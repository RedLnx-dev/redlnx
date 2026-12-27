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
// Preview path: the develop pipeline split into cache tiers. The UI caches
// `prepare_preview_base` (demosaic + colour matrix + downscale, the bulk of a
// preview's cost) and the checkpoint buffers, and re-runs only the cuts whose
// upstream params changed (slider→tier map on `param_hash`).
//
// The operator sequence lives once in `op_table::OPERATOR_CHAIN`; this path and
// `pipeline::render_core` both iterate it, so a new row reaches both paths and
// the checkpoint hashes. Hand-written in both paths, outside the table: the
// decode prologue (`prepare_preview_base`) and the tonescale/display tail
// (`render_tonescale_tail`); they must stay bit-exact mirrors of
// `render_core`'s prologue and tail.
//
// Canaries (`preview_tests`, e.g. `full_res_preview_at_native_max_dim_matches_export`)
// assert the split preview equals `pipeline::render_with` byte for byte. They run
// without a GPU context, the only setting where both paths share all their math.
// Preview-only by design: the solo GPU carve-outs (NR / clarity / dehaze
// dispatched alone when no chain run covers them); the export reaches the GPU
// only through the resident chain under `gpu::export_admission`.

use std::borrow::Cow;

use redlnx_common::DevelopSettings;
use redlnx_core::RawLinearFrame;

use crate::Result;
use crate::operators::basic::film_negative;
use crate::operators::colour;
use crate::operators::curve;
use crate::operators::detail;
use crate::operators::{ai_denoise, ai_denoise_bayer, demosaic, highlights};
use crate::pipeline::{
    LinearImage, RenderContext, chroma_scale_params, resize_max_dim_cancellable, timed,
    tone_curve_params,
};
use crate::preview_frame::CutFrame;
pub use crate::preview_frame::{CanvasRef, CutOutcome, PreviewCheckpoint};

#[path = "preview_base_image.rs"]
mod base_image;
pub use base_image::PreviewBaseImage;

