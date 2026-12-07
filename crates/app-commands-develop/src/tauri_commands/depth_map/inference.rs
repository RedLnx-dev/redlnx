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

use super::models::{ESTIMATOR_CACHE, ESTIMATOR_CACHE_PATH};
use super::{CLOSED_SESSION, ProducedDepth};
use redlnx_engine::raster_store::RasterStore;
use redlnx_ml::{DepthAnythingEstimator, ModelLoadCache};
use redlnx_render::operators::masks_semantic::SemanticMaskKind;

/// `memory_pre_reserved`: the export's job holds its whole forecast.
pub(in super::super) fn run_depth_map(
    base_image: &super::super::mask_producer::SubjectInput,
    orientation: u16,
    store: &RasterStore,
    memory_pre_reserved: bool,
    is_cancelled: impl Fn() -> bool,
) -> Result<ProducedDepth, String> {
    run_depth_map_with_commit(
        base_image,
        orientation,
        store,
        |estimate| {
            if memory_pre_reserved {
                return Ok(None);
            }
            super::super::mask_producer::admit_mask_memory(estimate, &is_cancelled)
                .map(Some)
                .ok_or_else(|| CLOSED_SESSION.to_string())
        },
        &is_cancelled,
        |depth_ref, raster| {
            store.bind_mask(depth_ref, raster.clone());
            store.bind_kind(SemanticMaskKind::Depth, raster.clone());
            Ok(())
        },
    )
}

/// `admit`: the masks part's share of the step, from its estimate
/// ([`super::super::mask_producer::MaskJob::depth_estimate`]).
pub(super) fn run_depth_map_with_commit(
    base_image: &super::super::mask_producer::SubjectInput,
    orientation: u16,
    store: &RasterStore,
    admit: impl FnOnce(u64) -> Result<Option<redlnx_common::resource_budget::Permit>, String>,
    is_cancelled: impl Fn() -> bool,
    commit: impl FnOnce(&str, &redlnx_engine::raster_store::RasterId) -> Result<(), String>,
) -> Result<ProducedDepth, String> {
    if is_cancelled() {
        return Err(CLOSED_SESSION.into());
    }
    let model_path = redlnx_app::runtime_setup::resolve_depth_model_path().ok_or_else(|| {
        "Depth-Anything-V2-Small model not found — install it in Settings".to_string()
    })?;
    let _memory = admit(super::super::mask_producer::MaskJob::depth_estimate(
        base_image.width,
        base_image.height,
        &model_path,
    ))?;
    // A device lost under the estimator: its session reopens on the new
    // device and the estimate runs once more.
    let mut commit = Some(commit);
    let (loaded, produced) = redlnx_common::resource_budget::retry_after_device_loss(|| {
        let loaded = ESTIMATOR_CACHE
            .get_or_init(|| {
                ModelLoadCache::in_family(
                    super::super::mask_producer::MaskModelFamily::Depth.name(),
                    None,
                )
            })
            .get_or_load(|| {
                *ESTIMATOR_CACHE_PATH
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(model_path.clone());
                DepthAnythingEstimator::load(&model_path).map_err(|error| error.to_string())
            })?;
        if is_cancelled() {
            return Err("mask request belongs to a closed edit session".into());
        }
        let initial_provider = loaded.model.execution_provider();
        if !loaded.cached {
            tracing::info!(
                target: "redlnx_app::depth_map",
                provider = %initial_provider,
                model = %model_path.display(),
                "Depth-Anything estimator loaded"
            );
        }
        if initial_provider == "CPU" {
            tracing::warn!("Depth-Anything initialized on CPU; depth preparation may be slower");
        }

        let rgb = base_image.model_rgb();
        if is_cancelled() {
            return Err("mask request belongs to a closed edit session".into());
        }
        let produced = redlnx_engine::mask_producer::produce_depth_map_with_commit(
            &loaded.model,
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            orientation,
            store,
            |id: &str, raster: &redlnx_engine::raster_store::RasterId| match commit.take() {
                Some(commit) => commit(id, raster),
                None => Err("depth raster already committed".to_string()),
            },
        )?;
        Ok((loaded, produced))
    })?;
    store.set_producer(
        &produced.raster,
        &redlnx_app::mask_selection::producer_identity(
            redlnx_app::mask_selection::ProducerFamily::Depth,
        ),
    );
    let provider = loaded.model.execution_provider();
    Ok(ProducedDepth {
        depth_ref: produced.depth_ref,
        raster_id: produced.raster.as_str().to_string(),
        width: produced.raster_width,
        height: produced.raster_height,
        provider,
        cached: produced.cached,
        inference_ms: produced.inference_ms,
        upload_ms: produced.upload_ms,
    })
}
