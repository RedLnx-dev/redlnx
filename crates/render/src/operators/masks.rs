// RedLnx - 2026 - Read the manifesto : https://redlnx.dev
// Agpl3 - © Daniele Di Egidio
//
//
//                  ▄
//                  █   ▄
//                 █▀  ▄▀
//               ▄██▒▄▄█
//              ▄███▄▄███▄▄
//    ▒▒▒▒▒▒▒▒▒▄████████████      ██████╗ ███████╗██████╗ ██╗     ███╗   ██╗██╗  ██╗
//      ▒▒▒▒▒▒▀███████████▄██▄    ██╔══██╗██╔════╝██╔══██╗██║     ████╗  ██║╚██╗██╔╝
//        ▒▒▒▒▄████████████████   ██████╔╝█████╗  ██║  ██║██║     ██╔██╗ ██║ ╚███╔╝
//           ▄████████████████    ██╔══██╗██╔══╝  ██║  ██║██║     ██║╚██╗██║ ██╔██╗
//          ▄███████████▀▀▀▀▀▀    ██║  ██║███████╗██████╔╝███████╗██║ ╚████║██╔╝ ██╗
//          ██████▀▒▒▀██▄         ╚═╝  ╚═╝╚══════╝╚═════╝ ╚══════╝╚═╝  ╚═══╝╚═╝  ╚═╝
//         ████▀▀▒▒▒▒▒▀██▄
//        ██▀▀       ▒▒▒███
//       ▀▀              ▀▀█
//
//    "The old world is dying, and the new world struggles to be born: now is the time of monsters."
//    A. Gramsci
//

// SPDX-License-Identifier: AGPL-3.0-only
//
// Local adjustments through masks. Supports the two geometric mask types —
// Linear gradients and Radial gradients — plus content-based Range masks
// (luma / hue / sat selection). Top-level masks are image layers: the first
// array entry is visually on top, every selection is evaluated against the
// same pre-mask image, and layers composite bottom-to-top. A layer candidate
// is built by the weighted local apply; compositing then lets its selection
// occlude lower layers, even when its adjustments are neutral.
//
// Every mask resolves to a per-pixel weight map; how that weight becomes pixels
// differs by mask family:
//
//   * Linear / Radial (geometry): two passes sharing one weight map.
//       1. Relative exposure / contrast / temperature / tint applied inline.
//       2. The remaining MaskAdjustments fields, through the global develop
//          operators (`masks_local_ops`) run on a clone and blended back by
//          the weight: the only correct model for the spatial operators. See
//          `masks_local_ops.rs` for the field -> operator map and the fields
//          applied elsewhere (curve_refine_saturation / point_colors / curves).
//
//   * Range (content, no AI, no geometry): the per-pixel weight comes from
//     `masks_range::range_weight` on Point Color's output (the film and
//     toning rows between it and this row would grey or shift the colours),
//     frozen into a weight map before any of this mask's adjustments run, so
//     the point subset cannot shift the selection under the spatial ops; then
//     the same two-pass apply as Linear / Radial.
//
//   * Brush (geometry): weight map rasterized from the stroke polylines by
//     `masks_brush::brush_weight_map_oriented`, then the same two-pass apply as
//     Linear / Radial.
//
//   * Combined (composition): the component maps are resolved and folded per
//     combination mode by `masks_combined::combined_weight_map_oriented`, then the
//     same two-pass apply carries the CombinedMask's own adjustments.
//
//   * Subject / Sky / Background (semantic, AI as a primitive): the pipeline
//     never runs a model — a [`masks_semantic::MaskRasterSource`] resolves the
//     per-photo raster the producers cached, resampled to the render size and
//     snapped to the frame's edges by `masks_semantic::semantic_selection`,
//     then the same two-pass apply. With no raster registered the mask is
//     skipped (`apply` passes an empty source).

use rayon::prelude::*;
use redlnx_common::{
    LinearMask, Mask, MaskAdjustments, MaskCombinationMode, NativePointColorSample, RadialMask,
    RangeMask,
};

use crate::operators::colour::{native_point_color, skin_match, skin_tone};
use crate::operators::detail::DetailScale;
use crate::operators::masks_semantic::{MaskRasterSource, NoRasterSource, SemanticMaskKind};
use crate::operators::{
    masks_brush, masks_combined, masks_depth, masks_edge, masks_local_ops, masks_range,
    masks_refinement, masks_semantic,
};
use crate::pipeline::LinearImage;

