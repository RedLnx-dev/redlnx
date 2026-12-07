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
// Product router for RawNIND's joint Bayer denoise+demosaic model. Admission
// is explicit because mutations on rawler's scaled CFA cannot be replayed on
// the preserved training-domain codes; auto falls back to the linear engine.

mod geometry;
#[cfg(feature = "ai-denoise")]
mod inference;

use std::fmt;

use redlnx_core::RawLinearFrame;

#[cfg(feature = "ai-denoise")]
use crate::denoise_plane;
use crate::denoise_plane::DenoisePlaneStore;
use crate::nr_execution::{NrExecutionPlan, NrVariantPolicy};
use crate::operators::highlights::HighlightOutcome;
use crate::pipeline::LinearImage;

pub use geometry::{
    CHANNELS, CORE, OVERLAP, PACKER_VERSION, PADDING_POLICY, PLANE_TILE, SENSOR_TILE, TileOrigin,
    apply_global_match_gain, pack_tile, tile_origins,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestedVariant {
    Auto,
    Linear,
    Bayer,
}

impl RequestedVariant {
    fn from_plan(plan: Option<&NrExecutionPlan>) -> Self {
        match plan.map(|plan| plan.variant) {
            None | Some(NrVariantPolicy::Auto) => Self::Auto,
            Some(NrVariantPolicy::Linear) => Self::Linear,
            Some(NrVariantPolicy::Bayer) => Self::Bayer,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Linear => "linear",
            Self::Bayer => "bayer",
        }
    }
}

/// Whether an already-requested non-zero render should enrich its RAW decode.
pub fn source_requested(strength: f32, plan: Option<&NrExecutionPlan>) -> bool {
    if strength <= 0.0 || !cfg!(feature = "ai-denoise") {
        return false;
    }
    !matches!(RequestedVariant::from_plan(plan), RequestedVariant::Linear)
}

#[derive(Clone, Copy, Debug)]
pub struct AdmissionFacts {
    pub dng_list2_work: bool,
    pub raw_auto_ca: bool,
    pub highlights: HighlightOutcome,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotEligibleReason {
    RequestedLinear,
    FeatureUnavailable,
    ModelUnavailable,
    SourceUnavailable,
    ComponentsPerPixel { actual: usize },
    UnsupportedCfa,
    SourceGeometry,
    DngList2,
    RawAutoCa,
    HighlightP0 { clipped: usize },
}

impl NotEligibleReason {
    pub fn code(&self) -> &'static str {
        match self {
            Self::RequestedLinear => "requested-linear",
            Self::FeatureUnavailable => "feature-unavailable",
            Self::ModelUnavailable => "bayer-model-unavailable",
            Self::SourceUnavailable => "bayer-source-unavailable",
            Self::ComponentsPerPixel { .. } => "cpp-not-one",
            Self::UnsupportedCfa => "cfa-not-rgb-2x2",
            Self::SourceGeometry => "source-geometry-invalid",
            Self::DngList2 => "dng-list2-pixel-work",
            Self::RawAutoCa => "raw-auto-ca-active",
            Self::HighlightP0 { .. } => "highlight-p0-changed",
        }
    }
}

impl fmt::Display for NotEligibleReason {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ComponentsPerPixel { actual } => {
                write!(formatter, "{} (cpp={actual})", self.code())
            }
            Self::HighlightP0 { clipped } => {
                write!(formatter, "{} (clipped={clipped})", self.code())
            }
            _ => formatter.write_str(self.code()),
        }
    }
}

pub enum ApplyResult {
    FinalLinear {
        requested: RequestedVariant,
        reason: NotEligibleReason,
    },
    ProvisionalLinearNeedsBayer,
    FinalBayer {
        key: String,
        provider: String,
        reused: bool,
        session_reused: bool,
        tier_reused: bool,
        /// Fresh inference output awaiting deferred persistence; `None` on
        /// every reuse path (the collateral file already holds this plane).
        pending_collateral: Option<std::sync::Arc<crate::denoise_plane::PendingDenoiseCollateral>>,
    },
}

/// Whether this render may create/read a Bayer model plane or may only reuse
/// an exact in-memory tier. Interactive frames are reuse-only: a decoded RAW
/// source is readiness for the typed refine, never permission to pull native
/// ONNX/JXL work back in front of a gesture.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BayerExecutionMode {
    ProduceOrReuse,
    ReuseOnly,
}

