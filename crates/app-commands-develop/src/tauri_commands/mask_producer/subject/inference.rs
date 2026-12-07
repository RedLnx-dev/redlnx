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

use super::super::admission::{MaskJob, estimated_subject_new_bytes};
use super::super::input::SubjectInput;
use super::super::models::release_subject_models_for_tier;
use redlnx_engine::mask_producer::SUBJECT_PRODUCER_CANCELLED;
use redlnx_engine::raster_store::RasterStore;

pub(super) struct SubjectPass<'a, F: Fn() -> bool> {
    pub(super) base_image: &'a SubjectInput,
    pub(super) orientation: u16,
    pub(super) store: &'a RasterStore,
    pub(super) retain_gpu_for_following: bool,
    pub(super) is_cancelled: &'a F,
}

/// The blocking half: when the saved matting-refinement preference resolves
/// to an installed model, load (or reuse) its session and the coarse general
/// BiRefNet session and compose the two
/// (`redlnx_engine::mask_producer::produce_subject_refined`): matting alone
/// follows skin and limb texture and dithers the subject interior. A
/// continuous Euclidean trimap from both passes makes broad opaque regions
/// solid while matting decides thin detail and the outer edge. Without a
/// coarse model, matting runs full-frame; without a matting preference, the
/// general subject model runs.
pub(in super::super) fn run_subject_producer(
    base_image: &SubjectInput,
    orientation: u16,
    store: &RasterStore,
    job: &mut MaskJob<'_>,
    retain_gpu_for_following: bool,
    is_cancelled: impl Fn() -> bool,
) -> Result<redlnx_engine::mask_producer::ProducedSubjectMasks, String> {
    if is_cancelled() {
        return Err(SUBJECT_PRODUCER_CANCELLED.to_string());
    }
    // Before the models resolve: the hair matting's TensorRT-RTX graph is
    // chosen only once its engine exists.
    redlnx_app::engine_compile::compile_for_mask(
        redlnx_app::engine_compile::MaskEngines::Subject,
        &is_cancelled,
    );
    let cpu_intra_threads = job.quota.onnx_cpu_threads();
    let tier = redlnx_app::runtime_setup::resolve_mask_engine_tier();
    let estimate = estimated_subject_new_bytes(base_image.width, base_image.height, tier);
    if job.admits_steps() {
        release_subject_models_for_tier(tier);
    }
    let _memory = job.admit(|| estimate, &is_cancelled, SUBJECT_PRODUCER_CANCELLED)?;
    // A device lost under the pass: its sessions reopen on the new device
    // and the pass runs once more.
    redlnx_common::resource_budget::retry_after_device_loss(|| {
        let quota = &mut *job.quota;
        let pass = SubjectPass {
            base_image,
            orientation,
            store,
            retain_gpu_for_following,
            is_cancelled: &is_cancelled,
        };
        if tier == redlnx_app::runtime_setup::MaskEngineTier::Auto {
            return super::tiers::auto(&pass, quota, cpu_intra_threads);
        }
        if tier == redlnx_app::runtime_setup::MaskEngineTier::Light {
            match redlnx_app::runtime_setup::resolve_light_matting_model() {
                Some(resolved) => {
                    return super::tiers::light(&pass, resolved, quota, cpu_intra_threads);
                }
                // A selected-but-missing light model must not kill the mask:
                // fall through to the quality resolution, loudly.
                None => tracing::warn!(
                    target: "redlnx_app::mask_producer",
                    "light mask tier selected but no light matting model installed — using the quality tier"
                ),
            }
        }
        if let Some(resolved) = redlnx_app::runtime_setup::resolve_matting_model_path() {
            return super::tiers::quality(&pass, resolved, quota, cpu_intra_threads);
        }
        super::tiers::coarse(&pass, quota, cpu_intra_threads)
    })
}
