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

use super::inference::run_depth_map_with_commit;
use super::{CLOSED_SESSION, DEPTH_SUPERSEDED, DepthMapPreparation, DepthMapRefreshed};
use crate::state::AppState;
use crate::tauri_commands::manual_edit::MaskProducerStatus;
use redlnx_engine::raster_store::RasterStore;
use redlnx_render::operators::masks_semantic::SemanticMaskKind;
use tauri::{AppHandle, Emitter, Manager};

fn geometry_is_current(
    state: &AppState,
    store: &std::sync::Arc<RasterStore>,
    geometry: &str,
) -> Result<bool, String> {
    let latest = state
        .last_develop_state
        .lock()
        .map_err(|_| "develop-state lock poisoned")?;
    let guard = state
        .manual_edit
        .0
        .lock()
        .map_err(|_| "manual-edit session lock poisoned")?;
    let Some(session) = guard
        .as_ref()
        .filter(|session| std::sync::Arc::ptr_eq(&session.raster_store, store))
    else {
        return Ok(false);
    };
    let Some(latest) = latest.as_ref() else {
        return Ok(false);
    };
    Ok(super::super::mask_producer::session_geometry_key(
        session,
        &latest.adjustments.lens_corrections,
        &latest.adjustments.film_negative,
    )? == geometry)
}

/// Prepare and bind depth for the open session on the frame `source_edit`, the
/// lens corrections and the film negative inversion, produces; `None` takes
/// those of the latest edit.
pub(super) async fn prepare_for_session(
    app: AppHandle,
    expected_session: Option<u64>,
    source_edit: Option<(
        redlnx_common::LensCorrections,
        redlnx_common::FilmNegativeSettings,
    )>,
) -> Result<DepthMapPreparation, String> {
    let started = std::time::Instant::now();
    super::super::mask_producer::prime_session_source(&app).await?;
    let state = app.state::<AppState>();
    let (lens_corrections, film_negative) = match source_edit {
        Some(edit) => edit,
        None => state
            .last_develop_state
            .lock()
            .map_err(|_| "develop-state lock poisoned".to_string())?
            .as_ref()
            .map(|edit| {
                (
                    edit.adjustments.lens_corrections.clone(),
                    edit.adjustments.film_negative,
                )
            })
            .ok_or_else(|| "preview edit state is not ready".to_string())?,
    };
    let DepthRequest {
        session_id,
        photo_path,
        source,
        orientation,
        store,
        geometry,
        mask_owner,
    } = capture_depth_request(&state, expected_session, &lens_corrections, &film_negative)?;
    let bound_before = bound_depth_id(&store);

    // The model input, the masks' one (fitted and lens-corrected on the device,
    // shared with them), is read before the GPU token, so the renders waiting
    // for the token do not wait for it.
    let base_image =
        tauri::async_runtime::spawn_blocking(move || source.model_input(CLOSED_SESSION))
            .await
            .map_err(|error| format!("depth-map task panicked: {error}"))??;

    let expected_store = store.clone();
    let quota = redlnx_app::governor::governor()
        .acquire(redlnx_app::governor::JobKind::MaskProducer)
        .await;
    if !crate::tauri_commands::mask_producer::raster_store_is_current(&state, &store) {
        return Err("mask request belongs to a closed edit session".into());
    }
    if !geometry_is_current(&state, &store, &geometry)? {
        return Err(DEPTH_SUPERSEDED.into());
    }
    let produced_for = lens_corrections.clone();
    let worker_app = app.clone();
    let produced = quota
        .spawn_blocking("depth-map", move |quota| {
            let is_cancelled = || {
                !crate::tauri_commands::mask_producer::raster_store_is_current(
                    &worker_app.state::<AppState>(),
                    &store,
                )
            };
            if is_cancelled() {
                return Err(CLOSED_SESSION.into());
            }
            let job = super::super::mask_producer::MaskJob::stepwise(quota);
            run_depth_map_with_commit(
                &base_image,
                orientation,
                &store,
                |estimate| job.admit(|| estimate, is_cancelled, CLOSED_SESSION),
                is_cancelled,
                |depth_ref, raster| {
                    commit_depth(
                        &worker_app.state::<AppState>(),
                        session_id,
                        &store,
                        &geometry,
                        &produced_for,
                        depth_ref,
                        raster,
                    )
                },
            )
        })
        .await
        .map_err(|error| format!("depth-map task panicked: {error}"))??;

    {
        let guard = state
            .manual_edit
            .0
            .lock()
            .map_err(|_| "manual-edit session lock poisoned")?;
        if !guard
            .as_ref()
            .is_some_and(|session| std::sync::Arc::ptr_eq(&session.raster_store, &expected_store))
        {
            return Err("depth request belongs to a closed edit session".into());
        }
    }
    // A cached depth can still replace the bound one (corrections set back).
    if bound_before.as_deref() != Some(produced.raster_id.as_str()) {
        crate::tauri_commands::render_session::republish_after_raster_bind(&app, &photo_path);
        // Into the photo's collateral now, as the masks at the end of their
        // producers, so a reopen binds it instead of running the model.
        if !produced.cached {
            crate::tauri_commands::manual_edit::persist_session_masks(&state, &photo_path).await;
        }
    }
    let _ = app.emit(
        "depth-map-refreshed",
        DepthMapRefreshed {
            photo_path: photo_path.to_string_lossy().into_owned(),
            lens_corrections,
            mask_owner,
            depth_ref: produced.depth_ref.clone(),
        },
    );
    let total_ms = started.elapsed().as_millis() as u64;
    redlnx_common::trace_event!(
        "depth_map",
        "photo={} depth_ref={} raster={} provider={} cached={} inference_ms={} upload_ms={} total_ms={}",
        photo_path.display(),
        produced.depth_ref,
        format!("{}x{}", produced.width, produced.height),
        produced.provider,
        produced.cached,
        produced.inference_ms,
        produced.upload_ms,
        total_ms
    );
    Ok(DepthMapPreparation {
        depth_ref: produced.depth_ref,
        raster_id: produced.raster_id,
        width: produced.width,
        height: produced.height,
        provider: produced.provider,
        cached: produced.cached,
        inference_ms: produced.inference_ms,
        upload_ms: produced.upload_ms,
        total_ms,
        photo_path: photo_path.to_string_lossy().into_owned(),
    })
}

