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

use super::MaskModelFamily;
use super::auto::AUTO_MASK_PLAN;
use super::sky::SKY_SEGMENTER_CACHE;
use redlnx_ml::{
    KeyedModelLoadCache, MattingSegmenter, ModnetMattingSegmenter, RvmMattingSegmenter,
};

pub(in super::super) static MATTING_SEGMENTER_CACHE: std::sync::OnceLock<
    KeyedModelLoadCache<(std::path::PathBuf, bool), MattingSegmenter>,
> = std::sync::OnceLock::new();
pub(in super::super) static RVM_SEGMENTER_CACHE: std::sync::OnceLock<
    KeyedModelLoadCache<std::path::PathBuf, RvmMattingSegmenter>,
> = std::sync::OnceLock::new();
pub(in super::super) static MODNET_SEGMENTER_CACHE: std::sync::OnceLock<
    KeyedModelLoadCache<std::path::PathBuf, ModnetMattingSegmenter>,
> = std::sync::OnceLock::new();
pub(super) static HR_MATTING_CACHE: std::sync::OnceLock<
    KeyedModelLoadCache<std::path::PathBuf, redlnx_ml::BirefnetSegmenter>,
> = std::sync::OnceLock::new();

pub(in super::super) fn subject_cache<K: Eq, T>() -> KeyedModelLoadCache<K, T> {
    KeyedModelLoadCache::in_family(MaskModelFamily::Subject.name(), None)
}

pub(in super::super) fn release_subject_models_for_tier(
    tier: redlnx_app::runtime_setup::MaskEngineTier,
) {
    use redlnx_app::runtime_setup::{LightMattingModel, MaskEngineTier};

    match tier {
        MaskEngineTier::Auto => {
            redlnx_app::auto_crop::release_idle_subject_model();
            if let Some(cache) = MATTING_SEGMENTER_CACHE.get() {
                cache.clear_if_idle();
            }
            // RVM stays: the sky's people run it on this tier, and dropped
            // here it loaded again for every photo.
            if let Some(cache) = MODNET_SEGMENTER_CACHE.get() {
                cache.clear_if_idle();
            }
        }
        MaskEngineTier::Quality | MaskEngineTier::Light => {
            if let Some(cache) = AUTO_MASK_PLAN.get() {
                cache.clear_if_idle();
            }
            // The edge at the photo's size runs only behind the Auto plan.
            if let Some(cache) = HR_MATTING_CACHE.get() {
                cache.clear_if_idle();
            }
            let light = (tier == MaskEngineTier::Light)
                .then(redlnx_app::runtime_setup::resolve_light_matting_model)
                .flatten()
                .map(|model| model.model);
            if (light.is_some()
                || redlnx_app::runtime_setup::resolve_matting_model_path().is_none())
                && let Some(cache) = MATTING_SEGMENTER_CACHE.get()
            {
                cache.clear_if_idle();
            }
            if light != Some(LightMattingModel::Rvm)
                && let Some(cache) = RVM_SEGMENTER_CACHE.get()
            {
                cache.clear_if_idle();
            }
            if light != Some(LightMattingModel::Modnet)
                && let Some(cache) = MODNET_SEGMENTER_CACHE.get()
            {
                cache.clear_if_idle();
            }
        }
    }
}

/// The people matting (RVM) at `path`, shared by the subject's light tier,
/// its people draft and the people by the sky. It stays loaded between photos
/// where the provider holds idle sessions ([`redlnx_ml::holds_idle_sessions`]),
/// and leaves under memory pressure or at rest. Measured on an RTX 4070: its
/// CUDA arena holds 0.22-0.28 GB between Runs, a load costs 0.11-0.18 s, and a
/// session's first Run on an input size 0.6-1.6 s against 0.11 s for the next.
/// Elsewhere it is loaded for each Run.
pub(in super::super) fn load_rvm(
    path: &std::path::Path,
    threads: usize,
) -> Result<redlnx_ml::CachedModel<RvmMattingSegmenter>, String> {
    RVM_SEGMENTER_CACHE
        .get_or_init(subject_cache)
        .get_or_load(path.to_path_buf(), || {
            let model = RvmMattingSegmenter::load_with_cpu_threads(path, threads)
                .map_err(|e| e.to_string())?;
            if !redlnx_ml::holds_idle_sessions(&model.execution_provider()) {
                model.release_after_each_run();
            }
            Ok(model)
        })
}

