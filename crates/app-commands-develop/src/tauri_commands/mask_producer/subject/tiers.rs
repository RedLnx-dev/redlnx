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

use super::super::input::SubjectInput;
use super::super::models::{
    MODNET_SEGMENTER_CACHE, load_matting, load_rvm, plan_is_cpu, resolve_auto_mask_plan,
    subject_cache,
};
use super::inference::SubjectPass;
use super::passes::{run_auto_subject_producer, run_foreground_producer};
use redlnx_engine::mask_producer::SUBJECT_PRODUCER_CANCELLED;
use redlnx_engine::raster_store::RasterStore;
use redlnx_ml::ModnetMattingSegmenter;

pub(super) fn auto<F: Fn() -> bool>(
    pass: &SubjectPass<'_, F>,
    quota: &mut redlnx_app::governor::Quota,
    cpu_intra_threads: usize,
) -> Result<redlnx_engine::mask_producer::ProducedSubjectMasks, String> {
    let SubjectPass {
        base_image,
        orientation,
        store,
        retain_gpu_for_following,
        is_cancelled,
    } = *pass;
    let plan = resolve_auto_mask_plan(cpu_intra_threads)?;
    if is_cancelled() {
        return Err(SUBJECT_PRODUCER_CANCELLED.to_string());
    }
    let on_cpu = plan_is_cpu(&plan.model);
    // Queued off the token for a CPU plan that has since moved to a GPU:
    // the retry queues for the token.
    if !on_cpu && !quota.holds_gpu() {
        return Err(SUBJECT_PRODUCER_CANCELLED.to_string());
    }
    if !retain_gpu_for_following && on_cpu {
        quota.release_gpu();
    }
    run_auto_subject_producer(
        &plan.model,
        base_image.model_rgb(),
        orientation,
        Some(base_image),
        store,
        is_cancelled,
    )
}

pub(super) fn light<F: Fn() -> bool>(
    pass: &SubjectPass<'_, F>,
    resolved: redlnx_app::runtime_setup::ResolvedLightMatting,
    quota: &mut redlnx_app::governor::Quota,
    cpu_intra_threads: usize,
) -> Result<redlnx_engine::mask_producer::ProducedSubjectMasks, String> {
    let SubjectPass {
        base_image,
        orientation,
        store,
        retain_gpu_for_following,
        is_cancelled,
    } = *pass;
    let load_started = std::time::Instant::now();
    let coarse_model_path = redlnx_app::runtime_setup::resolve_birefnet_model_path();
    let coarse = coarse_model_path
        .as_ref()
        .map(|path| {
            redlnx_app::auto_crop::load_birefnet_segmenter_with_cpu_threads(
                path.clone(),
                cpu_intra_threads,
            )
        })
        .transpose()?;
    if is_cancelled() {
        return Err(SUBJECT_PRODUCER_CANCELLED.to_string());
    }
    if coarse.is_none() {
        tracing::warn!(
            target: "redlnx_app::mask_producer",
            "coarse subject model unavailable — light matting full-frame (interior dither possible)"
        );
    }
    match resolved.model {
        redlnx_app::runtime_setup::LightMattingModel::Rvm => {
            let light = load_rvm(&resolved.path, cpu_intra_threads)?;
            finish_light_tier(
                coarse,
                light.model.as_ref(),
                "rvm",
                &resolved.path,
                load_started,
                base_image,
                orientation,
                store,
                quota,
                cpu_intra_threads,
                retain_gpu_for_following,
                is_cancelled,
            )
        }
        redlnx_app::runtime_setup::LightMattingModel::Modnet => {
            let light = MODNET_SEGMENTER_CACHE
                .get_or_init(subject_cache)
                .get_or_load(resolved.path.clone(), || {
                    ModnetMattingSegmenter::load_with_cpu_threads(&resolved.path, cpu_intra_threads)
                        .map_err(|e| e.to_string())
                })?;
            finish_light_tier(
                coarse,
                light.model.as_ref(),
                "modnet",
                &resolved.path,
                load_started,
                base_image,
                orientation,
                store,
                quota,
                cpu_intra_threads,
                retain_gpu_for_following,
                is_cancelled,
            )
        }
    }
}

