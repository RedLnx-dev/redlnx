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
// Combined-mask weight map: resolves each enabled component to its own weight
// map (recursively for nested Combined) and folds them per combination mode:
//
//   * Intersect — product of the component maps (fuzzy AND).
//   * Add      — probabilistic union `1 - Π(1 - w)` (fuzzy OR).
//   * Subtract — first enabled component is the base, every later one is
//                carved out: `base · Π(1 - w)`.
//   * Overlap  — no verified reference: resolves to a zero map, so the mask
//                keeps its pre-existing skip behaviour instead of guessing
//                math.
//
// Semantic components (Subject / Sky / Background) resolve through the same
// `MaskRasterSource` seam as the top-level semantic masks: a producer-cached
// raster becomes the component's weight map; absent raster = weight 0 (the
// pre-existing behaviour, so callers without a producer are unchanged).
// A Combined with no resolvable components yields a zero map: an empty
// Intersect must not degenerate to a full-frame weight-1 apply.

use rayon::prelude::*;
use redlnx_common::{CombinedMask, Mask, MaskAdjustments, MaskCombinationMode};

use crate::operators::masks_semantic::{MaskRasterSource, SemanticMaskKind};
use crate::operators::{
    masks, masks_brush, masks_depth, masks_edge, masks_refinement, masks_semantic,
};
use crate::pipeline::LinearImage;

/// Per-pixel weight map (0..1) for a Combined mask. Pure: never mutates its
/// inputs. The Range components read `colours`, every other component `image`.
pub fn combined_weight_map_oriented(
    image: &LinearImage,
    colours: &LinearImage,
    mask: &CombinedMask,
    rasters: &dyn MaskRasterSource,
    exif_orientation: Option<u16>,
) -> Vec<f32> {
    let n = (image.width as usize) * (image.height as usize);
    if mask.mode == MaskCombinationMode::Overlap {
        return vec![0.0; n];
    }
    // A missing persisted click is not an empty Subtract operand: treating it
    // as zero would widen the edited area. Suppress the whole composite until
    // its exact raster is available; export additionally reports an error.
    if mask
        .components
        .iter()
        .any(|component| missing_exact_component(component, rasters))
    {
        return vec![0.0; n];
    }
    let mut maps = mask
        .components
        .iter()
        .filter(|c| component_enabled(c))
        .map(|c| component_weight_map(image, colours, c, rasters, exif_orientation));

    let Some(base) = maps.next() else {
        return vec![0.0; n];
    };
    let combined = maps.fold(base, |mut acc, next| {
        combine_into(&mut acc, &next, mask.mode);
        acc
    });
    masks_refinement::refine_weight_map(
        combined,
        image.width,
        image.height,
        &mask.adjustments.selection_refinement,
    )
}

fn missing_exact_component(mask: &Mask, rasters: &dyn MaskRasterSource) -> bool {
    match mask {
        Mask::Subject(subject) => {
            subject.enabled
                && rasters.requires_exact_id(&subject.id)
                && rasters
                    .raster(&subject.id, SemanticMaskKind::Subject)
                    .is_none()
        }
        Mask::Combined(combined) => {
            combined.enabled
                && combined
                    .components
                    .iter()
                    .any(|child| missing_exact_component(child, rasters))
        }
        _ => false,
    }
}

/// Fold one more component map into the accumulator, per mode. Overlap is
/// unreachable here (`combined_weight_map_oriented` returns early).
fn combine_into(acc: &mut [f32], next: &[f32], mode: MaskCombinationMode) {
    acc.par_iter_mut()
        .zip(next.par_iter())
        .for_each(|(a, &b)| match mode {
            MaskCombinationMode::Intersect => *a *= b,
            MaskCombinationMode::Add => *a = *a + b - *a * b,
            MaskCombinationMode::Subtract => *a *= 1.0 - b,
            MaskCombinationMode::Overlap => unreachable!("Overlap short-circuits to a zero map"),
        });
}

