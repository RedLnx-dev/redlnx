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
// Mask admission accounts for live ancestor accumulators, raster ownership,
// and the largest local scratch population, rather than charging one flat row.
// Every term below is a conservative upper bound on buffers alive at once, not
// a measured allocation: it may over-charge, it must never under-charge.

use super::plan::{MaskGpuPlan, MaskParameters};
use crate::operators::basic::contrast_texture::ContrastTextureParams;
use crate::operators::colour::tone_log::ANCHOR_HIST_BINS;
use redlnx_common::Mask;

const F32_BYTES: u64 = 4;

/// One scalar f32 plane at frame geometry: a selection map, a guided-filter
/// plane, a raster upload.
const PLANE_BYTES_PER_PIXEL: u64 = F32_BYTES;

/// The resident frame itself, `array<vec4<f32>>`.
const FRAME_BYTES_PER_PIXEL: u64 = 16;

/// A local edit holds one scratch frame and the selection it blends through.
const LOCAL_SCRATCH_BYTES_PER_PIXEL: u64 = FRAME_BYTES_PER_PIXEL + PLANE_BYTES_PER_PIXEL;

/// Planes alive across a leaf refinement: the map, the dilate/erode pair, and
/// the two extreme scratches feeding them. Six covers that peak with a margin.
const SELECTION_PLANES_PER_LEAF: u64 = 6;

/// Dehaze holds seven retained planes beside the twelve of the guided filter.
/// At small detail scales all nineteen carry full frame geometry.
const DEHAZE_PLANES: u64 = 19;

/// One ambient probe: four f32 packed per lattice site.
const PROBE_BYTES: u64 = 16;

/// The haze order statistics: eight f32.
const HAZE_STATS_BYTES: u64 = 32;

/// The skin medians' selection: three 256-bin histograms, each channel's
/// key prefix and rank, and the two tallies, in u32.
const SKIN_SELECTION_BYTES: u64 = (3 * 256 + 6 + 2) * 4;

/// The skin order statistics: four f32.
const SKIN_STATS_BYTES: u64 = 16;

/// The skin match's plan: seven f32.
const SKIN_MATCH_STATS_BYTES: u64 = 28;

impl MaskGpuPlan {
    /// The rasters' upload, at their own size: a run on any rows of the frame
    /// uploads them whole.
    pub(crate) fn raster_bytes(&self) -> u64 {
        self.rasters
            .values()
            .filter_map(|entry| entry.as_ref().ok())
            .map(|r| {
                let view = r.data.view();
                u64::from(view.width) * u64::from(view.height) * PLANE_BYTES_PER_PIXEL
            })
            .sum()
    }

    pub(crate) fn peak_bytes(&self, width: u32, height: u32) -> u64 {
        let pixels = u64::from(width) * u64::from(height);
        let canvas = self.window.map_or((width, height), |(canvas, _)| canvas);
        let keeps = matches!(self.tone_reference, super::ToneReference::Capture(_));
        let masks = self
            .masks
            .iter()
            .map(|mask| self.mask_bytes(mask, (width, height), canvas, keeps))
            .max()
            .unwrap_or(0);
        // The layer compositor keeps the immutable pre-mask base and the
        // current layer candidate beside the caller-owned accumulator.
        self.fixed_bytes(canvas)
            + masks
            + pixels * FRAME_BYTES_PER_PIXEL * 3
            // Point Color's output, kept through film_sim for the Range selection.
            + u64::from(self.keeps_colours) * pixels * FRAME_BYTES_PER_PIXEL
    }

    /// Device bytes [`super::measure_resident`] holds on a whole
    /// `width`×`height` frame: the upload each layer it measures edits (and
    /// that upload's copy where an edit reads it beside its result), that
    /// layer's selection or local peak, and what the capture keeps of every
    /// layer it measures.
    pub(crate) fn analysis_bytes(&self, width: u32, height: u32) -> u64 {
        let dims = (width, height);
        let pixels = u64::from(width) * u64::from(height);
        let mut peak = 0;
        let mut kept = 0;
        for mask in &self.masks {
            let analysis = super::plan::analysis(mask.adjustments());
            let selection = super::plan::kept_selection(mask);
            if analysis.is_none() && !selection {
                continue;
            }
            let frames = 1 + u64::from(
                analysis
                    .as_ref()
                    .is_some_and(|analysis| analysis.reads_base),
            );
            peak = peak.max(
                frames * pixels * FRAME_BYTES_PER_PIXEL + self.mask_bytes(mask, dims, dims, false),
            );
            kept += kept_bytes(mask.adjustments(), self.scale, dims)
                + u64::from(selection) * pixels * PLANE_BYTES_PER_PIXEL;
        }
        self.fixed_bytes(dims) + peak + kept
    }

    /// The device bytes of the measures a mapped row binds, resident while
    /// it runs.
    pub(crate) fn mapped_bytes(&self) -> u64 {
        match &self.tone_reference {
            super::ToneReference::Mapped(capture) => capture.resident_bytes() as u64,
            _ => 0,
        }
    }