/// The Quality tier's matting graph, loaded for each Run.
pub(in super::super) fn load_matting(
    resolved: &redlnx_app::runtime_setup::ResolvedMatting,
    threads: usize,
) -> Result<redlnx_ml::CachedModel<MattingSegmenter>, String> {
    MATTING_SEGMENTER_CACHE
        .get_or_init(subject_cache)
        .get_or_load((resolved.path.clone(), resolved.apply_sigmoid), || {
            let model = MattingSegmenter::load_with_cpu_threads(
                &resolved.path,
                resolved.apply_sigmoid,
                threads,
            )
            .map_err(|error| error.to_string())?;
            model.release_after_each_run();
            Ok(model)
        })
}

/// Drop the HR-matting session at `model` once a pass of its tiles on
/// `provider` is over, unless that provider holds idle sessions and another
/// pass of the photo still to run holds it ([`redlnx_ml::hold_session`]): the
/// next pass loads it again.
pub(in super::super) fn release_hr_matting(provider: &str, model: &std::path::Path) {
    if !(redlnx_ml::holds_idle_sessions(provider) && redlnx_ml::session_held(model))
        && let Some(cache) = HR_MATTING_CACHE.get()
    {
        cache.clear_if_idle();
    }
}

/// The mask sessions that stayed for a pass and that no pass holds any more,
/// released: the Auto plan's (never its cache slot, whose release probes the
/// plan again), UperNet's and the HR matting's. A session in a Run is left to
/// the end of its Run.
pub(in super::super) fn release_unheld_models() {
    if let Some(cache) = AUTO_MASK_PLAN.get() {
        cache.with_loaded(|plan, _| plan.release_idle_sessions());
    }
    if let Some(cache) = SKY_SEGMENTER_CACHE.get() {
        cache.with_loaded(|model, _| model.release_idle_session());
    }
    if let Some(cache) = HR_MATTING_CACHE.get()
        && cache
            .with_loaded(|model, _| !redlnx_ml::session_held(model.model_path()))
            .unwrap_or(false)
    {
        cache.clear_if_idle();
    }
}

/// BiRefNet HR-matting, shared by the subject's edge and the people by the sky.
pub(in super::super) fn load_hr_matting(
    model: &std::path::Path,
) -> Result<redlnx_ml::CachedModel<redlnx_ml::BirefnetSegmenter>, String> {
    HR_MATTING_CACHE
        .get_or_init(subject_cache)
        .get_or_load(model.to_path_buf(), || {
            redlnx_ml::BirefnetSegmenter::load(model).map_err(|e| e.to_string())
        })
}

/// The people draft's RVM runs on the CPU here: its loaded session says so,
/// else the provider `RvmMattingSegmenter` picks (the CPU ahead of WebGPU, or
/// the CPU as the plan). Where it would load on a GPU, no draft is drawn, so it
/// is not loaded for one.
pub(in super::super) fn people_draft_on_cpu(rvm: &std::path::Path) -> bool {
    RVM_SEGMENTER_CACHE
        .get()
        .filter(|cache| cache.is_loaded_for(&rvm.to_path_buf()))
        .and_then(|cache| cache.with_loaded(|model, _| model.execution_provider() == "CPU"))
        .unwrap_or_else(|| {
            redlnx_ml::cpu_is_the_plan()
                || (redlnx_ml::requested_device() == "auto"
                    && redlnx_ml::preferred_provider_hint() == "Vulkan")
        })
}
