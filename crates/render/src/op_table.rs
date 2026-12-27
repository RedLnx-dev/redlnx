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
// Operator table: the single source of truth for the develop chain.
//
//   - `pipeline::render_core` (export) and the preview checkpoint fns iterate
//     its rows (by cache cut / `op_range`), so a new operator reaches both.
//   - `param_hash` derives its param subsets ([`param_key_for_cut`]) from the
//     ops at or before each cut.
//   - the GPU chain planners walk the rows in table order; a row with no device
//     arm closes the run and runs on the CPU at its position. The preview's
//     economic and spatial cuts still name their rows by hand, so a new row in
//     those cuts must be added there too.
//
// Out of the table: the decode prologue (demosaic / colour matrix / resize,
// `prepare_preview_base`, cacheable per photo) and the tonescale +
// display-referred tail (`tone_log`, CAM ODT, user tone curve).
//
// Invariants:
//   I1  preview/export operator order identity, GPU runs included (except the
//       preview's hand-named economic and spatial cuts).
//   I2  hash-subset completeness: an op's params are in every cut hash at or
//       below its own cut, because the hash derives from the executed rows.

use redlnx_common::DevelopSettings;
use redlnx_core::RawLinearFrame;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::operators::detail::DetailScale;
use crate::operators::{
    basic, colour, detail, effect, film_simulation, geometry, lens, lens_blur, masks, orientation,
    output_sharpen, pipeline_core, retouch,
};
use crate::pipeline::LinearImage;

/// Emergency product gate for the CA family — `bayer_ca_raw`, the measured
/// lateral CA the lens rows apply, and the automatic defringe.
pub const CHROMATIC_ABERRATION_DISABLED: bool = false;

/// The cache-cut tier an operator belongs to, in chain order. The three
/// preview checkpoints are the boundaries between tiers:
/// economic cut = after `Economic`, spatial checkpoint = after
/// `ClarityDehaze`, tonescale checkpoint = after `MiddleTail`.
/// `TonescaleTail` is the six-lever tail (`tone_log` + CAM ODT), never
/// cached.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Cut {
    /// NR → demosaic sharpen → optional early capture-sharpen → lens → film
    /// negative → WB → camera-profile baseline → starved chroma → defringe
    /// (everything before clarity-LL/dehaze).
    Economic,
    /// clarity-LL + dehaze — the two costliest spatial ops.
    ClarityDehaze,
    /// Colour block (vibrance/sat → HSL → calibration → colorist → grading →
    /// point colour → film → toning) → masks → late detail → lens blur → glow/diffusion →
    /// geometry → output sharpen → grain → vignette (spatial checkpoint →
    /// tonescale checkpoint). The optical blur comes before the glows; masks,
    /// sharpening and geometry come before the grain, which is laid on the
    /// final frame. The user tone curve is NOT here — it is display-referred,
    /// after the CAM ODT (out of the table, in the tail).
    MiddleTail,
    /// tone_log + CAM ODT (the six tone levers) — hand-written in the tail of
    /// both consumers, never cached; no rows populated in the table.
    TonescaleTail,
}

/// Everything an operator needs besides the buffer: the union of what
/// `render_core` threads from `RenderContext`/`RawLinearFrame` and what the
/// preview caches on `PreviewBase`, so both callers feed the chain alike.
pub struct OpCtx<'a> {
    pub adj: &'a DevelopSettings,
    pub detail_scale: DetailScale,
    /// The scale of the output sharpening's radius, a px count of the file
    /// that leaves: native for an export at any size, `detail_scale` for a
    /// preview, which stands for the full-size file.
    pub output_scale: DetailScale,
    /// The frame this buffer belongs to: native extent, stage canvas and buffer
    /// region, so the transform crop spans resolve against the native extent.
    pub frame: crate::frame_context::FrameContext,
    pub demosaic_sharpen: bool,
    pub iso: Option<u32>,
    /// Sensor signal -> working buffer (camera matrix and scene-grey lift;
    /// `None` without a sensor): maps the sensor noise model onto the NR input.
    pub sensor_to_buffer: Option<crate::operators::detail::noise_reduction::SensorToBuffer>,
    pub camera_make: Option<&'a str>,
    pub camera_model: Option<&'a str>,
    pub as_shot_cct: f32,
    pub as_shot_tint: f32,
    pub capture_white: Option<redlnx_core::CaptureWhite>,
    /// The camera profile's HueSatMap, applied in the white balance row.
    pub camera_hue_sat: Option<&'a crate::operators::dcp::CameraHueSat>,
    pub exif_orientation: Option<u16>,
    pub lens_profile: Option<&'a crate::operators::geometry::lens::ResolvedLensCorrection>,
    /// Admission of the `starved_chroma` row, resolved once per render on the
    /// buffer leaving the colour matrix. `None` = the row is an exact no-op.
    pub starved_chroma: Option<&'a detail::starved_chroma::Admission>,
    /// Semantic-mask raster source for the `masks` row (Subject/Sky/Background).
    /// `NoRasterSource` skips semantic masks.
    pub rasters: &'a dyn crate::operators::masks_semantic::MaskRasterSource,
    pub cancel_probe: Option<&'a CancelProbe<'a>>,
    /// Per-render transport for display-seam local curves. It is absent when
    /// no local curve is active, so ordinary renders allocate no weight maps.
    pub local_curves: Option<std::sync::Arc<crate::operators::curve::local::Capture>>,
    /// Where `film_sim` keeps Point Color's output for the masks' Range
    /// selection; `None` = the masks select on their own input.
    pub selection_colours: Option<&'a masks::SelectionColours>,
}

/// Latches a cooperative cancellation request so an operator with a void
/// table signature can propagate an internal abort to the range executor.
pub struct CancelProbe<'a> {
    should_abort: &'a (dyn Fn() -> bool + Sync),
    aborted: AtomicBool,
}

impl<'a> CancelProbe<'a> {
    pub fn new(should_abort: &'a (dyn Fn() -> bool + Sync)) -> Self {
        Self {
            should_abort,
            aborted: AtomicBool::new(false),
        }
    }

    pub fn check(&self) -> bool {
        if self.aborted.load(Ordering::Acquire) || (self.should_abort)() {
            self.aborted.store(true, Ordering::Release);
            true
        } else {
            false
        }
    }

    pub fn aborted(&self) -> bool {
        self.aborted.load(Ordering::Acquire)
    }
}

/// A chain pass: mutates the buffer in place (the render's working copy, never
/// the caller's input).
pub type ApplyFn = fn(&mut LinearImage, &OpCtx);