    /// What a run holds whatever its masks edit. Cached planes remain live
    /// between runs, so admission reserves both declared cache caps in
    /// addition to this run's transient peak. That stays conservative while a
    /// later display-seam consumer holds an Arc after LRU eviction. Then the
    /// edge tiles and the rasters.
    fn fixed_bytes(&self, canvas: (u32, u32)) -> u64 {
        let colour = if self.masks.iter().any(takes_colour) {
            super::edge_refine::colour_tile_bytes(canvas)
        } else {
            0
        };
        super::cache::CACHE_CAP_BYTES
            + super::edge_refine::FINE_CACHE_CAP_BYTES
            + super::edge_refine::fine_tile_bytes()
            + colour
            + self.raster_bytes()
    }

    /// The larger of one mask's selection planes and its local edits' scratch
    /// on a `width`×`height` buffer of `canvas`; with `keeps` the halo-gated
    /// Clarity keeps its coarse grids.
    fn mask_bytes(
        &self,
        mask: &Mask,
        (width, height): (u32, u32),
        canvas: (u32, u32),
        keeps: bool,
    ) -> u64 {
        let pixels = u64::from(width) * u64::from(height);
        let selection = selection_planes(mask) * pixels * PLANE_BYTES_PER_PIXEL
            + selection_aux_bytes(mask, (width, height), self.orientation);
        let a = mask.adjustments();
        // The run's chain row (`resource_budget::need::CHAIN`) already
        // declares the frame and a pointwise edit's own pass.
        let mut scratch = pixels * LOCAL_SCRATCH_BYTES_PER_PIXEL;
        if let Some(plan) = halo_gated_clarity(a) {
            // The halo-gated pyramid: lowpass and corrections, the
            // ping, mean and mean of squares of its finest level and
            // the reduced plane of the next, 4 · (2 + 3 + 1/4) =
            // 21 B/px with factors 2 and 1 there, and the coarse grids
            // a capturing whole frame keeps.
            scratch = scratch.max(
                pixels * LOCAL_SCRATCH_BYTES_PER_PIXEL
                    + super::super::contrast_texture::peak_bytes(
                        &plan,
                        self.scale,
                        canvas,
                        (width, height),
                        keeps,
                    ),
            );
        }
        if a.hue_shift.abs() > 0.5 {
            scratch = scratch.max(
                pixels * LOCAL_SCRATCH_BYTES_PER_PIXEL
                    + super::super::hsl::scratch_bytes(width, height),
            );
        }
        if a.dehaze > 0.5 {
            let stride = crate::operators::basic::dehaze::ambient_probe_stride(
                pixels as usize,
                width as usize,
            ) as u64;
            let probes = pixels.div_ceil(stride).next_power_of_two();
            scratch = scratch.max(
                pixels * (LOCAL_SCRATCH_BYTES_PER_PIXEL + DEHAZE_PLANES * PLANE_BYTES_PER_PIXEL)
                    + probes * PROBE_BYTES
                    + HAZE_STATS_BYTES,
            );
        }
        let native_skin = a
            .native_point_colors
            .iter()
            .any(|sample| sample.enabled && sample.skin_tone > 0.0);
        let skin_match =
            crate::operators::colour::skin_match::resolve(a.skin_match.as_ref()).is_some();
        if a.skin_tone > 0.5 || native_skin || skin_match {
            // The target mask's selection, the match's own selection
            // less it, and the frame the target edits when it is on
            // and not made already, live through its medians.
            let target = self.skin_target(a).map_or(0, |target| {
                let edits = crate::operators::masks::engages(target)
                    && !crate::operators::masks::target_applied(a, target);
                (selection_planes(target) + 1) * pixels * PLANE_BYTES_PER_PIXEL
                    + selection_aux_bytes(target, (width, height), self.orientation)
                    + u64::from(edits) * pixels * LOCAL_SCRATCH_BYTES_PER_PIXEL
            });
            scratch = scratch.max(
                pixels
                    * (LOCAL_SCRATCH_BYTES_PER_PIXEL
                        + u64::from(native_skin) * PLANE_BYTES_PER_PIXEL)
                    + target
                    + SKIN_SELECTION_BYTES
                    + SKIN_STATS_BYTES.max(u64::from(skin_match) * SKIN_MATCH_STATS_BYTES),
            );
        }
        let uploaded =
            crate::operators::colour::native_point_color::resolve(&a.native_point_colors)
                .iter()
                .filter(|sample| sample.color_active)
                .count();
        scratch = scratch.saturating_add(
            u64::try_from(uploaded)
                .unwrap_or(u64::MAX)
                .saturating_mul(48),
        );
        if a.moire > 0.5 {
            scratch += super::super::moire::scratch_bytes(width, height);
        }
        if [a.highlights, a.shadows, a.whites, a.blacks]
            .iter()
            .any(|v| v.abs() > 0.5)
        {
            // The EIGF passes of its EV plane: luma and EV at frame
            // geometry and the five planes of their subsampled grid,
            // 9.25 B/px at a factor of 4.
            scratch = scratch.max(
                pixels * LOCAL_SCRATCH_BYTES_PER_PIXEL
                    + super::super::tone_log::ev_pass_bytes(width, height),
            );
            let row = crate::operators::colour::tone_log::base_gain_lut(0.0, 0.0, 0.0, 0.0, 0.0)
                .len() as u64;
            let bins = ANCHOR_HIST_BINS as u64;
            let rows = super::tone::distinct_anchor_count() as u64;
            // One baked gain row and its anchor per distinct anchor (the
            // ramp saturates, so most bins share a row), the bin -> row
            // map, the histogram, the selected index.
            scratch +=
                rows * (row + 1) * F32_BYTES + bins * F32_BYTES + bins * F32_BYTES + F32_BYTES;
        }
        selection.max(scratch)
    }
}