/// Run the contiguous `OPERATOR_CHAIN` rows `first..=last` with the junction
/// cancellation check and the per-row wall-time accounting the cost line reads.
/// `false` = `should_abort` fired between two rows, and the caller must exit
/// with `Ok(None)` (superseded, not an error).
fn run_timed_range(
    first: &str,
    last: &str,
    image: &mut LinearImage,
    op_ctx: &crate::op_table::OpCtx,
    should_abort: &(dyn Fn() -> bool + Sync),
    timings: &mut Vec<(&'static str, u128)>,
) -> bool {
    for idx in crate::op_table::op_range(first, last) {
        if should_abort() {
            return false;
        }
        let op = &crate::op_table::OPERATOR_CHAIN[idx];
        timed!(
            timings,
            op.name,
            crate::op_table::apply_op(idx, image, op_ctx)
        );
        if op_ctx
            .cancel_probe
            .is_some_and(crate::op_table::CancelProbe::aborted)
        {
            return false;
        }
    }
    true
}

/// Solo (one operator per dispatch) GPU carve-outs for lens/sharpen/defringe
/// are not selected: measured slower than the CPU alone (RTX 4070/Vulkan, 1280
/// px: lens 24.7→46.6 ms, sharpen 26.8→58.3, defringe 23.8→66.5), upload and
/// readback being 95%+ of the GPU time. They stay wired and parity-tested and
/// run inside the resident chain, which pays one transport per run.
/// NR/clarity/dehaze measured faster solo and stay selected.
#[cfg(feature = "gpu")]
const GPU_SOLO_TRANSPORT_NEGATIVE_SELECTED: bool = false;

/// Cached output of `prepare_preview_base`: the demosaiced, colour-matrixed,
/// downscaled buffer the UI keeps per session. Carries the EXIF orientation so
/// `render_from_base` can rotate without the caller threading it.
///
/// **Cache invariant**: besides photo/tier/orientation, every pre-demosaic
/// adjustment baked into this buffer is recorded below. Session caches must
/// compare those fields before reusing or deriving a base.
#[derive(Clone, Debug)]
pub struct PreviewBase {
    pub rendered_source: bool,
    pub dcp_look: Option<std::sync::Arc<redlnx_common::DcpLook>>,
    /// Illuminant baked into the DCP matrix and HueSatMap, absent without a
    /// selected DCP or bundled body calibration.
    pub dcp_temperature: Option<u32>,
    pub image: PreviewBaseImage,
    /// True native extent of the frame this base was sampled from, so the
    /// transform crop spans resolve against it instead of inverting the single
    /// pipe ratio (QC-1). Constant across derived tiers.
    pub native: (u32, u32),
    pub demosaic_intent: demosaic::DemosaicIntent,
    /// Apply automatic AA100 at the economic cut. Disabled for Bayer,
    /// provisional FastPreview, decoded RGB and LUT lattices; `image` itself
    /// is still unsharpened.
    pub demosaic_sharpen: bool,
    pub exif_orientation: Option<u16>,
    /// The file's EXIF tag when the decoder already presented the frame in it
    /// (HEIF), for an edit's frame orientation to turn only the difference.
    pub presented_orientation: Option<u16>,
    /// EXIF ISO, so the preview's NR auto-seed uses the same ISO as the export.
    pub iso: Option<u32>,
    /// Camera matrix and scene gain, for the NR noise model (`OpCtx::sensor_to_buffer`).
    pub sensor_to_buffer: Option<crate::operators::detail::noise_reduction::SensorToBuffer>,
    /// EXIF maker/model, so the preview's NR auto-seed resolves the same
    /// per-camera profile (`crate::noise_profiles_db`) as the export. `None` ⇒
    /// analytic fallback.
    pub camera_make: Option<String>,
    pub camera_model: Option<String>,
    /// Camera as-shot neutral (CCT in Kelvin, crs: tint scale), the anchor of
    /// the relative WB operator in `render_from_base`.
    pub as_shot_cct: f32,
    pub as_shot_tint: f32,
    pub capture_white: Option<redlnx_core::CaptureWhite>,
    /// The camera profile's HueSatMap, which the render applies after the white
    /// balance; `image` is decoded without it.
    pub camera_hue_sat: Option<crate::operators::dcp::CameraHueSat>,
    /// Pipe scale of this buffer relative to the native demosaic:
    /// `render_long / native_long`, in `(0, 1]`. The detail operators multiply
    /// their px parameters by it so the preview predicts the export. It is a
    /// pixel-density ratio, not a function of the buffer's dimensions: the
    /// full-res preview keeps `1.0`, and a derived base composes it
    /// multiplicatively ([`PreviewBase::downscaled_to`]). See
    /// `operators::detail::DetailScale`.
    pub detail_scale: f32,
    /// Resolved lens-profile corrections (unscaled lensfun coeffs), mirrored
    /// from `RenderContext::lens_profile`; the per-edit enable and 0..100
    /// scales are read from the adjustments at develop time. `None` = no-op.
    pub lens_profile: Option<crate::operators::geometry::lens::ResolvedLensCorrection>,
    pub dng_lens_correction: bool,
    /// Normalized AI-denoise blend baked into this camera-linear base; a cache
    /// key like the HL recon mode. Zero bakes no denoise.
    pub denoise_strength: f32,
    pub denoise_model: Option<redlnx_common::AiDenoiseModel>,
    /// The highlight-reconstruction mode this base was built with. HL recon is
    /// pre-demosaic, so a caller whose mode differs must rebuild the base.
    pub hl_recon_mode: highlights::HlReconMode,
    /// Whether the Bayer-only raw CA pass was baked into this base. The same
    /// Auto Lateral CA flag also enables the later guided residual pass.
    pub raw_auto_ca: bool,
    /// Whether the demosaic of this base owns lateral CA (X-Trans,
    /// [`crate::operators::geometry::lens::demosaic_registers_ca`]).
    pub demosaic_ca: bool,
    /// Causal Bayer finality of these exact base pixels. A decoded model source
    /// is deliberately not used as this signal: cancellation can leave the
    /// source ready while the stable model/JXL plane is still missing.
    pub bayer_refine_status: ai_denoise_bayer::BayerRefineStatus,
    /// Fresh NR inference output awaiting deferred persistence. The base
    /// pixels ARE the authoritative plane; this handle lets the session/app
    /// seam persist the JXL collateral after the frame is delivered. `None`
    /// when NR did not run fresh or no placement exists.
    pub pending_collateral: Option<std::sync::Arc<crate::denoise_plane::PendingDenoiseCollateral>>,
}

/// What the adjustment-blind base entries bake for Auto Lateral CA: the type
/// default, read rather than written here, because `pipeline::render_core`
/// decides the same pass from the caller's real flag and a frozen literal
/// would diverge from the export when the default changes. Callers that know
/// the edit use [`prepare_preview_base_adjusted`].
fn default_raw_auto_ca() -> bool {
    redlnx_common::ChromaticAberrationSettings::default().remove_chromatic_aberration
}

/// Whether a base built from `frame` bakes the raw CA pass for this request.
/// The pass is Bayer-only. [`PreviewBase::raw_auto_ca`] records this answer, so
/// a cache checker must ask it here rather than read the user's flag.
pub fn bakes_raw_auto_ca(frame: &RawLinearFrame, requested: bool) -> bool {
    let mut probe = DevelopSettings::default();
    probe
        .lens_corrections
        .chromatic_aberration
        .remove_chromatic_aberration = requested;
    crate::op_table::raw_pre_demosaic_would_mutate(frame, &probe)
}

/// Run the expensive pre-develop chain once per photo / max-dim / orientation,
/// in `pipeline::render_core`'s order:
///   highlights_p0 -> Bayer raw CA -> demosaic -> ai_denoise ->
///   apply_colour_matrix -> optional resize.
///
/// Cacheable across slider tweaks: the two pre-demosaic adjustments it reads
/// (`hl_recon_mode`, Auto Lateral CA) are recorded on `PreviewBase`.
pub fn prepare_preview_base(frame: &RawLinearFrame, ctx: &RenderContext) -> Result<PreviewBase> {
    prepare_preview_base_hl(frame, ctx, highlights::HlReconMode::default())
}

pub fn prepare_fast_preview_base(
    frame: &RawLinearFrame,
    ctx: &RenderContext,
) -> Result<PreviewBase> {
    prepare_fast_preview_base_hl(frame, ctx, highlights::HlReconMode::default())
}

/// [`prepare_preview_base`] with an explicit highlight-reconstruction mode
/// (`adj.hl_recon_mode`).
pub fn prepare_preview_base_hl(
    frame: &RawLinearFrame,
    ctx: &RenderContext,
    hl_recon_mode: highlights::HlReconMode,
) -> Result<PreviewBase> {
    prepare_preview_base_hl_with_denoise(
        frame,
        ctx,
        hl_recon_mode,
        if ctx.denoise { 1.0 } else { 0.0 },
    )
}

/// Reference-quality preview base with an explicit, normalized AI-denoise
/// blend (the Develop 0..100 spatial-lazy control).
pub fn prepare_preview_base_hl_with_denoise(
    frame: &RawLinearFrame,
    ctx: &RenderContext,
    hl_recon_mode: highlights::HlReconMode,
    denoise_strength: f32,
) -> Result<PreviewBase> {
    never_aborted(prepare_preview_base_with_intent(
        frame,
        ctx,
        hl_recon_mode,
        demosaic::DemosaicIntent::Reference,
        denoise_strength.clamp(0.0, 1.0),
        default_raw_auto_ca(),
        ai_denoise_bayer::BayerExecutionMode::ProduceOrReuse,
        &|| false,
        &|| false,
    ))
}

/// Unwrap the supersede arm of a base prep the caller ran with a never-abort
/// predicate. Every non-cancellable entry below goes through here so the
/// contract "never-abort cannot supersede" is stated once.
fn never_aborted(prepared: Result<Option<PreviewBase>>) -> Result<PreviewBase> {
    Ok(prepared?.expect("never-abort predicate cannot supersede a base"))
}

/// Adjustment-aware preview base for product paths. Auto Lateral CA is
/// pre-demosaic on Bayer, so this entry bakes the caller's current flag into
/// the base instead of assuming the user-facing default.
pub fn prepare_preview_base_adjusted(
    frame: &RawLinearFrame,
    ctx: &RenderContext,
    adjustments: &DevelopSettings,
) -> Result<PreviewBase> {
    prepare_preview_base_adjusted_with_denoise(frame, ctx, adjustments, 0.0)
}

pub fn prepare_preview_base_adjusted_with_denoise(
    frame: &RawLinearFrame,
    ctx: &RenderContext,
    adjustments: &DevelopSettings,
    denoise_strength: f32,
) -> Result<PreviewBase> {
    never_aborted(prepare_preview_base_adjusted_with_denoise_cancellable(
        frame,
        ctx,
        adjustments,
        denoise_strength,
        ai_denoise_bayer::BayerExecutionMode::ProduceOrReuse,
        &|| false,
        &|| false,
    ))
}

/// [`prepare_preview_base_adjusted_with_denoise`] under the cooperative-abort
/// contract of [`render_from_base_cancellable`]: the cancellable entry into the
/// base prep, used by every interactive caller, so a navigation burst or a
/// session close stops at the next junction. `Ok(None)` = superseded, nothing
/// built.
///
/// `denoise_should_abort` replaces `should_abort` inside the AI denoise legs
/// only: an inference whose plane a newer request reuses can outlive the
/// supersede. It must never be true while `should_abort` is false, or the base
/// is built without its denoise.
pub fn prepare_preview_base_adjusted_with_denoise_cancellable(
    frame: &RawLinearFrame,
    ctx: &RenderContext,
    adjustments: &DevelopSettings,
    denoise_strength: f32,
    bayer_execution: ai_denoise_bayer::BayerExecutionMode,
    should_abort: &(dyn Fn() -> bool + Sync),
    denoise_should_abort: &(dyn Fn() -> bool + Sync),
) -> Result<Option<PreviewBase>> {
    let resolved_frame = frame.for_dcp_temperature(film_negative::camera_temperature(adjustments));
    let frame = resolved_frame.as_ref();
    prepare_preview_base_with_intent(
        frame,
        ctx,
        adjustments.hl_recon_mode,
        demosaic::DemosaicIntent::Reference,
        denoise_strength.clamp(0.0, 1.0),
        adjustments
            .lens_corrections
            .chromatic_aberration
            .remove_chromatic_aberration,
        bayer_execution,
        should_abort,
        denoise_should_abort,
    )
}

pub fn prepare_fast_preview_base_adjusted_cancellable(
    frame: &RawLinearFrame,
    ctx: &RenderContext,
    adjustments: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Result<Option<PreviewBase>> {
    let resolved_frame = frame.for_dcp_temperature(film_negative::camera_temperature(adjustments));
    let frame = resolved_frame.as_ref();
    prepare_preview_base_with_intent(
        frame,
        ctx,
        adjustments.hl_recon_mode,
        demosaic::DemosaicIntent::FastPreview,
        0.0,
        adjustments
            .lens_corrections
            .chromatic_aberration
            .remove_chromatic_aberration,
        ai_denoise_bayer::BayerExecutionMode::ReuseOnly,
        should_abort,
        should_abort,
    )
}

pub fn prepare_fast_preview_base_hl(
    frame: &RawLinearFrame,
    ctx: &RenderContext,
    hl_recon_mode: highlights::HlReconMode,
) -> Result<PreviewBase> {
    never_aborted(prepare_preview_base_with_intent(
        frame,
        ctx,
        hl_recon_mode,
        demosaic::DemosaicIntent::FastPreview,
        if ctx.denoise { 1.0 } else { 0.0 },
        default_raw_auto_ca(),
        ai_denoise_bayer::BayerExecutionMode::ProduceOrReuse,
        &|| false,
        &|| false,
    ))
}

/// `should_abort` is polled between the prep's legs (raw mutators, demosaic,
/// headroom, denoise, colour matrix, resize) and once per row inside the two
/// plane-filling legs that admit it. A leg is never half-applied. The AI
/// denoise legs poll `denoise_should_abort` instead (see
/// [`prepare_preview_base_adjusted_with_denoise_cancellable`]).
#[allow(clippy::too_many_arguments)]
fn prepare_preview_base_with_intent(
    frame: &RawLinearFrame,
    ctx: &RenderContext,
    hl_recon_mode: highlights::HlReconMode,
    demosaic_intent: demosaic::DemosaicIntent,
    denoise_strength: f32,
    raw_auto_ca: bool,
    bayer_execution: ai_denoise_bayer::BayerExecutionMode,
    should_abort: &(dyn Fn() -> bool + Sync),
    denoise_should_abort: &(dyn Fn() -> bool + Sync),
) -> Result<Option<PreviewBase>> {
    let denoise_strength = if frame.skips_sensor_denoise() {
        0.0
    } else {
        denoise_strength
    };
    let hl_recon_mode = if frame.is_rendered_source() {
        highlights::HlReconMode::Clip
    } else {
        hl_recon_mode
    };
    // Exit-clean junction check (between legs only — mirrors the `ck!()` of the
    // develop chain below).
    macro_rules! ck {
        () => {
            if should_abort() {
                return Ok(None);
            }
        };
    }
    ck!();
    #[cfg(feature = "ai-denoise")]
    if crate::cfa_denoise::active(ctx, denoise_strength) && !frame.is_rendered_source() {
        let produce = bayer_execution == ai_denoise_bayer::BayerExecutionMode::ProduceOrReuse;
        // TreeNet's RGB goes over the reference demosaic of the original, as
        // on export, unless a raw-domain row rewrites the CFA first; the fast
        // bridge's reduced demosaic reads the re-mosaicked frame instead.
        let rgb = demosaic_intent == demosaic::DemosaicIntent::Reference
            && !bakes_raw_auto_ca(frame, raw_auto_ca)
            && !crate::operators::pipeline_core::dng_opcode::has_stage2_work(frame, false);
        return redlnx_common::resource_budget::job(|| -> Result<Option<PreviewBase>> {
            // One device admission for the base, the denoiser's stages included
            // (`export_chain::admit_photo`), taken after the denoiser's
            // host-only lookup; the CFA stage asks at the source size.
            #[cfg(feature = "gpu")]
            let mut _device = None;
            let mut admit = || {
                #[cfg(feature = "gpu")]
                if _device.is_none() && demosaic_intent == demosaic::DemosaicIntent::Reference {
                    _device = crate::export_chain::admit_photo(
                        frame.width as u32,
                        frame.height as u32,
                        None,
                        true,
                    );
                }
            };
            let prepared = crate::cfa_denoise::prepare(
                ctx,
                frame,
                denoise_strength,
                produce,
                rgb,
                denoise_should_abort,
                &mut admit,
            )
            .map_err(crate::RenderError::AiDenoise)?;
            admit();
            if denoise_should_abort() {
                return Ok(None);
            }
            let rebuild_started = std::time::Instant::now();
            let mut base = crate::cfa_denoise::with_model_rgb(
                prepared.as_ref().and_then(|p| p.rgb.clone()),
                || {
                    prepare_preview_base_with_intent(
                        prepared
                            .as_ref()
                            .and_then(|p| p.frame.as_ref())
                            .unwrap_or(frame),
                        ctx,
                        hl_recon_mode,
                        demosaic_intent,
                        0.0,
                        raw_auto_ca,
                        bayer_execution,
                        should_abort,
                        denoise_should_abort,
                    )
                },
            )?;
            redlnx_common::trace_event!(
                "preview_denoise_sensor_rebuild",
                "purpose={} elapsed_us={} cfa_prepared={}",
                "denoised-cfa-rebuild",
                rebuild_started.elapsed().as_micros(),
                prepared.is_some()
            );
            if let Some(base) = &mut base {
                base.denoise_strength = denoise_strength;
                base.denoise_model = ctx.nr_model;
                // TreeNet's camera RGB went into the base, over the demosaic or
                // re-mosaicked; a base built while its plane is pending holds none.
                if prepared.is_some()
                    && ctx.nr_model == Some(redlnx_common::AiDenoiseModel::TreeNet)
                {
                    base.sensor_to_buffer = base
                        .sensor_to_buffer
                        .map(|terms| terms.after_sensor_denoise(denoise_strength));
                }
                base.bayer_refine_status = if prepared.is_some() {
                    ai_denoise_bayer::BayerRefineStatus::Final
                } else {
                    ai_denoise_bayer::BayerRefineStatus::Pending
                };
                base.pending_collateral = prepared.and_then(|p| p.pending);
            }
            Ok(base)
        });
    }

    // As in `render_core`: clone the CFA plane only when a pre-demosaic mutator
    // is active, else borrow the caller's frame. A disposable 640px bridge must
    // not clone or scan the full CFA before its reduced demosaic.
    let preview_quality = demosaic_intent == demosaic::DemosaicIntent::FastPreview;
    let mut raw_frame: Cow<RawLinearFrame> = Cow::Borrowed(frame);
    let dng_list2_work =
        crate::operators::pipeline_core::dng_opcode::has_stage2_work(&raw_frame, preview_quality);
    if dng_list2_work {
        crate::operators::pipeline_core::dng_opcode::apply_stage2(
            raw_frame.to_mut(),
            preview_quality,
        );
    }
    let mut raw_adjustments = DevelopSettings::default();
    raw_adjustments
        .lens_corrections
        .chromatic_aberration
        .remove_chromatic_aberration = raw_auto_ca;
    let raw_ca_enabled = !preview_quality && bakes_raw_auto_ca(&raw_frame, raw_auto_ca);
    let hl_recon_wanted = !frame.is_rendered_source()
        && !preview_quality
        && crate::operators::pre_demosaic_needs_owned(hl_recon_mode);
    // The resident CFA stage owns highlights → raw CA → hotpixels as one atomic
    // span (mirror of `render_core`), and reports what the NR Bayer admission
    // reads; so does its CPU recovery below.
    let hotpixels_wanted = !frame.is_rendered_source() && !preview_quality && !raw_ca_enabled;
    let mut hotpixel_fixes = 0usize;
    let mut highlight_outcome = highlights::HighlightOutcome::UNCHANGED;
    ck!();
    // Resolution-aware demosaic: on the interactive preview the target long
    // side selects the CFA-downsample kernel (skips the full Markesteijn/RCD
    // pass); `resize_max_dim` below still refines to the exact size.
    let gpu_nr_seam = denoise_strength > 0.0
        && ctx.nr_plan.as_ref().is_some_and(|plan| {
            plan.adapter.backend != crate::nr_execution::ShaderBackend::Unavailable
        });
    // A reference preview whose resolved kernel has a device port takes the
    // stage even without NR: shader availability is not execution, and the raw
    // corrections ride the same span. A fast preview takes it too, its reduced
    // kernels included; the CPU kernels below serve when the device declines.
    let resolved_method = demosaic::resolved_method(&raw_frame, demosaic_intent, ctx.max_dimension);
    let gpu_reference = demosaic_intent == demosaic::DemosaicIntent::Reference
        && matches!(
            resolved_method,
            Some(demosaic::DemosaicMethod::BayerRcd | demosaic::DemosaicMethod::XtransDt1)
        );
    #[cfg(feature = "gpu")]
    let gpu_fast_preview = preview_quality
        && matches!(
            resolved_method,
            Some(
                demosaic::DemosaicMethod::BayerRcd
                    | demosaic::DemosaicMethod::XtransDt1
                    | demosaic::DemosaicMethod::BayerHalfSize
                    | demosaic::DemosaicMethod::XtransThirdSize
            )
        );
    #[cfg(feature = "gpu")]
    if (gpu_reference || gpu_fast_preview) && denoise_strength == 0.0 {
        let mut stage = crate::export_chain::ExportDemosaic::enter(
            raw_frame.width as u32,
            raw_frame.height as u32,
            true,
            ctx.max_dimension,
            false,
            true,
        );
        // The stage takes the model RGB on offer; the host recovery keeps it.
        #[cfg(feature = "ai-denoise")]
        let model_rgb = crate::cfa_denoise::offered_model_rgb();
        if let Some(checkpoint) = stage.try_preview_stage(
            &raw_frame,
            ctx.max_dimension,
            hl_recon_wanted,
            raw_ca_enabled,
            hotpixels_wanted,
            demosaic_intent,
        ) {
            ck!();
            let image = PreviewBaseImage::from_device(
                checkpoint,
                base_image::RawRecovery {
                    frame: raw_frame.as_ref().clone(),
                    hl_recon_mode,
                    rebuild_highlights: hl_recon_wanted,
                    raw_ca: raw_ca_enabled,
                    hotpixels_before_highlights: hotpixels_wanted,
                    max_dimension: ctx.max_dimension,
                    demosaic_intent,
                    #[cfg(feature = "ai-denoise")]
                    model_rgb,
                },
            );
            return Ok(Some(make_preview_base(
                frame,
                ctx,
                image,
                demosaic_intent,
                denoise_strength,
                hl_recon_mode,
                raw_ca_enabled,
                ai_denoise_bayer::BayerRefineStatus::NotNeeded,
                None,
            )));
        }
    }
    // Without NR, preserve the CPU seam's native camera-RGB dimensions: DNG
    // opcodes and colour processing still precede the final preview resize.
    let gpu_stage_target = if gpu_nr_seam { ctx.max_dimension } else { None };
    let mut gpu_stage = (demosaic_intent != demosaic::DemosaicIntent::FastPreview).then(|| {
        crate::export_chain::ExportDemosaic::enter(
            raw_frame.width as u32,
            raw_frame.height as u32,
            false,
            gpu_stage_target,
            gpu_nr_seam || gpu_reference,
            true,
        )
    });
    let cfa_kind = crate::nr_execution::NrCfa::from_frame(&raw_frame);
    let cache_tier = ctx
        .max_dimension
        .unwrap_or_else(|| raw_frame.width.max(raw_frame.height) as u32)
        .min(raw_frame.width.max(raw_frame.height) as u32);
    let cached_joint_classic = (demosaic_intent != demosaic::DemosaicIntent::FastPreview
        && denoise_strength > 0.0
        && cfa_kind == crate::nr_execution::NrCfa::Bayer
        && raw_frame.bayer_model_source().is_some())
    .then(|| {
        ctx.denoise_plane.as_ref().and_then(|store| {
            store
                .memory_get_classic(
                    crate::denoise_plane::CLASSIC_CAMERA_RGB_GPU_CACHE_KEY,
                    cache_tier,
                )
                .map(|(image, facts)| (image, facts, crate::nr_execution::NrDemosaic::WgpuRcd))
                .or_else(|| {
                    store
                        .memory_get_classic(
                            crate::denoise_plane::CLASSIC_CAMERA_RGB_CPU_CACHE_KEY,
                            cache_tier,
                        )
                        .map(|(image, facts)| {
                            (
                                image,
                                facts,
                                crate::nr_execution::NrDemosaic::CpuFallback(
                                    "cached-classic-cpu-fallback".to_string(),
                                ),
                            )
                        })
                })
        })
    })
    .flatten();
    // A cached plane skips the stage: its device grant goes with it.
    if cached_joint_classic.is_some() {
        gpu_stage = None;
    }
    // Stored after the headroom below, as on the export path in pipeline.rs.
    let from_classic_cache = cached_joint_classic.is_some();
    let demosaic_started = std::time::Instant::now();
    let mut device_stage_ran = false;
    let staged = cached_joint_classic
        .map(|(image, facts, route)| {
            highlight_outcome = facts.highlights;
            ((*image).clone(), route)
        })
        .or_else(|| {
            gpu_stage
                .as_mut()
                .and_then(|stage| {
                    stage.try_stage_with_raw_ca(
                        &raw_frame,
                        gpu_stage_target,
                        hl_recon_wanted,
                        raw_ca_enabled,
                        hotpixels_wanted,
                    )
                })
                .map(|image| {
                    device_stage_ran = true;
                    let route = match cfa_kind {
                        crate::nr_execution::NrCfa::Bayer => {
                            crate::nr_execution::NrDemosaic::WgpuRcd
                        }
                        crate::nr_execution::NrCfa::XTrans => {
                            crate::nr_execution::NrDemosaic::WgpuMarkesteijn
                        }
                        _ => crate::nr_execution::NrDemosaic::CpuFallback(
                            "unsupported-cfa-shader-route".to_string(),
                        ),
                    };
                    (image, route)
                })
        });
    let (mut image, nr_demosaic) = match staged {
        Some(staged) => {
            if let Some(stage) = gpu_stage.as_ref() {
                if let Some((fixes, _)) = stage.raw_correction_timings(&mut Vec::new()) {
                    hotpixel_fixes = fixes;
                }
                if let Some(outcome) = stage.highlight_outcome() {
                    highlight_outcome = outcome;
                }
            }
            staged
        }
        None => {
            // Atomic recovery of the rows the device span did not take: the
            // same operators, in the same order, over the caller's frame.
            if hotpixels_wanted {
                hotpixel_fixes = crate::operators::apply_hotpixels_copy_on_write(&mut raw_frame);
            }
            if hl_recon_wanted {
                highlight_outcome =
                    highlights::apply_with_outcome(raw_frame.to_mut(), hl_recon_mode);
            }
            if raw_ca_enabled {
                crate::op_table::run_raw_pre_demosaic(raw_frame.to_mut(), &raw_adjustments);
                hotpixel_fixes = crate::operators::apply_hotpixels_copy_on_write(&mut raw_frame);
            }
            let Some(image) = demosaic::demosaic_to_camera_linear_cancellable(
                &raw_frame,
                demosaic_intent,
                ctx.max_dimension,
                should_abort,
            )?
            else {
                return Ok(None);
            };
            (
                image,
                crate::nr_execution::NrDemosaic::CpuFallback(
                    "shader-unavailable-or-dispatch-failed".to_string(),
                ),
            )
        }
    };
    let demosaic_us = demosaic_started.elapsed().as_micros();
    if demosaic_intent == demosaic::DemosaicIntent::Reference {
        redlnx_common::trace_event!(
            "preview_reference_demosaic",
            "route={:?} demosaic_us={} width={} height={} device_stage_ran={} raw_ca_staged={} hl_recon_staged={} hotpixel_fixes={}",
            nr_demosaic,
            demosaic_us,
            image.width,
            image.height,
            device_stage_ran,
            raw_ca_enabled,
            hl_recon_wanted,
            hotpixel_fixes
        );
    }
    // Carry the OPPOSED highlight headroom back onto the camera-RGB (mirrors the
    // export path in pipeline.rs); `headroom == 1.0` ⇒ no-op.
    if highlight_outcome.headroom > 1.0 && !from_classic_cache {
        image.pixels.iter_mut().for_each(|px| {
            px[0] *= highlight_outcome.headroom;
            px[1] *= highlight_outcome.headroom;
            px[2] *= highlight_outcome.headroom;
        });
    }
    // A model RGB no device stage took goes over this demosaic, as on export.
    #[cfg(feature = "ai-denoise")]
    if let Some(rgb) = crate::cfa_denoise::take_model_rgb() {
        crate::cfa_denoise::blend_model_rgb(&mut image, &rgb)
            .map_err(crate::RenderError::AiDenoise)?;
    }
    // A fast preview skips the raw corrections, so its frame and facts are not
    // the ones a reference render or an export would read back.
    if denoise_strength > 0.0
        && cfa_kind == crate::nr_execution::NrCfa::Bayer
        && !from_classic_cache
        && !preview_quality
        && let Some(store) = ctx.denoise_plane.as_ref()
    {
        let key = match nr_demosaic {
            crate::nr_execution::NrDemosaic::WgpuRcd => {
                crate::denoise_plane::CLASSIC_CAMERA_RGB_GPU_CACHE_KEY
            }
            _ => crate::denoise_plane::CLASSIC_CAMERA_RGB_CPU_CACHE_KEY,
        };
        store.memory_put_classic(
            key.to_string(),
            cache_tier,
            image.clone(),
            crate::denoise_plane::ClassicFacts {
                highlights: highlight_outcome,
            },
        );
    }
    ck!();
    let nr_started = std::time::Instant::now();
    let bayer_result = ai_denoise_bayer::apply_with_strength(
        &mut image,
        &raw_frame,
        denoise_strength,
        ai_denoise_bayer::AdmissionFacts {
            dng_list2_work,
            raw_auto_ca: raw_ca_enabled,
            highlights: highlight_outcome,
        },
        ctx.denoise_plane.as_ref(),
        ctx.nr_plan.as_deref(),
        bayer_execution,
        denoise_should_abort,
    )?;
    ck!();
    crate::operators::pipeline_core::dng_opcode::apply_stage3_accelerated(
        &mut image,
        &raw_frame,
        preview_quality,
    );
    ck!();
    // Spatial-lazy AI denoise is baked into the base; Develop changes its
    // strength only on release. Zero returns before any model lookup.
    let mut linear_telemetry = None;
    let mut pending_collateral = None;
    if !bayer_result.applied() {
        let telemetry = ai_denoise::apply_with_strength(
            &mut image,
            &raw_frame,
            denoise_strength,
            ctx.denoise_plane.as_ref(),
            ctx.nr_plan.as_deref(),
            denoise_should_abort,
        )?;
        if denoise_strength > 0.0 {
            bayer_result.trace_linear(&telemetry.provider);
            pending_collateral = telemetry.pending_collateral.clone();
            linear_telemetry = Some(telemetry);
        }
    }
    if denoise_strength > 0.0
        && let Some(plan) = ctx.nr_plan.as_deref()
    {
        let (consumer, provider, nr, session_reused, demosaic) =
            if let Some(provider) = bayer_result.final_provider() {
                (
                    "ai_denoise_bayer",
                    provider,
                    "onnx-bayer",
                    bayer_result.session_reused(),
                    crate::nr_execution::NrDemosaic::OnnxBayer,
                )
            } else {
                (
                    "ai_denoise",
                    linear_telemetry
                        .as_ref()
                        .map_or("unresolved", |telemetry| telemetry.provider.as_str()),
                    "onnx-linear",
                    linear_telemetry
                        .as_ref()
                        .is_some_and(|telemetry| telemetry.session_reused),
                    nr_demosaic,
                )
            };
        crate::nr_execution::NrLedger {
            cfa: cfa_kind,
            demosaic,
            nr,
            consumer,
            provider,
            plan,
            provisional: bayer_result.needs_bayer_refine(),
            session_reused,
            plane_reused: if bayer_result.applied() {
                bayer_result.plane_reused()
            } else {
                linear_telemetry
                    .as_ref()
                    .is_some_and(|telemetry| telemetry.plane_reused)
            },
            tier_reused: if bayer_result.applied() {
                bayer_result.tier_reused()
            } else {
                linear_telemetry
                    .as_ref()
                    .is_some_and(|telemetry| telemetry.tier_reused)
            },
            shader_us: demosaic_us,
            onnx_us: nr_started.elapsed().as_micros(),
        }
        .trace();
    }
    ck!();
    // Last point where the per-channel ceiling is still a known constant. The
    // bridge got here without OPPOSED, so its clipped highlights are asymmetric
    // and the white balance downstream would read them as magenta; neutralize
    // them now or they reach the screen. Never on a Reference/export frame:
    // there OPPOSED already ran and this would overwrite a real reconstruction.
    if preview_quality && !frame.is_rendered_source() {
        crate::operators::highlights::bridge_clip_to_white(
            &mut image.pixels,
            raw_frame.wb_coeffs(),
        );
    }
    #[cfg(feature = "gpu")]
    if !preview_quality {
        let stage = gpu_stage.get_or_insert_with(|| {
            crate::export_chain::ExportDemosaic::enter(
                image.width,
                image.height,
                false,
                ctx.max_dimension,
                false,
                true,
            )
        });
        if let Some(checkpoint) = stage.try_preview_after_nr(
            &raw_frame,
            &image,
            ctx.max_dimension,
            denoise_strength > 0.0,
        ) {
            let image = PreviewBaseImage::from_camera(
                checkpoint,
                raw_frame.as_ref().clone(),
                image,
                ctx.max_dimension,
            );
            return Ok(Some(make_preview_base(
                frame,
                ctx,
                image,
                demosaic_intent,
                denoise_strength,
                hl_recon_mode,
                raw_ca_enabled,
                bayer_result.refine_status(),
                pending_collateral,
            )));
        }
    }
    if let Some(stage) = gpu_stage.as_ref() {
        stage.colour_matrix(&raw_frame, &mut image)?;
    } else {
        demosaic::apply_colour_matrix(&raw_frame, &mut image)?;
    }
    ck!();
    // Pipe scale for the detail operators: long side of the (optionally
    // downscaled) buffer over the native frame, taken around the same resize
    // `pipeline::render_with` uses. Anchored to the native frame dims, not
    // `image`: the reduced preview kernel already returns a native/2 or /3 buffer.
    if let Some(max_dim) = ctx.max_dimension
        && !resize_max_dim_cancellable(&mut image, max_dim, should_abort)
    {
        return Ok(None);
    }
    Ok(Some(make_preview_base(
        frame,
        ctx,
        image.into(),
        demosaic_intent,
        denoise_strength,
        hl_recon_mode,
        raw_ca_enabled,
        bayer_result.refine_status(),
        pending_collateral,
    )))
}

#[allow(clippy::too_many_arguments)]
fn make_preview_base(
    frame: &RawLinearFrame,
    ctx: &RenderContext,
    image: PreviewBaseImage,
    demosaic_intent: demosaic::DemosaicIntent,
    denoise_strength: f32,
    hl_recon_mode: highlights::HlReconMode,
    raw_auto_ca: bool,
    bayer_refine_status: ai_denoise_bayer::BayerRefineStatus,
    pending_collateral: Option<std::sync::Arc<crate::denoise_plane::PendingDenoiseCollateral>>,
) -> PreviewBase {
    let detail_scale = detail::DetailScale::from_dims(
        frame.width.max(frame.height) as u32,
        image.width.max(image.height),
    )
    .factor();
    let (as_shot_cct, as_shot_tint, _) = frame.as_shot_neutral();
    PreviewBase {
        rendered_source: frame.is_rendered_source(),
        dcp_look: frame.dcp_profile().map(|p| p.look.clone()),
        dcp_temperature: frame.dcp_temperature(),
        image,
        native: (frame.width as u32, frame.height as u32),
        demosaic_intent,
        demosaic_sharpen: demosaic_intent != demosaic::DemosaicIntent::FastPreview
            && detail::demosaic_sharpen::enabled_for(frame, denoise_strength > 0.0),
        exif_orientation: if frame.orientation_baked() {
            None
        } else {
            ctx.exif_orientation
        },
        presented_orientation: frame
            .orientation_baked()
            .then_some(ctx.exif_orientation)
            .flatten(),
        iso: if frame.is_rendered_source() {
            None
        } else {
            ctx.iso
        },
        sensor_to_buffer: (!frame.is_rendered_source())
            .then(|| detail::noise_reduction::SensorToBuffer::of_frame(frame)),
        camera_make: ctx.camera_make.clone(),
        camera_model: ctx.camera_model.clone(),
        as_shot_cct: as_shot_cct as f32,
        as_shot_tint,
        capture_white: frame.capture_white(),
        camera_hue_sat: crate::operators::dcp::CameraHueSat::for_frame(frame),
        detail_scale,
        lens_profile: ctx.lens_profile,
        dng_lens_correction: frame.dng_opcodes().has_lens_correction(),
        denoise_strength,
        denoise_model: ctx.nr_model,
        hl_recon_mode,
        raw_auto_ca,
        demosaic_ca: crate::operators::geometry::lens::demosaic_registers_ca(frame),
        bayer_refine_status,
        pending_collateral,
    }
}

impl PreviewBase {
    /// The tag the develop applies to this base under `transform`: the edit's
    /// frame orientation when it sets one, else the file's.
    pub fn orientation_for(&self, transform: &redlnx_common::TransformSettings) -> Option<u16> {
        crate::operators::orientation::for_edit(
            self.exif_orientation,
            self.presented_orientation,
            transform.orientation,
        )
    }

    /// The lens profile the economic rows apply for dj (a DNG whose opcodes
    /// already corrected the lens skips it unless the user forces a profile).
    pub fn resolved_lens_profile(
        &self,
        adj: &DevelopSettings,
    ) -> Option<crate::operators::geometry::lens::ResolvedLensCorrection> {
        let profile = if self.dng_lens_correction && adj.lens_corrections.profile_override.is_none()
        {
            None
        } else {
            self.lens_profile
        };
        crate::operators::geometry::lens::with_measured_ca(
            profile,
            self.measured_ca(&adj.lens_corrections),
        )
    }

    /// Whether Auto Lateral CA is served before the profile remap on this
    /// base: by the raw Bayer pass it baked, or by the X-Trans demosaic.
    pub fn measured_ca(
        &self,
        lc: &redlnx_common::LensCorrections,
    ) -> crate::operators::geometry::lens::MeasuredCa {
        use crate::operators::geometry::lens::MeasuredCa;
        if lc.chromatic_aberration.remove_chromatic_aberration
            && (self.raw_auto_ca || self.demosaic_ca)
        {
            MeasuredCa::Raw
        } else {
            MeasuredCa::None
        }
    }

    /// Build a smaller base fitted to `max_dim` (the manual-edit interactive
    /// "drag-resolution" derived base) without cloning the source pixel plane.
    /// Metadata remains identical and [`PreviewBase::detail_scale`] =
    /// `current_long / native_long` stays consistent: it composes
    /// multiplicatively by the realized dimensions, so a 1280-base downscaled
    /// to 854 ends at `(1280/native)·(854/1280) = 854/native` and the
    /// resolution-aware detail operators see the right pixel density on the
    /// derived buffer too.
    pub fn downscaled_to(&self, max_dim: u32) -> Self {
        let old_long = self.image.width.max(self.image.height);
        let image = self.image.resized(max_dim);
        let new_long = image.width.max(image.height);
        let detail_scale = if old_long > 0 {
            self.detail_scale * new_long as f32 / old_long as f32
        } else {
            self.detail_scale
        };
        Self {
            rendered_source: self.rendered_source,
            image,
            native: self.native,
            dcp_look: self.dcp_look.clone(),
            dcp_temperature: self.dcp_temperature,
            demosaic_intent: self.demosaic_intent,
            demosaic_sharpen: self.demosaic_sharpen,
            exif_orientation: self.exif_orientation,
            presented_orientation: self.presented_orientation,
            iso: self.iso,
            sensor_to_buffer: self.sensor_to_buffer,
            camera_make: self.camera_make.clone(),
            camera_model: self.camera_model.clone(),
            as_shot_cct: self.as_shot_cct,
            as_shot_tint: self.as_shot_tint,
            capture_white: self.capture_white,
            camera_hue_sat: self.camera_hue_sat.clone(),
            detail_scale,
            lens_profile: self.lens_profile,
            dng_lens_correction: self.dng_lens_correction,
            denoise_strength: self.denoise_strength,
            denoise_model: self.denoise_model,
            hl_recon_mode: self.hl_recon_mode,
            raw_auto_ca: self.raw_auto_ca,
            demosaic_ca: self.demosaic_ca,
            bayer_refine_status: self.bayer_refine_status,
            pending_collateral: self.pending_collateral.clone(),
        }
    }

    /// The same base as its own host pixels, without what would rebuild them
    /// after a device eviction (a RAW base keeps the whole sensor plane for
    /// that): what a cache holding many small bases between renders keeps.
    /// One readback.
    pub fn detached(&self) -> Result<Self> {
        Ok(Self {
            image: PreviewBaseImage::from(self.image.to_host()?),
            ..self.clone()
        })
    }
}

/// `adj` with its automatic Upright settled (`upright::settle`) from the answer
/// `base` keeps for it: analysed once, on a lens-corrected copy of the base
/// fitted to the detection plane, so the transform row runs on the device
/// instead of solving on the frame it renders. Anything else is borrowed.
pub fn settle_upright<'a>(
    base: &PreviewBase,
    adj: &'a DevelopSettings,
) -> Result<std::borrow::Cow<'a, DevelopSettings>> {
    use crate::operators::geometry::{lens, transform, upright};
    if !transform::upright_needs_pixels(&adj.transform) {
        return Ok(std::borrow::Cow::Borrowed(adj));
    }
    let orientation = base.orientation_for(&adj.transform);
    let lc = &adj.lens_corrections;
    let key = upright::analysis_key(&adj.transform, orientation, lc);
    let solution = base.image.upright_answer(key, |image| {
        let profile = base.resolved_lens_profile(adj);
        let long_side = upright::ANALYSIS_LONG_SIDE;
        let frame =
            match image.read_fitted_lens_corrected(long_side, profile.as_ref(), lc, || false)? {
                Some(frame) => frame,
                None => {
                    let mut frame = image.read_host_fitted(long_side)?;
                    lens::apply_input(&mut frame, profile.as_ref(), lc);
                    frame
                }
            };
        Ok(upright::analyse(frame, orientation, &adj.transform))
    })?;
    let mut settled = adj.clone();
    settled.transform = upright::settle(&adj.transform, solution.as_ref());
    Ok(std::borrow::Cow::Owned(settled))
}