fn bound_depth_id(store: &RasterStore) -> Option<String> {
    use redlnx_render::operators::masks_semantic::{MaskRasterSource, SemanticMaskKind};
    store
        .snapshot()
        .owned_raster("", SemanticMaskKind::Depth)
        .map(|raster| raster.content_id)
}

struct DepthRequest {
    session_id: u64,
    photo_path: std::path::PathBuf,
    source: super::super::mask_producer::InputSource,
    orientation: u16,
    store: std::sync::Arc<RasterStore>,
    geometry: String,
    mask_owner: Option<String>,
}

fn capture_depth_request(
    state: &AppState,
    expected_session: Option<u64>,
    lens_corrections: &redlnx_common::LensCorrections,
    film_negative: &redlnx_common::FilmNegativeSettings,
) -> Result<DepthRequest, String> {
    let (session_id, photo_path, source, orientation, store, geometry, mask_owner) = {
        let guard = state
            .manual_edit
            .0
            .lock()
            .map_err(|_| "manual-edit session lock poisoned".to_string())?;
        let session = guard
            .as_ref()
            .ok_or_else(|| "no manual-edit session open".to_string())?;
        if expected_session.is_some_and(|id| id != session.session_id) {
            return Err("depth request belongs to a closed edit session".into());
        }
        let base = super::super::mask_producer::session_base(session)
            .ok_or_else(|| "preview base is not ready".to_string())?;
        let geometry = super::super::mask_producer::session_geometry_key(
            session,
            lens_corrections,
            film_negative,
        )?;
        (
            session.session_id,
            session.photo_path.clone(),
            super::super::mask_producer::InputSource::new(
                session,
                base,
                lens_corrections,
                film_negative,
                geometry.clone(),
            ),
            base.exif_orientation.unwrap_or(1),
            session.raster_store.clone(),
            geometry,
            session.active_mask_owner.map(|owner| owner.to_string()),
        )
    };
    Ok(DepthRequest {
        session_id,
        photo_path,
        source,
        orientation,
        store,
        geometry,
        mask_owner,
    })
}

fn commit_depth(
    state: &AppState,
    session_id: u64,
    store: &std::sync::Arc<RasterStore>,
    geometry: &str,
    produced_for: &redlnx_common::LensCorrections,
    depth_ref: &str,
    raster: &redlnx_engine::raster_store::RasterId,
) -> Result<(), String> {
    // set_render_state publishes the latest edit under this lock
    // before touching the session. Hold both through binding so a
    // newer lens state cannot slip between the check and commit.
    let latest = state
        .last_develop_state
        .lock()
        .map_err(|_| "develop-state lock poisoned".to_string())?;
    let guard = state
        .manual_edit
        .0
        .lock()
        .map_err(|_| "manual-edit session lock poisoned".to_string())?;
    let session = guard
        .as_ref()
        .filter(|session| {
            session.session_id == session_id && std::sync::Arc::ptr_eq(&session.raster_store, store)
        })
        .ok_or("mask request belongs to a closed edit session")?;
    let latest = latest.as_ref().ok_or(DEPTH_SUPERSEDED)?;
    if super::super::mask_producer::session_geometry_key(
        session,
        &latest.adjustments.lens_corrections,
        &latest.adjustments.film_negative,
    )? != geometry
    {
        return Err(DEPTH_SUPERSEDED.into());
    }
    let mut depth_lens = session
        .depth_lens
        .lock()
        .map_err(|_| "depth lens lock poisoned".to_string())?;
    store.bind_mask_with_geometry(depth_ref, raster.clone(), geometry);
    store.bind_kind_with_geometry(SemanticMaskKind::Depth, raster.clone(), geometry);
    *depth_lens = Some((*produced_for).clone());
    *session
        .depth_producer_status
        .lock()
        .map_err(|_| "depth producer status lock poisoned")? = MaskProducerStatus::Ready;
    Ok(())
}