/// Raster-less apply: semantic masks are skipped. Callers with a raster
/// producer use `apply_with_rasters`.
pub fn apply(image: &mut LinearImage, masks: &[Mask], detail_scale: DetailScale) {
    apply_with_rasters(image, masks, detail_scale, &NoRasterSource);
}

pub fn apply_with_rasters(
    image: &mut LinearImage,
    masks: &[Mask],
    detail_scale: DetailScale,
    rasters: &dyn MaskRasterSource,
) {
    apply_with_rasters_oriented(image, masks, detail_scale, rasters, None);
}

/// A Combined whose weight map is all zeros BY CONSTRUCTION, decided from the
/// mask description alone. Both resolvers agree on these two shapes without
/// looking at a pixel — `masks_combined::combined_weight_map_oriented` returns `vec![0.0]`
/// and the device `combined::evaluate` returns a fresh zero plane — so the row
/// can be skipped on the host, with no reduction pass and no readback to learn
/// what the description already says.
///
/// Only the two provable shapes live here. A zero child inside an `Add` is not
/// one of them (its siblings still contribute), and inferring further would mean
/// a third copy of the fold's semantics drifting against the two real ones.
fn yields_zero_weights(mask: &Mask) -> bool {
    let Mask::Combined(m) = mask else {
        return false;
    };
    m.mode == MaskCombinationMode::Overlap
        || !m.components.iter().any(masks_combined::component_enabled)
}

/// Whether this mask reaches its apply at all — the per-family gate the loop
/// below filters on and [`is_identity`] answers from. A semantic family still
/// counts as engaged without its raster: whether a producer cached one is not
/// knowable from the adjustments alone.
pub(crate) fn engages(mask: &Mask) -> bool {
    if yields_zero_weights(mask) {
        return false;
    }
    match mask {
        Mask::Radial(m) => m.enabled,
        Mask::Linear(m) => m.enabled,
        Mask::Range(m) => m.enabled,
        Mask::DepthRange(m) => m.enabled,
        Mask::Brush(m) => m.enabled && !m.strokes.is_empty(),
        Mask::Combined(m) => m.enabled && !m.components.is_empty(),
        Mask::Subject(m) => m.enabled,
        Mask::Sky(m) => m.enabled,
        Mask::Background(m) => m.enabled,
    }
}

/// No mask engages, so the row leaves the buffer untouched — what a caller
/// that must know whether this row writes asks.
pub fn is_identity(masks: &[Mask]) -> bool {
    !masks.iter().any(engages)
}

/// Whether a selection reads colours: a Range leaf, a top-level one enabled or
/// not (a skin match can take it as its target), or one reached through a
/// Combined's enabled components.
pub(crate) fn reads_colours(masks: &[Mask]) -> bool {
    fn range(mask: &Mask) -> bool {
        match mask {
            Mask::Range(_) => true,
            Mask::Combined(m) => m
                .components
                .iter()
                .filter(|component| masks_combined::component_enabled(component))
                .any(range),
            _ => false,
        }
    }
    masks.iter().any(range)
}

/// Point Color's output, kept by the `film_sim` row until the `masks` row
/// takes it for the Range selection.
#[derive(Default)]
pub struct SelectionColours(std::sync::Mutex<Option<LinearImage>>);

impl SelectionColours {
    pub(crate) fn keep(&self, image: &LinearImage) {
        *self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(image.clone());
    }

    pub(crate) fn take(&self) -> Option<LinearImage> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
    }
}

pub fn apply_with_rasters_oriented(
    image: &mut LinearImage,
    masks: &[Mask],
    detail_scale: DetailScale,
    rasters: &dyn MaskRasterSource,
    exif_orientation: Option<u16>,
) {
    apply_with_rasters_oriented_capture(
        image,
        None,
        masks,
        detail_scale,
        rasters,
        exif_orientation,
        None,
    );
}