/// The raw-domain chain is separate because a CFA plane and a working-RGB image
/// cannot share an apply signature; its rows still live here in order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RawDomain {
    PreDemosaic,
}

pub type RawApplyFn = fn(&mut RawLinearFrame);

pub struct RawOpSpec {
    pub name: &'static str,
    pub domain: RawDomain,
    pub param_key: fn(&DevelopSettings) -> String,
    pub enabled: fn(&RawLinearFrame, &DevelopSettings) -> bool,
    pub apply: RawApplyFn,
}

pub fn raw_pre_demosaic_would_mutate(
    frame: &RawLinearFrame,
    adjustments: &DevelopSettings,
) -> bool {
    RAW_PRE_DEMOSAIC_CHAIN
        .iter()
        .any(|operator| (operator.enabled)(frame, adjustments))
}

pub fn run_raw_pre_demosaic(frame: &mut RawLinearFrame, adjustments: &DevelopSettings) {
    for operator in RAW_PRE_DEMOSAIC_CHAIN {
        if (operator.enabled)(frame, adjustments) {
            (operator.apply)(frame);
        }
    }
}

pub const RAW_PRE_DEMOSAIC_CHAIN: &[RawOpSpec] = &[RawOpSpec {
    name: "bayer_ca_raw",
    domain: RawDomain::PreDemosaic,
    param_key: |adjustments| {
        format!(
            "{:?}",
            adjustments
                .lens_corrections
                .chromatic_aberration
                .remove_chromatic_aberration
        )
    },
    enabled: |frame, adjustments| {
        !CHROMATIC_ABERRATION_DISABLED
            && adjustments
                .lens_corrections
                .chromatic_aberration
                .remove_chromatic_aberration
            && pipeline_core::bayer_ca::is_bayer(frame)
    },
    apply: pipeline_core::bayer_ca::apply,
}];

/// One operator row. Table position IS execution order (dual-position
/// ops like capture-sharpen early/late are TWO rows with complementary
/// `enabled` predicates).
pub struct OpSpec {
    /// Stable name — also the `timed!` label in the export breakdown and in
    /// the interactive per-edit cost line.
    pub name: &'static str,
    /// Cache tier; drives which checkpoint hashes fold this row.
    pub cut: Cut,
    /// The adjustment subset this op consumes, folded through Debug and
    /// concatenated per cut into the checkpoint param hashes.
    pub param_key: fn(&DevelopSettings) -> String,
    /// Row is active for this adjustment set (dual-position ops; always
    /// `|_| true` otherwise).
    pub enabled: fn(&DevelopSettings) -> bool,
    pub apply: ApplyFn,
}

/// Run one table row on the buffer, honoring its enable predicate.
pub fn apply_op(idx: usize, image: &mut LinearImage, ctx: &OpCtx) {
    let op = &OPERATOR_CHAIN[idx];
    if (op.enabled)(ctx.adj) {
        (op.apply)(image, ctx);
    }
}

/// The rows of `cut` with their table index, in chain order.
pub fn rows_of(cut: Cut) -> impl Iterator<Item = (usize, &'static OpSpec)> {
    OPERATOR_CHAIN
        .iter()
        .enumerate()
        .filter(move |(_, op)| op.cut == cut)
}

/// Table index of the row named `name`. Panics if absent: [`OPERATOR_CHAIN`] is
/// a `const`, so an unknown name is a programmer error.
fn op_index(name: &str) -> usize {
    OPERATOR_CHAIN
        .iter()
        .position(|op| op.name == name)
        .unwrap_or_else(|| panic!("op_table: unknown operator {name:?}"))
}

/// Whether the named row's own enable predicate lets it touch the buffer. The
/// export's resident CFA stage asks it about the rows that sit between the
/// colour matrix and the first chained op: one of them running is what makes
/// the device copy of the frame stale.
pub fn row_enabled(name: &str, adjustments: &DevelopSettings) -> bool {
    (OPERATOR_CHAIN[op_index(name)].enabled)(adjustments)
}

/// Would the named row leave the buffer bit-identical for these adjustments?
/// The row's `enabled` predicate first, then the operator's own identity gate
/// (never a second copy of it here).
///
/// An unlisted row answers `false`: crossing a row that writes costs pixels, so
/// a new row breaks a GPU run until it gets a predicate.
fn row_is_identity(name: &str, adj: &DevelopSettings) -> bool {
    if !row_enabled(name, adj) {
        return true;
    }
    match name {
        // `enabled` IS the gate: an enabled spot / a configured lens blur writes.
        "spot_retouch" | "lens_blur" => false,
        "film_negative" => basic::film_negative::is_identity(&adj.film_negative),
        "contrast_eq" => contrast_equalizer_params(adj).is_identity(),
        "vibrance_sat" => basic::vibrance_saturation::is_identity(&vibrance_sat_params(adj)),
        "hsl" => {
            colour::hsl::is_identity(&adj.hsl)
                && colour::hsl_perceptual::is_identity(&adj.hsl_perceptual)
        }
        "calibration" => colour::calibration::is_identity(&adj.calibration),
        "colorist" => colour::colorist::is_identity(&adj.colorist),
        "color_grading" | "color_grading_toned" => colour::color_grading::is_identity(
            &colour::color_grading::ColorGradingParams::from_adjustments(adj),
        ),
        "film_sim" => film_simulation::is_identity(
            film_simulation::effective_simulation(adj),
            adj.convert_to_grayscale,
        ),
        "soften" => effect::soften::is_identity(&adj.soften),
        "pro_mist" => effect::diffusion::mist(&adj.pro_mist, adj.exposure).is_none(),
        "dark_orton" => effect::diffusion::dark(&adj.dark_orton, adj.exposure).is_none(),
        "crisp" => effect::diffusion::crisp(&adj.crisp, adj.exposure).is_none(),
        "light_wrap" => effect::light_wrap::is_identity(&adj.light_wrap),
        "bloom" => effect::bloom::is_identity(&adj.bloom),
        "halation" => effect::halation::is_identity(&adj.halation),
        "anamorphic" => effect::anamorphic::is_identity(&adj.anamorphic),
        "grain" => effect::grain::is_identity(&adj.grain),
        "masks" => masks::is_identity(&adj.masks),
        "capture_sharpen_early" | "capture_sharpen_late" => {
            detail::capture_sharpen::is_identity(&capture_sharpen_params(adj))
        }
        "sharpening" => detail::sharpening::is_identity(&sharpening_params(adj)),
        _ => false,
    }
}

