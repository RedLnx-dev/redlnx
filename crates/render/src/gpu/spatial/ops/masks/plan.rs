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
// Plans carry immutable editorial parameters and raster ownership, never a
// render-sized host selection. Range reads Point Color's output when the run
// kept it; every other content-based selection reads the pre-mask GPU frame.

use super::tone::Statistic;
use crate::operators::basic::contrast_texture::ContrastTextureParams;
use crate::operators::detail::DetailScale;
use crate::operators::{
    masks,
    masks_semantic::{MaskRasterSource, OwnedMaskRaster, SemanticMaskKind},
};
use redlnx_common::{Mask, MaskAdjustments};
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub(crate) struct MaskGpuPlan {
    pub masks: Vec<Mask>,
    pub scale: DetailScale,
    pub orientation: Option<u16>,
    pub rasters: HashMap<(String, SemanticMaskKind), Result<OwnedMaskRaster, String>>,
    pub local_curves: Option<std::sync::Arc<crate::operators::curve::local::Capture>>,
    /// The canvas window of a regional run: selections resolve on the canvas
    /// and evaluate at each buffer pixel's canvas position.
    pub window: crate::gpu::spatial::plumbing::CanvasWindow,
    pub tone_reference: super::ToneReference,
    /// The top-level masks the skin matches of `masks` take their target
    /// skin from, enabled or not.
    pub skin_targets: Vec<Mask>,
    /// Point Color's output is kept in this run for the Range selection.
    pub keeps_colours: bool,
}

impl MaskGpuPlan {
    pub(crate) fn selection(mask: &Mask, scale: DetailScale, orientation: Option<u16>) -> Self {
        Self {
            masks: vec![mask.clone()],
            scale,
            orientation,
            rasters: HashMap::new(),
            local_curves: None,
            window: None,
            tone_reference: super::ToneReference::Measure,
            skin_targets: Vec::new(),
            keeps_colours: false,
        }
    }

    /// The target mask of `adjustments`' skin match, when it engages.
    pub(super) fn skin_target(&self, adjustments: &MaskAdjustments) -> Option<&Mask> {
        crate::operators::colour::skin_match::resolve(adjustments.skin_match.as_ref())?;
        let id = &adjustments.skin_match.as_ref()?.target_mask;
        self.skin_targets
            .iter()
            .find(|mask| masks::mask_id(mask) == id)
    }
    pub(crate) fn selection_region_support(&self, canvas: (u32, u32)) -> Option<(u32, u32)> {
        selection_support(self.masks.first()?, canvas)
    }

    pub fn resolve(masks: &[Mask], scale: DetailScale, orientation: Option<u16>) -> Option<Self> {
        let engaged: Vec<Mask> = masks
            .iter()
            .filter(|m| masks::engages(m))
            .cloned()
            .collect();
        let mut skin_targets: Vec<Mask> = Vec::new();
        for adjustments in engaged.iter().map(|mask| mask.adjustments()) {
            if crate::operators::colour::skin_match::resolve(adjustments.skin_match.as_ref())
                .is_none()
            {
                continue;
            }
            let Some(id) = adjustments.skin_match.as_ref().map(|m| &m.target_mask) else {
                continue;
            };
            if let Some(target) = masks.iter().find(|mask| masks::mask_id(mask) == id)
                && !skin_targets.iter().any(|kept| masks::mask_id(kept) == id)
            {
                skin_targets.push(target.clone());
            }
        }
        (!masks::is_identity(masks)).then(|| Self {
            masks: engaged,
            scale,
            orientation,
            rasters: HashMap::new(),
            local_curves: None,
            window: None,
            tone_reference: super::ToneReference::Measure,
            skin_targets,
            keeps_colours: false,
        })
    }

