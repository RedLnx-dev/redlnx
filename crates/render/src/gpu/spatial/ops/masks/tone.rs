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
// The tone anchor has exactly ANCHOR_HIST_BINS outcomes. Their gain rows are
// baked with the CPU resolver, so device histogram selection reproduces the
// tone model with no EV-plane readback and no second formula port. Anchor
// domain, quantile and bin count reach the shaders as CPU constants.
//
// The table is deduplicated (the device reads `bin_rows[selected]`; the map is
// built on the host beside the anchor formula, not re-derived in WGSL) and
// memoised on the four tone sliders. Exposure is not in the key: it enters
// through `submit_ev_passes`, not the table, so other levers on the mask reuse
// it. One slot only, so the memo never raises the peak above one table.

use super::weights::Params;
use crate::gpu::{
    context::GpuContext,
    spatial::{
        GpuImage,
        ops::{contrast_texture, tone_log},
        plumbing,
    },
};
use crate::operators::basic::{clarity_hybrid, contrast_texture::ContrastTextureParams};
use crate::operators::colour::tone_log::{
    ANCHOR_GAIN, ANCHOR_HIST_BINS, ANCHOR_TOP_EV, ANCHOR_TOP_Q, MAX_ANCHOR_EV, MAX_EV, MIN_EV,
};
use crate::operators::detail::DetailScale;
use rayon::prelude::*;
use std::sync::{Arc, Mutex, OnceLock};
static PIPELINES: crate::gpu::context::DeviceCell<[wgpu::ComputePipeline; 3]> =
    crate::gpu::context::DeviceCell::new();
fn pipelines(ctx: &GpuContext) -> &'static [wgpu::ComputePipeline; 3] {
    PIPELINES.get_or_init(ctx, || {
        let source = [
            &tone_log::common_shader_source(),
            include_str!("../../shaders/masks_tone.wgsl"),
        ]
        .concat();
        let module = plumbing::module(&ctx.device, "mask-tone", &source);
        ["histogram", "select_anchor", "apply_tone"]
            .map(|entry| plumbing::pipeline(&ctx.device, &module, entry))
    })
}

struct GainTable {
    key: [u32; 4],
    device: Arc<wgpu::Device>,
    row_len: u32,
    gains: Arc<wgpu::Buffer>,
    anchors: Arc<wgpu::Buffer>,
    bin_rows: Arc<wgpu::Buffer>,
}
static GAINS: OnceLock<Mutex<Option<GainTable>>> = OnceLock::new();

/// Anchor EV of histogram bin `index` — the domain the device selector indexes.
fn anchor_ev(index: usize) -> f32 {
    let top = MIN_EV + (MAX_EV - MIN_EV) * (index as f32 + 0.5) / ANCHOR_HIST_BINS as f32;
    (ANCHOR_TOP_EV - top).clamp(0.0, MAX_ANCHOR_EV) * ANCHOR_GAIN
}

/// Rows the baked table actually holds. Admission sizes the table from here so
/// the bound tracks the collapse instead of charging one row per bin.
pub(super) fn distinct_anchor_count() -> usize {
    distinct_anchors().0.len()
}

/// The distinct anchors in bin order, and the bin -> row map onto them.
///
/// `anchor_ev` is a clamped ramp: it saturates at `MAX_ANCHOR_EV * ANCHOR_GAIN`
/// for the dark bins and at zero for the bright ones, so only the bins between
/// the two knees carry distinct values (294 of ANCHOR_HIST_BINS over the
/// shipped domain).
///
/// Invariant: the ramp is monotone, so equal anchors are contiguous and
/// comparing with the previous one is enough.
///
/// Process-constant (reads only anchor constants): admission asks for the
/// count on every planned mask row.
fn distinct_anchors() -> &'static (Vec<f32>, Vec<u32>) {
    static ANCHORS: OnceLock<(Vec<f32>, Vec<u32>)> = OnceLock::new();
    ANCHORS.get_or_init(|| {
        let mut anchors: Vec<f32> = Vec::new();
        let mut bin_rows: Vec<u32> = Vec::with_capacity(ANCHOR_HIST_BINS);
        for bin in 0..ANCHOR_HIST_BINS {
            let anchor = anchor_ev(bin);
            if anchors
                .last()
                .is_none_or(|last| last.to_bits() != anchor.to_bits())
            {
                anchors.push(anchor);
            }
            bin_rows.push((anchors.len() - 1) as u32);
        }
        (anchors, bin_rows)
    })
}

/// Bit patterns, not values: a spurious miss on -0.0 costs one rebake, while an
/// epsilon compare would serve a table fitted to different sliders.
fn table_key(p: [f32; 5]) -> [u32; 4] {
    [
        p[0].to_bits(),
        p[1].to_bits(),
        p[2].to_bits(),
        p[3].to_bits(),
    ]
}