/// `colours` is what the Range selections read; `None` = `image` itself.
pub(crate) fn apply_with_rasters_oriented_capture(
    image: &mut LinearImage,
    colours: Option<&LinearImage>,
    masks: &[Mask],
    detail_scale: DetailScale,
    rasters: &dyn MaskRasterSource,
    exif_orientation: Option<u16>,
    local_curves: Option<&crate::operators::curve::local::Capture>,
) {
    // Opens the selection transaction before the early return too: this arm is
    // also the atomic recovery of a resident run that already pushed layers.
    if let Some(capture) = local_curves {
        capture.begin();
    }
    if is_identity(masks) {
        return;
    }
    let base = image.clone();
    let colours = colours.unwrap_or(&base);
    // The layers first, bottom to top; then Retouch's fixes on what they made.
    let layers = masks
        .iter()
        .rev()
        .filter(|mask| engages(mask) && !mask_adjustments(mask).retouch);
    for mask in layers.chain(ordered_fixes(masks)) {
        let Some(weights) = selection_weights((&base, colours), mask, rasters, exif_orientation)
        else {
            continue;
        };
        if let Some(capture) = local_curves {
            capture.push(mask_adjustments(mask), weights.clone());
        }
        let adjustments = mask_adjustments(mask);
        // A layer edits the frozen pre-mask frame and covers the layers under
        // its selection; a fix edits the composed frame and covers nothing.
        let composed;
        let source = if adjustments.retouch {
            composed = image.clone();
            &composed
        } else {
            &base
        };
        let target = skin_target(
            (&base, colours),
            source,
            masks,
            adjustments,
            (rasters, exif_orientation),
            detail_scale,
        );
        let mut candidate = source.clone();
        apply_masked(
            source,
            &mut candidate,
            adjustments,
            &weights,
            detail_scale,
            target.as_ref(),
        );
        if adjustments.retouch {
            *image = candidate;
        } else {
            composite_layer(image, &base, &candidate, &weights);
        }
    }
}

/// Retouch's fixes, bottom to top, those that match a skin after the others:
/// the good skin a match reads is already the skin its fix made.
fn ordered_fixes(masks: &[Mask]) -> impl Iterator<Item = &Mask> {
    let fixes = || {
        masks
            .iter()
            .rev()
            .filter(|mask| engages(mask) && mask_adjustments(mask).retouch)
    };
    let matches =
        |mask: &&Mask| skin_match::resolve(mask_adjustments(mask).skin_match.as_ref()).is_some();
    fixes()
        .filter(move |mask| !matches(mask))
        .chain(fixes().filter(matches))
}

/// Whether a match of `adj` reads its `target` already made: both are
/// Retouch's fixes, and the target, matching nothing, ran first.
pub(crate) fn target_applied(adj: &MaskAdjustments, target: &Mask) -> bool {
    let target = mask_adjustments(target);
    adj.retouch && target.retouch && skin_match::resolve(target.skin_match.as_ref()).is_none()
}

/// `source` with every layer but Retouch's fixes applied: what a fix edits.
fn composed_layers(
    (source, colours): (&LinearImage, &LinearImage),
    masks: &[Mask],
    rasters: &dyn MaskRasterSource,
    exif_orientation: Option<u16>,
    detail_scale: DetailScale,
) -> LinearImage {
    let layers: Vec<Mask> = masks
        .iter()
        .filter(|mask| !mask_adjustments(mask).retouch)
        .cloned()
        .collect();
    let mut composed = source.clone();
    apply_with_rasters_oriented_capture(
        &mut composed,
        Some(colours),
        &layers,
        detail_scale,
        rasters,
        exif_orientation,
        None,
    );
    composed
}

/// The skin match's target mask, a top-level mask enabled or not: a mask can
/// stand as the reference without editing or occluding anything.
fn skin_target_mask<'a>(masks: &'a [Mask], adj: &MaskAdjustments) -> Option<&'a Mask> {
    skin_match::resolve(adj.skin_match.as_ref())?;
    let id = &adj.skin_match.as_ref()?.target_mask;
    masks.iter().find(|mask| mask_id(mask) == id)
}

/// The skin match's target: its target mask's selection on the pre-mask
/// `base` (Range on `colours`), and the medians of that skin on `measured` as
/// the mask edits it.
fn skin_target(
    selection: (&LinearImage, &LinearImage),
    measured: &LinearImage,
    masks: &[Mask],
    adj: &MaskAdjustments,
    (rasters, exif_orientation): (&dyn MaskRasterSource, Option<u16>),
    detail_scale: DetailScale,
) -> Option<masks_local_ops::SkinTarget> {
    let target = skin_target_mask(masks, adj)?;
    let weights = selection_weights(selection, target, rasters, exif_orientation)?;
    let analysis = if target_applied(adj, target) {
        skin_match::analyze(measured, &weights)
    } else {
        measure_target(measured, target, &weights, detail_scale)
    };
    let median = skin_match::target(&analysis)?;
    Some(masks_local_ops::SkinTarget { median, weights })
}