/// Causal state carried by a cached preview base. The app arms a Bayer refine
/// from `Pending`, including after a refine was cancelled after source decode;
/// admission-negative linear frames are `NotNeeded` and cannot loop.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BayerRefineStatus {
    NotNeeded,
    Pending,
    Final,
}

#[cfg(any(test, feature = "ai-denoise"))]
fn reuse_only_miss(execution: BayerExecutionMode) -> Option<ApplyResult> {
    (execution == BayerExecutionMode::ReuseOnly).then_some(ApplyResult::ProvisionalLinearNeedsBayer)
}

impl ApplyResult {
    pub fn applied(&self) -> bool {
        matches!(self, Self::FinalBayer { .. })
    }

    pub fn needs_bayer_refine(&self) -> bool {
        matches!(self, Self::ProvisionalLinearNeedsBayer)
    }

    pub fn refine_status(&self) -> BayerRefineStatus {
        match self {
            Self::ProvisionalLinearNeedsBayer => BayerRefineStatus::Pending,
            Self::FinalBayer { .. } => BayerRefineStatus::Final,
            Self::FinalLinear { .. } => BayerRefineStatus::NotNeeded,
        }
    }

    pub fn final_provider(&self) -> Option<&str> {
        match self {
            Self::FinalBayer { provider, .. } => Some(provider),
            _ => None,
        }
    }

    pub fn session_reused(&self) -> bool {
        matches!(
            self,
            Self::FinalBayer {
                session_reused: true,
                ..
            }
        )
    }

    /// The fresh inference output awaiting deferred persistence, if any.
    pub fn pending_collateral(
        &self,
    ) -> Option<&std::sync::Arc<crate::denoise_plane::PendingDenoiseCollateral>> {
        match self {
            Self::FinalBayer {
                pending_collateral, ..
            } => pending_collateral.as_ref(),
            _ => None,
        }
    }

    pub fn plane_reused(&self) -> bool {
        matches!(self, Self::FinalBayer { reused: true, .. })
    }

    pub fn tier_reused(&self) -> bool {
        matches!(
            self,
            Self::FinalBayer {
                tier_reused: true,
                ..
            }
        )
    }

    pub fn trace_linear(&self, provider: &str) {
        let (requested, reason, provisional) = match self {
            Self::FinalLinear { requested, reason } => (*requested, reason.code(), false),
            Self::ProvisionalLinearNeedsBayer => (
                RequestedVariant::Auto,
                NotEligibleReason::SourceUnavailable.code(),
                true,
            ),
            Self::FinalBayer { .. } => return,
        };
        redlnx_common::trace_event!(
            "ai_denoise_route",
            "requested={} selected={} provider={} fallback_reason={} provisional={} tiles={} pack_ms={} inference_ms={} stitch_ms={} gain_ms={}",
            requested.as_str(),
            "linear",
            provider,
            reason,
            provisional,
            0,
            0,
            0,
            0,
            0
        );
    }
}