/// Do the contiguous rows `first..=last` all leave the buffer bit-identical?
/// The GPU chain planner asks this before covering an op that sits beyond them:
/// a run never reorders the pipeline, so it may only reach across rows that
/// would have written nothing.
pub fn rows_are_identity(first: &str, last: &str, adj: &DevelopSettings) -> bool {
    op_range(first, last).all(|idx| row_is_identity(OPERATOR_CHAIN[idx].name, adj))
}

/// Whether the masks row's input differs from Point Color's output: only the
/// pointwise film and toning rows sit between them.
pub fn selection_colours_differ(adj: &DevelopSettings) -> bool {
    !rows_are_identity("film_sim", "color_grading_toned", adj)
}

/// Whether a render keeps Point Color's output for the masks' Range
/// selection. Only `film_sim` and `color_grading_toned` separate it from the
/// masks row, so `film_sim`, the first of them, keeps its own input.
pub fn keeps_selection_colours(adj: &DevelopSettings) -> bool {
    !masks::is_identity(&adj.masks)
        && masks::reads_colours(&adj.masks)
        && selection_colours_differ(adj)
}

/// Inclusive index range of the contiguous rows `first..=last` (by name), which
/// both consumers run wrapping each [`apply_op`] in `timed!` (plus `ck!` on the
/// preview), skipping rows a GPU carve-out already produced. Names keep both
/// call sites on the same endpoints across index shifts.
pub fn op_range(first: &str, last: &str) -> std::ops::RangeInclusive<usize> {
    let i = op_index(first);
    let j = op_index(last);
    assert!(
        i <= j,
        "op_table: {first:?} is not before {last:?} in the chain"
    );
    i..=j
}

/// Concatenated param keys of every op at or before `cut`, enabled-gated: the
/// param half of the economic/spatial checkpoint hashes. A disabled row
/// contributes an empty slot, which keeps the prefix nesting economic ⊂
/// spatial ⊂ middle.
pub fn param_key_for_cut(cut: Cut, adj: &DevelopSettings) -> String {
    let rows = OPERATOR_CHAIN
        .iter()
        .filter(|op| op.cut <= cut)
        .map(|op| {
            if (op.enabled)(adj) {
                (op.param_key)(adj)
            } else {
                String::new()
            }
        })
        .collect::<Vec<_>>()
        .join("|");
    format!("{}|{rows}", adj.rendered_source)
}

// ── Sample wrappers (uniform ApplyFn signature over today's operators) ──

fn nr_ported(image: &mut LinearImage, ctx: &OpCtx) {
    detail::noise_reduction::apply_scaled_iso(
        image,
        &ctx.adj.noise_reduction,
        &ctx.adj.color_noise_reduction,
        ctx.detail_scale,
        ctx.camera_make,
        ctx.camera_model,
        ctx.iso,
        ctx.sensor_to_buffer,
    );
}

fn dehaze_ported(image: &mut LinearImage, ctx: &OpCtx) {
    let Some(amount) = dehaze_amount(ctx.adj) else {
        return;
    };
    basic::dehaze::apply(
        image,
        &basic::dehaze::DehazeParams { amount },
        ctx.detail_scale,
    );
}

fn contrast_eq_ported(image: &mut LinearImage, ctx: &OpCtx) {
    basic::contrast_equalizer::apply(image, &contrast_equalizer_params(ctx.adj));
}

fn vibrance_sat_params(
    adj: &DevelopSettings,
) -> basic::vibrance_saturation::VibranceSaturationParams {
    basic::vibrance_saturation::VibranceSaturationParams {
        vibrance: adj.vibrance as f32 / 100.0,
        saturation: adj.saturation as f32 / 100.0,
    }
}

fn vibrance_sat_ported(image: &mut LinearImage, ctx: &OpCtx) {
    basic::vibrance_saturation::apply(image, &vibrance_sat_params(ctx.adj));
}

fn spot_retouch_apply(image: &mut LinearImage, ctx: &OpCtx) {
    retouch::apply_scaled_oriented(
        image,
        &ctx.adj.spots,
        &ctx.adj.transform,
        ctx.detail_scale,
        ctx.exif_orientation,
    );
}

/// The Classic set, then the Perceptual one, each only when it moves a colour:
/// one order in preview and export, whichever colour mode the photo shows.
fn hsl_ported(image: &mut LinearImage, ctx: &OpCtx) {
    let cancel_probe = ctx.cancel_probe;
    let should_abort = move || cancel_probe.is_some_and(|probe| probe.check());
    colour::hsl::apply_scaled_cancellable(
        image,
        &ctx.adj.hsl,
        ctx.detail_scale,
        ctx.adj.exposure,
        &should_abort,
    );
    colour::hsl_perceptual::apply_scaled_cancellable(
        image,
        &ctx.adj.hsl_perceptual,
        ctx.detail_scale,
        ctx.adj.exposure,
        &should_abort,
    );
}

fn calibration_ported(image: &mut LinearImage, ctx: &OpCtx) {
    colour::calibration::apply(image, &ctx.adj.calibration);
}

fn colorist_apply(image: &mut LinearImage, ctx: &OpCtx) {
    colour::colorist::apply(image, &ctx.adj.colorist, ctx.adj.exposure);
}

fn point_color_apply(image: &mut LinearImage, ctx: &OpCtx) {
    colour::native_point_color::apply_in_place(
        image,
        &colour::native_point_color::resolve(&colour::crs_point_color::frame_samples(ctx.adj)),
    );
}

fn color_grading_ported(image: &mut LinearImage, ctx: &OpCtx) {
    colour::color_grading::apply_after_exposure_with_skin(
        image,
        &colour::color_grading::ColorGradingParams::from_adjustments(ctx.adj),
        ctx.adj.exposure,
        ctx.adj.colorist.skin,
    );
}

fn color_grading_toned_ported(image: &mut LinearImage, ctx: &OpCtx) {
    colour::color_grading::apply_after_exposure(
        image,
        &colour::color_grading::ColorGradingParams::from_adjustments(ctx.adj),
        ctx.adj.exposure,
    );
}

/// The `(canvas, origin)` a row that places or sizes pixels on the canvas
/// reads: the frame's when the buffer is its region, the buffer itself when a
/// geometry row resized it (a crop) or the caller carries no frame facts.
fn frame_window(image: &LinearImage, ctx: &OpCtx) -> ((u32, u32), (u32, u32)) {
    if ctx.frame.extent() == (image.width, image.height) {
        (ctx.frame.canvas(), ctx.frame.region().origin())
    } else {
        ((image.width, image.height), (0, 0))
    }
}