/// Run the develop chain on a cached `PreviewBase`: the `OPERATOR_CHAIN` rows
/// (Economic → ClarityDehaze → MiddleTail) the export iterates, then the
/// tonescale/display tail, so every row acts on the preview as on a full
/// render.
///
/// `ctx.denoise` and `ctx.max_dimension` are already applied by
/// `prepare_preview_base`.
pub fn render_from_base(base: &PreviewBase, adj: &DevelopSettings) -> Result<LinearImage> {
    let rendered = render_from_base_cancellable(base, adj, &|| false)?;
    Ok(rendered.expect("never-abort predicate cannot supersede a render"))
}

/// The set-match tap on a base: [`render_from_base`]'s chain to the Tonescale
/// checkpoint, then the scene-referred LOG tonal band (`tone_log`), stopping
/// before the CAM ODT. `adj.exposure` is not a gain on this buffer (it drives
/// the CAM curve's J axis; `tone_log` only keys its bands on the
/// exposure-shifted EV): consumers that model exposure as a scene-linear gain
/// apply `2^exposure` themselves.
pub fn render_post_tonal_from_base(
    base: &PreviewBase,
    adj: &DevelopSettings,
) -> Result<LinearImage> {
    let source_bound = crate::nonraw::bind_source_adjustments(adj, base.rendered_source);
    let bound = crate::operators::dcp::bind_look(source_bound.as_ref(), base.dcp_look.as_ref());
    let adj = bound.as_ref();
    let (mut image, _) = base_to_tonescale(
        base,
        adj,
        &|| false,
        MiddleTailTarget::Complete,
        &crate::operators::masks_semantic::NoRasterSource,
    )?
    .expect("never-abort predicate cannot supersede a render");
    colour::tone_log::apply(
        &mut image,
        adj.highlights as f32 / 100.0,
        adj.shadows as f32 / 100.0,
        crate::pipeline::scene_whites(adj),
        adj.blacks as f32 / 100.0,
        adj.exposure,
    );
    Ok(image)
}

/// A Point Color pick in the immutable scene-linear domain consumed by Masks,
/// plus a display-only swatch for the editor.
#[derive(Clone, Copy, Debug)]
pub struct NativePointColorPick {
    pub sample_rgb: [f32; 3],
    pub display_srgb: [u8; 3],
}

/// The frozen source a Point Color seam measures, from a spatial checkpoint
/// of the same edit: only the middle-tail rows ahead of that seam run. Point
/// Color reads its picks, its range view and its Skin Tone verdicts here. `adj`
/// is the render's own effective edit, unbound, as the render session hands it
/// to the Tonescale cut.
pub fn render_point_color_source_from_checkpoint(
    checkpoint: &PreviewCheckpoint,
    base: &PreviewBase,
    adj: &DevelopSettings,
    seam: PointColorSeam,
    should_abort: &(dyn Fn() -> bool + Sync),
    rasters: &dyn crate::operators::masks_semantic::MaskRasterSource,
) -> Result<CutOutcome<LinearImage>> {
    Ok(
        match tonescale_cut(
            CutFrame::from_checkpoint(checkpoint),
            base,
            adj,
            should_abort,
            rasters,
            &crate::operators::detail::sharpening_native::NativeDetailRoute::Standard,
            &mut Vec::new(),
            seam.target(),
        )? {
            CutOutcome::Ready((frame, _)) => frame
                .into_host()
                .map_or(CutOutcome::DeviceLost, CutOutcome::Ready),
            CutOutcome::Superseded => CutOutcome::Superseded,
            CutOutcome::DeviceLost => CutOutcome::DeviceLost,
        },
    )
}

/// [`render_point_color_source_from_checkpoint`] when no spatial checkpoint
/// of the edit is resident: every cut from the base.
pub fn render_point_color_source(
    base: &PreviewBase,
    adj: &DevelopSettings,
    seam: PointColorSeam,
    should_abort: &(dyn Fn() -> bool + Sync),
    rasters: &dyn crate::operators::masks_semantic::MaskRasterSource,
) -> Result<Option<LinearImage>> {
    Ok(base_to_tonescale(base, adj, should_abort, seam.target(), rasters)?.map(|(image, _)| image))
}

/// The colours the colour rows read, the `hsl` row's input, as at most `count`
/// pixels, each the average of the area it covers: from `checkpoint`, a
/// spatial checkpoint of the same edit, else from the base. The rows ahead run
/// where the frame stands; a device frame is fitted on the device and read
/// back at that size, never whole. `adj` is the render's own effective edit,
/// as for [`render_point_color_source_from_checkpoint`].
pub fn render_colour_rows_source(
    checkpoint: Option<&PreviewCheckpoint>,
    base: &PreviewBase,
    adj: &DevelopSettings,
    count: usize,
    should_abort: &(dyn Fn() -> bool + Sync),
    rasters: &dyn crate::operators::masks_semantic::MaskRasterSource,
) -> Result<Option<LinearImage>> {
    render_fitted_source(
        MiddleTailTarget::BeforeColourRows,
        checkpoint,
        base,
        adj,
        count,
        should_abort,
        rasters,
    )
}

/// [`render_colour_rows_source`] at the `colorist` row's input: the colour
/// rows ahead of it have run.
pub fn render_colorist_source(
    checkpoint: Option<&PreviewCheckpoint>,
    base: &PreviewBase,
    adj: &DevelopSettings,
    count: usize,
    should_abort: &(dyn Fn() -> bool + Sync),
    rasters: &dyn crate::operators::masks_semantic::MaskRasterSource,
) -> Result<Option<LinearImage>> {
    render_fitted_source(
        MiddleTailTarget::BeforeColorist,
        checkpoint,
        base,
        adj,
        count,
        should_abort,
        rasters,
    )
}

fn render_fitted_source(
    target: MiddleTailTarget,
    checkpoint: Option<&PreviewCheckpoint>,
    base: &PreviewBase,
    adj: &DevelopSettings,
    count: usize,
    should_abort: &(dyn Fn() -> bool + Sync),
    rasters: &dyn crate::operators::masks_semantic::MaskRasterSource,
) -> Result<Option<LinearImage>> {
    let fitted = |frame: CutFrame, _: Option<crate::LocalCurveSelections>| {
        let (width, height) = frame.dimensions();
        frame
            .into_checkpoint()
            .read_host_fitted(long_side_within(width, height, count))
    };
    if let Some(checkpoint) = checkpoint {
        match tonescale_cut(
            CutFrame::from_checkpoint(checkpoint),
            base,
            adj,
            should_abort,
            rasters,
            &crate::operators::detail::sharpening_native::NativeDetailRoute::Standard,
            &mut Vec::new(),
            target,
        )? {
            CutOutcome::Ready((frame, local_curves)) => {
                if let Some(image) = fitted(frame, local_curves) {
                    return Ok(Some(image));
                }
            }
            CutOutcome::Superseded => return Ok(None),
            CutOutcome::DeviceLost => {}
        }
    }
    base_to_cut(base, adj, should_abort, target, rasters, fitted)
}

/// The long side that fits a `width x height` frame, resized as
/// `pipeline::resize_dimensions` resizes it, in at most `count` pixels.
fn long_side_within(width: u32, height: u32, count: usize) -> u32 {
    let pixels = |side| {
        crate::pipeline::resize_dimensions(width, height, side)
            .map_or(width as usize * height as usize, |(w, h)| {
                w as usize * h as usize
            })
    };
    let aspect = f64::from(width.max(height)) / f64::from(width.min(height).max(1));
    let mut side = ((count as f64 * aspect).sqrt() as u32).max(1);
    while side > 1 && pixels(side) > count {
        side -= 1;
    }
    side
}

/// The normalized pre-mask point under a display coordinate of a
/// `width × height` pre-mask image. Orientation and transform are downstream
/// of Masks, so only the requested coordinate is inverted.
fn pre_mask_point(
    width: u32,
    height: u32,
    exif_orientation: Option<u16>,
    adj: &DevelopSettings,
    display_x: f64,
    display_y: f64,
) -> Result<(f32, f32)> {
    if !display_x.is_finite()
        || !display_y.is_finite()
        || !(0.0..=1.0).contains(&display_x)
        || !(0.0..=1.0).contains(&display_y)
    {
        return Err(crate::RenderError::Pipeline(
            "point color coordinate lies outside the displayed image".into(),
        ));
    }
    let (sx, sy) = crate::operators::geometry::transform::display_to_pre_geometry_normalized_oriented_unclamped(
        display_x as f32,
        display_y as f32,
        width,
        height,
        &adj.transform,
        exif_orientation,
    )
    .ok_or_else(|| {
        crate::RenderError::Pipeline(
            "point color coordinate cannot be mapped through current geometry".into(),
        )
    })?;
    if !sx.is_finite()
        || !sy.is_finite()
        || !(0.0..=1.0).contains(&sx)
        || !(0.0..=1.0).contains(&sy)
    {
        return Err(crate::RenderError::Pipeline(
            "point color coordinate maps outside the pre-mask image".into(),
        ));
    }
    Ok((sx, sy))
}

/// The depth under a display coordinate: the depth raster as a Depth Range
/// mask reads it on the `source`-sized pre-mask image.
pub fn sample_depth_source(
    raster: crate::operators::masks_semantic::RasterRef<'_>,
    source: &LinearImage,
    exif_orientation: Option<u16>,
    adj: &DevelopSettings,
    display_x: f64,
    display_y: f64,
) -> Result<f32> {
    if raster.width == 0
        || raster.height == 0
        || raster.weights.len() < raster.width as usize * raster.height as usize
    {
        return Err(crate::RenderError::Pipeline(
            "the depth map is empty".into(),
        ));
    }
    let (sx, sy) = pre_mask_point(
        source.width,
        source.height,
        exif_orientation,
        adj,
        display_x,
        display_y,
    )?;
    Ok(crate::operators::masks_semantic::raster_value_at(
        &raster,
        sx * source.width.saturating_sub(1) as f32,
        sy * source.height.saturating_sub(1) as f32,
        source.width,
        source.height,
    ))
}

/// The pre-mask colour under a display coordinate.
pub fn sample_point_color_source(
    source: &LinearImage,
    exif_orientation: Option<u16>,
    adj: &DevelopSettings,
    display_x: f64,
    display_y: f64,
) -> Result<NativePointColorPick> {
    let (sx, sy) = pre_mask_point(
        source.width,
        source.height,
        exif_orientation,
        adj,
        display_x,
        display_y,
    )?;
    let px = (sx * source.width.saturating_sub(1) as f32).round() as usize;
    let py = (sy * source.height.saturating_sub(1) as f32).round() as usize;
    // The 5x5 mean around the pixel, as the white-balance picker reads its
    // patch: one pixel of a high-ISO frame is mostly its noise.
    let (mut sum, mut count) = ([0.0f32; 3], 0.0f32);
    for y in py.saturating_sub(2)..=(py + 2).min(source.height.saturating_sub(1) as usize) {
        for x in px.saturating_sub(2)..=(px + 2).min(source.width.saturating_sub(1) as usize) {
            let Some(pixel) = source.pixels.get(y * source.width as usize + x) else {
                continue;
            };
            if pixel.iter().all(|value| value.is_finite()) {
                sum = [sum[0] + pixel[0], sum[1] + pixel[1], sum[2] + pixel[2]];
                count += 1.0;
            }
        }
    }
    if count == 0.0 {
        return Err(crate::RenderError::Pipeline(
            "point color sample lies outside the pre-mask image".into(),
        ));
    }
    let sample_rgb = sum.map(|value| value / count);
    let display = crate::color::mat3_mul_vec3(&crate::color::LIN_REC2020_TO_LIN_SRGB, sample_rgb);
    let display_srgb = display
        .map(|value| (crate::color::srgb_encode(value).clamp(0.0, 1.0) * 255.0).round() as u8);
    Ok(NativePointColorPick {
        sample_rgb,
        display_srgb,
    })
}

/// Cancellable [`render_from_base`], the interactive entry point.
/// `should_abort` is polled between operators, never inside one; when true the
/// chain exits with `Ok(None)` (superseded, not an error), so a stale render
/// stops within one operator's latency. The export never passes a real
/// predicate.
///
/// Runs the cuts of the checkpoint route (economic → spatial → tonescale, then
/// the tail), handing the frame from cut to cut without a readback per seam.
pub fn render_from_base_cancellable(
    base: &PreviewBase,
    adj: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Result<Option<LinearImage>> {
    let source_bound = crate::nonraw::bind_source_adjustments(adj, base.rendered_source);
    let bound = crate::operators::dcp::bind_look(source_bound.as_ref(), base.dcp_look.as_ref());
    let adj = bound.as_ref();
    let Some((mut image, local_curves)) = base_to_tonescale(
        base,
        adj,
        should_abort,
        MiddleTailTarget::Complete,
        &crate::operators::masks_semantic::NoRasterSource,
    )?
    else {
        return Ok(None);
    };
    if should_abort() {
        return Ok(None);
    }
    if !render_tonescale_tail_with_local_curves_timed_cancellable(
        &mut image,
        adj,
        crate::color::OutputProfile::Srgb,
        local_curves.as_ref(),
        &mut Vec::new(),
        should_abort,
    ) {
        return Ok(None);
    }
    Ok(Some(image))
}

/// A develop's Tonescale checkpoint on a base: [`render_from_base`] of a
/// develop with the same [`crate::param_hash::tonescale_checkpoint_params_hash`]
/// runs only the tonescale tail on it.
pub struct BaseTonescale<'a> {
    base: &'a PreviewBase,
    key: u64,
    image: LinearImage,
    local_curves: Option<crate::LocalCurveSelections>,
}

impl<'a> BaseTonescale<'a> {
    /// `adj` on `base` up to the Tonescale checkpoint.
    pub fn new(base: &'a PreviewBase, adj: &DevelopSettings) -> Result<Self> {
        let source_bound = crate::nonraw::bind_source_adjustments(adj, base.rendered_source);
        let bound = crate::operators::dcp::bind_look(source_bound.as_ref(), base.dcp_look.as_ref());
        let (image, local_curves) = base_to_tonescale(
            base,
            bound.as_ref(),
            &|| false,
            MiddleTailTarget::Complete,
            &crate::operators::masks_semantic::NoRasterSource,
        )?
        .expect("never-abort predicate cannot supersede a render");
        Ok(Self {
            base,
            key: crate::param_hash::tonescale_checkpoint_params_hash(adj),
            image,
            local_curves,
        })
    }

    /// [`render_from_base`] of `adj` on the checkpoint's base: the tail alone
    /// when the checkpoint serves `adj`, the whole chain otherwise.
    pub fn render(&self, adj: &DevelopSettings) -> Result<LinearImage> {
        if crate::param_hash::tonescale_checkpoint_params_hash(adj) != self.key {
            return render_from_base(self.base, adj);
        }
        let source_bound = crate::nonraw::bind_source_adjustments(adj, self.base.rendered_source);
        let bound =
            crate::operators::dcp::bind_look(source_bound.as_ref(), self.base.dcp_look.as_ref());
        let mut image = self.image.clone();
        let _ = render_tonescale_tail_with_local_curves_timed_cancellable(
            &mut image,
            bound.as_ref(),
            crate::color::OutputProfile::Srgb,
            self.local_curves.as_ref(),
            &mut Vec::new(),
            &|| false,
        );
        Ok(image)
    }
}

/// Base → economic → spatial → Tonescale in one go, each cut handing its frame
/// to the next wherever it stands; one readback at the end. The base is the
/// authority: a device frame an external-compute pause revokes re-runs the
/// chain from it.
fn base_to_tonescale(
    base: &PreviewBase,
    adj: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
    target: MiddleTailTarget,
    rasters: &dyn crate::operators::masks_semantic::MaskRasterSource,
) -> Result<Option<(LinearImage, Option<crate::LocalCurveSelections>)>> {
    base_to_cut(
        base,
        adj,
        should_abort,
        target,
        rasters,
        |frame, local_curves| frame.into_host().map(|image| (image, local_curves)),
    )
}

/// [`base_to_tonescale`] with the last frame read by `finish`; `None` from it
/// is a lost frame, and the chain re-runs from the base.
fn base_to_cut<T>(
    base: &PreviewBase,
    adj: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
    target: MiddleTailTarget,
    rasters: &dyn crate::operators::masks_semantic::MaskRasterSource,
    finish: impl Fn(CutFrame, Option<crate::LocalCurveSelections>) -> Option<T>,
) -> Result<Option<T>> {
    let mut timings = Vec::new();
    for _ in 0..BASE_CUT_ATTEMPTS {
        let economic = match economic_cut_recovering(base, adj, should_abort, &mut timings, false)?
        {
            CutOutcome::Ready(frame) => frame,
            CutOutcome::Superseded => return Ok(None),
            CutOutcome::DeviceLost => continue,
        };
        let spatial = match spatial_cut(economic, base, adj, should_abort, &mut timings)? {
            CutOutcome::Ready(frame) => frame,
            CutOutcome::Superseded => return Ok(None),
            CutOutcome::DeviceLost => continue,
        };
        match tonescale_cut(
            spatial,
            base,
            adj,
            should_abort,
            rasters,
            &crate::operators::detail::sharpening_native::NativeDetailRoute::Standard,
            &mut timings,
            target,
        )? {
            CutOutcome::Ready((frame, local_curves)) => {
                if let Some(out) = finish(frame, local_curves) {
                    return Ok(Some(out));
                }
            }
            CutOutcome::Superseded => return Ok(None),
            CutOutcome::DeviceLost => {}
        }
        tracing::warn!("preview chain lost its device frame; re-running from the base");
    }
    Err(device_lost())
}