#[allow(clippy::too_many_arguments)] // one route seam: admission, plan, mode and cancellation stay explicit
pub fn apply_with_strength(
    classic: &mut LinearImage,
    frame: &RawLinearFrame,
    strength: f32,
    facts: AdmissionFacts,
    plane: Option<&DenoisePlaneStore>,
    plan: Option<&NrExecutionPlan>,
    execution: BayerExecutionMode,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> crate::Result<ApplyResult> {
    #[cfg(not(feature = "ai-denoise"))]
    let _ = (classic, plane, execution, should_abort);
    let strength = strength.clamp(0.0, 1.0);
    if strength == 0.0 {
        return Ok(ApplyResult::FinalLinear {
            requested: RequestedVariant::Linear,
            reason: NotEligibleReason::RequestedLinear,
        });
    }
    let requested = RequestedVariant::from_plan(plan);
    if requested == RequestedVariant::Linear {
        return Ok(ApplyResult::FinalLinear {
            requested,
            reason: NotEligibleReason::RequestedLinear,
        });
    }
    if !cfg!(feature = "ai-denoise") {
        return reject_or_fallback(requested, NotEligibleReason::FeatureUnavailable);
    }
    let reason = admission_reason(frame, facts);
    if let Some(reason) = reason {
        return reject_or_fallback(requested, reason);
    }

    #[cfg(not(feature = "ai-denoise"))]
    {
        reject_or_fallback(requested, NotEligibleReason::FeatureUnavailable)
    }
    #[cfg(feature = "ai-denoise")]
    {
        let Some(plan) = plan else {
            return reject_or_fallback(requested, NotEligibleReason::ModelUnavailable);
        };
        apply_enabled(
            classic,
            frame,
            strength,
            requested,
            plane,
            plan,
            execution,
            should_abort,
        )
    }
}

fn admission_reason(frame: &RawLinearFrame, facts: AdmissionFacts) -> Option<NotEligibleReason> {
    if frame.cpp() != 1 {
        return Some(NotEligibleReason::ComponentsPerPixel {
            actual: frame.cpp(),
        });
    }
    let Some(cfa) = frame.cfa() else {
        return Some(NotEligibleReason::UnsupportedCfa);
    };
    if cfa.width != 2 || cfa.height != 2 || !cfa.is_rgb() {
        return Some(NotEligibleReason::UnsupportedCfa);
    }
    if facts.dng_list2_work {
        return Some(NotEligibleReason::DngList2);
    }
    if facts.raw_auto_ca {
        return Some(NotEligibleReason::RawAutoCa);
    }
    // The model's source carries no highlight reconstruction: clipped areas
    // would come out with a colour cast.
    if facts.highlights.changed || facts.highlights.clipped != 0 {
        return Some(NotEligibleReason::HighlightP0 {
            clipped: facts.highlights.clipped,
        });
    }
    let Some(source) = frame.bayer_model_source() else {
        return Some(NotEligibleReason::SourceUnavailable);
    };
    if source.width() != frame.width
        || source.height() != frame.height
        || source.cfa().as_str() != frame.cfa_pattern.as_deref().unwrap_or_default()
        || geometry::validate_source(source).is_err()
    {
        return Some(NotEligibleReason::SourceGeometry);
    }
    None
}

fn reject_or_fallback(
    requested: RequestedVariant,
    reason: NotEligibleReason,
) -> crate::Result<ApplyResult> {
    if requested == RequestedVariant::Bayer {
        Err(crate::RenderError::AiDenoise(format!(
            "Bayer denoise is not eligible: {reason}"
        )))
    } else {
        if reason == NotEligibleReason::SourceUnavailable && requested == RequestedVariant::Auto {
            Ok(ApplyResult::ProvisionalLinearNeedsBayer)
        } else {
            Ok(ApplyResult::FinalLinear { requested, reason })
        }
    }
}

#[cfg(feature = "ai-denoise")]
#[allow(clippy::too_many_arguments)] // mirrors the public route after variant resolution
fn apply_enabled(
    classic: &mut LinearImage,
    frame: &RawLinearFrame,
    strength: f32,
    requested: RequestedVariant,
    plane: Option<&DenoisePlaneStore>,
    plan: &NrExecutionPlan,
    execution: BayerExecutionMode,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> crate::Result<ApplyResult> {
    let model_path = match plan.models.bayer.as_deref().filter(|path| path.is_file()) {
        Some(path) => path,
        None => return reject_or_fallback(requested, NotEligibleReason::ModelUnavailable),
    };
    let model_sha256 =
        inference::verified_model_sha256(model_path).map_err(crate::RenderError::AiDenoise)?;
    let source = frame
        .bayer_model_source()
        .expect("admission verified Bayer source");
    let key = denoise_plane::bayer_plane_key(
        &model_sha256,
        source,
        SENSOR_TILE,
        OVERLAP,
        PACKER_VERSION,
        PADDING_POLICY,
    );
    let max_dim = classic.width.max(classic.height);
    if let Some(store) = plane
        && let Some(cached) = store.memory_get(&key, max_dim)
    {
        let mut cached = (*cached).clone();
        blend(classic, &mut cached, strength)?;
        *classic = cached;
        store.report(denoise_plane::DenoisePlaneOutcome {
            key: key.clone(),
            width: classic.width,
            height: classic.height,
            bytes: std::mem::size_of_val(classic.pixels.as_slice()) as u64,
            codec: store.codec(),
            encode_micros: 0,
            decode_micros: 0,
            reused: true,
        });
        return Ok(ApplyResult::FinalBayer {
            key,
            provider: "not-run".to_string(),
            reused: true,
            session_reused: false,
            tier_reused: true,
            pending_collateral: None,
        });
    }
    if let Some(provisional) = reuse_only_miss(execution) {
        return Ok(provisional);
    }
    let mut reused_plane = false;
    let mut provider = "collateral".to_string();
    let mut tile_count = 0usize;
    let mut pack_ms = 0.0;
    let mut inference_ms = 0.0;
    let mut stitch_ms = 0.0;
    let mut gain_ms = 0.0;
    let mut load_ms = 0.0;
    let mut reused_session = false;

    let mut fresh_collateral = None;
    let mut native = match plane.and_then(|store| read_native(store, &key, source)) {
        Some(image) => {
            reused_plane = true;
            image
        }
        None => {
            let run = match inference::run(source, model_path, &model_sha256, plan, should_abort) {
                Ok(run) => run,
                Err(error) if should_abort() && error == inference::CANCELLED => {
                    return Ok(ApplyResult::ProvisionalLinearNeedsBayer);
                }
                Err(error) => return Err(crate::RenderError::AiDenoise(error)),
            };
            provider = run.provider;
            tile_count = run.tile_count;
            pack_ms = run.pack_ms;
            inference_ms = run.inference_ms;
            stitch_ms = run.stitch_ms;
            load_ms = run.load_ms;
            reused_session = run.reused_session;
            let mut image = run.image;
            if should_abort() {
                return Ok(ApplyResult::ProvisionalLinearNeedsBayer);
            }
            let gain_started = std::time::Instant::now();
            geometry::apply_global_match_gain(source, &mut image)
                .map_err(crate::RenderError::AiDenoise)?;
            gain_ms = gain_started.elapsed().as_secs_f64() * 1e3;
            // Blend and render from the freshly inferred pixels; persistence
            // is deferred until after the frame is delivered, so the
            // encode/decode round-trip does not delay it.
            fresh_collateral = denoise_plane::pending_collateral(plane, key.clone(), image.clone())
                .map(std::sync::Arc::new);
            image
        }
    };

    if should_abort() {
        return Ok(ApplyResult::ProvisionalLinearNeedsBayer);
    }

    if native.width != classic.width || native.height != classic.height {
        native.pixels = crate::pipeline::resize_pixels(
            &native.pixels,
            native.width as usize,
            native.height as usize,
            classic.width as usize,
            classic.height as usize,
        );
        native.width = classic.width;
        native.height = classic.height;
    }
    if let Some(store) = plane {
        store.memory_put(key.clone(), max_dim, native.clone());
    }
    blend(classic, &mut native, strength)?;
    *classic = native;

    redlnx_common::trace_event!(
        "ai_denoise_route",
        "requested={} selected={} provider={} fallback_reason={} tiles={} reused_plane={} reused_session={} load_ms={} pack_ms={} inference_ms={} stitch_ms={} gain_ms={}",
        requested.as_str(),
        "bayer",
        redlnx_common::trace::quoted(&provider.to_string()),
        "none",
        tile_count,
        reused_plane,
        reused_session,
        load_ms.round() as i64,
        pack_ms.round() as i64,
        inference_ms.round() as i64,
        stitch_ms.round() as i64,
        gain_ms.round() as i64
    );
    Ok(ApplyResult::FinalBayer {
        key,
        provider,
        reused: reused_plane,
        session_reused: reused_session,
        tier_reused: false,
        pending_collateral: fresh_collateral,
    })
}

#[cfg(feature = "ai-denoise")]
fn read_native(
    store: &DenoisePlaneStore,
    key: &str,
    source: &redlnx_core::BayerModelSource,
) -> Option<LinearImage> {
    let started = std::time::Instant::now();
    match denoise_plane::read_plane(store.path(), key, None) {
        Ok(Some(image))
            if image.width as usize == source.width()
                && image.height as usize == source.height() =>
        {
            store.report(denoise_plane::DenoisePlaneOutcome {
                key: key.to_string(),
                width: image.width,
                height: image.height,
                bytes: std::fs::metadata(store.path()).map_or(0, |metadata| metadata.len()),
                codec: store.codec(),
                encode_micros: 0,
                decode_micros: started.elapsed().as_micros() as u64,
                reused: true,
            });
            Some(image)
        }
        Ok(_) => None,
        Err(error) => {
            tracing::warn!(
                target: "redlnx_render::ai_denoise_bayer",
                path = %store.path().display(),
                %error,
                "unreadable Bayer denoise plane; regenerating"
            );
            None
        }
    }
}

#[cfg(any(test, feature = "ai-denoise"))]
fn blend(source: &LinearImage, processed: &mut LinearImage, strength: f32) -> crate::Result<()> {
    if source.width != processed.width
        || source.height != processed.height
        || source.pixels.len() != processed.pixels.len()
    {
        return Err(crate::RenderError::Pipeline(
            "Bayer denoise blend geometry mismatch".to_string(),
        ));
    }
    for (denoised, original) in processed.pixels.iter_mut().zip(&source.pixels) {
        for channel in 0..3 {
            denoised[channel] =
                original[channel] + (denoised[channel] - original[channel]) * strength;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