/// A target mask's skin on `measured` as that mask edits it (its own skin
/// match aside), or as it stands when the mask is off: the face the
/// photographer sees.
fn measure_target(
    measured: &LinearImage,
    target: &Mask,
    weights: &[f32],
    detail_scale: DetailScale,
) -> skin_match::SkinMatchAnalysis {
    if !engages(target) {
        return skin_match::analyze(measured, weights);
    }
    let mut edited = measured.clone();
    apply_masked(
        measured,
        &mut edited,
        mask_adjustments(target),
        weights,
        detail_scale,
        None,
    );
    skin_match::analyze(&edited, weights)
}

/// What Skin Match measures for top-level mask `mask_id`, as the render
/// does: the skin it moves (its selection less the target's) and, when the
/// target mask resolves, the target's skin. `None` when the mask is absent or
/// its raster is not resolved. The Range selections read `colours`.
pub fn skin_match_analyses(
    (source, colours): (&LinearImage, &LinearImage),
    masks: &[Mask],
    mask_id_wanted: &str,
    rasters: &dyn MaskRasterSource,
    exif_orientation: Option<u16>,
    detail_scale: DetailScale,
) -> Option<(
    skin_match::SkinMatchAnalysis,
    Option<skin_match::SkinMatchAnalysis>,
)> {
    let mask = masks.iter().find(|mask| mask_id(mask) == mask_id_wanted)?;
    let adj = mask_adjustments(mask);
    let weights = selection_weights((source, colours), mask, rasters, exif_orientation)?;
    let composed;
    let measured = if adj.retouch {
        composed = composed_layers(
            (source, colours),
            masks,
            rasters,
            exif_orientation,
            detail_scale,
        );
        &composed
    } else {
        source
    };
    let target = adj
        .skin_match
        .as_ref()
        .and_then(|skin_match| {
            masks
                .iter()
                .find(|mask| mask_id(mask) == skin_match.target_mask)
        })
        .and_then(|target| {
            let target_weights =
                selection_weights((source, colours), target, rasters, exif_orientation)?;
            let analysis = measure_target(measured, target, &target_weights, detail_scale);
            Some((analysis, target_weights))
        });
    let moved = match &target {
        Some((_, target_weights)) => skin_match::exclude(&weights, target_weights),
        None => weights,
    };
    Some((
        skin_match::analyze(measured, &moved),
        target.map(|(analysis, _)| analysis),
    ))
}

/// `mask`'s selection: Range reads `colours`, every other family `base`.
fn selection_weights(
    (base, colours): (&LinearImage, &LinearImage),
    mask: &Mask,
    rasters: &dyn MaskRasterSource,
    exif_orientation: Option<u16>,
) -> Option<Vec<f32>> {
    let raw = match mask {
        Mask::Radial(m) => radial_weight_map(base.width, base.height, m, exif_orientation),
        Mask::Linear(m) => linear_weight_map(base.width, base.height, m, exif_orientation),
        Mask::Range(m) => range_weight_map(colours, m),
        Mask::DepthRange(m) => masks_depth::depth_range_weight_map(
            base.width,
            base.height,
            rasters.raster(&m.depth_ref, SemanticMaskKind::Depth)?,
            m.near,
            m.far,
            m.feather,
        ),
        Mask::Brush(m) => masks_brush::brush_weight_map_from_source(base, m, exif_orientation),
        Mask::Combined(m) => {
            return Some(masks_combined::combined_weight_map_oriented(
                base,
                colours,
                m,
                rasters,
                exif_orientation,
            ));
        }
        Mask::Subject(m) => masks_semantic::semantic_selection(
            base,
            rasters,
            (&m.id, SemanticMaskKind::Subject),
            (m.density, m.invert),
            masks_edge::edge_stage(mask),
        )?,
        Mask::Sky(m) => masks_semantic::semantic_selection(
            base,
            rasters,
            (&m.id, SemanticMaskKind::landscape(m.region)),
            (m.density, m.invert),
            masks_edge::edge_stage(mask),
        )?,
        Mask::Background(m) => masks_semantic::semantic_selection(
            base,
            rasters,
            (&m.id, SemanticMaskKind::Background),
            (m.density, m.invert),
            masks_edge::edge_stage(mask),
        )?,
    };
    Some(masks_refinement::refine_weight_map(
        raw,
        base.width,
        base.height,
        &mask_adjustments(mask).selection_refinement,
    ))
}