    /// The regional support of the mask row on `canvas`: the widest mask's
    /// selection support (or its skin match target's) plus its local edits'.
    /// Layers composite from the frozen pre-mask frame, so their supports do
    /// not add up; each fix edits the frame the layers and the fixes before it
    /// composed, so its support adds to theirs. `None` = a mask feeds the
    /// display seam's local curves (which need the whole selection plane), or
    /// reads what a region cannot see and no whole frame measured for it (see
    /// `ToneReference`): an Auto Mask's selection and defringe's mean edge,
    /// measured on this canvas only, and the tone anchor and EV statistics,
    /// the haze ambient or the skin medians.
    pub fn region_support(&self, canvas: (u32, u32)) -> Option<(u32, u32)> {
        let device = crate::gpu::context::current().map(|ctx| ctx.device.clone());
        let capture = match (&self.tone_reference, &device) {
            (super::ToneReference::Mapped(capture), Some(device)) => Some((capture, device)),
            _ => None,
        };
        self.support(
            canvas,
            &|index, statistic| {
                capture.is_some_and(|(capture, device)| match statistic {
                    None => capture.covers(index, device),
                    Some(statistic) => capture
                        .statistic(index, statistic, device, canvas)
                        .is_some(),
                })
            },
            &|index, params| {
                capture
                    .and_then(|(capture, device)| capture.clarity(index, params, device))
                    .map_or(0, |grids| grids.levels())
            },
        )
    }

    /// Whether the row develops in regions of a whole frame once that frame's
    /// statistics are measured (`super::measure_resident`): every one its
    /// masks read is a layer's, and the EV grid of the frame maps onto its own
    /// regions exactly. A fix reads the frame the layers composed, a kept
    /// Range colour frame lives only in its run.
    pub(crate) fn measurable(&self, canvas: (u32, u32)) -> bool {
        !self.keeps_colours
            && crate::gpu::spatial::ops::tone_log::maps_own_grid_exactly(canvas.0, canvas.1)
            && self
                .masks
                .iter()
                .all(|mask| !mask.adjustments().retouch || analysis(mask.adjustments()).is_none())
            && self.support(canvas, &|_, _| true, &|_, _| 0).is_some()
    }

    /// The layers whose statistics [`super::measure_resident`] measures.
    pub(crate) fn measured_layers(&self) -> usize {
        self.masks
            .iter()
            .filter(|mask| analysis(mask.adjustments()).is_some())
            .count()
    }

    /// [`Self::region_support`] with the statistics `mapped` says a region of
    /// the mask at an index binds, and the coarse Clarity levels `clarity`
    /// says it maps. A skin match also reads its target's selection.
    fn support(
        &self,
        canvas: (u32, u32),
        mapped: &dyn Fn(usize, Option<Statistic>) -> bool,
        clarity: &dyn Fn(usize, &ContrastTextureParams) -> usize,
    ) -> Option<(u32, u32)> {
        let lcm = crate::gpu::spatial::plumbing::lcm;
        let (mut layers, mut fixes, mut align_total) = (0_u32, 0_u32, 1_u32);
        for (index, mask) in self.masks.iter().enumerate() {
            let adjustments = mask.adjustments();
            if crate::operators::curve::local::resolve(adjustments).is_some() {
                return None;
            }
            // An Auto Mask's selection is measured on the whole frame and
            // cropped to the region: it reads nothing around it there.
            let (mut halo, mut align) = match selection_support(mask, canvas) {
                Some(support) => support,
                None if kept_selection(mask) && mapped(index, Some(Statistic::Selection)) => (0, 1),
                None => return None,
            };
            if let Some(target) = self.skin_target(adjustments) {
                let (target_halo, target_align) = selection_support(target, canvas)?;
                halo = halo.max(target_halo);
                align = lcm(align, target_align);
            }
            for (step, step_align) in local_edit_supports(
                adjustments,
                self.scale,
                canvas,
                &|statistic| mapped(index, statistic),
                &|params| clarity(index, params),
            )? {
                halo = halo.checked_add(step)?;
                align = lcm(align, step_align);
            }
            if adjustments.retouch {
                fixes = fixes.checked_add(halo)?;
            } else {
                layers = layers.max(halo);
            }
            align_total = lcm(align_total, align);
        }
        Some((layers.checked_add(fixes)?, align_total))
    }