fn vignette_ported(image: &mut LinearImage, ctx: &OpCtx) {
    let (canvas, origin) = frame_window(image, ctx);
    effect::vignette::apply_in(
        image,
        &ctx.adj.post_crop_vignette,
        canvas,
        origin,
        ctx.adj.exposure,
    );
}

fn film_sim_apply(image: &mut LinearImage, ctx: &OpCtx) {
    // The first row after Point Color that changes colours: a row inserted
    // between them would hand the masks' Range selection the wrong frame.
    if let Some(kept) = ctx.selection_colours {
        kept.keep(image);
    }
    film_simulation::apply(
        image,
        film_simulation::effective_simulation(ctx.adj),
        ctx.adj.film_simulation_strength,
        ctx.adj.convert_to_grayscale,
    );
}

fn soften_apply(image: &mut LinearImage, ctx: &OpCtx) {
    let (canvas, _) = frame_window(image, ctx);
    effect::soften::apply_in(image, &ctx.adj.soften, canvas, ctx.adj.exposure);
}

fn pro_mist_apply(image: &mut LinearImage, ctx: &OpCtx) {
    if let Some(p) = effect::diffusion::mist(&ctx.adj.pro_mist, ctx.adj.exposure) {
        let (canvas, _) = frame_window(image, ctx);
        effect::diffusion::apply(image, p, canvas);
    }
}
fn dark_orton_apply(image: &mut LinearImage, ctx: &OpCtx) {
    if let Some(p) = effect::diffusion::dark(&ctx.adj.dark_orton, ctx.adj.exposure) {
        let (canvas, _) = frame_window(image, ctx);
        effect::diffusion::apply(image, p, canvas);
    }
}
fn crisp_apply(image: &mut LinearImage, ctx: &OpCtx) {
    if let Some(p) = effect::diffusion::crisp(&ctx.adj.crisp, ctx.adj.exposure) {
        let (canvas, _) = frame_window(image, ctx);
        effect::diffusion::apply(image, p, canvas);
    }
}
fn light_wrap_apply(image: &mut LinearImage, ctx: &OpCtx) {
    let p = &ctx.adj.light_wrap;
    if effect::light_wrap::is_identity(p) {
        return;
    }
    if let Some(weights) = masks::mask_selection_weights(
        (image, image),
        &ctx.adj.masks,
        &p.mask_id,
        ctx.rasters,
        ctx.exif_orientation,
    ) {
        let (canvas, _) = frame_window(image, ctx);
        effect::light_wrap::apply(image, p, &weights, canvas);
    }
}

fn bloom_apply(image: &mut LinearImage, ctx: &OpCtx) {
    let (canvas, _) = frame_window(image, ctx);
    effect::bloom::apply_in(image, &ctx.adj.bloom, canvas, ctx.adj.exposure);
}

fn halation_apply(image: &mut LinearImage, ctx: &OpCtx) {
    let (canvas, _) = frame_window(image, ctx);
    effect::halation::apply_in(
        image,
        &effect::halation::of(ctx.adj),
        ctx.detail_scale,
        canvas,
        ctx.adj.exposure,
    );
}

fn anamorphic_apply(image: &mut LinearImage, ctx: &OpCtx) {
    let (canvas, _) = frame_window(image, ctx);
    effect::anamorphic::apply_in(image, &ctx.adj.anamorphic, canvas, ctx.adj.exposure);
}

fn grain_ported(image: &mut LinearImage, ctx: &OpCtx) {
    let (canvas, origin) = frame_window(image, ctx);
    effect::grain::apply_in(image, &ctx.adj.grain, canvas, origin, ctx.adj.exposure);
}

// `enabled` guarantees `lens_blur` is Some here; the if-let keeps a direct
// call sound.
fn lens_blur_apply(image: &mut LinearImage, ctx: &OpCtx) {
    if let Some(lb) = &ctx.adj.lens_blur {
        lens_blur::apply_with_rasters(image, lb, ctx.detail_scale.factor(), ctx.rasters);
    }
}

fn masks_apply(image: &mut LinearImage, ctx: &OpCtx) {
    let colours = ctx.selection_colours.and_then(|kept| {
        let colours = kept.take();
        if colours.is_none() {
            tracing::warn!("film_sim kept no colours for the masks' Range selection");
        }
        colours
    });
    masks::apply_with_rasters_oriented_capture(
        image,
        colours.as_ref(),
        &ctx.adj.masks,
        ctx.detail_scale,
        ctx.rasters,
        ctx.exif_orientation,
        ctx.local_curves.as_deref(),
    );
}

fn capture_sharpen_params(adj: &DevelopSettings) -> detail::capture_sharpen::CaptureSharpenParams {
    detail::capture_sharpen::CaptureSharpenParams::from_settings(&adj.capture_sharpen)
}

fn demosaic_sharpen_apply(image: &mut LinearImage, ctx: &OpCtx) {
    if ctx.demosaic_sharpen {
        detail::demosaic_sharpen::apply_cancellable(image, ctx.detail_scale, &|| {
            ctx.cancel_probe.is_some_and(|probe| probe.check())
        });
    }
}

// Shared by the early (Economic) and late (MiddleTail) capture-sharpen rows;
// only the `enabled` predicate and cut differ.
fn capture_sharpen_apply(image: &mut LinearImage, ctx: &OpCtx) {
    detail::capture_sharpen::apply_scaled(
        image,
        &capture_sharpen_params(ctx.adj),
        ctx.detail_scale,
    );
}

fn lens_profile_apply(image: &mut LinearImage, ctx: &OpCtx) {
    // Gated on the resolved lens profile (ctx), not on `adj` — so the guard is
    // here, not in `enabled`. None / enable=off → bit-exact no-op.
    if let Some(profile) = ctx.lens_profile {
        geometry::lens::apply_profile(image, profile, &ctx.adj.lens_corrections);
    }
}

// Manual lens vignette (`operators::lens`), always runs.
fn lens_manual_vignette_apply(image: &mut LinearImage, ctx: &OpCtx) {
    lens::apply(image, &ctx.adj.lens_corrections.manual);
}

fn lens_distortion_ca_apply(image: &mut LinearImage, ctx: &OpCtx) {
    geometry::lens::apply(
        image,
        &ctx.adj.lens_corrections.manual,
        &ctx.adj.lens_corrections.chromatic_aberration,
    );
}