pub(super) fn quality<F: Fn() -> bool>(
    pass: &SubjectPass<'_, F>,
    resolved: redlnx_app::runtime_setup::ResolvedMatting,
    quota: &mut redlnx_app::governor::Quota,
    cpu_intra_threads: usize,
) -> Result<redlnx_engine::mask_producer::ProducedSubjectMasks, String> {
    let SubjectPass {
        base_image,
        orientation,
        store,
        retain_gpu_for_following,
        is_cancelled,
    } = *pass;
    let coarse_model_path = redlnx_app::runtime_setup::resolve_birefnet_model_path();
    let load_started = std::time::Instant::now();
    // Sessions are built serially: ORT/CUDA initialization touches
    // process-global cuDNN planning state, not reliably thread-safe upstream.
    let coarse = coarse_model_path
        .as_ref()
        .map(|path| {
            redlnx_app::auto_crop::load_birefnet_segmenter_with_cpu_threads(
                path.clone(),
                cpu_intra_threads,
            )
        })
        .transpose()?;
    if is_cancelled() {
        return Err(SUBJECT_PRODUCER_CANCELLED.to_string());
    }
    let matting = load_matting(&resolved, cpu_intra_threads)?;
    let load_ms = load_started.elapsed().as_millis() as u64;
    if is_cancelled() {
        return Err(SUBJECT_PRODUCER_CANCELLED.to_string());
    }
    let matting_provider = matting.model.execution_provider().to_string();
    if !matting.cached {
        tracing::info!(
            target: "redlnx_app::mask_producer",
            provider = %matting_provider,
            model = %resolved.path.display(),
            "matting segmenter loaded"
        );
    }
    if matting_provider == "CPU" {
        tracing::warn!(
            target: "redlnx_app::mask_producer",
            provider = %matting_provider,
            "BiRefNet matting is running on CPU — expect a much slower mask pass"
        );
    }

    let Some(coarse_model_path) = coarse_model_path else {
        tracing::warn!(
            target: "redlnx_app::mask_producer",
            "coarse subject model unavailable — matting full-frame (interior dither possible)"
        );
        if matting_provider == "CPU" && !retain_gpu_for_following {
            quota.release_gpu();
            redlnx_common::trace_event!(
                "subject_provider",
                "governor_workers={} ort_intra_threads={}",
                quota.decode_workers,
                cpu_intra_threads
            );
        }
        return run_foreground_producer(
            matting.model.as_ref(),
            base_image,
            orientation,
            false,
            store,
        );
    };
    let coarse = coarse.ok_or_else(|| {
        "coarse subject model resolved but its cache result is missing".to_string()
    })?;
    let coarse_provider = coarse.model.execution_provider().to_string();
    if !coarse.cached {
        tracing::info!(
            target: "redlnx_app::mask_producer",
            provider = %coarse_provider,
            model = %coarse_model_path.display(),
            "BiRefNet coarse segmenter loaded"
        );
    }
    if coarse_provider == "CPU" {
        tracing::warn!(
            target: "redlnx_app::mask_producer",
            provider = %coarse_provider,
            "coarse BiRefNet is running on CPU — expect a much slower mask pass"
        );
    }
    if coarse_provider == "CPU" && matting_provider == "CPU" && !retain_gpu_for_following {
        quota.release_gpu();
        redlnx_common::trace_event!(
            "subject_provider",
            "governor_workers={} ort_intra_threads={}",
            quota.decode_workers,
            cpu_intra_threads
        );
    }
    tracing::info!(
        target: "redlnx_app::mask_producer",
        coarse_provider = %coarse_provider,
        matting_provider = %matting_provider,
        coarse_model = %coarse_model_path.display(),
        matting_model = %resolved.path.display(),
        matting_sigmoid = resolved.apply_sigmoid,
        load_ms,
        "matting refinement (continuous Euclidean trimap) ATTIVO"
    );

    let rgb = base_image.model_rgb();
    let (width, height) = (rgb.width(), rgb.height());
    redlnx_engine::mask_producer::produce_subject_refined_with_cancel(
        coarse.model.as_ref(),
        matting.model.as_ref(),
        rgb.as_raw(),
        width,
        height,
        orientation,
        store,
        is_cancelled,
    )
}

