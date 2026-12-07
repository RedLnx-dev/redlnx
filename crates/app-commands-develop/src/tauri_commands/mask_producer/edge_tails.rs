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
// The passes behind a producer that redraw its edge: the subject's edge at
// the photo's size (BiRefNet HR-matting), the people by the sky, the sky's
// ViTMatte-B matte and the subject's ViTMatte matte. One runner holds what
// they share.

use redlnx_engine::mask_producer::SUBJECT_PRODUCER_CANCELLED;
use redlnx_engine::raster_store::RasterStore;
use redlnx_render::operators::masks_semantic::SemanticMaskKind;
use tauri::{AppHandle, Manager};

use super::admission::{admit_mask_memory, estimated_sky_edge_bytes, model_input_bytes};
use super::commit::{
    commit_staged_rasters, follow_up_started, is_subject_draft, pass_is_current,
    persist_produced_masks,
};
use super::input::InputSource;
use super::job::JobPiece;
use super::models::{load_hr_matting, release_hr_matting, subject_hr_model, subject_matte_model};
use super::raster_store_is_current;
use super::sky::PeopleBySky;
use crate::state::AppState;

/// A pass behind a producer on the open photo's `store`: `tail` runs on the
/// device token with the photo still open (`current`), drawing into a staging
/// store committed as `kinds` when it returns true; the photo then repaints.
/// Bound or not, the session's masks are then written to the collateral, and
/// `skipped` is logged for a failure. From its start to its end the pass is
/// part of the photo's raster job, holding the models at `holds` until it has
/// the device.
#[allow(clippy::too_many_arguments)] // the pass's identity, its commit and its body
fn start_tail(
    app: AppHandle,
    store: std::sync::Arc<RasterStore>,
    geometry: String,
    photo_path: std::path::PathBuf,
    label: &'static str,
    kinds: &'static [SemanticMaskKind],
    skipped: &'static str,
    holds: Vec<std::path::PathBuf>,
    mut tail: impl FnMut(
        &mut redlnx_app::governor::Quota,
        &dyn Fn() -> bool,
        &RasterStore,
        &RasterStore,
    ) -> Result<bool, String>
    + Send
    + 'static,
) {
    follow_up_started(&store);
    let mut piece = JobPiece::enter(&store, &photo_path, holds);
    tauri::async_runtime::spawn(async move {
        let quota = redlnx_app::governor::governor()
            .acquire(redlnx_app::governor::JobKind::MaskProducer)
            .await;
        piece.consume();
        let (worker_app, worker_store) = (app.clone(), store.clone());
        let matted = quota
            .spawn_blocking(label, move |quota| {
                let current =
                    || pass_is_current(&worker_app.state::<AppState>(), &worker_store, &geometry);
                let staging = RasterStore::new();
                // A device lost under the tail: its sessions reopen on the new
                // device and the tail runs once more.
                if !redlnx_common::resource_budget::retry_after_device_loss(|| {
                    tail(quota, &current, &worker_store, &staging)
                })? {
                    return Ok(false);
                }
                commit_staged_rasters(
                    &worker_app.state::<AppState>(),
                    &worker_store,
                    &staging,
                    &geometry,
                    kinds,
                    &[],
                )?;
                Ok::<_, String>(true)
            })
            .await
            .map_err(|e| format!("{label} task panicked: {e}"))
            .and_then(|r| r);
        match matted {
            Ok(true) if raster_store_is_current(&app.state::<AppState>(), &store) => {
                crate::tauri_commands::render_session::republish_after_raster_bind(
                    &app,
                    &photo_path,
                );
            }
            Ok(_) => {}
            Err(error) if error == SUBJECT_PRODUCER_CANCELLED => {}
            Err(error) => tracing::warn!(
                target: "redlnx_app::mask_producer",
                photo = %photo_path.display(),
                %error,
                "{skipped}"
            ),
        }
        persist_produced_masks(&app, &store, &photo_path, true).await;
    });
}

/// Between tiles: the photo is still open, and a waiting hover or click had
/// the device first.
fn keep_going(quota: &mut redlnx_app::governor::Quota, current: &dyn Fn() -> bool) -> bool {
    current()
        && matches!(
            quota.yield_for_interactive(&std::sync::atomic::AtomicBool::new(false)),
            Ok(redlnx_app::governor::YieldOutcome::NotNeeded
                | redlnx_app::governor::YieldOutcome::Yielded)
        )
}