fn white_balance_ported(image: &mut LinearImage, ctx: &OpCtx) {
    basic::white_balance::apply_with_white(
        image,
        ctx.adj.temperature,
        ctx.adj.tint,
        ctx.as_shot_cct,
        ctx.as_shot_tint,
        ctx.capture_white,
    );
    if let Some(hue_sat) = camera_hue_sat(ctx.adj, ctx.camera_hue_sat) {
        hue_sat.apply(image);
    }
}

/// The camera profile's HueSatMap for the white balance row: it corrects the
/// scene colours the camera saw, so the positive of a film negative skips it.
pub(crate) fn camera_hue_sat<'a>(
    adj: &DevelopSettings,
    profile: Option<&'a crate::operators::dcp::CameraHueSat>,
) -> Option<&'a crate::operators::dcp::CameraHueSat> {
    profile.filter(|_| basic::film_negative::is_identity(&adj.film_negative))
}

fn film_negative_apply(image: &mut LinearImage, ctx: &OpCtx) {
    basic::film_negative::apply(image, &ctx.adj.film_negative);
}

/// Standard Compatible's saturation that follows lightness reads the Exposure
/// slider (`camera_profile_presets::exposure_lightness`). The baseline row
/// applies it at Exposure 0 and its own row, in the middle tail, carries it to
/// the slider: an Exposure edit keeps the economic and spatial checkpoints.
fn profile_reads_exposure(adj: &DevelopSettings) -> bool {
    colour::camera_profile::baseline_from_profile(&adj.camera_profile)
        == colour::camera_profile_presets::CameraProfileBaseline::StandardCompatible
}

/// The Classic HSL luminance weight and the whole Perceptual equalizer read
/// the Exposure slider (`hsl_equalizer::Plan::after_exposure`), so an active
/// HSL row keys it.
fn hsl_reads_exposure(adj: &DevelopSettings) -> bool {
    !colour::hsl::is_identity(&adj.hsl) || !colour::hsl_perceptual::is_identity(&adj.hsl_perceptual)
}

/// The Colorist gives the same picture before or after Exposure but for its
/// skin control's lightness ceiling, which reads the slider.
fn colorist_reads_exposure(adj: &DevelopSettings) -> bool {
    colour::colorist::reads_exposure(&adj.colorist)
}

/// The Color Grading zones read the lightness after Exposure
/// (`color_grading::GradingPlan::after_exposure`), so an active wheel keys it.
fn grading_reads_exposure(adj: &DevelopSettings) -> bool {
    !colour::color_grading::is_identity(
        &colour::color_grading::ColorGradingParams::from_adjustments(adj),
    )
}

/// Exposure-aware effects evaluate their thresholds/envelopes in
/// exposure-shifted space, so an active effect keys Exposure.
fn effects_read_exposure(adj: &DevelopSettings) -> bool {
    !effect::soften::is_identity(&adj.soften)
        || !effect::bloom::is_identity(&adj.bloom)
        || !effect::halation::is_identity(&adj.halation)
        || !effect::anamorphic::is_identity(&adj.anamorphic)
        || effect::diffusion::mist(&adj.pro_mist, adj.exposure).is_some()
        || effect::diffusion::dark(&adj.dark_orton, adj.exposure).is_some()
        || effect::diffusion::crisp(&adj.crisp, adj.exposure).is_some()
        || !effect::grain::is_identity(&adj.grain)
        || !effect::vignette::is_identity(&adj.post_crop_vignette)
}

/// Whether a develop row reads the Exposure slider, which otherwise drives
/// only the tone stage: every checkpoint after that row keys it too.
pub fn develop_reads_exposure(adj: &DevelopSettings) -> bool {
    profile_reads_exposure(adj)
        || hsl_reads_exposure(adj)
        || colorist_reads_exposure(adj)
        || grading_reads_exposure(adj)
        || effects_read_exposure(adj)
}

fn camera_profile_baseline_apply(image: &mut LinearImage, ctx: &OpCtx) {
    let baseline = colour::camera_profile::baseline_from_profile(&ctx.adj.camera_profile);
    colour::camera_profile::apply_baseline_preset(image, baseline);
}

fn camera_profile_lightness_apply(image: &mut LinearImage, ctx: &OpCtx) {
    let baseline = colour::camera_profile::baseline_from_profile(&ctx.adj.camera_profile);
    colour::camera_profile_presets::apply_lightness_exposure(image, baseline, ctx.adj.exposure);
}

fn starved_chroma_apply(image: &mut LinearImage, ctx: &OpCtx) {
    if let Some(plan) = ctx
        .starved_chroma
        .and_then(detail::starved_chroma::Admission::host_plan)
    {
        if let Some(cancel_probe) = ctx.cancel_probe {
            detail::starved_chroma::apply_scaled_cancellable(
                image,
                plan,
                ctx.detail_scale,
                &|| cancel_probe.check(),
            );
        } else {
            detail::starved_chroma::apply_scaled(image, plan, ctx.detail_scale);
        }
    }
}

fn defringe_ported(image: &mut LinearImage, ctx: &OpCtx) {
    detail::defringe::apply_row(
        image,
        &ctx.adj.lens_corrections.defringe,
        detail::defringe::auto_enabled(ctx.adj),
        ctx.detail_scale,
    );
}

/// The lc_texture_clarity row's params, resolved once for both backends:
/// texture in `[-1,1]` (a negative is the halo-free soften axis), clarity
/// clamped to the solo-positive range. `None` = both sliders below the activity
/// floor, which is the bands operator's own exact-identity gate (1e-4), so the
/// CPU row and the GPU planner skip the same no-op.
pub fn clarity_params(
    adj: &DevelopSettings,
) -> Option<basic::local_contrast_bands::LocalContrastBandsParams> {
    let texture = (adj.texture as f32 / 100.0).clamp(-1.0, 1.0);
    let clarity = (adj.clarity as f32 / 100.0).max(0.0).clamp(-1.0, 1.0);
    (texture.abs() > 1e-4 || clarity.abs() > 1e-4)
        .then_some(basic::local_contrast_bands::LocalContrastBandsParams { texture, clarity })
}

/// The lc_dehaze row's normalized amount, resolved once for both backends.
/// `None` = below the activity floor, the operator's own exact-identity gate.
pub fn dehaze_amount(adj: &DevelopSettings) -> Option<f32> {
    let amount = basic::dehaze::slider_to_amount(adj.dehaze as f32);
    (amount.abs() >= 1e-4).then_some(amount)
}