pub(super) fn coarse<F: Fn() -> bool>(
    pass: &SubjectPass<'_, F>,
    quota: &mut redlnx_app::governor::Quota,
    cpu_intra_threads: usize,
) -> Result<redlnx_engine::mask_producer::ProducedSubjectMasks, String> {
    let SubjectPass {
        base_image,
        orientation,
        store,
        retain_gpu_for_following,
        is_cancelled,
    } = *pass;
    tracing::info!(
        target: "redlnx_app::mask_producer",
        "matting model off/unresolved — coarse subject mask"
    );

    let Some(model_path) = redlnx_app::runtime_setup::resolve_birefnet_model_path() else {
        return Err(
            "BiRefNet model not found (birefnet_lite_fp16.onnx) — install the RedLnx \
             runtime models"
                .to_string(),
        );
    };
    let loaded = redlnx_app::auto_crop::load_birefnet_segmenter_with_cpu_threads(
        model_path.clone(),
        cpu_intra_threads,
    )?;
    if is_cancelled() {
        return Err(SUBJECT_PRODUCER_CANCELLED.to_string());
    }
    let provider = loaded.model.execution_provider().to_string();
    if !loaded.cached {
        tracing::info!(
            target: "redlnx_app::mask_producer",
            provider = %provider,
            model = %model_path.display(),
            "BiRefNet segmenter loaded"
        );
    }
    // CPU fallback must remain visible on every platform.
    if provider == "CPU" {
        tracing::warn!(
            target: "redlnx_app::mask_producer",
            provider = %provider,
            "BiRefNet is running on CPU — expect a much slower mask pass"
        );
    }
    if provider == "CPU" && !retain_gpu_for_following {
        quota.release_gpu();
        redlnx_common::trace_event!(
            "subject_provider",
            "governor_workers={} ort_intra_threads={}",
            quota.decode_workers,
            cpu_intra_threads
        );
    }

    run_foreground_producer(loaded.model.as_ref(), base_image, orientation, true, store)
}

/// Light-tier tail of [`super::run_subject_producer`], with the models loaded:
/// surface the settled providers, hand the GPU back when all resolved on CPU
/// (the usual case), write the provenance line, run the engine's light
/// producer.
#[allow(clippy::too_many_arguments)] // mirrors the producer seam it tails
fn finish_light_tier<L: redlnx_ml::LightMattingSegmenter>(
    coarse: Option<redlnx_ml::CachedModel<redlnx_ml::BirefnetSegmenter>>,
    light: &L,
    light_model: &'static str,
    light_model_path: &std::path::Path,
    load_started: std::time::Instant,
    base_image: &SubjectInput,
    orientation: u16,
    store: &RasterStore,
    quota: &mut redlnx_app::governor::Quota,
    cpu_intra_threads: usize,
    retain_gpu_for_following: bool,
    is_cancelled: &dyn Fn() -> bool,
) -> Result<redlnx_engine::mask_producer::ProducedSubjectMasks, String> {
    let load_ms = load_started.elapsed().as_millis() as u64;
    let coarse_provider = coarse
        .as_ref()
        .map(|loaded| loaded.model.execution_provider());
    let light_provider = light.execution_provider();
    if is_cancelled() {
        return Err(SUBJECT_PRODUCER_CANCELLED.to_string());
    }
    if !retain_gpu_for_following
        && light_provider == "CPU"
        && coarse_provider
            .as_deref()
            .is_none_or(|provider| provider == "CPU")
    {
        quota.release_gpu();
        redlnx_common::trace_event!(
            "subject_provider",
            "governor_workers={} ort_intra_threads={}",
            quota.decode_workers,
            cpu_intra_threads
        );
    }
    // RVM and MODNet see only people: the light tier is an explicit choice.
    tracing::info!(
        target: "redlnx_app::mask_producer",
        tier = "light",
        people_only = true,
        light_model,
        light_model_path = %light_model_path.display(),
        light_provider = %light_provider,
        coarse_provider = coarse_provider.as_deref().unwrap_or("none"),
        load_ms,
        "light matting tier active"
    );

    let rgb = base_image.model_rgb();
    let (width, height) = (rgb.width(), rgb.height());
    redlnx_engine::mask_producer::produce_subject_light_with_cancel(
        coarse.as_ref().map(|loaded| loaded.model.as_ref()),
        light,
        rgb.as_raw(),
        width,
        height,
        orientation,
        store,
        is_cancelled,
    )
}