/// Weight map for a single component. Semantic variants resolve through the
/// raster source; without a cached raster they keep the zero-weight skip.
fn component_weight_map(
    image: &LinearImage,
    colours: &LinearImage,
    mask: &Mask,
    rasters: &dyn MaskRasterSource,
    exif_orientation: Option<u16>,
) -> Vec<f32> {
    match mask {
        Mask::Radial(m) => refine_leaf(
            image,
            masks::radial_weight_map(image.width, image.height, m, exif_orientation),
            &m.adjustments,
        ),
        Mask::Linear(m) => refine_leaf(
            image,
            masks::linear_weight_map(image.width, image.height, m, exif_orientation),
            &m.adjustments,
        ),
        // Same source-aware brush resolution as a top-level Brush mask: a
        // component with Auto Mask gets the colour-affinity gate here too.
        Mask::Brush(m) => refine_leaf(
            image,
            masks_brush::brush_weight_map_from_source(image, m, exif_orientation),
            &m.adjustments,
        ),
        Mask::Range(m) => refine_leaf(image, masks::range_weight_map(colours, m), &m.adjustments),
        Mask::DepthRange(m) => match rasters.raster(&m.depth_ref, SemanticMaskKind::Depth) {
            Some(raster) => refine_leaf(
                image,
                masks_depth::depth_range_weight_map(
                    image.width,
                    image.height,
                    raster,
                    m.near,
                    m.far,
                    m.feather,
                ),
                &m.adjustments,
            ),
            None => vec![0.0; (image.width as usize) * (image.height as usize)],
        },
        Mask::Combined(m) => {
            combined_weight_map_oriented(image, colours, m, rasters, exif_orientation)
        }
        Mask::Subject(m) => refine_leaf(
            image,
            semantic_component_map(
                image,
                rasters,
                (&m.id, SemanticMaskKind::Subject),
                (m.density, m.invert),
                masks_edge::edge_stage(mask),
            ),
            &m.adjustments,
        ),
        Mask::Sky(m) => refine_leaf(
            image,
            semantic_component_map(
                image,
                rasters,
                (&m.id, SemanticMaskKind::landscape(m.region)),
                (m.density, m.invert),
                masks_edge::edge_stage(mask),
            ),
            &m.adjustments,
        ),
        Mask::Background(m) => refine_leaf(
            image,
            semantic_component_map(
                image,
                rasters,
                (&m.id, SemanticMaskKind::Background),
                (m.density, m.invert),
                masks_edge::edge_stage(mask),
            ),
            &m.adjustments,
        ),
    }
}

fn refine_leaf(image: &LinearImage, weights: Vec<f32>, adjustments: &MaskAdjustments) -> Vec<f32> {
    masks_refinement::refine_weight_map(
        weights,
        image.width,
        image.height,
        &adjustments.selection_refinement,
    )
}

/// Semantic component: the cached raster resolved with the same
/// density/invert semantics as a top-level semantic mask; zero map when no
/// raster is cached.
fn semantic_component_map(
    image: &LinearImage,
    rasters: &dyn MaskRasterSource,
    (mask_id, kind): (&str, SemanticMaskKind),
    selection: (f32, bool),
    stage: masks_edge::EdgeStage,
) -> Vec<f32> {
    masks_semantic::semantic_selection(image, rasters, (mask_id, kind), selection, stage)
        .unwrap_or_else(|| vec![0.0; (image.width as usize) * (image.height as usize)])
}

pub(crate) fn component_enabled(mask: &Mask) -> bool {
    match mask {
        Mask::Subject(m) => m.enabled,
        Mask::Sky(m) => m.enabled,
        Mask::Background(m) => m.enabled,
        Mask::Radial(m) => m.enabled,
        Mask::Linear(m) => m.enabled,
        Mask::Brush(m) => m.enabled,
        Mask::Range(m) => m.enabled,
        Mask::DepthRange(m) => m.enabled,
        Mask::Combined(m) => m.enabled,
    }
}