/// The subject's edge matted at the photo's size by BiRefNet HR-matting on
/// 1024 tiles over its band, behind the subject (4.5-8.7 s for 12-23 tiles
/// on an RTX 4070): the whole base read back for this pass, the model loaded
/// for it and dropped after it, unless the people by the sky still to run
/// hold it; between tiles it hands the GPU to a waiting hover or click, and
/// another photo or geometry drops it. Bound or not, the subject is then
/// written to the photo's mask collateral. A session the provider chain left
/// on the CPU does not run it.
pub(super) fn start_subject_hr(
    app: AppHandle,
    store: std::sync::Arc<RasterStore>,
    geometry: String,
    photo_path: std::path::PathBuf,
    model: std::path::PathBuf,
    native: InputSource,
) {
    start_tail(
        app,
        store,
        geometry,
        photo_path,
        "subject-hr",
        &[SemanticMaskKind::Subject, SemanticMaskKind::Background],
        "subject edge at the photo's size skipped; the subject keeps its edge",
        vec![model.clone()],
        move |quota, current, session, staging| {
            let Some((_, subject)) = session
                .kind_binding(SemanticMaskKind::Subject)
                .filter(|_| current() && !is_subject_draft(session))
            else {
                return Ok(false);
            };
            let rgb = native.native_model_rgb(|| !current())?;
            let loaded = load_hr_matting(&model)?;
            let provider = loaded.model.execution_provider();
            if provider == "CPU" {
                tracing::warn!(
                    target: "redlnx_app::mask_producer",
                    model = %model.display(),
                    "subject edge at the photo's size skipped: its model runs on the CPU here"
                );
                return Ok(false);
            }
            let produced = redlnx_engine::mask_producer::produce_subject_hr_band(
                &loaded.model,
                rgb.as_raw(),
                (rgb.width(), rgb.height()),
                &subject,
                staging,
                &mut || keep_going(quota, current),
            );
            drop(loaded);
            release_hr_matting(&provider, &model);
            Ok(produced?.is_some())
        },
    );
}

/// The people the sky producer took out of the sky, drawn again at the
/// photo's size behind it: the subject matte it read, matted by BiRefNet
/// HR-matting over the whole base, the tiles that recognized it alone, or
/// where the Auto plan has no hair matting by the ViTMatte that draws the
/// subject's edge; within reach of the light matting's people and of the sky;
/// bound as People, the Sky's edge against them; bound or not, the sky is then
/// written to the collateral. Where neither runs (no model, a CPU session)
/// the sky keeps the edge its producer gave it.
pub(super) fn start_sky_people(
    app: AppHandle,
    store: std::sync::Arc<RasterStore>,
    geometry: String,
    photo_path: std::path::PathBuf,
    native: InputSource,
    PeopleBySky { people, subject }: PeopleBySky,
) {
    let hr = subject_hr_model();
    let Some(model) = hr.clone().or_else(subject_matte_model) else {
        return;
    };
    start_tail(
        app,
        store,
        geometry,
        photo_path,
        "sky-people",
        &[SemanticMaskKind::People],
        "people by the sky skipped; the sky keeps its edge",
        hr.iter().cloned().collect(),
        move |quota, current, session, staging| {
            let Some((_, sky)) = session
                .kind_binding(SemanticMaskKind::Sky)
                .filter(|_| current())
            else {
                return Ok(false);
            };
            let rgb = native.native_model_rgb(|| !current())?;
            let size = (rgb.width(), rgb.height());
            if hr.is_none() {
                let refiner =
                    redlnx_ml::VitMatteRefiner::load(&model, quota.onnx_cpu_threads(), false)
                        .map_err(|e| e.to_string())?;
                if refiner.execution_provider() == "CPU" {
                    return Ok(false);
                }
                let found = redlnx_engine::mask_producer::produce_people_by_sky_matted(
                    &refiner,
                    rgb.as_raw(),
                    size,
                    &subject,
                    &people,
                    &sky,
                    staging,
                    &mut || keep_going(quota, current),
                )?;
                return Ok(found.is_some());
            }
            let loaded = load_hr_matting(&model)?;
            let provider = loaded.model.execution_provider();
            if provider == "CPU" {
                return Ok(false);
            }
            let found = redlnx_engine::mask_producer::produce_people_by_sky(
                &loaded.model,
                rgb.as_raw(),
                size,
                &subject,
                &people,
                &sky,
                staging,
                &mut || keep_going(quota, current),
            );
            drop(loaded);
            release_hr_matting(&provider, &model);
            Ok(found?.is_some())
        },
    );
}