fn mask_adjustments(mask: &Mask) -> &MaskAdjustments {
    match mask {
        Mask::Radial(m) => &m.adjustments,
        Mask::Linear(m) => &m.adjustments,
        Mask::Range(m) => &m.adjustments,
        Mask::DepthRange(m) => &m.adjustments,
        Mask::Brush(m) => &m.adjustments,
        Mask::Combined(m) => &m.adjustments,
        Mask::Subject(m) => &m.adjustments,
        Mask::Sky(m) => &m.adjustments,
        Mask::Background(m) => &m.adjustments,
    }
}

/// Reduce every native Point Color list and skin match in `mask` to its render
/// key: a skin match that does not engage, or its swatch, never renders.
pub(crate) fn key_point_colors(mask: &mut Mask) {
    let adjustments = match mask {
        Mask::Radial(m) => &mut m.adjustments,
        Mask::Linear(m) => &mut m.adjustments,
        Mask::Range(m) => &mut m.adjustments,
        Mask::DepthRange(m) => &mut m.adjustments,
        Mask::Brush(m) => &mut m.adjustments,
        Mask::Combined(m) => &mut m.adjustments,
        Mask::Subject(m) => &mut m.adjustments,
        Mask::Sky(m) => &mut m.adjustments,
        Mask::Background(m) => &mut m.adjustments,
    };
    adjustments.native_point_colors =
        native_point_color::render_key(&adjustments.native_point_colors);
    if skin_match::resolve(adjustments.skin_match.as_ref()).is_none() {
        adjustments.skin_match = None;
    }
    if let Mask::Combined(m) = mask {
        m.components.iter_mut().for_each(key_point_colors);
    }
}

fn composite_layer(
    accumulator: &mut LinearImage,
    base: &LinearImage,
    candidate: &LinearImage,
    weights: &[f32],
) {
    accumulator
        .pixels
        .par_iter_mut()
        .zip(base.pixels.par_iter())
        .zip(candidate.pixels.par_iter())
        .zip(weights.par_iter())
        .for_each(|(((out, base), candidate), &weight)| {
            let lower = 1.0 - weight.clamp(0.0, 1.0);
            for channel in 0..3 {
                out[channel] = candidate[channel] + lower * (out[channel] - base[channel]);
            }
        });
}

/// Apply one mask's adjustments to `image` over its per-pixel `weights`:
/// first the relative point adjustments, then the full-MaskAdjustments
/// operators that reuse the global develop operators.
fn apply_masked(
    source: &LinearImage,
    image: &mut LinearImage,
    adj: &MaskAdjustments,
    weights: &[f32],
    detail_scale: DetailScale,
    skin_target: Option<&masks_local_ops::SkinTarget>,
) {
    apply_point_subset(image, adj, weights);
    masks_local_ops::apply(source, image, adj, weights, detail_scale, skin_target);
    for sample in crate::operators::colour::native_point_color::resolve(&adj.native_point_colors)
        .into_iter()
        .filter(|sample| sample.skin_tone > 0.0)
    {
        let combined =
            crate::operators::colour::native_point_color::skin_weights(source, weights, sample);
        crate::operators::colour::skin_tone::apply(image, &combined, sample.skin_tone);
    }
}

pub(crate) fn mask_id(mask: &Mask) -> &str {
    match mask {
        Mask::Radial(m) => &m.id,
        Mask::Linear(m) => &m.id,
        Mask::Range(m) => &m.id,
        Mask::DepthRange(m) => &m.id,
        Mask::Brush(m) => &m.id,
        Mask::Combined(m) => &m.id,
        Mask::Subject(m) => &m.id,
        Mask::Sky(m) => &m.id,
        Mask::Background(m) => &m.id,
    }
}