/// Bake one gain row per distinct anchor and flatten them. Rayon's `collect`
/// preserves order, which keeps a row addressable as
/// `bin_rows[selected] * row_len`.
fn bake_gains(p: [f32; 5], anchors: &[f32]) -> Vec<f32> {
    anchors
        .par_iter()
        .flat_map_iter(|&anchor| {
            crate::operators::colour::tone_log::base_gain_lut(p[0], p[1], p[2], p[3], anchor)
        })
        .collect()
}

struct ResolvedTable {
    gains: Arc<wgpu::Buffer>,
    anchors: Arc<wgpu::Buffer>,
    bin_rows: Arc<wgpu::Buffer>,
    row_len: u32,
}

/// Look the memo up under the lock and release it before baking: export
/// workers (one per granted core, `gpu::export_admission`) reach this
/// concurrently, and holding the lock across the bake would serialise them.
/// Two workers that miss together may both bake; the last writer wins.
fn lookup(ctx: &GpuContext, key: [u32; 4]) -> Result<Option<ResolvedTable>, String> {
    let slot = GAINS
        .get_or_init(Mutex::default)
        .lock()
        .map_err(|_| "mask tone gain cache poisoned")?;
    let Some(entry) = slot.as_ref() else {
        return Ok(None);
    };
    if entry.key != key || !Arc::ptr_eq(&entry.device, &ctx.device) {
        return Ok(None);
    }
    Ok(Some(ResolvedTable {
        gains: Arc::clone(&entry.gains),
        anchors: Arc::clone(&entry.anchors),
        bin_rows: Arc::clone(&entry.bin_rows),
        row_len: entry.row_len,
    }))
}

fn gain_table(ctx: &GpuContext, p: [f32; 5]) -> Result<ResolvedTable, String> {
    let key = table_key(p);
    if let Some(hit) = lookup(ctx, key)? {
        return Ok(hit);
    }
    let (anchors, bin_rows) = distinct_anchors();
    let gains = bake_gains(p, anchors);
    let row_len = u32::try_from(gains.len() / anchors.len())
        .map_err(|_| "mask tone gain row length overflow")?;
    let upload = |label, contents: &[u8]| {
        plumbing::create_buffer_init_checked(
            &ctx.device,
            &wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage: wgpu::BufferUsages::STORAGE,
            },
        )
        .map(Arc::new)
    };
    let gains = upload("mask-tone-gains", bytemuck::cast_slice(&gains))?;
    let anchors = upload("mask-tone-anchors", bytemuck::cast_slice(anchors))?;
    let bin_rows = upload("mask-tone-bin-rows", bytemuck::cast_slice(bin_rows))?;
    *GAINS
        .get_or_init(Mutex::default)
        .lock()
        .map_err(|_| "mask tone gain cache poisoned")? = Some(GainTable {
        key,
        device: ctx.device.clone(),
        row_len,
        gains: Arc::clone(&gains),
        anchors: Arc::clone(&anchors),
        bin_rows: Arc::clone(&bin_rows),
    });
    Ok(ResolvedTable {
        gains,
        anchors,
        bin_rows,
        row_len,
    })
}

/// What a mask's local tone row measured on a whole frame: the EIGF statistics
/// of its EV fit and the anchor bin its histogram selected, both still on the
/// device. A region of a canvas never developed whole maps them onto itself
/// instead of measuring its own pixels, as the frame-wide tone row does with
/// its reference (`tone_log::analyse_resident_from_reference`).
struct ToneMeasure {
    grid: tone_log::EigfGrid,
    selected: wgpu::Buffer,
    extent: (u32, u32),
    device: Arc<wgpu::Device>,
}

/// A frame statistic a mask's local edit reduces besides the tone row's: the
/// local dehaze's ambient, the skin medians of the mask's Skin Tone
/// (`Skin(0)`) or of its `n`-th skin Point Color (`Skin(n + 1)`), and the
/// skin match's plan from its pre-mask medians (`SkinMatch`), the inverse
/// mean edge of the mask's defringe (`Defringe`) and the selection plane of
/// an Auto Mask brush (`Selection`). The last two serve only regions of the
/// canvas they were measured on.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum Statistic {
    Haze,
    Skin(usize),
    SkinMatch,
    Defringe,
    Selection,
}

impl Statistic {
    /// Whether only the canvas it was measured on maps it.
    fn exact(self) -> bool {
        matches!(self, Self::Defringe | Self::Selection)
    }
}

/// One [`Statistic`] as its whole-frame run left it on the device.
struct StatisticMeasure {
    stats: wgpu::Buffer,
    device: Arc<wgpu::Device>,
    canvas: (u32, u32),
}

