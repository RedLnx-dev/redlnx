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

use super::super::admission::{MaskJob, admit_mask_memory, estimated_sky_new_bytes};
use super::super::input::SubjectInput;
use super::super::models::{load_sky_segmenter, sky_capability_key};
use super::SKY_PRODUCER_CANCELLED;
use redlnx_engine::raster_store::RasterStore;
use redlnx_render::operators::masks_semantic::SemanticMaskKind;

/// The landscape planes of one RGB8 image, for a reader of regions rather
/// than a mask (the reference colour match): the session's segmenter behind
/// the same memory admission as the sky producer. The caller holds the GPU.
pub(crate) fn landscape_planes(
    rgb: &[u8],
    width: u32,
    height: u32,
) -> Result<Vec<(redlnx_common::LandscapeRegion, redlnx_ml::SkyMap)>, String> {
    let model_path = redlnx_app::runtime_setup::resolve_sky_mask_model_path()
        .ok_or("the sky model is not installed")?;
    let _memory = admit_mask_memory(estimated_sky_new_bytes(width, height, &model_path), || {
        false
    });
    load_sky_segmenter(&model_path)?
        .model
        .predict_landscape(rgb, width, height)
        .map_err(|e| e.to_string())
}

/// The blocking half of the sky producer: load (or reuse) the UperNet
/// session, build the canonical neutral model input and produce + bind the Sky
/// raster.
pub(in super::super) fn run_sky_producer(
    base_image: &SubjectInput,
    orientation: u16,
    store: &RasterStore,
    job: &MaskJob<'_>,
    wanted: &[SemanticMaskKind],
    is_cancelled: impl Fn() -> bool,
) -> Result<redlnx_engine::mask_producer::ProducedSkyMask, String> {
    use redlnx_app::runtime_setup::{SKY_MASK_MODEL_FILE, SKY_ONLY_MASK_MODEL_FILE};

    if is_cancelled() {
        return Err(SKY_PRODUCER_CANCELLED.to_string());
    }
    let Some(model_path) = redlnx_app::runtime_setup::resolve_sky_mask_model_path() else {
        return Err(format!(
            "Sky model not found ({SKY_MASK_MODEL_FILE}) — download it in Settings"
        ));
    };
    if model_path.ends_with(SKY_ONLY_MASK_MODEL_FILE)
        && wanted.iter().any(|kind| *kind != SemanticMaskKind::Sky)
    {
        return Err(format!(
            "Landscape masks need {SKY_MASK_MODEL_FILE} — download it in Settings"
        ));
    }
    let estimate = estimated_sky_new_bytes(base_image.width, base_image.height, &model_path);
    let _memory = job.admit(|| estimate, &is_cancelled, SKY_PRODUCER_CANCELLED)?;
    // A device lost under the segmenter: its session reopens on the new
    // device and the pass runs once more.
    let (loaded, initial_provider, produced) =
        redlnx_common::resource_budget::retry_after_device_loss(|| {
            let loaded = load_sky_segmenter(&model_path)?;
            if is_cancelled() {
                return Err(SKY_PRODUCER_CANCELLED.to_string());
            }
            let initial_provider = loaded.model.execution_provider();
            if !loaded.cached {
                tracing::info!(
                    target: "redlnx_app::mask_producer",
                    provider = %initial_provider,
                    model = %model_path.display(),
                    "UperNet sky segmenter loaded"
                );
            }

            let rgb = base_image.model_rgb();
            if is_cancelled() {
                return Err(SKY_PRODUCER_CANCELLED.to_string());
            }
            let (width, height) = (rgb.width(), rgb.height());
            let produced = redlnx_engine::mask_producer::produce_sky(
                &loaded.model,
                rgb.as_raw(),
                width,
                height,
                orientation,
                base_image,
                store,
                wanted,
            )?;
            Ok((loaded, initial_provider, produced))
        })?;
    let provider = loaded.model.execution_provider();
    if provider == "CPU" {
        tracing::warn!(
            target: "redlnx_app::mask_producer",
            provider = %provider,
            "UperNet sky is running on CPU — expect a much slower mask pass"
        );
    }
    // A run the GPU failed (on a Radeon 780M the driver resets the ring and the
    // device is lost) recovered on the CPU: the rest of the session runs there,
    // and every later one once a second session fails too. The
    // recorded reason is the Run's own error, which the capability cache reads
    // to keep a device that only ran out of memory.
    if initial_provider != "CPU"
        && provider == "CPU"
        && let Some(key) = sky_capability_key(&model_path, &initial_provider)
        && let Err(error) = redlnx_ml::provider_capability::record_unsupported(
            key,
            redlnx_ml::last_provider_downgrade("mask_sky").unwrap_or_else(|| {
                format!("UperNet sky failed on {initial_provider} and ran on the CPU")
            }),
        )
    {
        tracing::warn!(%error, "sky provider capability could not be persisted");
    }
    Ok(produced)
}