/// The selection of mask `mask_id`, a top-level mask or a component, on the
/// frozen pre-mask `source`, Range on `colours`. `None` when the mask is
/// absent or its raster is not resolved.
pub fn mask_selection_weights(
    selection: (&LinearImage, &LinearImage),
    masks: &[Mask],
    mask_id_wanted: &str,
    rasters: &dyn MaskRasterSource,
    exif_orientation: Option<u16>,
) -> Option<Vec<f32>> {
    fn find<'a>(masks: &'a [Mask], id: &str) -> Option<&'a Mask> {
        masks.iter().find_map(|mask| match mask {
            _ if mask_id(mask) == id => Some(mask),
            Mask::Combined(m) => find(&m.components, id),
            _ => None,
        })
    }
    selection_weights(
        selection,
        find(masks, mask_id_wanted)?,
        rasters,
        exif_orientation,
    )
}

/// Where `sample` acts inside top-level mask `mask_id`: the mask's applied
/// weight times the sample's colour membership, on the frozen pre-mask
/// `source`, the mask's Range on `colours`. `None` when the mask is absent or
/// its raster is not resolved.
pub fn point_color_range_weights(
    (source, colours): (&LinearImage, &LinearImage),
    masks: &[Mask],
    mask_id_wanted: &str,
    sample: &NativePointColorSample,
    rasters: &dyn MaskRasterSource,
    exif_orientation: Option<u16>,
) -> Option<Vec<f32>> {
    let mask = masks.iter().find(|mask| mask_id(mask) == mask_id_wanted)?;
    let selection = native_point_color::selection(sample)?;
    let weights = selection_weights((source, colours), mask, rasters, exif_orientation)?;
    Some(native_point_color::range_weights(
        source, &weights, selection,
    ))
}

/// What Skin Tone decides inside top-level mask `mask_id`: the analysis its
/// apply runs, on the candidate it runs on. With `sample` it is that native
/// sample's control, measured after the local ops and the earlier skin
/// samples; without, the mask-wide control. The Range selections read
/// `colours`. `None` when the mask is absent or its raster is not resolved.
pub fn skin_tone_analysis(
    (source, colours): (&LinearImage, &LinearImage),
    masks: &[Mask],
    mask_id_wanted: &str,
    sample: Option<&NativePointColorSample>,
    rasters: &dyn MaskRasterSource,
    exif_orientation: Option<u16>,
    detail_scale: DetailScale,
) -> Option<skin_tone::SkinToneAnalysis> {
    let mask = masks.iter().find(|mask| mask_id(mask) == mask_id_wanted)?;
    let adj = mask_adjustments(mask);
    let weights = selection_weights((source, colours), mask, rasters, exif_orientation)?;
    let base = source;
    // A Retouch fix edits the frame the layers composed.
    let composed;
    let source = if adj.retouch {
        composed = composed_layers(
            (base, colours),
            masks,
            rasters,
            exif_orientation,
            detail_scale,
        );
        &composed
    } else {
        base
    };
    let mut candidate = source.clone();
    apply_point_subset(&mut candidate, adj, &weights);
    let Some(sample) = sample else {
        masks_local_ops::apply_before_skin(source, &mut candidate, adj, &weights, detail_scale);
        return Some(skin_tone::analyze(&candidate, &weights));
    };
    let target = skin_target(
        (base, colours),
        source,
        masks,
        adj,
        (rasters, exif_orientation),
        detail_scale,
    );
    masks_local_ops::apply(
        source,
        &mut candidate,
        adj,
        &weights,
        detail_scale,
        target.as_ref(),
    );
    for earlier in adj
        .native_point_colors
        .iter()
        .take_while(|earlier| earlier.id != sample.id)
    {
        for plan in native_point_color::resolve(std::slice::from_ref(earlier))
            .into_iter()
            .filter(|plan| plan.skin_tone > 0.0)
        {
            let combined = native_point_color::skin_weights(source, &weights, plan);
            skin_tone::apply(&mut candidate, &combined, plan.skin_tone);
        }
    }
    let selection = native_point_color::selection(sample)?;
    let combined = native_point_color::range_weights(source, &weights, selection);
    Some(skin_tone::analyze(&candidate, &combined))
}