/// The contrast_eq row's band gains: neutral bands shaped by the three Mood
/// sliders, resolved once for both backends so the CPU row and the GPU planner
/// skip the same identity.
pub(crate) fn contrast_equalizer_params(
    adj: &DevelopSettings,
) -> basic::contrast_equalizer::ContrastEqualizerParams {
    let mut params = basic::contrast_equalizer::ContrastEqualizerParams::default();
    let fine = (adj.contrast_equalizer.fine as f32 / 100.0).clamp(-1.0, 1.0);
    let coarse = (adj.contrast_equalizer.coarse as f32 / 100.0).clamp(-1.0, 1.0);
    let edge = (adj.contrast_equalizer.edge as f32 / 100.0).clamp(-1.0, 1.0);
    let fine_shape = [0.30, 0.28, 0.20, 0.0, 0.0, 0.0];
    let coarse_shape = [0.0, 0.0, 0.08, 0.16, 0.20, 0.16];
    let edge_shape = [0.22, 0.20, 0.15, 0.10, 0.06, 0.03];
    for scale in 0..basic::contrast_equalizer::NUM_SCALES {
        params.luma[scale] *= 1.0 + fine * fine_shape[scale] + coarse * coarse_shape[scale];
        params.edge[scale] *= 1.0 + edge * edge_shape[scale];
    }
    params
}

// Coupled texture+clarity. Host arm: runs only when no device run carrying
// `OpPayload::Clarity` covers the row.
fn lc_texture_clarity_ported(image: &mut LinearImage, ctx: &OpCtx) {
    let Some(params) = clarity_params(ctx.adj) else {
        return;
    };
    if let Some(cancel_probe) = ctx.cancel_probe {
        basic::clarity::apply_texture_and_clarity_cancellable(
            image,
            params.texture,
            params.clarity,
            ctx.adj.clarity_mode,
            ctx.detail_scale,
            &|| cancel_probe.check(),
        );
    } else {
        basic::clarity::apply_texture_and_clarity(
            image,
            params.texture,
            params.clarity,
            ctx.adj.clarity_mode,
            ctx.detail_scale,
        );
    }
}

/// The USM row's params — read by the row itself and by the GPU chain, which
/// engages its own arm on exactly these (`gpu::spatial::sharpen_gpu`).
pub fn sharpening_params(adj: &DevelopSettings) -> detail::sharpening::SharpeningParams {
    detail::sharpening::SharpeningParams::from_settings(&adj.sharpening)
}

fn sharpening_ported(image: &mut LinearImage, ctx: &OpCtx) {
    let params = sharpening_params(ctx.adj);
    if let Some(cancel_probe) = ctx.cancel_probe {
        detail::sharpening::apply_scaled_cancellable(image, &params, ctx.detail_scale, &|| {
            cancel_probe.check()
        });
    } else {
        detail::sharpening::apply_scaled(image, &params, ctx.detail_scale);
    }
}

// Orientation gates on the EXIF tag (ctx), which `enabled` cannot see.
fn orientation_apply(image: &mut LinearImage, ctx: &OpCtx) {
    if let Some(tag) = ctx.exif_orientation {
        orientation::apply(image, tag);
    }
}

// The pipe scale rides into the crop so a tier frames the rect the native
// render frames, not the one its own rounding lands on. `ctx.frame` carries the
// native extent, transposed into the post-EXIF frame. The resolved plan is
// published to the local-curve capture so the selections cross the same
// transform (no Upright re-solve on a weight raster).
fn transform_ported(image: &mut LinearImage, ctx: &OpCtx) {
    let plan = geometry::transform::apply_scaled_resolved(
        image,
        &ctx.adj.transform,
        ctx.detail_scale,
        ctx.frame.oriented_native(ctx.exif_orientation),
    );
    if let Some(capture) = ctx.local_curves.as_ref() {
        capture.publish_geometry(plan);
    }
}

fn output_sharpen_apply(image: &mut LinearImage, ctx: &OpCtx) {
    if let Some(cancel_probe) = ctx.cancel_probe {
        output_sharpen::apply_cancellable(
            image,
            &ctx.adj.output_sharpening,
            ctx.output_scale,
            &|| cancel_probe.check(),
        );
    } else {
        output_sharpen::apply(image, &ctx.adj.output_sharpening, ctx.output_scale);
    }
}