/// The sky's edge away from the leaves matted by ViTMatte-B behind the sky
/// producer, on the base its planes were placed on (0.56-0.93 s for 3-15
/// tiles on an RTX 4070 on the session's first Run, after a 2 s load): bound
/// as SkyEdge, which the Sky mask draws with the snap and the leaves' band.
/// The model is loaded for the pass and dropped after it; between tiles it
/// hands the GPU to a waiting hover or click, and another photo or geometry
/// drops it. Bound or not, the sky is then written to the collateral; where
/// it is not bound the sky keeps its edge.
pub(super) fn start_sky_edge(
    app: AppHandle,
    store: std::sync::Arc<RasterStore>,
    geometry: String,
    photo_path: std::path::PathBuf,
    source: InputSource,
    model: std::path::PathBuf,
) {
    start_tail(
        app,
        store,
        geometry,
        photo_path,
        "sky-edge",
        &[SemanticMaskKind::SkyEdge],
        "sky edge matte skipped; the sky keeps its placed edge",
        Vec::new(),
        move |quota, current, session, staging| {
            let Some((_, sky)) = session
                .kind_binding(SemanticMaskKind::Sky)
                .filter(|(_, sky)| current() && redlnx_engine::mask_producer::sky_has_edge(sky))
            else {
                return Ok(false);
            };
            let vegetation = session
                .kind_binding(SemanticMaskKind::Vegetation)
                .map(|(_, plane)| plane);
            // The input is read again after a collateral restore: its host
            // peak is held with the pass's.
            let _memory = admit_mask_memory(
                estimated_sky_edge_bytes(sky.width, sky.height, &model)
                    .saturating_add(model_input_bytes(sky.width, sky.height, u32::MAX)),
                || !current(),
            )
            .ok_or(SUBJECT_PRODUCER_CANCELLED)?;
            let rgb = source.model_rgb(SUBJECT_PRODUCER_CANCELLED)?;
            let size = (rgb.width(), rgb.height());
            if (sky.width, sky.height) != size {
                return Ok(false);
            }
            let refiner = redlnx_ml::VitMatteRefiner::load_as(
                &model,
                "mask_sky_edge",
                quota.onnx_cpu_threads(),
                false,
            )
            .map_err(|e| e.to_string())?;
            let produced = redlnx_engine::mask_producer::produce_sky_edge(
                &refiner,
                rgb.as_raw(),
                size,
                &sky,
                vegetation.as_deref(),
                staging,
                &mut || keep_going(quota, current),
            );
            drop(refiner);
            Ok(produced?.is_some())
        },
    );
}

/// The subject's edge matted by ViTMatte behind the subject (4.5 s for 12
/// tiles on a Radeon 780M, 9-11 s on its CPU): between tiles it hands the GPU
/// to a waiting hover or click, and another photo or geometry drops it.
/// Bound or not, the subject is then written to the photo's mask collateral.
pub(super) fn start_subject_matte(
    app: AppHandle,
    store: std::sync::Arc<RasterStore>,
    geometry: String,
    photo_path: std::path::PathBuf,
    model: std::path::PathBuf,
    rgb: image::RgbImage,
) {
    start_tail(
        app,
        store,
        geometry,
        photo_path,
        "subject-matte",
        &[SemanticMaskKind::Subject, SemanticMaskKind::Background],
        "subject edge matte skipped; the subject keeps its placed edge",
        Vec::new(),
        move |quota, current, session, staging| {
            let Some((_, subject)) = session
                .kind_binding(SemanticMaskKind::Subject)
                .filter(|_| current() && !is_subject_draft(session))
            else {
                return Ok(false);
            };
            if (subject.width, subject.height) != (rgb.width(), rgb.height()) {
                return Ok(false);
            }
            // Loaded for this pass and dropped with it: its device memory
            // (1.2 GB through WebGPU on a Radeon 780M, shared with the
            // host) stays out of the way of a 1:1 render.
            let refiner = redlnx_ml::VitMatteRefiner::load(&model, quota.onnx_cpu_threads(), false)
                .map_err(|e| e.to_string())?;
            if refiner.execution_provider() == "CPU" {
                quota.release_gpu();
            }
            let produced = redlnx_engine::mask_producer::produce_subject_matted(
                &refiner,
                rgb.as_raw(),
                rgb.width(),
                rgb.height(),
                &subject.weights,
                staging,
                &mut || keep_going(quota, current),
            )?;
            Ok(produced.is_some())
        },
    );
}