/// Per-pixel relative adjustments, weighted by the mask.
fn apply_point_subset(image: &mut LinearImage, adj: &MaskAdjustments, weights: &[f32]) {
    let balance = crate::operators::basic::white_balance::local_matrix(adj.temperature, adj.tint);
    image.pixels.par_iter_mut().enumerate().for_each(|(i, px)| {
        let weight = weights[i];
        if weight <= 1e-4 {
            return;
        }
        apply_local_adjustments(px, adj, weight, balance.as_ref());
    });
}

/// Per-pixel weight map for a radial gradient mask (smoothstep falloff,
/// optional invert).
pub(crate) fn radial_weight_map(
    width: u32,
    height: u32,
    mask: &RadialMask,
    exif_orientation: Option<u16>,
) -> Vec<f32> {
    let [cx, cy, outer, aspect, inner, angle] =
        super::masks_geometry::radial(width, height, mask, exif_orientation);
    let (sin, cos) = angle.sin_cos();
    let invert = mask.invert;
    let pixels_w = width as usize;
    let n = (width as usize) * (height as usize);

    (0..n)
        .into_par_iter()
        .map(|i| {
            let x = (i % pixels_w) as f32;
            let y = (i / pixels_w) as f32;
            // The offset turned back into the ellipse's own axes.
            let (ox, oy) = (x - cx, y - cy);
            let dx = (ox * cos + oy * sin) / aspect;
            let dy = oy * cos - ox * sin;
            let dist = (dx * dx + dy * dy).sqrt();
            let mut weight = if dist <= inner {
                1.0
            } else if dist >= outer {
                0.0
            } else {
                let t = (dist - inner) / (outer - inner).max(1e-3);
                1.0 - t * t * (3.0 - 2.0 * t) // smoothstep falloff
            };
            if invert {
                weight = 1.0 - weight;
            }
            weight
        })
        .collect()
}

/// Per-pixel weight map for a linear gradient mask.
pub(crate) fn linear_weight_map(
    width: u32,
    height: u32,
    mask: &LinearMask,
    exif_orientation: Option<u16>,
) -> Vec<f32> {
    let [sx, sy, dx, dy, band] =
        super::masks_geometry::linear(width, height, mask, exif_orientation);
    let invert = mask.invert;
    let pixels_w = width as usize;
    let n = (width as usize) * (height as usize);

    (0..n)
        .into_par_iter()
        .map(|i| {
            let x = (i % pixels_w) as f32;
            let y = (i / pixels_w) as f32;
            let proj = (x - sx) * dx + (y - sy) * dy;
            let t = (proj / band).clamp(0.0, 1.0);
            let mut weight = 1.0 - t * t * (3.0 - 2.0 * t);
            if invert {
                weight = 1.0 - weight;
            }
            weight
        })
        .collect()
}

/// Content-based Range mask weight map: luma/hue/sat selection rather than
/// geometry, so there is no spatial term — each pixel is judged on its own
/// (pre-adjustment) value. Shared with `masks_combined` for Range components.
pub(crate) fn range_weight_map(image: &LinearImage, mask: &RangeMask) -> Vec<f32> {
    image
        .pixels
        .par_iter()
        .map(|px| masks_range::range_weight(*px, &mask.color_range, &mask.luminance_range))
        .collect()
}

fn apply_local_adjustments(
    px: &mut [f32; 3],
    adj: &MaskAdjustments,
    weight: f32,
    balance: Option<&[[f32; 3]; 3]>,
) {
    if adj.exposure.abs() > 1e-3 || adj.contrast.abs() > 0.5 {
        let luma = crate::color::luma_linear(*px);
        if luma > 1e-6 {
            let warped = crate::operators::colour::tone_curve_unified::scene_linear_precurve(
                luma,
                adj.exposure,
                adj.contrast / 100.0,
            );
            let gain = warped / luma;
            let blended_gain = 1.0 + (gain - 1.0) * weight;
            for v in px.iter_mut() {
                *v *= blended_gain;
            }
        }
    }
    // Temp and Tint: the Basic panel's balance, from `local_matrix`.
    if let Some(balance) = balance {
        let target = crate::color::mat3_mul_vec3(balance, *px);
        for channel in 0..3 {
            px[channel] += (target[channel] - px[channel]) * weight;
        }
    }
}

#[cfg(test)]
#[path = "masks_layer_tests.rs"]
mod layer_tests;

#[cfg(test)]
#[path = "masks_tests.rs"]
mod tests;