    pub fn bind(&mut self, source: &dyn MaskRasterSource) {
        self.rasters.clear();
        for mask in self.masks.iter().chain(&self.skin_targets) {
            bind_mask(mask, source, &mut self.rasters);
        }
    }

    pub fn bind_local_curves(
        &mut self,
        capture: Option<std::sync::Arc<crate::operators::curve::local::Capture>>,
    ) {
        self.local_curves = capture;
    }
}

/// Whether a mask's selection reads pixels anywhere in the frame, so a region
/// crops the plane a whole frame measured: an Auto Mask brush.
pub(super) fn kept_selection(mask: &Mask) -> bool {
    matches!(mask, Mask::Brush(brush) if brush.auto_mask)
}

/// The support of a mask's selection plane: shapes, dabs, colour/luminance
/// ranges and depth are pointwise at the canvas position; a semantic raster
/// reaches as far as its render stage (`masks_edge::fine_halo`, and the
/// colour edge's halo after it); the
/// refinement's dilate/erode radii and feather blur add to it, a combination
/// takes its widest child and its own refinement.
fn selection_support(mask: &Mask, canvas: (u32, u32)) -> Option<(u32, u32)> {
    let lcm = crate::gpu::spatial::plumbing::lcm;
    let (mut halo, mut align) = match mask {
        Mask::Brush(brush) if brush.auto_mask => return None,
        Mask::Combined(combined)
            if combined.mode == redlnx_common::MaskCombinationMode::Overlap =>
        {
            return Some((0, 1));
        }
        Mask::Combined(combined) => {
            let mut widest = (0_u32, 1_u32);
            for child in combined
                .components
                .iter()
                .filter(|child| crate::operators::masks_combined::component_enabled(child))
            {
                let (halo, align) = selection_support(child, canvas)?;
                widest = (widest.0.max(halo), lcm(widest.1, align));
            }
            widest
        }
        Mask::Subject(_) | Mask::Sky(_) | Mask::Background(_) => {
            use crate::operators::masks_edge::{self, ColourBand, EdgeStage};
            let colour = match masks_edge::edge_stage(mask) {
                EdgeStage::Colour => ColourBand::new(canvas).halo(),
                EdgeStage::Snap => 0,
            };
            // The sky's colour edge, the vegetation's too, climbs and filters
            // past the colour band's halo.
            let sky = match mask {
                Mask::Sky(sky)
                    if matches!(
                        sky.region,
                        redlnx_common::LandscapeRegion::Sky
                            | redlnx_common::LandscapeRegion::Vegetation
                    ) =>
                {
                    ColourBand::new(canvas).halo() + super::sky_colour::halo(canvas)
                }
                _ => 0,
            };
            // The Subject's light share reads past the snap's halo.
            let share = match mask {
                Mask::Subject(subject) if subject.selection.is_subject() => {
                    super::subject_share::halo()
                }
                _ => 0,
            };
            (masks_edge::fine_halo() + colour.max(sky) + share, 1)
        }
        _ => (0, 1),
    };
    let plan = crate::operators::masks_refinement::resolve(
        &mask.adjustments().selection_refinement,
        canvas.0.min(canvas.1) as usize,
    );
    halo = halo.checked_add(u32::try_from(plan.expand + plan.border).ok()?)?;
    if plan.feather > 0 {
        let (blur, blur_align) =
            crate::gpu::spatial::plumbing::gaussian_support(plan.feather as f32 / 3.0);
        halo = halo.checked_add(blur)?;
        align = lcm(align, blur_align);
    }
    Some((halo, align))
}