/// What a capturing whole `dims` frame keeps of one mask's statistics
/// (`MaskToneCapture`): its tone row's EV grid and anchor, the halo-gated
/// Clarity's coarse grids and the order statistics.
fn kept_bytes(
    adjustments: &redlnx_common::MaskAdjustments,
    scale: crate::operators::detail::DetailScale,
    dims: (u32, u32),
) -> u64 {
    use crate::operators::masks_local_ops::LocalOp;
    let clarity = halo_gated_clarity(adjustments).map_or(0, |plan| {
        let peak =
            |keep| super::super::contrast_texture::peak_bytes(&plan, scale, dims, dims, keep);
        peak(true).saturating_sub(peak(false))
    });
    let skin_points =
        crate::operators::colour::native_point_color::resolve(&adjustments.native_point_colors)
            .iter()
            .filter(|sample| sample.skin_tone > 0.0)
            .count() as u64;
    let statistics: u64 = crate::operators::masks_local_ops::resolve(adjustments)
        .iter()
        .map(|op| match op {
            LocalOp::Tone(_) => super::super::tone_log::ev_grid_bytes(dims.0, dims.1) + F32_BYTES,
            LocalOp::Dehaze(params) if params.amount >= 0.0 => HAZE_STATS_BYTES,
            LocalOp::Skin(_) => SKIN_STATS_BYTES,
            LocalOp::SkinMatch(_) => SKIN_MATCH_STATS_BYTES,
            _ => 0,
        })
        .sum();
    statistics + clarity + skin_points * SKIN_STATS_BYTES
}

fn selection_planes(mask: &Mask) -> u64 {
    match mask {
        Mask::Combined(m) => 1 + m.components.iter().map(selection_planes).max().unwrap_or(0),
        // The render stage's packed result beside the leaf's planes, and the
        // colour edge's.
        Mask::Subject(_) | Mask::Sky(_) | Mask::Background(_) => {
            // The sky's colour edge adds its vegetation and mountains planes
            // and the guided filter's coefficients; the vegetation's mask
            // draws it too, and holds its own, the sky's and the snapped
            // sky's selections at full strength.
            use redlnx_common::LandscapeRegion as Region;
            let sky = matches!(mask, Mask::Sky(sky) if matches!(sky.region, Region::Sky | Region::Vegetation));
            let vegetation = matches!(mask, Mask::Sky(sky) if sky.region == Region::Vegetation);
            // The Subject's light share keeps its packed plane beside it and
            // its guided filter's coefficients.
            let share = matches!(mask, Mask::Subject(subject) if subject.selection.is_subject());
            // The sky's edge against the people samples their raster and
            // writes a packed plane beside it.
            SELECTION_PLANES_PER_LEAF
                + 1
                + u64::from(takes_colour(mask))
                + 2 * u64::from(share)
                + 4 * u64::from(sky)
                + 3 * u64::from(vegetation)
        }
        _ => SELECTION_PLANES_PER_LEAF,
    }
}

/// The plan of a mask's Clarity when it runs the halo-gated engine.
fn halo_gated_clarity(
    adjustments: &redlnx_common::MaskAdjustments,
) -> Option<ContrastTextureParams> {
    use crate::operators::masks_local_ops::{self, LocalOp};
    masks_local_ops::resolve(adjustments)
        .into_iter()
        .find_map(|op| match op {
            LocalOp::Clarity(p)
                if masks_local_ops::clarity_mode(&p) == redlnx_common::ClarityMode::HybridGate =>
            {
                Some(crate::operators::basic::clarity_hybrid::params(
                    p.texture, p.clarity,
                ))
            }
            _ => None,
        })
}

fn takes_colour(mask: &Mask) -> bool {
    match mask {
        Mask::Combined(m) => m.components.iter().any(takes_colour),
        _ => {
            crate::operators::masks_edge::edge_stage(mask)
                == crate::operators::masks_edge::EdgeStage::Colour
        }
    }
}

fn selection_aux_bytes(mask: &Mask, dims: (u32, u32), orientation: Option<u16>) -> u64 {
    match mask {
        Mask::Brush(mask) => super::weights::brush_aux_bytes(mask, dims, orientation),
        Mask::Combined(mask) => mask
            .components
            .iter()
            .map(|component| selection_aux_bytes(component, dims, orientation))
            .max()
            .unwrap_or(0),
        _ => 0,
    }
}