/// First half of the preview chain: base → the spatial checkpoint (early
/// capture-sharpen → NR → lens → WB → camera profile → defringe → clarity →
/// dehaze), in `render_with` order.
///
/// The result depends only on the base and the params hashed by
/// [`crate::param_hash::checkpoint_params_hash`]; a tweak outside them reuses
/// it and re-runs [`render_to_tonescale_checkpoint`] + [`render_tonescale_tail`].
/// Composition of [`render_to_economic_checkpoint`] and
/// [`render_economic_to_checkpoint`], so the economic buffer can be cached
/// separately for clarity/texture/dehaze edits.
pub fn render_to_checkpoint(
    base: &PreviewBase,
    adj: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Result<Option<LinearImage>> {
    let mut timings = Vec::new();
    for _ in 0..BASE_CUT_ATTEMPTS {
        let economic = match economic_cut_recovering(base, adj, should_abort, &mut timings, false)?
        {
            CutOutcome::Ready(frame) => frame,
            CutOutcome::Superseded => return Ok(None),
            CutOutcome::DeviceLost => continue,
        };
        match with_host(spatial_cut(
            economic,
            base,
            adj,
            should_abort,
            &mut timings,
        )?) {
            CutOutcome::Ready(frame) => return Ok(frame.into_host()),
            CutOutcome::Superseded => return Ok(None),
            CutOutcome::DeviceLost => {
                tracing::warn!(
                    "spatial checkpoint lost its device frame; re-running from the base"
                );
            }
        }
    }
    Err(device_lost())
}

/// Economic sub-cut: base → the buffer just before clarity/dehaze (demosaic
/// sharpening → early capture-sharpen → NR → lens → WB → camera profile →
/// defringe), in `render_with` order. Depends only on the base and
/// [`crate::param_hash::economic_params_hash`]; no tone lever (exposure is the
/// curve's pre-curve gain at the tail), so a clarity/texture/dehaze edit reuses
/// it and re-runs only [`render_economic_to_checkpoint`].
pub fn render_to_economic_checkpoint(
    base: &PreviewBase,
    adj: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Result<Option<LinearImage>> {
    render_to_economic_checkpoint_timed(base, adj, should_abort, &mut Vec::new())
}

/// Transient device mirror for consecutive preview cuts. Pass it only alongside
/// the unchanged host result (or an exact clone) of the preceding cut.
/// A cache hit must start with an empty carry.
#[derive(Default)]
pub struct PreviewDeviceCarry {
    #[cfg(feature = "gpu")]
    frame: crate::gpu::context::ResidentSlot<crate::gpu::spatial::GpuImage>,
}

/// The working frame of a cut handed a host image and, maybe, its device
/// mirror in `carry`.
fn frame_from_carry(
    image: LinearImage,
    #[cfg_attr(not(feature = "gpu"), allow(unused_variables))] carry: &mut PreviewDeviceCarry,
) -> CutFrame {
    #[cfg(feature = "gpu")]
    if let Some(device) = carry.frame.take() {
        return CutFrame::owned_with_device(image, device);
    }
    CutFrame::owned(image)
}

/// Run a cut from an owned host input. On the host path the input is written
/// in place. On the device path the input is kept for the cut's duration, so a
/// frame an external-compute pause revokes re-runs the cut from it.
fn run_owned_cut<T>(
    input: LinearImage,
    carry: &mut PreviewDeviceCarry,
    mut cut: impl FnMut(CutFrame) -> Result<CutOutcome<T>>,
) -> Result<Option<T>> {
    if !device_path_available() {
        return match cut(frame_from_carry(input, carry))? {
            CutOutcome::Ready(value) => Ok(Some(value)),
            CutOutcome::Superseded => Ok(None),
            CutOutcome::DeviceLost => Err(device_lost()),
        };
    }
    let input = std::sync::Arc::new(input);
    #[cfg(feature = "gpu")]
    let mut mirror = carry.frame.take();
    for _ in 0..BASE_CUT_ATTEMPTS {
        #[cfg(feature = "gpu")]
        let frame = CutFrame::shared_with_device(std::sync::Arc::clone(&input), mirror.take());
        #[cfg(not(feature = "gpu"))]
        let frame = CutFrame::shared(std::sync::Arc::clone(&input));
        match cut(frame)? {
            CutOutcome::Ready(value) => return Ok(Some(value)),
            CutOutcome::Superseded => return Ok(None),
            CutOutcome::DeviceLost => {
                tracing::warn!("preview cut lost its device frame; re-running from its input");
            }
        }
    }
    Err(device_lost())
}

/// [`render_to_economic_checkpoint`] filling the per-operator wall-time sink
/// (`crate::edit_cost`). The sink only records: same bytes as untimed.
pub fn render_to_economic_checkpoint_timed(
    base: &PreviewBase,
    adj: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
    timings: &mut Vec<(&'static str, u128)>,
) -> Result<Option<LinearImage>> {
    render_to_economic_checkpoint_with_carry_timed(
        base,
        adj,
        should_abort,
        timings,
        &mut PreviewDeviceCarry::default(),
    )
}

pub fn render_to_economic_checkpoint_with_carry_timed(
    base: &PreviewBase,
    adj: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
    timings: &mut Vec<(&'static str, u128)>,
    carry: &mut PreviewDeviceCarry,
) -> Result<Option<LinearImage>> {
    #[cfg(feature = "gpu")]
    carry.frame.clear();
    match economic_cut_recovering(base, adj, should_abort, timings, true)? {
        CutOutcome::Ready(frame) => Ok(carry_host(frame, carry, timings)),
        CutOutcome::Superseded => Ok(None),
        CutOutcome::DeviceLost => Err(device_lost()),
    }
}

/// The economic cut as a [`PreviewCheckpoint`]: the result stays wherever its
/// last operator left it — on the device when the cut ended with a device run,
/// with no readback and no host copy. Recovery is built in: the cut's input is
/// the host base, so a device frame lost mid-cut re-runs the cut from it.
pub fn render_to_economic_preview_checkpoint_timed(
    base: &PreviewBase,
    adj: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
    timings: &mut Vec<(&'static str, u128)>,
) -> Result<CutOutcome<PreviewCheckpoint>> {
    Ok(
        economic_cut_recovering(base, adj, should_abort, timings, false)?
            .map(CutFrame::into_checkpoint),
    )
}

/// A finished cut whose host pixels exist: the readback of a device-only
/// result happens here, where a revoked frame can still be re-run.
fn with_host(outcome: CutOutcome<CutFrame>) -> CutOutcome<CutFrame> {
    match outcome {
        CutOutcome::Ready(mut frame) => {
            if frame.host_ref().is_some() {
                CutOutcome::Ready(frame)
            } else {
                CutOutcome::DeviceLost
            }
        }
        other => other,
    }
}

fn device_lost() -> crate::RenderError {
    crate::RenderError::Pipeline(
        "a device-only preview frame was revoked before its host copy existed".to_string(),
    )
}

/// The host result of a cut plus its device frame parked in `carry`, for the
/// `*_with_carry_timed` entry points.
fn carry_host(
    mut frame: CutFrame,
    #[cfg_attr(not(feature = "gpu"), allow(unused_variables))] carry: &mut PreviewDeviceCarry,
    timings: &mut Vec<(&'static str, u128)>,
) -> Option<LinearImage> {
    frame.host_ref()?;
    frame.fold_timings(timings);
    #[cfg(feature = "gpu")]
    {
        let (host, device) = frame.into_host_and_device()?;
        if let Some(device) = device {
            carry.frame.park(device);
        }
        Some(host)
    }
    #[cfg(not(feature = "gpu"))]
    frame.into_host()
}

/// Attempts of a cut whose input is the host base: a device frame an
/// external-compute pause revokes between two runs costs one re-run, and a
/// paused device runs the retry on the CPU rows.
const BASE_CUT_ATTEMPTS: usize = 3;

/// `host`: the caller wants host pixels, read back inside the attempt so a
/// frame revoked before the readback re-runs too.
fn economic_cut_recovering(
    base: &PreviewBase,
    adj: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
    timings: &mut Vec<(&'static str, u128)>,
    host: bool,
) -> Result<CutOutcome<CutFrame>> {
    for _ in 0..BASE_CUT_ATTEMPTS {
        let outcome = economic_cut(base, adj, should_abort, timings)?;
        match if host { with_host(outcome) } else { outcome } {
            CutOutcome::DeviceLost => {
                tracing::warn!("economic cut lost its device frame; re-running from the base");
            }
            outcome => return Ok(outcome),
        }
    }
    Ok(CutOutcome::DeviceLost)
}

/// Whether this cut may keep its frame on the device. Without a context every
/// row runs on host pixels exactly as the CPU reference does.
fn device_path_available() -> bool {
    #[cfg(feature = "gpu")]
    {
        crate::gpu::context::current().is_some()
    }
    #[cfg(not(feature = "gpu"))]
    {
        false
    }
}

fn economic_cut(
    base: &PreviewBase,
    adj: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
    timings: &mut Vec<(&'static str, u128)>,
) -> Result<CutOutcome<CutFrame>> {
    // The cached base is never written: a device run uploads from it and the
    // first host write takes the copy.
    economic_cut_in(
        CutFrame::from_checkpoint(&base.image.checkpoint()?),
        base,
        adj,
        should_abort,
        timings,
        None,
    )
}

/// The economic cut on `frame`: the whole base, or — with `window` — the
/// region `window.1` of the `window.0` canvas cut from it. A regional run
/// plans on the canvas and binds the window, and keeps every engaged row on
/// the device: a CPU row reads the region as its canvas, so the run gives the
/// request back (`Superseded`) and the whole frame keeps it.
fn economic_cut_in(
    mut frame: CutFrame,
    base: &PreviewBase,
    adj: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
    timings: &mut Vec<(&'static str, u128)>,
    window: Option<((u32, u32), crate::frame_context::FrameRegion)>,
) -> Result<CutOutcome<CutFrame>> {
    // Exit-clean junction check, between operators only.
    macro_rules! ck {
        () => {
            if should_abort() {
                return Ok(CutOutcome::Superseded);
            }
        };
    }

    if !device_path_available() && frame.host_mut().is_none() {
        return Ok(CutOutcome::DeviceLost);
    }
    let dims = frame.dimensions();
    // The frame the rows and the planner read: the canvas with the region
    // narrowed for a regional run, the buffer itself otherwise.
    let frame_context = window
        .and_then(|(canvas, region)| {
            crate::frame_context::FrameContext::full_frame(Some(base.native), canvas)
                .with_region(region)
                .ok()
        })
        .filter(|context| context.extent() == dims)
        .unwrap_or_else(|| crate::frame_context::FrameContext::full_frame(Some(base.native), dims));
    let regional = !frame_context.is_full_frame();
    // Host pixels for a CPU row or carve-out; a lost device frame ends the cut.
    macro_rules! host {
        () => {
            match frame.host_mut() {
                Some(image) => image,
                None => return Ok(CutOutcome::DeviceLost),
            }
        };
    }

    // Detail-operator scale cached on the base (1.0 at native, < 1 for a
    // downscaled preview); `pipeline::render_with` derives it from the same dims.
    let detail_scale = detail::DetailScale::from_factor(base.detail_scale);

    // Economic rows in table order, ck!() between rows. Exposure is not here:
    // it is the curve's pre-curve gain at the tail.
    let lens_profile = base.resolved_lens_profile(adj);
    let cancel_probe = crate::op_table::CancelProbe::new(should_abort);
    // As in `render_core`, the row's admission is resolved once on the base
    // buffer, so preview and export decide alike. On the device it is only
    // submitted: the planner plans the row and the passes read the decision.
    let row_off = base.rendered_source || !crate::op_table::row_enabled("starved_chroma", adj);
    let starved_chroma = if row_off {
        None
    } else {
        match timed!(
            timings,
            "starved_chroma_plan",
            base.image.starved_chroma_admission(should_abort)?
        ) {
            detail::starved_chroma::PlanProbe::Ready(admission) => admission,
            detail::starved_chroma::PlanProbe::Aborted => return Ok(CutOutcome::Superseded),
        }
    };
    let op_ctx = crate::op_table::OpCtx {
        demosaic_sharpen: base.demosaic_sharpen,
        adj,
        detail_scale,
        output_scale: detail_scale,
        frame: frame_context,
        iso: base.iso,
        sensor_to_buffer: base.sensor_to_buffer,
        camera_make: base.camera_make.as_deref(),
        camera_model: base.camera_model.as_deref(),
        as_shot_cct: base.as_shot_cct,
        as_shot_tint: base.as_shot_tint,
        capture_white: base.capture_white,
        camera_hue_sat: base.camera_hue_sat.as_ref(),
        exif_orientation: base.orientation_for(&adj.transform),
        lens_profile: lens_profile.as_ref(),
        starved_chroma: starved_chroma.as_ref(),
        rasters: &crate::operators::masks_semantic::NoRasterSource,
        cancel_probe: Some(&cancel_probe),
        local_curves: None,
        selection_colours: None,
    };
    // GPU chain residency: the planner mirrors the rows' engagement and groups
    // contiguous engaged GPU-able ops (NR, lens, film negative, WB, camera
    // profile, cacorrect, defringe); `advance_frame` runs a supported run on the
    // device and leaves its frame there. A failed run falls back to the CPU rows
    // on host pixels it never touched.
    #[cfg(feature = "gpu")]
    let (economic_runs, economic_breaks) = crate::gpu::spatial::chain::plan_economic_with_breaks(
        adj,
        &crate::gpu::spatial::chain::EconomicCtx {
            demosaic_sharpen: base.demosaic_sharpen,
            lens_profile: lens_profile.as_ref(),
            detail_scale: base.detail_scale,
            frame: frame_context,
            camera_make: base.camera_make.as_deref(),
            camera_model: base.camera_model.as_deref(),
            iso: base.iso,
            sensor_to_buffer: base.sensor_to_buffer,
            as_shot_cct: base.as_shot_cct,
            as_shot_tint: base.as_shot_tint,
            capture_white: base.capture_white,
            camera_hue_sat: base.camera_hue_sat.as_ref(),
            exif_orientation: None,
            starved_chroma: starved_chroma.as_ref(),
        },
    )
    .into_parts();
    #[cfg(feature = "gpu")]
    let mut economic_runs = economic_runs;
    #[cfg(feature = "gpu")]
    if let Some((canvas, region)) = window.filter(|_| regional) {
        use crate::gpu::spatial::nr_gpu::{CanvasFrame, CanvasSource};
        // Noise reduction reads its quarter grid around the region on the
        // canvas the region is cut from: the base, which no row before it
        // changes.
        let nr_canvas = if economic_runs.iter().any(|run| {
            run.kinds()
                .contains(&crate::gpu::spatial::chain::ChainOpKind::Nr)
        }) {
            let checkpoint = base.image.checkpoint()?;
            let canvas_frame = match checkpoint.with_device(crate::gpu::spatial::GpuImage::share) {
                Some(device) => CanvasFrame::Device(device),
                None => match checkpoint.read_host() {
                    Some(host) => CanvasFrame::Host(host),
                    None => return Ok(CutOutcome::DeviceLost),
                },
            };
            Some(CanvasSource::new(canvas_frame, region))
        } else {
            None
        };
        for run in &mut economic_runs {
            run.bind_canvas_window(canvas, region);
            if let Some(source) = &nr_canvas {
                run.bind_nr_canvas(source);
            }
        }
    }
    // Starved chroma's shrink threshold is a statistic of the whole canvas: the
    // whole frame measures it and keeps it on the base, a region takes the one
    // the base kept for this input. With none kept, the region measures its
    // own on the developed rectangle and keeps it for the later regions.
    #[cfg(feature = "gpu")]
    let starved_input = starved_chroma
        .as_ref()
        .map(|_| crate::param_hash::starved_chroma_input_params_hash(adj));
    #[cfg(feature = "gpu")]
    let starved_sink = crate::gpu::spatial::starved_chroma_gpu::ThresholdSink::default();
    #[cfg(feature = "gpu")]
    {
        use crate::gpu::spatial::starved_chroma_gpu::ThresholdSource;
        let kept = starved_input
            .filter(|_| regional)
            .and_then(|input| base.image.starved_threshold(input));
        let source = match kept {
            Some(threshold) => ThresholdSource::Given(threshold),
            None => ThresholdSource::Measure(starved_sink.clone()),
        };
        for run in &mut economic_runs {
            run.bind_starved_threshold(&source);
        }
    }
    #[cfg(feature = "gpu")]
    let mut econ_chains = crate::gpu::spatial::chain::PlannedChains::new(
        economic_runs,
        crate::gpu::spatial::chain::ResidentLifetime::Caller,
    );
    #[cfg(feature = "gpu")]
    macro_rules! advance_economic {
        ($op:expr) => {
            match econ_chains.advance_frame($op, &mut frame, should_abort) {
                Some(covered) => covered,
                None if frame.is_lost() => return Ok(CutOutcome::DeviceLost),
                None => return Ok(CutOutcome::Superseded),
            }
        };
    }
    // Whether the CPU row of `$op` has to run on host pixels: always on the
    // plain host path; on the device path only when the planner engaged it
    // (a planned op the device refused, or a CPU break). A row the planner
    // neither planned nor broke on is the identity by its contract.
    #[cfg(feature = "gpu")]
    macro_rules! on_host {
        ($op:expr, $row:expr) => {
            frame.host_only() || econ_chains.plans($op) || economic_breaks.contains(&$row)
        };
    }
    #[cfg(not(feature = "gpu"))]
    macro_rules! on_host {
        ($op:expr, $row:expr) => {
            true
        };
    }
    // Sibling of `ck!()` for one table row: same junction cancellation, plus
    // the per-row timing, run only when the row has to write host pixels.
    // A regional run skips a row the planner neither planned nor broke on (the
    // identity by the planner's contract, even on a host crop) and gives the
    // request back when an engaged row did not run on the device.
    #[cfg(feature = "gpu")]
    macro_rules! engaged {
        ($op:expr, $row:expr) => {
            econ_chains.plans($op) || economic_breaks.contains(&$row)
        };
    }
    #[cfg(not(feature = "gpu"))]
    macro_rules! engaged {
        ($op:expr, $row:expr) => {
            true
        };
    }
    macro_rules! row {
        ($op:expr, $row:expr) => {
            if regional {
                if engaged!($op, $row) {
                    redlnx_common::trace_event!("regional_economic_row_off", "row={}", $row);
                    return Ok(CutOutcome::Superseded);
                }
            } else if on_host!($op, $row)
                && !run_timed_range($row, $row, host!(), &op_ctx, should_abort, timings)
            {
                return Ok(CutOutcome::Superseded);
            }
        };
    }
    #[cfg(feature = "gpu")]
    use crate::gpu::spatial::chain::ChainOpKind as Kind;
    // NR leads, so the sharpening rows after it do not amplify the noise it
    // removes. Preview-only GPU path for the NR row; any bail falls back to the
    // CPU row with the input untouched.
    #[cfg(feature = "gpu")]
    let nr_gpu_done = timed!(
        timings,
        "noise_reduction_gpu",
        advance_economic!(Kind::Nr)
            || (!regional
                && on_host!(Kind::Nr, "noise_reduction")
                && crate::gpu::spatial::nr_gpu::try_apply_preview_stage2(
                    host!(),
                    &adj.noise_reduction,
                    &adj.color_noise_reduction,
                    detail_scale,
                    base.camera_make.as_deref(),
                    base.camera_model.as_deref(),
                    base.iso,
                    base.sensor_to_buffer,
                ))
    );
    #[cfg(not(feature = "gpu"))]
    let nr_gpu_done = false;
    if !nr_gpu_done {
        row!(Kind::Nr, "noise_reduction");
    }
    ck!();
    #[cfg(feature = "gpu")]
    let demosaic_sharpen_gpu_done = timed!(
        timings,
        "demosaic_sharpen_gpu",
        advance_economic!(Kind::DemosaicSharpen)
    );
    #[cfg(not(feature = "gpu"))]
    let demosaic_sharpen_gpu_done = false;
    if !demosaic_sharpen_gpu_done {
        row!(Kind::DemosaicSharpen, "demosaic_sharpen");
    }
    ck!();
    #[cfg(feature = "gpu")]
    let capture_sharpen_gpu_done = timed!(
        timings,
        "capture_sharpen_gpu",
        advance_economic!(Kind::CaptureSharpen)
    );
    #[cfg(not(feature = "gpu"))]
    let capture_sharpen_gpu_done = false;
    if !capture_sharpen_gpu_done {
        row!(Kind::CaptureSharpen, "capture_sharpen_early");
    }
    ck!();
    // GPU carve-outs for the lens rows (same shape as the NR one above).
    // `lens_distortion_ca` is DisabledWhenSet, so its GPU path is gated on the
    // same env; the manual vignette only rides a resident run.
    #[cfg(feature = "gpu")]
    let lens_profile_gpu_done = timed!(
        timings,
        "lens_profile_gpu",
        advance_economic!(Kind::LensProfile)
            || (!regional
                && GPU_SOLO_TRANSPORT_NEGATIVE_SELECTED
                && on_host!(Kind::LensProfile, "lens_profile")
                && crate::gpu::spatial::lens_gpu::try_apply_preview_profile(
                    host!(),
                    lens_profile.as_ref(),
                    &adj.lens_corrections,
                ))
    );
    #[cfg(not(feature = "gpu"))]
    let lens_profile_gpu_done = false;
    if !lens_profile_gpu_done {
        row!(Kind::LensProfile, "lens_profile");
    }
    #[cfg(feature = "gpu")]
    let lens_manual_vignette_gpu_done = timed!(
        timings,
        "lens_manual_vignette_gpu",
        advance_economic!(Kind::LensManualVignette)
    );
    #[cfg(not(feature = "gpu"))]
    let lens_manual_vignette_gpu_done = false;
    if !lens_manual_vignette_gpu_done {
        row!(Kind::LensManualVignette, "lens_manual_vignette");
    }
    ck!();
    #[cfg(feature = "gpu")]
    let lens_ca_gpu_done = timed!(
        timings,
        "lens_distortion_ca_gpu",
        advance_economic!(Kind::LensCa)
            || (!regional
                && GPU_SOLO_TRANSPORT_NEGATIVE_SELECTED
                && !crate::op_table::CHROMATIC_ABERRATION_DISABLED
                && on_host!(Kind::LensCa, "lens_distortion_ca")
                && crate::gpu::spatial::lens_gpu::try_apply_preview_distortion_ca(
                    host!(),
                    &adj.lens_corrections.manual,
                    &adj.lens_corrections.chromatic_aberration,
                ))
    );
    #[cfg(not(feature = "gpu"))]
    let lens_ca_gpu_done = false;
    if !lens_ca_gpu_done {
        row!(Kind::LensCa, "lens_distortion_ca");
    }
    #[cfg(feature = "gpu")]
    let film_negative_gpu_done = timed!(
        timings,
        "film_negative_gpu",
        advance_economic!(Kind::FilmNegative)
    );
    #[cfg(not(feature = "gpu"))]
    let film_negative_gpu_done = false;
    if !film_negative_gpu_done {
        row!(Kind::FilmNegative, "film_negative");
    }
    #[cfg(feature = "gpu")]
    let white_balance_gpu_done = timed!(
        timings,
        "white_balance_gpu",
        advance_economic!(Kind::WhiteBalance)
    );
    #[cfg(not(feature = "gpu"))]
    let white_balance_gpu_done = false;
    if !white_balance_gpu_done {
        row!(Kind::WhiteBalance, "white_balance");
    }
    #[cfg(feature = "gpu")]
    let camera_profile_gpu_done = timed!(
        timings,
        "camera_profile_gpu",
        advance_economic!(Kind::CameraProfile)
    );
    #[cfg(not(feature = "gpu"))]
    let camera_profile_gpu_done = false;
    if !camera_profile_gpu_done {
        row!(Kind::CameraProfile, "camera_profile_baseline");
    }
    #[cfg(feature = "gpu")]
    let starved_chroma_gpu_done = timed!(
        timings,
        "starved_chroma_gpu",
        advance_economic!(Kind::StarvedChroma)
    );
    #[cfg(not(feature = "gpu"))]
    let starved_chroma_gpu_done = false;
    if !starved_chroma_gpu_done {
        row!(Kind::StarvedChroma, "starved_chroma");
    }
    ck!();
    // GPU carve-out for the defringe row (same shape as the NR/lens ones).
    // Any bail falls back to the CPU row below.
    #[cfg(feature = "gpu")]
    let defringe_gpu_done = timed!(
        timings,
        "defringe_gpu",
        advance_economic!(Kind::Defringe)
            || (!regional
                && GPU_SOLO_TRANSPORT_NEGATIVE_SELECTED
                && on_host!(Kind::Defringe, "defringe")
                && crate::gpu::spatial::defringe_gpu::try_apply_preview_stage2(
                    host!(),
                    &adj.lens_corrections.defringe,
                    crate::operators::detail::defringe::auto_enabled(adj),
                    detail_scale,
                ))
    );
    #[cfg(not(feature = "gpu"))]
    let defringe_gpu_done = false;
    if !defringe_gpu_done {
        #[cfg(feature = "gpu")]
        warn_host_recovery(&econ_chains, Kind::Defringe, "defringe");
        row!(Kind::Defringe, "defringe");
    }
    #[cfg(feature = "gpu")]
    econ_chains.timings().fold_into(timings);
    frame.fold_timings(timings);
    #[cfg(feature = "gpu")]
    if let (Some(input), Some(threshold)) = (starved_input, starved_sink.take()) {
        base.image
            .keep_starved_threshold(input, threshold, !regional);
    }
    // ── Economic cut boundary: clarity + dehaze, the two costliest spatial ops,
    // run in `render_economic_to_checkpoint` on a reusable economic buffer.
    Ok(CutOutcome::Ready(frame))
}

/// Costly tail of the spatial checkpoint: economic buffer → clarity
/// (local-laplacian) → dehaze (dark-channel prior). Reads only
/// texture/clarity/dehaze and their tuning envs. Composed with
/// [`render_to_economic_checkpoint`] it is [`render_to_checkpoint`], same bytes.
/// Takes the economic buffer by value (fresh or a clone of the cached slot).
pub fn render_economic_to_checkpoint(
    economic: LinearImage,
    base: &PreviewBase,
    adj: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Result<Option<LinearImage>> {
    render_economic_to_checkpoint_timed(economic, base, adj, should_abort, &mut Vec::new())
}

/// [`render_economic_to_checkpoint`] filling the per-operator wall-time sink
/// (see [`render_to_economic_checkpoint_timed`]).
pub fn render_economic_to_checkpoint_timed(
    economic: LinearImage,
    base: &PreviewBase,
    adj: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
    timings: &mut Vec<(&'static str, u128)>,
) -> Result<Option<LinearImage>> {
    render_economic_to_checkpoint_with_carry_timed(
        economic,
        base,
        adj,
        should_abort,
        timings,
        &mut PreviewDeviceCarry::default(),
    )
}

pub fn render_economic_to_checkpoint_with_carry_timed(
    economic: LinearImage,
    base: &PreviewBase,
    adj: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
    timings: &mut Vec<(&'static str, u128)>,
    carry: &mut PreviewDeviceCarry,
) -> Result<Option<LinearImage>> {
    let frame = run_owned_cut(economic, carry, |frame| {
        Ok(with_host(spatial_cut(
            frame,
            base,
            adj,
            should_abort,
            timings,
        )?))
    })?;
    Ok(frame.and_then(|frame| carry_host(frame, carry, timings)))
}

/// The spatial cut from an economic [`PreviewCheckpoint`], left wherever its
/// last operator put it. The checkpoint is never written: a device run works
/// on a device copy of its frame, a host row on a host copy. `DeviceLost` = a
/// device-only input or frame vanished; the caller re-runs from the base.
pub fn render_economic_to_preview_checkpoint_timed(
    economic: &PreviewCheckpoint,
    base: &PreviewBase,
    adj: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
    timings: &mut Vec<(&'static str, u128)>,
) -> Result<CutOutcome<PreviewCheckpoint>> {
    render_economic_to_preview_checkpoint_with_ambient_timed(
        economic,
        base,
        adj,
        None,
        should_abort,
        timings,
    )
}

/// [`render_economic_to_preview_checkpoint_timed`] with the haze ambient a
/// spatial cut of the same canvas already measured on the same dehaze input
/// (`PreviewCheckpoint::dehaze_ambient_for`): the same value, so the cut skips
/// the measure and its readbacks, as a Dehaze drag does at every frame.
pub fn render_economic_to_preview_checkpoint_with_ambient_timed(
    economic: &PreviewCheckpoint,
    base: &PreviewBase,
    adj: &DevelopSettings,
    ambient: Option<crate::operators::basic::dehaze::DehazeAmbient>,
    should_abort: &(dyn Fn() -> bool + Sync),
    timings: &mut Vec<(&'static str, u128)>,
) -> Result<CutOutcome<PreviewCheckpoint>> {
    // The checkpoint carries the haze ambient its whole input measured, for a
    // region of a later edit with the same input.
    let input_hash = crate::param_hash::dehaze_input_params_hash(adj);
    Ok(spatial_cut_in(
        CutFrame::from_checkpoint(economic),
        base,
        adj,
        should_abort,
        timings,
        SpatialRun {
            window: None,
            ambient,
        },
    )?
    .map(|(frame, measured)| {
        frame
            .into_checkpoint()
            .with_dehaze_ambient(input_hash, measured.or(ambient))
    }))
}

fn spatial_cut(
    frame: CutFrame,
    base: &PreviewBase,
    adj: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
    timings: &mut Vec<(&'static str, u128)>,
) -> Result<CutOutcome<CutFrame>> {
    Ok(spatial_cut_in(
        frame,
        base,
        adj,
        should_abort,
        timings,
        SpatialRun::default(),
    )?
    .map(|(frame, _)| frame))
}

/// How [`spatial_cut_in`] runs: over the whole canvas, measuring the haze
/// ambient, or as a region of a canvas with the ambient its canvas measured.
#[derive(Clone, Copy, Default)]
struct SpatialRun {
    /// `(canvas, region)` of a regional buffer.
    window: Option<((u32, u32), crate::frame_context::FrameRegion)>,
    /// The canvas's haze ambient, for a region.
    ambient: Option<crate::operators::basic::dehaze::DehazeAmbient>,
}

/// The spatial cut (texture/clarity, dehaze), returning with the frame the
/// haze ambient a whole-canvas run measured. A regional run takes the window
/// and the canvas's ambient, and keeps every engaged row on the device: a CPU
/// row would measure its ambient and sample its blocks on the region, so the
/// run gives the request back (`Superseded`) and the whole frame keeps it.
fn spatial_cut_in(
    mut frame: CutFrame,
    base: &PreviewBase,
    adj: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
    timings: &mut Vec<(&'static str, u128)>,
    run: SpatialRun,
) -> Result<
    CutOutcome<(
        CutFrame,
        Option<crate::operators::basic::dehaze::DehazeAmbient>,
    )>,
> {
    // Exit-clean junction check (between operators only).
    macro_rules! ck {
        () => {
            if should_abort() {
                return Ok(CutOutcome::Superseded);
            }
        };
    }
    macro_rules! host {
        () => {
            match frame.host_mut() {
                Some(image) => image,
                None => return Ok(CutOutcome::DeviceLost),
            }
        };
    }

    ck!();
    if !device_path_available() {
        host!();
    }
    // Both rows have px-domain radii: they need the same pipe scale the
    // economic cut hands its detail rows.
    let detail_scale = detail::DetailScale::from_factor(base.detail_scale);
    // Chain residency over the two adjacent ClarityDehaze rows: one device run
    // for the pair when both are engaged; a run the cost model leaves on the
    // CPU falls to the solo carve-outs below. The solo texture+clarity arm runs
    // the chain's kernels within the gpu_parity tolerances; any bail falls back
    // to the CPU row. A device arm may already have written a row, so the rows
    // run one at a time.
    #[cfg(feature = "gpu")]
    let ambient_sink = crate::gpu::spatial::dehaze_gpu::AmbientSink::default();
    #[cfg(feature = "gpu")]
    let mut cd_chain = {
        let mut plan = crate::gpu::spatial::chain::plan_clarity_dehaze(adj, detail_scale);
        plan.bind_dehaze_ambient(&match run.ambient {
            Some(ambient) => crate::gpu::spatial::dehaze_gpu::AmbientSource::Given(ambient),
            None => crate::gpu::spatial::dehaze_gpu::AmbientSource::Measure(ambient_sink.clone()),
        });
        if let Some((canvas, region)) = run.window {
            plan.bind_canvas_window(canvas, region);
        }
        crate::gpu::spatial::chain::PlannedChains::new(
            vec![plan],
            crate::gpu::spatial::chain::ResidentLifetime::Caller,
        )
    };
    #[cfg(feature = "gpu")]
    macro_rules! advance {
        ($op:expr) => {
            match cd_chain.advance_frame($op, &mut frame, should_abort) {
                Some(covered) => covered,
                None if frame.is_lost() => return Ok(CutOutcome::DeviceLost),
                None => return Ok(CutOutcome::Superseded),
            }
        };
    }
    // The two rows write only when their levers are engaged.
    let clarity_engaged = adj.texture != 0 || adj.clarity != 0;
    let dehaze_engaged = adj.dehaze != 0;
    // A regional run whose engaged row fell off the device gives the request
    // back: the CPU arm would read the region as its canvas.
    macro_rules! regional_off_device {
        () => {
            if run.window.is_some() {
                redlnx_common::trace_event!(
                    "regional_spatial_row_off",
                    "msg=\"regional spatial row off the device; the whole frame keeps it\""
                );
                return Ok(CutOutcome::Superseded);
            }
        };
    }
    #[cfg(feature = "gpu")]
    let clarity_gpu_done = timed!(
        timings,
        "lc_texture_clarity_gpu",
        {
            let on_device = advance!(crate::gpu::spatial::chain::ChainOpKind::Clarity);
            if clarity_engaged && !on_device {
                regional_off_device!();
            }
            on_device
        } || ((frame.host_only() || clarity_engaged)
            && match crate::op_table::clarity_params(adj) {
                Some(params) => crate::gpu::spatial::clarity_bands::try_apply_preview_stage2(
                    host!(),
                    &params,
                    adj.clarity_mode,
                    detail_scale,
                ),
                None => false,
            })
    );
    #[cfg(not(feature = "gpu"))]
    let clarity_gpu_done = false;
    // If the GPU already applied texture+clarity, run only dehaze; otherwise
    // both on the CPU, byte-identical to `render_core`. These rows read only
    // texture/clarity/dehaze and the pipe scale, so a minimal OpCtx suffices.
    let cancel_probe = crate::op_table::CancelProbe::new(should_abort);
    let op_ctx = crate::op_table::OpCtx {
        demosaic_sharpen: false,
        adj,
        detail_scale,
        output_scale: detail_scale,
        frame: crate::frame_context::FrameContext::full_frame(
            Some(base.native),
            frame.dimensions(),
        ),
        iso: None,
        sensor_to_buffer: base.sensor_to_buffer,
        camera_make: None,
        camera_model: None,
        as_shot_cct: 0.0,
        as_shot_tint: 0.0,
        capture_white: None,
        camera_hue_sat: None,
        exif_orientation: None,
        lens_profile: None,
        starved_chroma: None,
        rasters: &crate::operators::masks_semantic::NoRasterSource,
        cancel_probe: Some(&cancel_probe),
        local_curves: None,
        selection_colours: None,
    };
    macro_rules! row {
        ($row:expr, $engaged:expr) => {
            if (frame.host_only() || $engaged)
                && !run_timed_range($row, $row, host!(), &op_ctx, should_abort, timings)
            {
                return Ok(CutOutcome::Superseded);
            }
        };
    }
    if !clarity_gpu_done {
        row!("lc_texture_clarity", clarity_engaged);
    }
    #[cfg(feature = "gpu")]
    let dehaze_gpu_done = timed!(
        timings,
        "lc_dehaze_gpu",
        {
            let on_device = advance!(crate::gpu::spatial::chain::ChainOpKind::Dehaze);
            if dehaze_engaged && !on_device {
                regional_off_device!();
            }
            on_device
        } || ((frame.host_only() || dehaze_engaged)
            && match crate::op_table::dehaze_amount(adj) {
                Some(amount) => crate::gpu::spatial::dehaze_gpu::try_apply_preview_stage2(
                    host!(),
                    amount,
                    detail_scale,
                    &ambient_sink,
                ),
                None => false,
            })
    );
    #[cfg(not(feature = "gpu"))]
    let dehaze_gpu_done = false;
    if !dehaze_gpu_done {
        row!("lc_dehaze", dehaze_engaged);
    }
    #[cfg(feature = "gpu")]
    cd_chain.timings().fold_into(timings);
    frame.fold_timings(timings);
    #[cfg(feature = "gpu")]
    let measured = ambient_sink.take();
    #[cfg(not(feature = "gpu"))]
    let measured = None;
    Ok(CutOutcome::Ready((frame, measured)))
}

/// Tonescale checkpoint: spatial checkpoint → the scene-linear Rec.2020 buffer
/// one step before the tonescale (`tone_log` + CAM ODT). Runs the pointwise
/// colour/tone block and the late spatial tail (masks, sharpening, geometry,
/// output sharpen, vignette) in `render_with` order. Depends on every param
/// except the tone levers, so a lever drag reuses it and rebuilds only
/// [`render_tonescale_tail`] (`tone_log` is spatial EIGF, so no LUT can bake
/// it). Keyed by [`crate::param_hash::tonescale_checkpoint_params_hash`].
pub fn render_to_tonescale_checkpoint(
    checkpoint: LinearImage,
    base: &PreviewBase,
    adj: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Result<Option<LinearImage>> {
    render_to_tonescale_checkpoint_with_rasters(
        checkpoint,
        base,
        adj,
        should_abort,
        &crate::operators::masks_semantic::NoRasterSource,
    )
}

/// [`render_to_tonescale_checkpoint`] with a semantic-mask raster source
/// (Subject/Sky/Background). `NoRasterSource` = bit-identical to the
/// raster-less path, where semantic masks are skipped.
pub fn render_to_tonescale_checkpoint_with_rasters(
    checkpoint: LinearImage,
    base: &PreviewBase,
    adj: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
    rasters: &dyn crate::operators::masks_semantic::MaskRasterSource,
) -> Result<Option<LinearImage>> {
    render_to_tonescale_checkpoint_with_rasters_timed(
        checkpoint,
        base,
        adj,
        should_abort,
        rasters,
        &mut Vec::new(),
    )
}

/// [`render_to_tonescale_checkpoint_with_rasters`] filling the per-operator
/// wall-time sink (see [`render_to_economic_checkpoint_timed`]).
pub fn render_to_tonescale_checkpoint_with_rasters_timed(
    checkpoint: LinearImage,
    base: &PreviewBase,
    adj: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
    rasters: &dyn crate::operators::masks_semantic::MaskRasterSource,
    timings: &mut Vec<(&'static str, u128)>,
) -> Result<Option<LinearImage>> {
    render_to_tonescale_checkpoint_with_sharpening_timed(
        checkpoint,
        base,
        adj,
        should_abort,
        rasters,
        &crate::operators::detail::sharpening_native::NativeDetailRoute::Standard,
        timings,
    )
}

pub fn render_to_tonescale_checkpoint_with_sharpening_timed(
    checkpoint: LinearImage,
    base: &PreviewBase,
    adj: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
    rasters: &dyn crate::operators::masks_semantic::MaskRasterSource,
    sharpening_route: &crate::operators::detail::sharpening_native::NativeDetailRoute,
    timings: &mut Vec<(&'static str, u128)>,
) -> Result<Option<LinearImage>> {
    Ok(render_to_tonescale_checkpoint_inner(
        checkpoint,
        base,
        adj,
        should_abort,
        rasters,
        sharpening_route,
        timings,
        false,
        &mut PreviewDeviceCarry::default(),
        MiddleTailTarget::Complete,
    )?
    .map(|rendered| rendered.image))
}

/// The Tonescale checkpoint a caller keeps: the host image, the verified
/// device mirror when one survived, and the mask selections the display seam
/// needs for local curves.
#[cfg(feature = "gpu")]
pub type TonescaleCheckpointCarry = (
    LinearImage,
    Option<crate::TonescaleDeviceCheckpoint>,
    Option<crate::LocalCurveSelections>,
);

/// Build the ordinary host Tonescale checkpoint and retain its verified final
/// device mirror when the middle tail completed without a CPU island after it.
#[cfg(feature = "gpu")]
pub fn render_to_tonescale_checkpoint_with_device_twin_timed(
    checkpoint: LinearImage,
    base: &PreviewBase,
    adj: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
    rasters: &dyn crate::operators::masks_semantic::MaskRasterSource,
    sharpening_route: &crate::operators::detail::sharpening_native::NativeDetailRoute,
    timings: &mut Vec<(&'static str, u128)>,
) -> Result<Option<TonescaleCheckpointCarry>> {
    render_to_tonescale_checkpoint_with_carry_timed(
        checkpoint,
        base,
        adj,
        should_abort,
        rasters,
        sharpening_route,
        timings,
        &mut PreviewDeviceCarry::default(),
    )
}

#[cfg(feature = "gpu")]
#[allow(clippy::too_many_arguments)]
pub fn render_to_tonescale_checkpoint_with_carry_timed(
    checkpoint: LinearImage,
    base: &PreviewBase,
    adj: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
    rasters: &dyn crate::operators::masks_semantic::MaskRasterSource,
    sharpening_route: &crate::operators::detail::sharpening_native::NativeDetailRoute,
    timings: &mut Vec<(&'static str, u128)>,
    carry: &mut PreviewDeviceCarry,
) -> Result<Option<TonescaleCheckpointCarry>> {
    Ok(render_to_tonescale_checkpoint_inner(
        checkpoint,
        base,
        adj,
        should_abort,
        rasters,
        sharpening_route,
        timings,
        true,
        carry,
        MiddleTailTarget::Complete,
    )?
    .map(|rendered| (rendered.image, rendered.device_twin, rendered.local_curves)))
}

/// What a region of the middle tail must be developed with so that its
/// interior is exactly what the full canvas produces there: `halo` canvas
/// pixels around it, and a first row and column on multiples of `align` (the
/// running box sums restart on fixed row blocks, which must fall on the same
/// canvas rows as the full frame's). `across` more pixels along the rows only,
/// for a row that blurs across them: a streak needs the lights beside the
/// region, not the ones above it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RegionSupport {
    pub halo: u32,
    pub align: u32,
    pub across: u32,
}

impl From<u32> for RegionSupport {
    fn from(halo: u32) -> Self {
        Self {
            halo,
            align: 1,
            across: 0,
        }
    }
}

#[cfg(feature = "gpu")]
impl RegionSupport {
    fn then(self, (halo, align): (u32, u32)) -> Option<Self> {
        Some(Self {
            halo: self.halo.checked_add(halo)?,
            align: crate::gpu::spatial::plumbing::lcm(self.align, align),
            across: self.across,
        })
    }

    /// A row that reaches `reach` pixels along the rows only.
    fn then_across(self, reach: u32) -> Option<Self> {
        Some(Self {
            across: self.across.checked_add(reach)?,
            ..self
        })
    }

    /// `region` of `canvas` widened by the halo (clamped at the canvas edge,
    /// where the full frame clamps too), its start aligned down.
    fn develop(
        self,
        region: crate::frame_context::FrameRegion,
        canvas: (u32, u32),
    ) -> crate::frame_context::FrameRegion {
        let align = self.align.max(1);
        let wide = self.halo.saturating_add(self.across);
        let x0 = region.x0.saturating_sub(wide) / align * align;
        let y0 = region.y0.saturating_sub(self.halo) / align * align;
        let x1 = region
            .x0
            .saturating_add(region.width)
            .saturating_add(wide)
            .min(canvas.0);
        let y1 = region
            .y0
            .saturating_add(region.height)
            .saturating_add(self.halo)
            .min(canvas.1);
        crate::frame_context::FrameRegion::new(x0, y0, x1 - x0, y1 - y0)
    }
}

/// What a region needs from its start to the tonescale input. Without a
/// geometry transition every row reads the start canvas and the region is a
/// rectangle of it. With one (EXIF orientation, crop, straighten,
/// perspective, panel flips) the region is a rectangle of the canvas the
/// geometry leaves: the rows after it need `after` there, the geometry maps
/// that rectangle back to the start canvas, and every row before it needs
/// its support around the result. Retouch spots split the rows before the
/// geometry: those after the spots need `retouch` around the rectangle, the
/// spots add the patches and sources it meets, and the rows before them need
/// `before` around that. `spatial` and `tail` are the parts of `before` the
/// rows from the spatial cut and from the middle tail on still need: each cut
/// runs on what the rows after it read, not on the whole developed buffer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RegionPlan {
    pub before: RegionSupport,
    pub spatial: RegionSupport,
    pub tail: RegionSupport,
    pub retouch: Option<RegionSupport>,
    pub geometry: Option<RegionGeometry>,
}

/// The geometry side of a [`RegionPlan`]: the canvas the geometry leaves and
/// the support of the rows after it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RegionGeometry {
    pub canvas: (u32, u32),
    pub after: RegionSupport,
}

impl RegionPlan {
    /// The canvas a region is a rectangle of, for a start on `start`.
    pub fn canvas(&self, start: (u32, u32)) -> (u32, u32) {
        self.geometry.map_or(start, |geometry| geometry.canvas)
    }
}

impl From<RegionSupport> for RegionPlan {
    fn from(before: RegionSupport) -> Self {
        Self {
            before,
            spatial: before,
            tail: before,
            retouch: None,
            geometry: None,
        }
    }
}

/// The middle tail as the device plans it on `canvas`: the runs a regional
/// development places its geometry along.
#[cfg(feature = "gpu")]
fn plan_middle_tail_on(
    adj: &DevelopSettings,
    base: &PreviewBase,
    canvas: (u32, u32),
    sharpening_route: &crate::operators::detail::sharpening_native::NativeDetailRoute,
) -> (Vec<crate::gpu::spatial::chain::ChainRun>, Vec<&'static str>) {
    crate::gpu::spatial::chain::plan_middle_tail_with_sharpening(
        adj,
        base.detail_scale,
        sharpening_route.clone(),
        crate::gpu::spatial::chain::GeometryCtx {
            exif_orientation: base.orientation_for(&adj.transform),
            width: canvas.0,
            height: canvas.1,
            native: Some(base.native),
        },
    )
    .into_parts()
}

/// The support a region of the middle tail needs on one canvas, across the
/// retouch spots and the geometry: each row adds to the support of the stage it
/// runs in (see [`RegionPlan`]), with the halo and alignment its engaged rows
/// derive from their own resolved kernels. `None` = the tail keeps the whole
/// frame.
///
/// The decision reads the plan the render will actually execute (and its CPU
/// breaks), so a row that engages or falls back outside the supported set
/// refuses the regional cut instead of silently skipping an operator. Rows
/// sized on the canvas (vignette, grain, the glow effects) read the canvas
/// window the regional run binds.
#[cfg(feature = "gpu")]
fn middle_tail_region_plan(
    adj: &DevelopSettings,
    base: &PreviewBase,
    canvas: (u32, u32),
    sharpening_route: &crate::operators::detail::sharpening_native::NativeDetailRoute,
    mask_tone: &crate::gpu::spatial::ops::masks::ToneReference,
) -> Option<RegionPlan> {
    use crate::gpu::spatial::chain::ChainOpKind;
    use crate::gpu::spatial::plumbing::gaussian_support;
    use crate::operators::detail::sharpening_native::NativeDetailRoute;

    // At native density Capture only saves collateral planes; the regional
    // run uses Standard and leaves the full-canvas capture to the silent warm.
    // A tier material is composed pointwise at the canvas coordinate before the
    // geometry, on the canvas it was built for.
    let (mut runs, breaks) = plan_middle_tail_on(adj, base, canvas, sharpening_route);
    for run in &mut runs {
        run.bind_mask_tone(mask_tone);
    }
    if let Some(cpu) = breaks.first() {
        log_region_refusal("middle-tail-cpu", cpu);
        return None;
    }
    let scale = detail::DetailScale::from_factor(base.detail_scale);
    let mut before = RegionSupport::from(0);
    let mut retouch = None;
    let mut after = None;
    for kind in runs.iter().flat_map(|run| run.kinds()) {
        if matches!(kind, ChainOpKind::Orientation | ChainOpKind::Transform) {
            after.get_or_insert(RegionSupport::from(0));
            continue;
        }
        if kind == ChainOpKind::Retouch {
            retouch.get_or_insert(RegionSupport::from(0));
            continue;
        }
        let row = |mut support: RegionSupport| -> Option<RegionSupport> {
            match kind {
                ChainOpKind::FilmNegative
                | ChainOpKind::WhiteBalance
                | ChainOpKind::CameraProfile
                | ChainOpKind::ProfileLightness
                | ChainOpKind::VibranceSaturation
                | ChainOpKind::Calibration
                | ChainOpKind::Colorist
                | ChainOpKind::ColorGrading
                | ChainOpKind::PointColor
                | ChainOpKind::FilmSimulation => {}
                // Pointwise at their canvas coordinate: the regional run binds the
                // canvas window, so the falloff and the grain field are the whole
                // canvas's.
                ChainOpKind::Vignette | ChainOpKind::Grain => {}
                // The a-trous contrast equalizer: dilated B3 taps on six scales.
                ChainOpKind::ContrastEqualizer => {
                    let payload = crate::gpu::spatial::contrast_equalizer_gpu::resolve(
                        crate::op_table::contrast_equalizer_params(adj),
                    )?;
                    support = support.then((
                        crate::gpu::spatial::contrast_equalizer_gpu::region_halo(payload),
                        1,
                    ))?;
                }
                // Relative defocus on the depth raster mapped onto the canvas, or
                // the uniform Gaussian.
                ChainOpKind::LensBlur => {
                    support = support.then(
                        crate::gpu::spatial::chain::lens_blur_region_support(&runs, canvas),
                    )?;
                }
                // Each mask's selection and local edits on the canvas window; a
                // mask that reads a frame-global statistic or a remote pixel, or
                // feeds the display seam's local curves, keeps the whole frame.
                ChainOpKind::Masks => {
                    support = support.then(crate::gpu::spatial::chain::masks_region_support(
                        &runs, canvas,
                    )?)?;
                }
                // The colour equalizer's guided filters, run in fixed row strips.
                ChainOpKind::Hsl => {
                    let payload = crate::gpu::spatial::hsl_gpu::resolve_modes(
                        &adj.hsl,
                        &adj.hsl_perceptual,
                        scale,
                        adj.exposure,
                    )?;
                    support =
                        support.then(crate::gpu::spatial::hsl_gpu::region_support(&payload))?;
                }
                // Late capture sharpening: Richardson-Lucy on exact taps.
                ChainOpKind::CaptureSharpen => {
                    let params =
                    crate::operators::detail::capture_sharpen::CaptureSharpenParams::from_settings(
                        &adj.capture_sharpen,
                    );
                    support = support.then((
                        crate::gpu::spatial::capture_sharpen_gpu::region_halo(&params, scale),
                        1,
                    ))?;
                }
                ChainOpKind::OutputSharpen => {
                    support =
                        support.then(crate::gpu::spatial::output_sharpen_gpu::region_support(
                            &adj.output_sharpening,
                            scale,
                        ))?;
                }
                ChainOpKind::Sharpen => match sharpening_route {
                    NativeDetailRoute::Material(material) => {
                        if after.is_some() || (material.width, material.height) != canvas {
                            return None;
                        }
                    }
                    _ => support = support.then((sharpening_halo(adj, scale)?, 1))?,
                },
                // The glow effects: pointwise gathers and blends around blurs sized
                // on the canvas diagonal or short side.
                ChainOpKind::Soften => {
                    let sigma = crate::operators::effect::soften::blur_sigma(
                        canvas.0,
                        canvas.1,
                        adj.soften.size,
                    );
                    support = support.then(gaussian_support(sigma))?;
                }
                ChainOpKind::ProMist | ChainOpKind::DarkOrton | ChainOpKind::Crisp => {
                    let params = match kind {
                        ChainOpKind::ProMist => {
                            crate::operators::effect::diffusion::mist(&adj.pro_mist, adj.exposure)?
                        }
                        ChainOpKind::DarkOrton => crate::operators::effect::diffusion::dark(
                            &adj.dark_orton,
                            adj.exposure,
                        )?,
                        _ => crate::operators::effect::diffusion::crisp(&adj.crisp, adj.exposure)?,
                    };
                    support = support.then(
                        crate::gpu::spatial::ops::diffusion::Payload::new(params)
                            .region_support(canvas),
                    )?;
                }
                ChainOpKind::LightWrap => {
                    let plan = crate::gpu::spatial::ops::light_wrap::resolve(
                        &adj.light_wrap,
                        &adj.masks,
                        scale,
                        None,
                    )?;
                    support = support.then(plan.region_support(canvas)?)?;
                }
                ChainOpKind::Bloom => {
                    let sigma =
                        crate::operators::effect::glow_common::glow_sigma(canvas, adj.bloom.size);
                    support = support.then(gaussian_support(sigma))?;
                }
                ChainOpKind::Halation => {
                    use crate::operators::effect::halation;
                    // Edge mask: one gradient pixel, its blur, a pointwise knee;
                    // then the feathered weight and the glow blur.
                    let edge = scale.px_floored(halation::SIGMA_EDGE).max(0.5);
                    support = support.then((1, 1))?.then(gaussian_support(edge))?;
                    let feather =
                        halation::edge_feather_sigma(canvas.0, canvas.1, adj.halation.size);
                    if feather > 0.0 {
                        support = support.then(gaussian_support(feather))?;
                    }
                    let sigma = crate::operators::effect::glow_common::glow_sigma(
                        canvas,
                        adj.halation.size,
                    );
                    support = support.then(gaussian_support(sigma))?;
                }
                // Bloom's gather and blur, then the streak: a blur along the
                // rows of the light less that glow.
                ChainOpKind::Anamorphic => {
                    use crate::operators::effect::{anamorphic, glow_common};
                    let terms = anamorphic::resolve(&adj.anamorphic)?;
                    let sigma = glow_common::glow_sigma(canvas, terms.size);
                    support = support.then(gaussian_support(sigma))?;
                    if terms.streak > 0.0 {
                        support = support.then_across(
                            crate::gpu::spatial::plumbing::gaussian_rows_support(
                                anamorphic::streak_sigma(canvas, terms.streak),
                            ),
                        )?;
                    }
                }
                _ => return None,
            }
            Some(support)
        };
        let Some(support) = row(after.or(retouch).unwrap_or(before)) else {
            log_region_refusal("middle-tail", &format!("{kind:?}"));
            return None;
        };
        match (after.as_mut(), retouch.as_mut()) {
            (Some(after), _) => *after = support,
            (None, Some(retouch)) => *retouch = support,
            (None, None) => before = support,
        }
    }
    Some(RegionPlan {
        before,
        spatial: before,
        tail: before,
        retouch,
        geometry: after.map(|after| RegionGeometry {
            canvas: crate::gpu::spatial::chain::output_canvas(&runs, canvas),
            after,
        }),
    })
}

/// The support radius of the capture-sharpening row at `scale` (see
/// [`crate::gpu::spatial::ops::sharpen::region_halo`]).
#[cfg(feature = "gpu")]
fn sharpening_halo(adj: &DevelopSettings, scale: detail::DetailScale) -> Option<u32> {
    Some(crate::gpu::spatial::ops::sharpen::region_halo(
        &crate::op_table::sharpening_params(adj),
        scale,
    ))
}

/// Whether the display tail needs NO full-canvas analysis: the four band levers
/// and the scene-chroma lever (custom tonal zones included) are neutral, so no
/// EIGF EV map, no frame anchor and no chroma scale map has to be resolved on
/// the canvas. A cut placed before the tonescale checkpoint is only valid when
/// this holds.
pub fn display_tail_needs_no_analysis(adj: &DevelopSettings) -> bool {
    !colour::tone_log::levers_active(
        adj.highlights as f32 / 100.0,
        adj.shadows as f32 / 100.0,
        crate::pipeline::scene_whites(adj),
        adj.blacks as f32 / 100.0,
    ) && !crate::pipeline::chroma_scale_params(adj).is_active()
}

/// Whether the mask row rotates skin: a region of a canvas never developed
/// whole maps those medians from a lower tier, up to 3 code values off the
/// crop of the whole canvas, which replaces it once developed.
#[cfg(feature = "gpu")]
pub fn masks_rotate_skin(adj: &DevelopSettings) -> bool {
    crate::gpu::spatial::ops::masks::rotates_skin(&adj.masks)
}

/// Where a regional development starts: the cut output the region is cropped
/// from. Every cut after it runs on the region alone.
#[cfg(feature = "gpu")]
#[derive(Clone, Copy)]
pub enum RegionStart<'a> {
    /// The preview base: every cut runs on the region. A positive dehaze needs
    /// the ambient its canvas measured on the same input.
    Base {
        dehaze_ambient: Option<crate::operators::basic::dehaze::DehazeAmbient>,
    },
    /// The spatial checkpoint: the middle tail runs on the region.
    Spatial(&'a PreviewCheckpoint),
    /// The economic checkpoint: texture/clarity, dehaze and the middle tail
    /// run on the region. A positive dehaze needs the ambient its canvas
    /// measured ([`PreviewCheckpoint::dehaze_ambient_for`]).
    Economic {
        checkpoint: &'a PreviewCheckpoint,
        dehaze_ambient: Option<crate::operators::basic::dehaze::DehazeAmbient>,
    },
}

#[cfg(feature = "gpu")]
impl<'a> RegionStart<'a> {
    /// The start checkpoint, `None` for the base.
    fn checkpoint(&self) -> Option<&'a PreviewCheckpoint> {
        match self {
            Self::Base { .. } => None,
            Self::Spatial(checkpoint) => Some(checkpoint),
            Self::Economic { checkpoint, .. } => Some(checkpoint),
        }
    }

    fn canvas(&self, base: &PreviewBase) -> (u32, u32) {
        self.checkpoint()
            .map_or((base.image.width, base.image.height), |checkpoint| {
                checkpoint.dimensions()
            })
    }

    fn dehaze_ambient(&self) -> Option<crate::operators::basic::dehaze::DehazeAmbient> {
        match self {
            Self::Base { dehaze_ambient } | Self::Economic { dehaze_ambient, .. } => {
                *dehaze_ambient
            }
            Self::Spatial(_) => None,
        }
    }
}

/// What a region needs from `start` to the tonescale input: the middle
/// tail's plan, with the spatial cut's support (and the economic cut's from
/// the base) added before the geometry. `None` = an engaged row has no
/// regional support from there.
#[cfg(feature = "gpu")]
pub fn region_support(
    start: &RegionStart<'_>,
    adj: &DevelopSettings,
    base: &PreviewBase,
    sharpening_route: &crate::operators::detail::sharpening_native::NativeDetailRoute,
) -> Option<RegionPlan> {
    region_support_cancellable(start, adj, base, sharpening_route, None, &|| false)
}

/// Regional admission with cancellation during the full-base chroma probe.
/// `mask_tone` = the local tone statistics a lower tier of the same edit kept
/// ([`PreviewCheckpoint::mask_tone`]): with them the masks' tone rows map
/// instead of refusing the region.
#[cfg(feature = "gpu")]
pub fn region_support_cancellable(
    start: &RegionStart<'_>,
    adj: &DevelopSettings,
    base: &PreviewBase,
    sharpening_route: &crate::operators::detail::sharpening_native::NativeDetailRoute,
    mask_tone: Option<&std::sync::Arc<crate::gpu::spatial::ops::masks::MaskToneCapture>>,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<RegionPlan> {
    if should_abort() {
        return None;
    }
    let canvas = start.canvas(base);
    let middle = middle_tail_region_plan(
        adj,
        base,
        canvas,
        sharpening_route,
        &mapped_mask_tone(mask_tone),
    )?;
    if let RegionStart::Spatial(_) = start {
        return Some(middle);
    }
    let spatial = spatial_region_support(adj, base, canvas, start.dehaze_ambient().is_some())?;
    let spatial = middle.before.then((spatial.halo, spatial.align))?;
    let mut before = spatial;
    if let RegionStart::Base { .. } = start {
        before = before.then(economic_region_support(adj, base, canvas, should_abort)?)?;
    }
    Some(RegionPlan {
        before,
        spatial,
        ..middle
    })
}

/// The masks' tone reference of a regional run: mapped when a lower tier kept
/// one, measured on the region otherwise (which admission refuses).
#[cfg(feature = "gpu")]
fn mapped_mask_tone(
    capture: Option<&std::sync::Arc<crate::gpu::spatial::ops::masks::MaskToneCapture>>,
) -> crate::gpu::spatial::ops::masks::ToneReference {
    capture.map_or_else(Default::default, |capture| {
        crate::gpu::spatial::ops::masks::ToneReference::Mapped(std::sync::Arc::clone(capture))
    })
}

/// A row the device planned but did not run is recovered on the CPU; with a
/// GPU backend active that recovery must show in the log, not only at debug.
#[cfg(feature = "gpu")]
fn warn_host_recovery(
    chains: &crate::gpu::spatial::chain::PlannedChains,
    op: crate::gpu::spatial::chain::ChainOpKind,
    row: &'static str,
) {
    if chains.plans(op) && crate::gpu::context::current().is_some() {
        tracing::warn!(
            row,
            reason = chains.last_routing_reason().map(|reason| reason.as_str()),
            "economic row recovered on the CPU with a GPU backend active"
        );
    }
}

/// The support of the economic cut's rows as the device plans them on the
/// canvas; `None` on a CPU break or a row with no regional support (see
/// [`crate::gpu::spatial::chain::economic_region_support`]).
#[cfg(feature = "gpu")]
fn economic_region_support(
    adj: &DevelopSettings,
    base: &PreviewBase,
    canvas: (u32, u32),
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<(u32, u32)> {
    let row_off = base.rendered_source || !crate::op_table::row_enabled("starved_chroma", adj);
    let starved_chroma = if row_off {
        None
    } else {
        match base.image.starved_chroma_admission(should_abort).ok()? {
            detail::starved_chroma::PlanProbe::Ready(admission) => admission,
            detail::starved_chroma::PlanProbe::Aborted => return None,
        }
    };
    let lens_profile = base.resolved_lens_profile(adj);
    let (runs, breaks) = crate::gpu::spatial::chain::plan_economic_with_breaks(
        adj,
        &crate::gpu::spatial::chain::EconomicCtx {
            demosaic_sharpen: base.demosaic_sharpen,
            lens_profile: lens_profile.as_ref(),
            detail_scale: base.detail_scale,
            frame: crate::frame_context::FrameContext::full_frame(Some(base.native), canvas),
            camera_make: base.camera_make.as_deref(),
            camera_model: base.camera_model.as_deref(),
            iso: base.iso,
            sensor_to_buffer: base.sensor_to_buffer,
            as_shot_cct: base.as_shot_cct,
            as_shot_tint: base.as_shot_tint,
            capture_white: base.capture_white,
            camera_hue_sat: base.camera_hue_sat.as_ref(),
            exif_orientation: None,
            starved_chroma: starved_chroma.as_ref(),
        },
    )
    .into_parts();
    if let Some(cpu) = breaks.first() {
        log_region_refusal("economic-cpu", cpu);
        return None;
    }
    let support = crate::gpu::spatial::chain::economic_region_support(&runs, canvas);
    if support.is_none() {
        let ops: Vec<_> = runs.iter().flat_map(|run| run.kinds()).collect();
        log_region_refusal("economic", &format!("{ops:?}"));
    }
    support
}

/// The support of the spatial cut's rows as the device runs them. A row the
/// adjustments engage but the device plan leaves out runs on the CPU, which
/// reads a region as its canvas: no regional support.
#[cfg(feature = "gpu")]
fn spatial_region_support(
    adj: &DevelopSettings,
    base: &PreviewBase,
    canvas: (u32, u32),
    dehaze_ambient: bool,
) -> Option<RegionSupport> {
    use crate::gpu::spatial::chain::ChainOpKind;
    let scale = detail::DetailScale::from_factor(base.detail_scale);
    let plan = crate::gpu::spatial::chain::plan_clarity_dehaze(adj, scale);
    let kinds = plan.kinds();
    let clarity_engaged = adj.texture != 0 || adj.clarity != 0;
    if clarity_engaged && !kinds.contains(&ChainOpKind::Clarity) {
        log_region_refusal("spatial-cpu", "Clarity");
        return None;
    }
    if adj.dehaze != 0 && !kinds.contains(&ChainOpKind::Dehaze) {
        log_region_refusal("spatial-cpu", "Dehaze");
        return None;
    }
    let mut support = RegionSupport::from(0);
    if kinds.contains(&ChainOpKind::Clarity) {
        let clarity = crate::op_table::clarity_params(adj).and_then(|params| {
            support.then(crate::gpu::spatial::clarity_bands::region_support(
                params.texture,
                params.clarity,
                adj.clarity_mode,
                scale,
                canvas,
            )?)
        });
        let Some(clarity) = clarity else {
            log_region_refusal("spatial", &format!("Clarity({:?})", adj.clarity_mode));
            return None;
        };
        support = clarity;
    }
    if kinds.contains(&ChainOpKind::Dehaze) {
        let dehaze = crate::op_table::dehaze_amount(adj).and_then(|amount| {
            support.then(crate::gpu::spatial::dehaze_gpu::region_support(
                amount,
                scale,
                canvas,
                dehaze_ambient,
            )?)
        });
        let Some(dehaze) = dehaze else {
            let reason = if dehaze_ambient {
                "Dehaze"
            } else {
                "Dehaze(no ambient)"
            };
            log_region_refusal("spatial", reason);
            return None;
        };
        support = dehaze;
    }
    Some(support)
}

/// The row that keeps a regional development off: the stage of the plan and
/// the operator with no regional support from there.
#[cfg(feature = "gpu")]
fn log_region_refusal(stage: &'static str, op: &str) {
    redlnx_common::trace_event!("preview_region_refused", "stage={} op={}", stage, op);
}

/// The rectangles a regional development works on: `developed` of the start
/// canvas, the buffer the first cut runs on, `spatial` and `tail` inside it,
/// what the spatial cut and the middle tail run on, and `output` of the
/// tonescale canvas, the buffer the middle tail leaves (`tail` itself without
/// geometry).
#[cfg(feature = "gpu")]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RegionDevelopment {
    pub output: crate::frame_context::FrameRegion,
    pub developed: crate::frame_context::FrameRegion,
    pub spatial: crate::frame_context::FrameRegion,
    pub tail: crate::frame_context::FrameRegion,
}

/// What developing `region` (of the tonescale canvas) from `start` with
/// `plan` works on, back from the region: the rectangle the middle tail
/// leaves, what the geometry reads for it, what the retouch spots read for
/// that, and the rectangle of the start canvas developed for it all. `None` =
/// the region is invalid or a transition has no bounded source.
#[cfg(feature = "gpu")]
pub fn region_development(
    start: &RegionStart<'_>,
    region: crate::frame_context::FrameRegion,
    plan: RegionPlan,
    base: &PreviewBase,
    adj: &DevelopSettings,
) -> Option<RegionDevelopment> {
    let canvas = start.canvas(base);
    let region = region.validated(plan.canvas(canvas)).ok()?;
    let runs = (plan.geometry.is_some() || plan.retouch.is_some()).then(|| {
        plan_middle_tail_on(
            adj,
            base,
            canvas,
            &crate::operators::detail::sharpening_native::NativeDetailRoute::Standard,
        )
        .0
    });
    let runs = runs.as_deref().unwrap_or_default();
    let (output, need) = match plan.geometry {
        None => (None, region),
        Some(geometry) => {
            let output = geometry.after.develop(region, geometry.canvas);
            (
                Some(output),
                crate::gpu::spatial::chain::geometry_source_region(runs, output)?,
            )
        }
    };
    let need = match plan.retouch {
        None => need,
        Some(retouch) => crate::gpu::spatial::chain::retouch_source_region(
            runs,
            canvas,
            retouch.develop(need, canvas),
        )?,
    };
    let tail = plan.tail.develop(need, canvas);
    Some(RegionDevelopment {
        output: output.unwrap_or(tail),
        developed: plan.before.develop(need, canvas),
        spatial: plan.spatial.develop(need, canvas),
        tail,
    })
}

/// Develop `region` of the canvas from `start` alone: the region with the
/// support's halo of the start checkpoint around it (clamped at the canvas
/// edge, where the full frame clamps too; the start aligned down to the
/// support's multiple), every later cut on that buffer with the canvas window
/// bound, and the result cropped back to `region`. Across a geometry
/// transition `region` is a rectangle of the canvas the geometry leaves: it is
/// widened by the support of the rows after the geometry, mapped back through
/// it to the start canvas and widened there by the support of the rows
/// before; each transition writes only what the next step reads. Valid only
/// with the plan [`region_support`] returned and no full-canvas analysis
/// engaged: the ToneLog EIGF EV map and the chroma scale map are resolved on
/// the canvas at the tail input, which this entry point never produces. The
/// result is a regional tonescale input, never a canvas checkpoint.
///
/// A checkpoint the device holds is cut on the device: only the developed
/// rectangle leaves it. `Ok(None)` = cancelled, or a row fell off the device
/// (the whole frame keeps the request).
#[cfg(feature = "gpu")]
#[allow(clippy::too_many_arguments)]
pub fn render_region_timed(
    start: RegionStart<'_>,
    region: crate::frame_context::FrameRegion,
    plan: impl Into<RegionPlan>,
    base: &PreviewBase,
    adj: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
    timings: &mut Vec<(&'static str, u128)>,
) -> Result<Option<LinearImage>> {
    render_region_with_rasters_timed(
        start,
        region,
        plan,
        base,
        adj,
        &crate::operators::masks_semantic::NoRasterSource,
        should_abort,
        timings,
    )
}

/// [`render_region_timed`] with the mask rasters (subject, sky, background,
/// depth) the whole-frame render binds.
#[cfg(feature = "gpu")]
#[allow(clippy::too_many_arguments)]
pub fn render_region_with_rasters_timed(
    start: RegionStart<'_>,
    region: crate::frame_context::FrameRegion,
    plan: impl Into<RegionPlan>,
    base: &PreviewBase,
    adj: &DevelopSettings,
    rasters: &dyn crate::operators::masks_semantic::MaskRasterSource,
    should_abort: &(dyn Fn() -> bool + Sync),
    timings: &mut Vec<(&'static str, u128)>,
) -> Result<Option<LinearImage>> {
    let Some((checkpoint, _, _)) = render_region_checkpoint_with_rasters_timed(
        start,
        region,
        plan,
        base,
        adj,
        rasters,
        None,
        &crate::operators::detail::sharpening_native::NativeDetailRoute::Standard,
        should_abort,
        timings,
    )?
    else {
        return Ok(None);
    };
    let started = std::time::Instant::now();
    let image = checkpoint.to_host().ok_or_else(device_lost)?;
    timings.push(("region_readback", started.elapsed().as_micros()));
    Ok(Some(image))
}

/// Develop the region as in [`render_region_with_rasters_timed`], cropping on
/// the device when available and leaving the result resident for the display
/// tail. This checkpoint covers only `region`; it must never enter a canvas
/// checkpoint cache. Host callers can use the image-returning wrapper.
/// `mask_tone` is the one [`region_support_cancellable`] admitted the plan with.
#[cfg(feature = "gpu")]
#[allow(clippy::too_many_arguments)]
pub fn render_region_checkpoint_with_rasters_timed(
    start: RegionStart<'_>,
    region: crate::frame_context::FrameRegion,
    plan: impl Into<RegionPlan>,
    base: &PreviewBase,
    adj: &DevelopSettings,
    rasters: &dyn crate::operators::masks_semantic::MaskRasterSource,
    mask_tone: Option<&std::sync::Arc<crate::gpu::spatial::ops::masks::MaskToneCapture>>,
    sharpening_route: &crate::operators::detail::sharpening_native::NativeDetailRoute,
    should_abort: &(dyn Fn() -> bool + Sync),
    timings: &mut Vec<(&'static str, u128)>,
) -> Result<Option<TonescaleCheckpointOutput>> {
    let canvas = start.canvas(base);
    let plan = plan.into();
    let Some(region) = region.validated(plan.canvas(canvas)).ok() else {
        return Ok(None);
    };
    let Some(RegionDevelopment {
        output,
        developed,
        spatial,
        tail,
    }) = region_development(&start, region, plan, base, adj)
    else {
        return Ok(None);
    };
    let mut frame = match start.checkpoint() {
        None => {
            let checkpoint = base.image.checkpoint()?;
            match crate::gpu::context::current()
                .and_then(|ctx| checkpoint.crop_on_device(&ctx, developed))
            {
                Some(frame) => CutFrame::from_device(frame),
                None => {
                    let host = base.image.read_host()?;
                    CutFrame::owned(crate::pipeline::region_image(&host, developed))
                }
            }
        }
        Some(checkpoint) => {
            let device_cut = crate::gpu::context::current()
                .and_then(|ctx| checkpoint.crop_on_device(&ctx, developed));
            match device_cut {
                Some(cut) => CutFrame::from_device(cut),
                None => match checkpoint.host() {
                    Some(host) => CutFrame::owned(crate::pipeline::region_image(host, developed)),
                    None => match checkpoint.to_host() {
                        Some(host) => {
                            CutFrame::owned(crate::pipeline::region_image(&host, developed))
                        }
                        None => return Err(device_lost()),
                    },
                },
            }
        }
    };
    if let RegionStart::Base { .. } = start {
        frame = match economic_cut_in(
            frame,
            base,
            adj,
            should_abort,
            timings,
            Some((canvas, developed)),
        )? {
            CutOutcome::Ready(frame) => narrow(frame, developed, spatial, timings)?,
            CutOutcome::Superseded => return Ok(None),
            CutOutcome::DeviceLost => return Err(device_lost()),
        };
    }
    if let RegionStart::Base { dehaze_ambient } | RegionStart::Economic { dehaze_ambient, .. } =
        start
    {
        frame = match spatial_cut_in(
            frame,
            base,
            adj,
            should_abort,
            timings,
            SpatialRun {
                window: Some((canvas, spatial)),
                ambient: dehaze_ambient,
            },
        )? {
            CutOutcome::Ready((frame, _)) => narrow(frame, spatial, tail, timings)?,
            CutOutcome::Superseded => return Ok(None),
            CutOutcome::DeviceLost => return Err(device_lost()),
        };
    }
    // A tier material composes at the window; the native routes run Standard.
    let route = match sharpening_route {
        crate::operators::detail::sharpening_native::NativeDetailRoute::Material(_) => {
            sharpening_route.clone()
        }
        _ => crate::operators::detail::sharpening_native::NativeDetailRoute::Standard,
    };
    let rendered = match tonescale_cut_in(
        frame,
        base,
        adj,
        should_abort,
        rasters,
        &route,
        timings,
        MiddleTailTarget::Complete,
        Some(TailWindow {
            canvas,
            developed: tail,
            output,
        }),
        mapped_mask_tone(mask_tone),
    )? {
        CutOutcome::Ready((frame, _)) => frame,
        CutOutcome::Superseded => return Ok(None),
        CutOutcome::DeviceLost => return Err(device_lost()),
    };
    if should_abort() {
        return Ok(None);
    }
    let cropped = narrow_labelled(rendered, output, region, "region_crop", timings)?;
    let (checkpoint, twin) = finish_tonescale_checkpoint(cropped, adj).ok_or_else(device_lost)?;
    Ok(Some((checkpoint, twin, None)))
}

/// `frame`, developed on `from`, cut to `to` inside it: the rows after a cut
/// read less halo than the cut wrote. The same rectangle passes as it is.
#[cfg(feature = "gpu")]
fn narrow(
    frame: CutFrame,
    from: crate::frame_context::FrameRegion,
    to: crate::frame_context::FrameRegion,
    timings: &mut Vec<(&'static str, u128)>,
) -> Result<CutFrame> {
    narrow_labelled(frame, from, to, "region_narrow", timings)
}

#[cfg(feature = "gpu")]
fn narrow_labelled(
    frame: CutFrame,
    from: crate::frame_context::FrameRegion,
    to: crate::frame_context::FrameRegion,
    label: &'static str,
    timings: &mut Vec<(&'static str, u128)>,
) -> Result<CutFrame> {
    frame.fold_timings(timings);
    if from == to {
        return Ok(frame);
    }
    let started = std::time::Instant::now();
    let checkpoint = frame.into_checkpoint();
    let crop = crate::frame_context::FrameRegion::new(
        to.x0 - from.x0,
        to.y0 - from.y0,
        to.width,
        to.height,
    );
    let cut = match crate::gpu::context::current()
        .and_then(|ctx| checkpoint.crop_on_device(&ctx, crop))
    {
        Some(device) => CutFrame::from_device(device),
        None => {
            let host = checkpoint.read_host().ok_or_else(device_lost)?;
            CutFrame::owned(crate::pipeline::region_image(&host, crop))
        }
    };
    timings.push((label, started.elapsed().as_micros()));
    Ok(cut)
}

struct RenderedTonescaleCheckpoint {
    image: LinearImage,
    local_curves: Option<crate::LocalCurveSelections>,
    #[cfg(feature = "gpu")]
    device_twin: Option<crate::TonescaleDeviceCheckpoint>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum MiddleTailTarget {
    /// The `hsl` row's input: what the colour rows read.
    BeforeColourRows,
    /// The `colorist` row's input.
    BeforeColorist,
    BeforePointColor,
    AfterPointColor,
    BeforeMasks,
    Complete,
}

/// Which frozen source a Point Color sample is measured on: the frame-wide
/// row's input, right after Color Grading, or the one the Masks row consumes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PointColorSeam {
    Frame,
    /// Point Color's output: what the masks' Range selection reads.
    Selection,
    Masks,
}

impl PointColorSeam {
    fn target(self) -> MiddleTailTarget {
        match self {
            Self::Frame => MiddleTailTarget::BeforePointColor,
            Self::Selection => MiddleTailTarget::AfterPointColor,
            Self::Masks => MiddleTailTarget::BeforeMasks,
        }
    }
}

/// What [`render_to_tonescale_preview_checkpoint_timed`] hands back: the
/// checkpoint, its verified device twin when the tail ended on the device, and
/// the mask selections the display seam needs for local curves.
#[cfg(feature = "gpu")]
pub type TonescaleCheckpointOutput = (
    PreviewCheckpoint,
    Option<crate::TonescaleDeviceCheckpoint>,
    Option<crate::LocalCurveSelections>,
);
#[cfg(not(feature = "gpu"))]
pub type TonescaleCheckpointOutput = (PreviewCheckpoint, Option<crate::LocalCurveSelections>);

/// The Tonescale checkpoint from a spatial [`PreviewCheckpoint`]. The input is
/// never written. When the tail ends on the device its frame becomes the twin
/// and the checkpoint holds no host copy: the display tail reads the twin, and
/// a host consumer (a CPU fallback) reads it back on demand. `DeviceLost` = a
/// device-only input or frame vanished; the caller re-runs from the base.
#[allow(clippy::too_many_arguments)]
pub fn render_to_tonescale_preview_checkpoint_timed(
    checkpoint: &PreviewCheckpoint,
    base: &PreviewBase,
    adj: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
    rasters: &dyn crate::operators::masks_semantic::MaskRasterSource,
    sharpening_route: &crate::operators::detail::sharpening_native::NativeDetailRoute,
    timings: &mut Vec<(&'static str, u128)>,
) -> Result<CutOutcome<TonescaleCheckpointOutput>> {
    // Below native, the mask row keeps its local tone statistics with the
    // checkpoint: the first native region of the same edit maps them.
    #[cfg(feature = "gpu")]
    let mask_tone = (!adj.masks.is_empty() && base.detail_scale < 1.0)
        .then(std::sync::Arc::<crate::gpu::spatial::ops::masks::MaskToneCapture>::default);
    let outcome = tonescale_cut_in(
        CutFrame::from_checkpoint(checkpoint),
        base,
        adj,
        should_abort,
        rasters,
        sharpening_route,
        timings,
        MiddleTailTarget::Complete,
        None,
        #[cfg(feature = "gpu")]
        mask_tone.clone().map_or_else(Default::default, |capture| {
            crate::gpu::spatial::ops::masks::ToneReference::Capture(capture)
        }),
    )?;
    Ok(match outcome {
        CutOutcome::Ready((frame, local_curves)) => {
            frame.fold_timings(timings);
            match finish_tonescale_checkpoint(frame, adj) {
                #[cfg(feature = "gpu")]
                Some((checkpoint, twin)) => {
                    CutOutcome::Ready((checkpoint.with_mask_tone(mask_tone), twin, local_curves))
                }
                #[cfg(not(feature = "gpu"))]
                Some(checkpoint) => CutOutcome::Ready((checkpoint, local_curves)),
                None => CutOutcome::DeviceLost,
            }
        }
        CutOutcome::Superseded => CutOutcome::Superseded,
        CutOutcome::DeviceLost => CutOutcome::DeviceLost,
    })
}

/// The Tonescale checkpoint a finished middle tail leaves, with no readback:
/// a device result parks as the twin and the checkpoint shares its slot; host
/// pixels are kept only when they are already current. `None` = the frame was
/// lost, or its device frame could not be parked with no host copy behind it.
#[cfg(feature = "gpu")]
fn finish_tonescale_checkpoint(
    frame: CutFrame,
    adj: &DevelopSettings,
) -> Option<(PreviewCheckpoint, Option<crate::TonescaleDeviceCheckpoint>)> {
    let extent = frame.dimensions();
    let (host, device) = frame.into_current_parts();
    let twin = device.and_then(|device| {
        crate::TonescaleDeviceCheckpoint::park_matching(
            device,
            extent,
            crate::param_hash::tonescale_checkpoint_params_hash(adj),
        )
    });
    let checkpoint = match (host, &twin) {
        (Some(host), twin) => PreviewCheckpoint::from_shared_host(host)
            .with_device_slot(twin.as_ref().map(crate::TonescaleDeviceCheckpoint::slot)),
        (None, Some(twin)) => twin.device_checkpoint(),
        (None, None) => return None,
    };
    Some((checkpoint, twin))
}

#[cfg(not(feature = "gpu"))]
fn finish_tonescale_checkpoint(
    frame: CutFrame,
    _adj: &DevelopSettings,
) -> Option<PreviewCheckpoint> {
    frame.into_host().map(PreviewCheckpoint::from_host)
}

#[allow(clippy::too_many_arguments)]
fn render_to_tonescale_checkpoint_inner(
    checkpoint: LinearImage,
    base: &PreviewBase,
    adj: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
    rasters: &dyn crate::operators::masks_semantic::MaskRasterSource,
    sharpening_route: &crate::operators::detail::sharpening_native::NativeDetailRoute,
    timings: &mut Vec<(&'static str, u128)>,
    capture_device_twin: bool,
    carry: &mut PreviewDeviceCarry,
    target: MiddleTailTarget,
) -> Result<Option<RenderedTonescaleCheckpoint>> {
    run_owned_cut(checkpoint, carry, |frame| {
        Ok(
            match tonescale_cut(
                frame,
                base,
                adj,
                should_abort,
                rasters,
                sharpening_route,
                timings,
                target,
            )? {
                CutOutcome::Ready((frame, local_curves)) => {
                    match finish_tonescale(frame, local_curves, capture_device_twin, adj, timings) {
                        Some(rendered) => CutOutcome::Ready(rendered),
                        None => CutOutcome::DeviceLost,
                    }
                }
                CutOutcome::Superseded => CutOutcome::Superseded,
                CutOutcome::DeviceLost => CutOutcome::DeviceLost,
            },
        )
    })
}

/// Read the finished middle tail back to the host once and keep its device
/// frame as the twin when asked. `None` = the frame was lost before the read.
fn finish_tonescale(
    mut frame: CutFrame,
    local_curves: Option<crate::LocalCurveSelections>,
    #[cfg_attr(not(feature = "gpu"), allow(unused_variables))] capture_device_twin: bool,
    #[cfg_attr(not(feature = "gpu"), allow(unused_variables))] adj: &DevelopSettings,
    timings: &mut Vec<(&'static str, u128)>,
) -> Option<RenderedTonescaleCheckpoint> {
    frame.host_ref()?;
    frame.fold_timings(timings);
    #[cfg(feature = "gpu")]
    {
        let (image, device) = frame.into_host_and_device()?;
        let device_twin = device.filter(|_| capture_device_twin).and_then(|device| {
            crate::TonescaleDeviceCheckpoint::park_matching(
                device,
                (image.width, image.height),
                crate::param_hash::tonescale_checkpoint_params_hash(adj),
            )
        });
        Some(RenderedTonescaleCheckpoint {
            image,
            local_curves,
            device_twin,
        })
    }
    #[cfg(not(feature = "gpu"))]
    Some(RenderedTonescaleCheckpoint {
        image: frame.into_host()?,
        local_curves,
    })
}

#[allow(clippy::too_many_arguments)]
fn tonescale_cut(
    frame: CutFrame,
    base: &PreviewBase,
    adj: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
    rasters: &dyn crate::operators::masks_semantic::MaskRasterSource,
    sharpening_route: &crate::operators::detail::sharpening_native::NativeDetailRoute,
    timings: &mut Vec<(&'static str, u128)>,
    target: MiddleTailTarget,
) -> Result<CutOutcome<(CutFrame, Option<crate::LocalCurveSelections>)>> {
    tonescale_cut_in(
        frame,
        base,
        adj,
        should_abort,
        rasters,
        sharpening_route,
        timings,
        target,
        None,
        #[cfg(feature = "gpu")]
        Default::default(),
    )
}

/// A regional middle tail's buffers: it starts as `developed` of `canvas` and
/// leaves `output` of the canvas its geometry leaves (`developed` itself when
/// the tail has no geometry transition).
#[derive(Clone, Copy)]
struct TailWindow {
    canvas: (u32, u32),
    developed: crate::frame_context::FrameRegion,
    output: crate::frame_context::FrameRegion,
}

/// [`tonescale_cut`] on a regional buffer (`window`): the tail is planned on
/// the canvas, its geometry placed along the runs and the rows that place
/// pixels at canvas coordinates read the window of the canvas they run on.
/// Across a geometry transition or retouch spots every engaged row must run
/// on the device: the CPU rows read one frame context, which describes
/// neither a second canvas nor a spot's remote source, so the run gives the
/// request back (`Superseded`). `None` = the buffer is the
/// whole canvas.
#[allow(clippy::too_many_arguments)]
fn tonescale_cut_in(
    mut frame: CutFrame,
    base: &PreviewBase,
    adj: &DevelopSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
    rasters: &dyn crate::operators::masks_semantic::MaskRasterSource,
    sharpening_route: &crate::operators::detail::sharpening_native::NativeDetailRoute,
    timings: &mut Vec<(&'static str, u128)>,
    target: MiddleTailTarget,
    window: Option<TailWindow>,
    #[cfg(feature = "gpu")] mask_tone: crate::gpu::spatial::ops::masks::ToneReference,
) -> Result<CutOutcome<(CutFrame, Option<crate::LocalCurveSelections>)>> {
    // Exit-clean junction check (between operators only).
    macro_rules! ck {
        () => {
            if should_abort() {
                return Ok(CutOutcome::Superseded);
            }
        };
    }
    macro_rules! host {
        () => {
            match frame.host_mut() {
                Some(image) => image,
                None => return Ok(CutOutcome::DeviceLost),
            }
        };
    }

    if !device_path_available() {
        host!();
    }
    let (width, height) = frame.dimensions();
    let local_curve_capture = std::sync::Arc::new(crate::operators::curve::local::Capture::new(
        &adj.masks,
        width,
        height,
        Some(base.native),
    ));
    ck!();
    // Resolution-aware detail-operator scale (late capture-sharpen + USM in this
    // half), cached on the base — mirrors `pipeline::render_with`.
    let detail_scale = detail::DetailScale::from_factor(base.detail_scale);
    #[cfg(feature = "gpu")]
    let (mut middle_runs, middle_breaks) = {
        // A regional buffer plans its geometry on the canvas.
        let (width, height) = window.map_or((width, height), |window| window.canvas);
        let geometry = crate::gpu::spatial::chain::GeometryCtx {
            exif_orientation: base.orientation_for(&adj.transform),
            width,
            height,
            native: Some(base.native),
        };
        if target == MiddleTailTarget::BeforeMasks {
            crate::gpu::spatial::chain::plan_middle_tail_before_masks(
                adj,
                base.detail_scale,
                geometry,
            )
        } else if target == MiddleTailTarget::BeforeColourRows {
            crate::gpu::spatial::chain::plan_middle_tail_before_colour_rows(
                adj,
                base.detail_scale,
                geometry,
            )
        } else if target == MiddleTailTarget::BeforeColorist {
            crate::gpu::spatial::chain::plan_middle_tail_before_colorist(
                adj,
                base.detail_scale,
                geometry,
            )
        } else if target == MiddleTailTarget::BeforePointColor {
            crate::gpu::spatial::chain::plan_middle_tail_before_point_color(
                adj,
                base.detail_scale,
                geometry,
            )
        } else if target == MiddleTailTarget::AfterPointColor {
            crate::gpu::spatial::chain::plan_middle_tail_after_point_color(
                adj,
                base.detail_scale,
                geometry,
            )
        } else {
            crate::gpu::spatial::chain::plan_middle_tail_with_sharpening(
                adj,
                base.detail_scale,
                sharpening_route.clone(),
                geometry,
            )
        }
        .into_parts()
    };
    // A regional tail across the geometry or the retouch spots keeps every
    // engaged row on the device (see above).
    #[cfg(feature = "gpu")]
    let device_only = window.is_some() && crate::gpu::spatial::chain::has_region_maps(&middle_runs);
    #[cfg(not(feature = "gpu"))]
    let device_only = false;
    #[cfg(feature = "gpu")]
    if let Some(window) = window
        && crate::gpu::spatial::chain::place_region(
            &mut middle_runs,
            window.canvas,
            window.developed,
            window.output,
        )
        .is_none()
    {
        redlnx_common::trace_event!(
            "regional_middle_tail_geometry",
            "msg=\"regional middle-tail geometry cannot be placed; the whole frame keeps it\""
        );
        return Ok(CutOutcome::Superseded);
    }
    #[cfg(feature = "gpu")]
    for run in &mut middle_runs {
        run.bind_mask_rasters(rasters);
        run.bind_local_curves(
            local_curve_capture
                .is_active()
                .then_some(local_curve_capture.clone()),
        );
        run.bind_mask_tone(&mask_tone);
    }
    #[cfg(feature = "gpu")]
    let mut middle_chains = crate::gpu::spatial::chain::PlannedChains::new(
        middle_runs,
        crate::gpu::spatial::chain::ResidentLifetime::Caller,
    );
    #[cfg(feature = "gpu")]
    macro_rules! advance {
        ($op:expr) => {
            match middle_chains.advance_frame($op, &mut frame, should_abort) {
                Some(covered) => covered,
                None if frame.is_lost() => return Ok(CutOutcome::DeviceLost),
                None => return Ok(CutOutcome::Superseded),
            }
        };
    }
    // The tone curve runs in `render_tonescale_tail` (display-referred, after
    // the CAM ODT), so a curve drag reuses this checkpoint.
    ck!();
    // Contrast and the H/S/W/B levers belong to the tail as well.
    ck!();
    // MiddleTail rows from `OPERATOR_CHAIN` (contrast_eq → … → vignette), same
    // rows and order as `render_core`; ck!() per iteration.
    let cancel_probe = crate::op_table::CancelProbe::new(should_abort);
    let lens_profile = base.resolved_lens_profile(adj);
    let selection_colours = crate::operators::masks::SelectionColours::default();
    let op_ctx = crate::op_table::OpCtx {
        demosaic_sharpen: base.demosaic_sharpen,
        adj,
        detail_scale,
        output_scale: detail_scale,
        frame: window
            .and_then(|window| {
                crate::frame_context::FrameContext::full_frame(Some(base.native), window.canvas)
                    .with_region(window.developed)
                    .ok()
            })
            .filter(|frame| frame.extent() == (width, height))
            .unwrap_or_else(|| {
                crate::frame_context::FrameContext::full_frame(Some(base.native), (width, height))
            }),
        iso: base.iso,
        sensor_to_buffer: base.sensor_to_buffer,
        camera_make: base.camera_make.as_deref(),
        camera_model: base.camera_model.as_deref(),
        as_shot_cct: base.as_shot_cct,
        as_shot_tint: base.as_shot_tint,
        capture_white: base.capture_white,
        camera_hue_sat: base.camera_hue_sat.as_ref(),
        exif_orientation: base.orientation_for(&adj.transform),
        lens_profile: lens_profile.as_ref(),
        // The row belongs to the Economic cut, which this checkpoint starts
        // after.
        starved_chroma: None,
        rasters,
        cancel_probe: Some(&cancel_probe),
        local_curves: local_curve_capture
            .is_active()
            .then_some(local_curve_capture.clone()),
        selection_colours: (target == MiddleTailTarget::Complete
            && crate::op_table::keeps_selection_colours(adj))
        .then_some(&selection_colours),
    };
    // A truncated tail ends before the named row, as the device plan does.
    let first_left_out = match target {
        MiddleTailTarget::BeforeColourRows => Some("hsl"),
        MiddleTailTarget::BeforeColorist => Some("colorist"),
        MiddleTailTarget::BeforePointColor => Some("point_color"),
        MiddleTailTarget::AfterPointColor => Some("film_sim"),
        MiddleTailTarget::BeforeMasks => Some("masks"),
        MiddleTailTarget::Complete => None,
    };
    for index in crate::op_table::op_range("contrast_eq", "vignette")
        .take_while(|&index| Some(crate::op_table::OPERATOR_CHAIN[index].name) != first_left_out)
    {
        ck!();
        let op = &crate::op_table::OPERATOR_CHAIN[index];
        #[cfg(feature = "gpu")]
        {
            let chain_row = crate::export_chain::chain_row(op.name);
            if let Some((kind, timing_row)) = chain_row {
                let covered = timed!(timings, timing_row, advance!(kind));
                if covered {
                    continue;
                }
            }
            // Off the plain host path a row the device plan did not engage is
            // skipped: a ported row the planner neither planned nor broke on
            // is the identity by its contract, and a row with no device port
            // only when the table vouches for it. A device-only regional run
            // skips it even on a host crop and gives back any engaged row left
            // to the CPU.
            if (device_only || !frame.host_only()) && !middle_breaks.contains(&op.name) {
                let identity = match chain_row {
                    Some((kind, _)) => !middle_chains.plans(kind),
                    None => crate::op_table::rows_are_identity(op.name, op.name, adj),
                };
                if identity {
                    continue;
                }
            }
            if device_only {
                redlnx_common::trace_event!("regional_middle_tail_row", "row={}", op.name);
                return Ok(CutOutcome::Superseded);
            }
        }
        if op.name == "sharpening"
            && !matches!(
                sharpening_route,
                crate::operators::detail::sharpening_native::NativeDetailRoute::Standard
            )
        {
            let params = crate::op_table::sharpening_params(adj);
            let completed = timed!(
                timings,
                op.name,
                crate::operators::detail::sharpening::apply_scaled_cancellable_with_route(
                    host!(),
                    &params,
                    detail_scale,
                    sharpening_route,
                    should_abort,
                )
            );
            if !completed {
                return Ok(CutOutcome::Superseded);
            }
            continue;
        }
        timed!(
            timings,
            op.name,
            crate::op_table::apply_op(index, host!(), &op_ctx)
        );
    }
    #[cfg(feature = "gpu")]
    middle_chains.timings().fold_into(timings);
    if target == MiddleTailTarget::Complete {
        local_curve_capture.apply_geometry(
            base.orientation_for(&adj.transform),
            &adj.transform,
            detail_scale,
        )?;
    }
    // ── Tonescale checkpoint boundary ─────────────────────────────────────
    Ok(CutOutcome::Ready((frame, local_curve_capture.snapshot())))
}

/// Interactive arm of the CAM/ODT display transform: the same routing helper
/// and kernel as the export tail (`export_chain::ExportChains::cam_odt`). The
/// preview closes on `odt`, the monitor profile from
/// `pipeline::preview_display_target`; the export on the requested profile.
///
/// Entered from the cached CPU checkpoint; the device-checkpoint route closes
/// through `pipeline::render_display_terminal_from_tonescale_checkpoint`.
///
/// `false` = the caller runs its CPU row on an untouched buffer (`apply_linear`
/// writes the image only from the final readback). The split rides back with
/// the flag: this arm and `tone_log`'s are the only GPU work of a
/// `tonescale-hit`.
#[cfg(feature = "gpu")]
fn cam_odt_gpu_arm(
    image: &mut LinearImage,
    curve: &colour::tone_curve_lut::UnifiedToneCurve,
    chroma_scales: Option<&[f32]>,
    odt: crate::color::OutputProfile,
) -> (bool, crate::gpu::spatial::chain::ChainTimings) {
    let (covered, timings, _) =
        crate::gpu::spatial::chain::try_apply_cam_odt(image, curve, chroma_scales, odt);
    (covered, timings)
}

#[cfg(feature = "gpu")]
#[allow(clippy::too_many_arguments)]
fn tone_log_gpu_arm(
    image: &mut LinearImage,
    adj: &DevelopSettings,
    curve: &colour::tone_curve_lut::UnifiedToneCurve,
    chroma_scale: colour::chroma_lever::ChromaScaleParams,
    tables: &curve::DisplayCurveTables,
    odt: crate::color::OutputProfile,
    local_curves: Option<&crate::LocalCurveSelections>,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<(bool, crate::gpu::spatial::chain::ChainTimings)> {
    use crate::gpu::spatial::chain::{ChainTimings, PlannedChains, ResidentLifetime};

    // Carry the profile and user curves in the same resident display run.
    let run = crate::gpu::spatial::chain::plan_display_tail(
        crate::gpu::spatial::tone_log_gpu::ToneLogParams::from_adjustments(adj),
        curve,
        chroma_scale,
        tables,
        &crate::operators::effect::display_looks::looks(adj),
        odt,
        local_curves,
    );
    let Some(first) = run.kinds().first().copied() else {
        return Some((false, ChainTimings::default()));
    };
    let mut chain = PlannedChains::new(vec![run], ResidentLifetime::Run);
    let covered = chain.advance_cancellable(first, image, should_abort)?;
    Some((covered, chain.timings()))
}

/// The tonescale tail: the scene-referred tone levers (`tone_log`, a spatial
/// EIGF-masked gain, so not LUT-bakeable) + the CAM ODT tonescale. In place.
/// Only the tone and scene-chroma levers read it, so their drags rebuild just
/// this on the cached tonescale checkpoint. Must stay a bit-exact mirror of
/// `pipeline::render_core`'s tail.
pub fn render_tonescale_tail(image: &mut LinearImage, adj: &DevelopSettings) {
    render_tonescale_tail_timed(image, adj, &mut Vec::new());
}

/// Model/picker input: the neutral develop's display-referred sRGB8.
///
/// The segmentation, depth and upright models were validated on
/// display-referred renders, not scene light; a bare sRGB OETF on the
/// scene-linear Rec.2020 base gives them the wrong primaries and an untone-mapped
/// highlight response. So this runs the neutral tonescale tail (default
/// adjustments: no grade, no masks, no monitor CM) and then encodes sRGB.
///
/// A `rendered_source` base (JPEG, TIFF, HEIF) takes its develop's tail
/// (`nonraw::bind_source_adjustments`): a second scene-referred shoulder greys
/// a JPEG's sky enough for the sky model to reject it. A film negative goes in
/// as its positive.
pub fn neutral_model_input_srgb8(
    image: &LinearImage,
    rendered_source: bool,
    film_negative: &redlnx_common::FilmNegativeSettings,
) -> image::RgbImage {
    let mut display = image.clone();
    // The models' input stays on RedLnx Standard: `default()` names the
    // imported generic profile, whose base is Standard Compatible.
    let neutral = DevelopSettings {
        camera_profile: redlnx_common::CameraProfile::CanonStandard,
        film_negative: *film_negative,
        ..DevelopSettings::default()
    };
    let adjustments = crate::nonraw::bind_source_adjustments(&neutral, rendered_source);
    film_negative::apply(&mut display, &adjustments.film_negative);
    render_tonescale_tail(&mut display, &adjustments);
    crate::pipeline::to_srgb_u8(&display)
}

/// [`render_tonescale_tail`] filling the per-operator wall-time sink: the whole
/// cost of a tone or scene-chroma drag, shown on the `tonescale-hit` tier.
pub fn render_tonescale_tail_timed(
    image: &mut LinearImage,
    adj: &DevelopSettings,
    timings: &mut Vec<(&'static str, u128)>,
) {
    let _ = render_tonescale_tail_timed_cancellable(image, adj, timings, &|| false);
}

pub fn render_tonescale_tail_timed_cancellable(
    image: &mut LinearImage,
    adj: &DevelopSettings,
    timings: &mut Vec<(&'static str, u128)>,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> bool {
    render_tonescale_tail_with_local_curves_timed_cancellable(
        image,
        adj,
        crate::color::OutputProfile::Srgb,
        None,
        timings,
        should_abort,
    )
}

pub fn render_tonescale_tail_with_local_curves_timed_cancellable(
    image: &mut LinearImage,
    adj: &DevelopSettings,
    odt: crate::color::OutputProfile,
    local_curves: Option<&crate::LocalCurveSelections>,
    timings: &mut Vec<(&'static str, u128)>,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> bool {
    if should_abort() {
        return false;
    }
    let local_curves = local_curves.filter(|stack| curve::local::engages(image, stack));
    let chroma_params = chroma_scale_params(adj);
    let curve = colour::tone_curve_lut::UnifiedToneCurve::build(&tone_curve_params(adj), true)
        .with_rendered_source(adj.rendered_source);
    #[cfg(feature = "gpu")]
    let mut tables = curve::display_curve_tables(
        colour::camera_profile::baseline_from_profile(&adj.camera_profile),
        &curve::settings_for_treatment(adj),
    );
    #[cfg(feature = "gpu")]
    {
        tables.dcp = adj.dcp_look.clone();
    }
    #[cfg(feature = "gpu")]
    let gpu_display = timed!(
        timings,
        "tonelog_gpu",
        tone_log_gpu_arm(
            image,
            adj,
            &curve,
            chroma_params,
            &tables,
            odt,
            local_curves,
            should_abort,
        )
    );
    #[cfg(feature = "gpu")]
    let Some((display_run_covered, mut display_split)) = gpu_display else {
        return false;
    };
    #[cfg(not(feature = "gpu"))]
    let display_run_covered = false;
    let chroma_scales = if display_run_covered {
        None
    } else {
        if should_abort() {
            return false;
        }
        timed!(
            timings,
            "chroma_scale_map",
            colour::chroma_lever::scale_map(image, &chroma_params)
        )
    };
    if !display_run_covered {
        let completed = timed!(
            timings,
            "tonelog",
            colour::tone_log::apply_cancellable(
                image,
                adj.highlights as f32 / 100.0,
                adj.shadows as f32 / 100.0,
                crate::pipeline::scene_whites(adj),
                adj.blacks as f32 / 100.0,
                adj.exposure,
                should_abort,
            )
        );
        if !completed {
            return false;
        }
    }
    let chroma_slice = chroma_scales.as_deref();
    #[cfg(feature = "gpu")]
    let cam_odt_gpu_done = display_run_covered || {
        let (covered, split) = timed!(
            timings,
            "cam_odt_unified_gpu",
            cam_odt_gpu_arm(image, &curve, chroma_slice, odt)
        );
        display_split.accumulate(split);
        covered
    };
    #[cfg(feature = "gpu")]
    display_split.fold_into(timings);
    #[cfg(not(feature = "gpu"))]
    let cam_odt_gpu_done = false;
    if !cam_odt_gpu_done {
        if should_abort() {
            return false;
        }
        timed!(
            timings,
            "cam_odt_unified",
            apply_cam_odt_cpu(image, &curve, chroma_slice, odt)
        );
    }
    if should_abort() {
        return false;
    }
    if !display_run_covered {
        apply_display_referred_rows(image, adj, odt, local_curves, timings);
    }
    !should_abort()
}

/// The CPU CAM Output Transform of the preview tail: per-pixel on the buffer as
/// it stands after ToneLog, with the chroma scales the tail resolved on the
/// stage input. Shared by the full-frame tail and the regional arm (which
/// reaches it with region-sliced scales), so the two cannot drift.
fn apply_cam_odt_cpu(
    image: &mut LinearImage,
    curve: &colour::tone_curve_lut::UnifiedToneCurve,
    chroma_slice: Option<&[f32]>,
    odt: crate::color::OutputProfile,
) {
    colour::cam_odt::process_cam_odt_unified_linear_for_profile(
        &mut image.pixels,
        image.width as usize,
        curve,
        chroma_slice,
        odt,
    );
}

/// The display-referred rows after the ODT, shared by the full-frame tail and
/// the regional arm: DCP look, profile baseline + user curves (point, then
/// 4-zone parametric), local curves, on the ODT's display-linear [0,1] output
/// in `odt`, as in `pipeline::render_core`. `preserve_headroom` false: no
/// values >1 at this seam.
fn apply_display_referred_rows(
    image: &mut LinearImage,
    adj: &DevelopSettings,
    odt: crate::color::OutputProfile,
    local_curves: Option<&crate::LocalCurveSelections>,
    timings: &mut Vec<(&'static str, u128)>,
) {
    if let Some(look) = &adj.dcp_look {
        crate::operators::dcp::apply_render_look(image, look, odt);
    }
    curve::apply_display_curves(
        image,
        colour::camera_profile::baseline_from_profile(&adj.camera_profile),
        &crate::operators::curve::settings_for_treatment(adj),
        odt,
        local_curves,
        timings,
    );
    for look in crate::operators::effect::display_looks::looks(adj) {
        crate::operators::lut3d::apply_3d_lut_weighted(image, &look.lut, look.weight);
    }
}

/// Run the display-referred tail on `region` of `canvas` alone.
///
/// `canvas` is the full-frame tonescale checkpoint. The global analyses the tail
/// depends on (ToneLog EIGF EV map and frame anchor, chroma scale map) are
/// resolved on the full canvas and sliced with the buffer: re-running them on
/// the region would develop a different photograph. Only the per-pixel stages
/// run on the region. Returns a region-sized buffer.
///
/// `None` = the caller keeps the full-frame route: the region does not fit the
/// canvas or is the whole canvas, a local-curve carrier is engaged (its weight
/// maps have no regional form), or the run was cancelled (a partial region is
/// never published).
///
/// Host arm; the device arm is `pipeline::render_display_terminal_region_resolved`.
pub fn render_tonescale_tail_region_with_local_curves_timed_cancellable(
    canvas: &LinearImage,
    region: crate::frame_context::FrameRegion,
    adj: &DevelopSettings,
    local_curves: Option<&crate::LocalCurveSelections>,
    timings: &mut Vec<(&'static str, u128)>,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<LinearImage> {
    if !region_tail_eligible(canvas, region, local_curves) {
        return None;
    }
    let analysis = timed!(
        timings,
        "region_analysis",
        crate::pipeline::resolve_region_analysis(canvas, adj, should_abort)
    )?;
    render_tonescale_tail_region_resolved_timed_cancellable(
        canvas,
        region,
        adj,
        &analysis,
        crate::color::OutputProfile::Srgb,
        local_curves,
        timings,
        should_abort,
    )
}

/// [`render_tonescale_tail_region_with_local_curves_timed_cancellable`] with the
/// full-canvas analysis already resolved by the caller: a pan of the same
/// canvas reuses it and pays only the region's per-pixel work. The analysis
/// must serve this edit and come from the host reference — a device-resolved
/// one would make the region the crop of a different full-frame route.
#[allow(clippy::too_many_arguments)]
pub fn render_tonescale_tail_region_resolved_timed_cancellable(
    canvas: &LinearImage,
    region: crate::frame_context::FrameRegion,
    adj: &DevelopSettings,
    analysis: &crate::pipeline::RegionAnalysis,
    odt: crate::color::OutputProfile,
    local_curves: Option<&crate::LocalCurveSelections>,
    timings: &mut Vec<(&'static str, u128)>,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<LinearImage> {
    if !region_tail_eligible(canvas, region, local_curves) || !analysis.serves(canvas, adj) {
        return None;
    }
    let (ev_map, chroma_scales) = analysis.host_planes()?;
    let canvas_extent = (canvas.width, canvas.height);
    let region = region.validated(canvas_extent).ok()?;
    if should_abort() {
        return None;
    }

    let mut image = crate::pipeline::region_image(canvas, region);
    if !ev_map.is_empty() {
        let regional = colour::tone_log::ToneLogAnalysis {
            ev_map: crate::pipeline::region_map(ev_map, canvas.width, region),
            anchor: analysis.anchor,
        };
        let completed = timed!(
            timings,
            "tonelog",
            colour::tone_log::apply_analysis_cancellable(
                &mut image,
                &regional,
                adj.highlights as f32 / 100.0,
                adj.shadows as f32 / 100.0,
                crate::pipeline::scene_whites(adj),
                adj.blacks as f32 / 100.0,
                adj.exposure,
                should_abort,
            )
        );
        if !completed {
            return None;
        }
    }
    if should_abort() {
        return None;
    }
    let curve = colour::tone_curve_lut::UnifiedToneCurve::build(&tone_curve_params(adj), true)
        .with_rendered_source(adj.rendered_source);
    let chroma_slice =
        chroma_scales.map(|scales| crate::pipeline::region_map(scales, canvas.width, region));
    timed!(
        timings,
        "cam_odt_unified",
        apply_cam_odt_cpu(&mut image, &curve, chroma_slice.as_deref(), odt)
    );
    if should_abort() {
        return None;
    }
    apply_display_referred_rows(&mut image, adj, odt, None, timings);
    if should_abort() {
        return None;
    }
    Some(image)
}

/// The cheap refusals shared by both regional host entries: a rectangle that
/// does not fit (or is the whole canvas) and an engaged local-curve carrier.
fn region_tail_eligible(
    canvas: &LinearImage,
    region: crate::frame_context::FrameRegion,
    local_curves: Option<&crate::LocalCurveSelections>,
) -> bool {
    let canvas_extent = (canvas.width, canvas.height);
    let Ok(region) = region.validated(canvas_extent) else {
        return false;
    };
    if region.is_full_canvas(canvas_extent) {
        return false;
    }
    !local_curves.is_some_and(|stack| curve::local::engages(canvas, stack))
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)] // test fixtures build config structs field-by-field
#[path = "preview_tests.rs"]
mod tests;