/// The supports of a mask's local edits, in order; each reads the previous
/// one's result around it. The tone/colour pass before them is pointwise. The
/// local tone row, a positive dehaze and the skin rotations reduce a frame
/// statistic: they have a support only when it is mapped (`mapped`: `None`
/// the tone row's, `Some` the others'). The halo-gated Clarity's coarsest
/// `clarity(plan)` levels map a lower tier's and read nothing around it.
fn local_edit_supports(
    adjustments: &MaskAdjustments,
    scale: DetailScale,
    canvas: (u32, u32),
    mapped: &dyn Fn(Option<Statistic>) -> bool,
    clarity: &dyn Fn(&ContrastTextureParams) -> usize,
) -> Option<Vec<(u32, u32)>> {
    use crate::gpu::spatial::ops;
    use crate::operators::masks_local_ops::{LocalOp, clarity_mode};
    let skin_points =
        crate::operators::colour::native_point_color::resolve(&adjustments.native_point_colors)
            .iter()
            .filter(|sample| sample.skin_tone > 0.0)
            .count();
    if (0..skin_points).any(|point| !mapped(Some(Statistic::Skin(point + 1)))) {
        return None;
    }
    crate::operators::masks_local_ops::resolve(adjustments)
        .into_iter()
        .map(|op| match op {
            LocalOp::Tone(_) if mapped(None) => Some((0, 1)),
            // The mist glow reads no statistic: sized on the canvas.
            LocalOp::Dehaze(params) if params.amount < 0.0 => {
                ops::dehaze::region_support(params.amount, scale, canvas, false)
            }
            LocalOp::Dehaze(params) if mapped(Some(Statistic::Haze)) => {
                ops::dehaze::region_support(params.amount, scale, canvas, true)
            }
            LocalOp::Skin(_) if mapped(Some(Statistic::Skin(0))) => Some((0, 1)),
            LocalOp::SkinMatch(_) if mapped(Some(Statistic::SkinMatch)) => Some((0, 1)),
            LocalOp::Defringe(_) if mapped(Some(Statistic::Defringe)) => {
                Some(ops::defringe::mask_region_support(scale))
            }
            LocalOp::Tone(_)
            | LocalOp::Dehaze(_)
            | LocalOp::Defringe(_)
            | LocalOp::Skin(_)
            | LocalOp::SkinMatch(_) => None,
            LocalOp::Clarity(params) => match clarity_mode(&params) {
                redlnx_common::ClarityMode::HybridGate => {
                    let plan = crate::operators::basic::clarity_hybrid::params(
                        params.texture,
                        params.clarity,
                    );
                    let kept = clarity(&plan);
                    Some(ops::contrast_texture::region_support_mapped(
                        &plan, scale, canvas, kept,
                    ))
                }
                mode => ops::clarity::region_support(
                    params.texture,
                    params.clarity,
                    mode,
                    scale,
                    canvas,
                ),
            },
            LocalOp::Sharpen(params) => Some((ops::sharpen::region_halo(&params, scale), 1)),
            LocalOp::Nr(luma, chroma) => Some(ops::nr::region_support(&luma, &chroma, scale)),
            // Two 3x3 passes: the chroma median, then its use.
            LocalOp::Moire(_) => Some((2, 1)),
            LocalOp::Hsl(hsl) => Some(
                ops::hsl::resolve(&hsl, scale, 0.0)
                    .map_or((0, 1), |payload| ops::hsl::region_support(&payload)),
            ),
            // Pointwise; grain reads the canvas window.
            LocalOp::Vibrance(_)
            | LocalOp::NativePointColor(_)
            | LocalOp::Grading(_)
            | LocalOp::Grain(_) => Some((0, 1)),
        })
        .collect()
}

/// What the whole-frame analysis of a mask's statistics runs
/// (`super::measure_resident`).
pub(super) struct Analysis {
    /// Its first local edits, through the last that reduces a frame
    /// statistic or keeps the halo-gated Clarity's coarse levels; all of them
    /// when a skin Point Color takes its medians after them.
    pub ops: usize,
    /// One of those, or a skin Point Color, reads the pre-mask frame beside
    /// the mask's own result.
    pub reads_base: bool,
}