/// Position is chain order: Economic (noise_reduction → … → defringe),
/// ClarityDehaze (lc_texture_clarity, lc_dehaze) and MiddleTail (contrast_eq →
/// … → vignette), between the decode prologue and the tonescale tail.
pub const OPERATOR_CHAIN: &[OpSpec] = &[
    // Noise reduction leads the chain: every sharpening row after it would
    // otherwise amplify the sensor noise before it is removed.
    OpSpec {
        name: "noise_reduction",
        cut: Cut::Economic,
        param_key: |adj| format!("{:?}|{:?}", adj.noise_reduction, adj.color_noise_reduction),
        enabled: |_| true,
        apply: nr_ported,
    },
    OpSpec {
        name: "demosaic_sharpen",
        cut: Cut::Economic,
        param_key: |_| "aa100-xtrans-default-v1".to_owned(),
        enabled: |_| true,
        apply: demosaic_sharpen_apply,
    },
    OpSpec {
        // Early (Economic) placement of RL capture-sharpen; the late sibling
        // (`capture_sharpen_late`, MiddleTail) has the complementary `enabled`
        // (`!early_pipeline`) so the two never both run.
        name: "capture_sharpen_early",
        cut: Cut::Economic,
        param_key: |adj| format!("{:?}", adj.capture_sharpen),
        enabled: |adj| adj.capture_sharpen.early_pipeline,
        apply: capture_sharpen_apply,
    },
    OpSpec {
        // Gates on the resolved lens profile (ctx), not `adj`: `enabled` stays
        // `true` and the guard lives in the apply.
        name: "lens_profile",
        cut: Cut::Economic,
        param_key: |adj| format!("{:?}", adj.lens_corrections),
        enabled: |_| true,
        apply: lens_profile_apply,
    },
    OpSpec {
        // Manual lens vignette, always runs.
        name: "lens_manual_vignette",
        cut: Cut::Economic,
        param_key: |adj| format!("{:?}", adj.lens_corrections.manual),
        enabled: |_| true,
        apply: lens_manual_vignette_apply,
    },
    OpSpec {
        name: "lens_distortion_ca",
        cut: Cut::Economic,
        param_key: |adj| {
            format!(
                "{:?}|{:?}",
                adj.lens_corrections.manual, adj.lens_corrections.chromatic_aberration
            )
        },
        enabled: |_| !CHROMATIC_ABERRATION_DISABLED,
        apply: lens_distortion_ca_apply,
    },
    OpSpec {
        // Every row from here on works on the positive.
        name: "film_negative",
        cut: Cut::Economic,
        param_key: |adj| format!("{:?}", adj.film_negative),
        enabled: |_| true,
        apply: film_negative_apply,
    },
    OpSpec {
        name: "white_balance",
        cut: Cut::Economic,
        param_key: |adj| format!("{:?}|{:?}", adj.temperature, adj.tint),
        enabled: |_| true,
        apply: white_balance_ported,
    },
    OpSpec {
        // Baked preset (Standard/Landscape/Portrait/Mono); Neutral = bit-exact
        // no-op.
        name: "camera_profile_baseline",
        cut: Cut::Economic,
        param_key: |adj| format!("{:?}", adj.camera_profile),
        enabled: |_| true,
        apply: camera_profile_baseline_apply,
    },
    OpSpec {
        // Automatic chroma regularisation for starved channels: reads the
        // buffer to decide, so its param_key is constant. After WB + profile
        // baseline, because "starved" needs a resolved illuminant balance, and
        // before the spatial tail, which would sharpen the mottle it removes.
        // Its admission is read on the frame leaving the colour matrix, which of
        // a film negative is not the picture this row would regularise.
        name: "starved_chroma",
        cut: Cut::Economic,
        param_key: |_| String::new(),
        enabled: |adj| {
            !adj.rendered_source && basic::film_negative::is_identity(&adj.film_negative)
        },
        apply: starved_chroma_apply,
    },
    OpSpec {
        name: "defringe",
        cut: Cut::Economic,
        param_key: |adj| {
            format!(
                "{:?}|{}",
                adj.lens_corrections.defringe,
                detail::defringe::auto_enabled(adj)
            )
        },
        // Automatic fringe removal has its own switch; the manual bands add
        // on top. With both off the row is skipped outright.
        enabled: |adj| {
            detail::defringe::auto_enabled(adj)
                || detail::defringe::is_active(&adj.lens_corrections.defringe)
        },
        apply: defringe_ported,
    },
    OpSpec {
        // Coupled texture+clarity.
        name: "lc_texture_clarity",
        cut: Cut::ClarityDehaze,
        param_key: |adj| format!("{:?}|{:?}|{:?}", adj.texture, adj.clarity, adj.clarity_mode),
        // Always "enabled": the row is skipped inside the apply when both
        // sliders are below the activity floor, and the checkpoint hash must
        // keep folding `clarity_mode` even then (param_key_for_cut is
        // enabled-gated).
        enabled: |_| true,
        apply: lc_texture_clarity_ported,
    },
    OpSpec {
        name: "lc_dehaze",
        cut: Cut::ClarityDehaze,
        param_key: |adj| format!("{:?}", adj.dehaze),
        // Always "enabled": the apply skips below the activity floor, and the
        // checkpoint hash stays independent of the enabled gate.
        enabled: |_| true,
        apply: dehaze_ported,
    },
    OpSpec {
        name: "contrast_eq",
        cut: Cut::MiddleTail,
        param_key: |adj| format!("{:?}", adj.contrast_equalizer),
        // Always "enabled": the operator early-returns on neutral bands.
        enabled: |_| true,
        apply: contrast_eq_ported,
    },
    OpSpec {
        name: "spot_retouch",
        cut: Cut::MiddleTail,
        param_key: |adj| format!("{:?}", adj.spots),
        enabled: |adj| adj.spots.iter().any(|spot| spot.enabled),
        apply: spot_retouch_apply,
    },
    OpSpec {
        // Standard Compatible's saturation that follows lightness, moved from
        // Exposure 0, where the baseline row applies it, to the Exposure
        // slider; ahead of the colour sliders, like the baseline.
        name: "camera_profile_lightness",
        cut: Cut::MiddleTail,
        param_key: |adj| format!("{:?}", adj.exposure),
        enabled: |adj| profile_reads_exposure(adj) && adj.exposure != 0.0,
        apply: camera_profile_lightness_apply,
    },
    OpSpec {
        name: "vibrance_sat",
        cut: Cut::MiddleTail,
        param_key: |adj| format!("{:?}|{:?}", adj.vibrance, adj.saturation),
        enabled: |_| true,
        apply: vibrance_sat_ported,
    },
    OpSpec {
        name: "hsl",
        cut: Cut::MiddleTail,
        param_key: |adj| {
            let exposure = hsl_reads_exposure(adj).then_some(adj.exposure);
            format!("{:?}|{:?}|{exposure:?}", adj.hsl, adj.hsl_perceptual)
        },
        enabled: |_| true,
        apply: hsl_ported,
    },
    OpSpec {
        name: "calibration",
        cut: Cut::MiddleTail,
        param_key: |adj| format!("{:?}", adj.calibration),
        enabled: |_| true,
        apply: calibration_ported,
    },
    OpSpec {
        name: "colorist",
        cut: Cut::MiddleTail,
        param_key: |adj| {
            let exposure = colorist_reads_exposure(adj).then_some(adj.exposure);
            format!("{:?}|{exposure:?}", adj.colorist)
        },
        enabled: |_| true,
        apply: colorist_apply,
    },
    OpSpec {
        name: "color_grading",
        cut: Cut::MiddleTail,
        param_key: |adj| {
            let active = grading_reads_exposure(adj);
            let exposure = active.then_some(adj.exposure);
            let skin = active.then_some(adj.colorist.skin);
            format!(
                "{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{exposure:?}|{skin:?}",
                adj.shadows_tint,
                adj.midtones_tint,
                adj.highlights_tint,
                adj.global_tint,
                adj.color_grading_blending,
                adj.split_toning_balance
            )
        },
        enabled: |adj| !adj.is_toned(),
        apply: color_grading_ported,
    },
    // RedLnx-native Point Color over the whole frame, measured on this row's
    // own input. Only samples that move a colour engage it.
    OpSpec {
        name: "point_color",
        cut: Cut::MiddleTail,
        param_key: |adj| {
            format!(
                "{:?}",
                colour::native_point_color::render_key(&colour::crs_point_color::frame_samples(
                    adj
                ))
            )
        },
        enabled: |adj| {
            colour::native_point_color::resolve(&colour::crs_point_color::frame_samples(adj))
                .iter()
                .any(|sample| sample.color_active)
        },
        apply: point_color_apply,
    },
    OpSpec {
        name: "film_sim",
        cut: Cut::MiddleTail,
        param_key: |adj| {
            format!(
                "{:?}|{:?}|{:?}",
                film_simulation::effective_simulation(adj),
                adj.film_simulation_strength,
                adj.convert_to_grayscale
            )
        },
        enabled: |_| true,
        apply: film_sim_apply,
    },
    OpSpec {
        name: "color_grading_toned",
        cut: Cut::MiddleTail,
        param_key: |adj| {
            let exposure = grading_reads_exposure(adj).then_some(adj.exposure);
            format!(
                "{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{exposure:?}",
                adj.shadows_tint,
                adj.midtones_tint,
                adj.highlights_tint,
                adj.global_tint,
                adj.color_grading_blending,
                adj.split_toning_balance
            )
        },
        enabled: |adj| adj.is_toned(),
        apply: color_grading_toned_ported,
    },
    OpSpec {
        name: "masks",
        cut: Cut::MiddleTail,
        param_key: |adj| format!("{:?}", adj.masks),
        enabled: |_| true,
        apply: masks_apply,
    },
    OpSpec {
        // Late (default) placement of RL capture-sharpen; the early sibling
        // (`capture_sharpen_early`) has the complementary `enabled`.
        name: "capture_sharpen_late",
        cut: Cut::MiddleTail,
        param_key: |adj| format!("{:?}", adj.capture_sharpen),
        enabled: |adj| !adj.capture_sharpen.early_pipeline,
        apply: capture_sharpen_apply,
    },
    OpSpec {
        name: "sharpening",
        cut: Cut::MiddleTail,
        param_key: |adj| format!("{:?}", adj.sharpening),
        enabled: |_| true,
        apply: sharpening_ported,
    },
    OpSpec {
        name: "lens_blur",
        cut: Cut::MiddleTail,
        param_key: |adj| format!("{:?}", adj.lens_blur),
        // Option-gated (the row is skipped when no lens blur is configured).
        enabled: |adj| adj.lens_blur.is_some(),
        apply: lens_blur_apply,
    },
    OpSpec {
        name: "soften",
        cut: Cut::MiddleTail,
        param_key: |adj| {
            let exposure = (!effect::soften::is_identity(&adj.soften)).then_some(adj.exposure);
            format!("{:?}|{exposure:?}", adj.soften)
        },
        enabled: |_| true,
        apply: soften_apply,
    },
    OpSpec {
        name: "bloom",
        cut: Cut::MiddleTail,
        param_key: |adj| {
            let exposure = (!effect::bloom::is_identity(&adj.bloom)).then_some(adj.exposure);
            format!("{:?}|{exposure:?}", adj.bloom)
        },
        enabled: |_| true,
        apply: bloom_apply,
    },
    OpSpec {
        name: "halation",
        cut: Cut::MiddleTail,
        param_key: |adj| {
            let exposure = (!effect::halation::is_identity(&adj.halation)).then_some(adj.exposure);
            format!("{:?}|{exposure:?}", effect::halation::of(adj))
        },
        enabled: |_| true,
        apply: halation_apply,
    },
    OpSpec {
        name: "anamorphic",
        cut: Cut::MiddleTail,
        param_key: |adj| {
            let exposure =
                (!effect::anamorphic::is_identity(&adj.anamorphic)).then_some(adj.exposure);
            format!("{:?}|{exposure:?}", adj.anamorphic)
        },
        enabled: |_| true,
        apply: anamorphic_apply,
    },
    OpSpec {
        name: "pro_mist",
        cut: Cut::MiddleTail,
        param_key: |adj| {
            let exposure =
                effect::diffusion::mist(&adj.pro_mist, adj.exposure).map(|_| adj.exposure);
            format!("{:?}|{exposure:?}", adj.pro_mist)
        },
        enabled: |_| true,
        apply: pro_mist_apply,
    },
    OpSpec {
        name: "dark_orton",
        cut: Cut::MiddleTail,
        param_key: |adj| {
            let exposure =
                effect::diffusion::dark(&adj.dark_orton, adj.exposure).map(|_| adj.exposure);
            format!("{:?}|{exposure:?}", adj.dark_orton)
        },
        enabled: |_| true,
        apply: dark_orton_apply,
    },
    OpSpec {
        name: "crisp",
        cut: Cut::MiddleTail,
        param_key: |adj| {
            let exposure = effect::diffusion::crisp(&adj.crisp, adj.exposure).map(|_| adj.exposure);
            format!("{:?}|{exposure:?}", adj.crisp)
        },
        enabled: |_| true,
        apply: crisp_apply,
    },
    OpSpec {
        name: "light_wrap",
        cut: Cut::MiddleTail,
        param_key: |adj| format!("{:?}|{:?}", adj.light_wrap, adj.masks),
        enabled: |_| true,
        apply: light_wrap_apply,
    },
    OpSpec {
        // The file's EXIF tag (ctx) is a per-photo constant hashed upstream via
        // PreviewBase; the edit's frame orientation replaces it.
        name: "orientation",
        cut: Cut::MiddleTail,
        param_key: |adj| format!("{:?}", adj.transform.orientation),
        enabled: |_| true,
        apply: orientation_apply,
    },
    OpSpec {
        name: "transform",
        cut: Cut::MiddleTail,
        param_key: |adj| format!("{:?}", adj.transform),
        enabled: |_| true,
        apply: transform_ported,
    },
    OpSpec {
        name: "output_sharpen",
        cut: Cut::MiddleTail,
        param_key: |adj| format!("{:?}", adj.output_sharpening),
        enabled: |_| true,
        apply: output_sharpen_apply,
    },
    OpSpec {
        name: "grain",
        cut: Cut::MiddleTail,
        param_key: |adj| {
            let exposure = (!effect::grain::is_identity(&adj.grain)).then_some(adj.exposure);
            format!("{:?}|{exposure:?}", adj.grain)
        },
        enabled: |_| true,
        apply: grain_ported,
    },
    OpSpec {
        name: "vignette",
        cut: Cut::MiddleTail,
        param_key: |adj| {
            let exposure =
                (!effect::vignette::is_identity(&adj.post_crop_vignette)).then_some(adj.exposure);
            format!("{:?}|{exposure:?}", adj.post_crop_vignette)
        },
        enabled: |_| true,
        apply: vignette_ported,
    },
];

#[cfg(test)]
#[path = "op_table_tests.rs"]
mod tests;