/// The coarse levels of a mask's halo-gated Clarity as its whole-frame run
/// left them on the device.
struct ClarityMeasure {
    grids: contrast_texture::CoarseGrids,
    device: Arc<wgpu::Device>,
}

/// The frame statistics of one whole-frame mask row, by the mask's position
/// in the row: the tone measures, each [`Statistic`] and the coarse levels of
/// the halo-gated Clarity. Kept with the tonescale checkpoint of a tier below
/// native, so the first native region of the same edit maps them. The skin
/// medians of a lower tier move a region up to 3 code values: that region
/// stands until the exact native frame replaces it. Defringe's edge mean
/// serves only the canvas it was measured on: a lower tier's moves a region
/// by 13-20.
#[derive(Default)]
pub struct MaskToneCapture {
    measures: Mutex<Vec<Option<ToneMeasure>>>,
    statistics: Mutex<std::collections::HashMap<(usize, Statistic), StatisticMeasure>>,
    clarity: Mutex<std::collections::HashMap<usize, ClarityMeasure>>,
}

impl MaskToneCapture {
    fn measures(&self) -> std::sync::MutexGuard<'_, Vec<Option<ToneMeasure>>> {
        self.measures
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Whether the mask at `index` has a measure on this device.
    pub(crate) fn covers(&self, index: usize, device: &Arc<wgpu::Device>) -> bool {
        self.measures()
            .get(index)
            .and_then(Option::as_ref)
            .is_some_and(|measure| Arc::ptr_eq(&measure.device, device))
    }

    pub fn resident_bytes(&self) -> usize {
        let statistics: u64 = self
            .statistics()
            .values()
            .map(|measure| measure.stats.size())
            .sum();
        let clarity: u64 = self
            .clarities()
            .values()
            .map(|measure| measure.grids.bytes())
            .sum();
        self.measures()
            .iter()
            .flatten()
            .map(|measure| measure.grid.bytes() + 4)
            .sum::<usize>()
            + statistics as usize
            + clarity as usize
    }

    fn clarities(
        &self,
    ) -> std::sync::MutexGuard<'_, std::collections::HashMap<usize, ClarityMeasure>> {
        self.clarity
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The coarse Clarity levels the mask at `index` kept for `params` on this
    /// device, if any.
    pub(crate) fn clarity(
        &self,
        index: usize,
        params: &ContrastTextureParams,
        device: &Arc<wgpu::Device>,
    ) -> Option<contrast_texture::CoarseGrids> {
        self.clarities()
            .get(&index)
            .filter(|measure| {
                Arc::ptr_eq(&measure.device, device) && measure.grids.kept_for(params)
            })
            .map(|measure| measure.grids.clone())
    }