/// The analysis of a mask's statistics; `None` = no edit of it reads one.
pub(super) fn analysis(adjustments: &MaskAdjustments) -> Option<Analysis> {
    use crate::operators::masks_local_ops::{LocalOp, clarity_mode};
    let ops = crate::operators::masks_local_ops::resolve(adjustments);
    let skin_points =
        crate::operators::colour::native_point_color::resolve(&adjustments.native_point_colors)
            .iter()
            .any(|sample| sample.skin_tone > 0.0);
    let through = if skin_points {
        ops.len()
    } else {
        ops.iter().rposition(|op| match op {
            LocalOp::Tone(_) | LocalOp::Skin(_) | LocalOp::SkinMatch(_) | LocalOp::Defringe(_) => {
                true
            }
            LocalOp::Dehaze(params) => params.amount >= 0.0,
            LocalOp::Clarity(params) => {
                clarity_mode(params) == redlnx_common::ClarityMode::HybridGate
            }
            _ => false,
        })? + 1
    };
    let reads_base = skin_points
        || ops[..through]
            .iter()
            .any(|op| matches!(op, LocalOp::NativePointColor(_) | LocalOp::SkinMatch(_)));
    Some(Analysis {
        ops: through,
        reads_base,
    })
}

/// Whether an engaged mask rotates skin, by its Skin Tone, a skin Point Color
/// or a skin match: a region maps those medians from a lower tier.
pub(crate) fn rotates_skin(masks: &[Mask]) -> bool {
    use crate::operators::masks_local_ops::LocalOp;
    masks
        .iter()
        .filter(|mask| masks::engages(mask))
        .any(|mask| {
            let adjustments = mask.adjustments();
            crate::operators::masks_local_ops::resolve(adjustments)
                .iter()
                .any(|op| matches!(op, LocalOp::Skin(_) | LocalOp::SkinMatch(_)))
                || crate::operators::colour::native_point_color::resolve(
                    &adjustments.native_point_colors,
                )
                .iter()
                .any(|sample| sample.skin_tone > 0.0)
        })
}

fn bind_mask(
    mask: &Mask,
    source: &dyn MaskRasterSource,
    output: &mut HashMap<(String, SemanticMaskKind), Result<OwnedMaskRaster, String>>,
) {
    let key = match mask {
        Mask::Subject(m) => Some((&m.id, SemanticMaskKind::Subject)),
        Mask::Sky(m) => Some((&m.id, SemanticMaskKind::landscape(m.region))),
        Mask::Background(m) => Some((&m.id, SemanticMaskKind::Background)),
        Mask::DepthRange(m) => Some((&m.depth_ref, SemanticMaskKind::Depth)),
        Mask::Combined(m) => {
            for child in &m.components {
                bind_mask(child, source, output);
            }
            None
        }
        _ => None,
    };
    // The sky's colour edge reads the vegetation and the mountains beside it;
    // the vegetation's edge against the sky is the sky's. The matted sky
    // stands in for the Sky region's.
    if let Mask::Sky(m) = mask
        && matches!(
            m.region,
            redlnx_common::LandscapeRegion::Sky | redlnx_common::LandscapeRegion::Vegetation
        )
    {
        for kind in [
            SemanticMaskKind::Sky,
            SemanticMaskKind::Vegetation,
            SemanticMaskKind::Mountains,
            SemanticMaskKind::People,
            SemanticMaskKind::SkyEdge,
        ] {
            if let Some(raster) = source.kind_raster(kind) {
                output.insert((m.id.clone(), kind), Ok(raster));
            }
        }
    }
    if let Some((id, kind)) = key {
        if let Some(raster) = source.owned_raster(id, kind) {
            output.insert((id.clone(), kind), Ok(raster));
        } else if source.raster(id, kind).is_some() {
            output.insert(
                (id.clone(), kind),
                Err(format!("mask raster {id} has no immutable ownership")),
            );
        }
    }
}

pub(super) trait MaskParameters {
    fn adjustments(&self) -> &MaskAdjustments;
}
impl MaskParameters for Mask {
    fn adjustments(&self) -> &MaskAdjustments {
        match self {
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
}