    fn statistics(
        &self,
    ) -> std::sync::MutexGuard<'_, std::collections::HashMap<(usize, Statistic), StatisticMeasure>>
    {
        self.statistics
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The `statistic` of the mask at `index` on this device, if kept.
    pub(crate) fn statistic(
        &self,
        index: usize,
        statistic: Statistic,
        device: &Arc<wgpu::Device>,
        canvas: (u32, u32),
    ) -> Option<wgpu::Buffer> {
        self.statistics()
            .get(&(index, statistic))
            .filter(|measure| {
                Arc::ptr_eq(&measure.device, device)
                    && (!statistic.exact() || measure.canvas == canvas)
            })
            .map(|measure| measure.stats.clone())
    }

    fn put(&self, index: usize, measure: ToneMeasure) {
        let mut measures = self.measures();
        if measures.len() <= index {
            measures.resize_with(index + 1, || None);
        }
        measures[index] = Some(measure);
    }
}

/// Where a mask's local edits take their frame statistics from: the tone
/// row's EV statistics and anchor, each [`Statistic`] and the halo-gated
/// Clarity's coarse levels.
#[derive(Clone, Copy)]
pub(super) enum ToneSource<'a> {
    /// Its own frame, as the whole-frame row always does.
    Measure,
    /// Its own frame, keeping the measure of the mask at this index.
    Capture(&'a MaskToneCapture, usize),
    /// The measure of the mask at this index, mapped onto a region of the
    /// canvas at `Place`.
    Mapped(&'a MaskToneCapture, usize, super::weights::Place),
}

impl ToneSource<'_> {
    /// The kept `statistic` a regional run binds instead of reducing its own
    /// pixels; `Err` when the region was admitted without it.
    pub(super) fn mapped(
        self,
        ctx: &GpuContext,
        statistic: Statistic,
    ) -> Result<Option<wgpu::Buffer>, String> {
        match self {
            Self::Mapped(capture, index, place) => capture
                .statistic(index, statistic, &ctx.device, place.canvas)
                .map(Some)
                .ok_or_else(|| format!("mask {statistic:?} reference missing for a regional run")),
            Self::Measure | Self::Capture(..) => Ok(None),
        }
    }

    /// Keep the `statistic` a whole-frame run measured on `canvas`, when this
    /// run captures.
    pub(super) fn keep(
        self,
        ctx: &GpuContext,
        statistic: Statistic,
        stats: wgpu::Buffer,
        canvas: (u32, u32),
    ) {
        if let Self::Capture(capture, index) = self {
            capture.statistics().insert(
                (index, statistic),
                StatisticMeasure {
                    stats,
                    device: ctx.device.clone(),
                    canvas,
                },
            );
        }
    }

    /// A mask's Clarity on the halo-gated engine, on `frame` at `place`: a
    /// capturing whole frame keeps its coarse levels, and a region maps the
    /// ones its canvas's lower tier kept for the same plan, which its support
    /// planned without their halo (`MaskGpuPlan::region_support`).
    pub(super) fn clarity(
        self,
        ctx: &GpuContext,
        frame: &GpuImage,
        params: &ContrastTextureParams,
        scale: DetailScale,
        place: super::weights::Place,
    ) -> Result<(), String> {
        let grids = match self {
            Self::Mapped(capture, index, _) => capture.clarity(index, params, &ctx.device),
            Self::Measure | Self::Capture(..) => None,
        };
        let coarse = match (&grids, self) {
            (Some(grids), _) => contrast_texture::Coarse::Mapped(grids, place.origin),
            (None, Self::Capture(..)) => contrast_texture::Coarse::Keep,
            (None, _) => contrast_texture::Coarse::Own,
        };
        let mut steps = Vec::new();
        let kept = contrast_texture::push_steps_with(
            ctx,
            frame,
            params,
            clarity_hybrid::VARIANT,
            scale,
            place.canvas,
            coarse,
            &mut steps,
        )?;
        plumbing::submit_steps(ctx, &steps)?;
        if let (Self::Capture(capture, index), Some(grids)) = (self, kept) {
            capture.clarities().insert(
                index,
                ClarityMeasure {
                    grids,
                    device: ctx.device.clone(),
                },
            );
        }
        Ok(())
    }
}

pub(super) fn apply(
    ctx: &GpuContext,
    frame: &GpuImage,
    p: [f32; 5],
    source: ToneSource<'_>,
) -> Result<(), String> {
    let table = gain_table(ctx, p)?;
    let params = Params {
        dims: [
            frame.width,
            frame.height,
            table.row_len,
            ANCHOR_HIST_BINS as u32,
        ],
        a: [p[0], p[4], ANCHOR_TOP_Q, 0.0],
        ..Params::default()
    };
    let apply_tone = |ev: &wgpu::Buffer, selected: &wgpu::Buffer| {
        plumbing::make_step_params(
            &ctx.device,
            &pipelines(ctx)[2],
            &params,
            &[
                (1, &frame.buf),
                (2, ev),
                (4, &table.gains),
                (5, &table.anchors),
                (6, selected),
                (7, &table.bin_rows),
            ],
            (frame.width, frame.height),
        )
    };
    if let ToneSource::Mapped(capture, index, place) = source {
        let measures = capture.measures();
        let measure = measures
            .get(index)
            .and_then(Option::as_ref)
            .filter(|measure| Arc::ptr_eq(&measure.device, &ctx.device))
            .ok_or("mask tone reference missing for a regional run")?;
        let ev = tone_log::submit_mapped_ev(
            ctx,
            frame,
            &measure.grid,
            tone_log::ReferencePlacement {
                canvas: place.canvas,
                origin: place.origin,
                reference: measure.extent,
            },
            p[4],
        )?;
        return plumbing::submit_steps(ctx, &[apply_tone(&ev, &measure.selected)?]);
    }
    let (ev, grid, _) = tone_log::submit_ev_passes_with_grid(ctx, frame, p[4])?;
    let histogram = plumbing::plane(&ctx.device, ANCHOR_HIST_BINS, "mask-tone-histogram")?;
    let selected = plumbing::plane(&ctx.device, 1, "mask-tone-selected")?;
    let steps = [
        plumbing::make_step_params(
            &ctx.device,
            &pipelines(ctx)[0],
            &params,
            &[(2, &ev), (3, &histogram)],
            (frame.width, frame.height),
        )?,
        plumbing::make_step_params(
            &ctx.device,
            &pipelines(ctx)[1],
            &params,
            &[(3, &histogram), (6, &selected)],
            (1, 1),
        )?,
        apply_tone(&ev, &selected)?,
    ];
    plumbing::submit_steps(ctx, &steps)?;
    if let ToneSource::Capture(capture, index) = source {
        capture.put(
            index,
            ToneMeasure {
                grid,
                selected: selected.into_buffer(),
                extent: (frame.width, frame.height),
                device: ctx.device.clone(),
            },
        );
    }
    Ok(())
}

pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipelines(ctx);
}
