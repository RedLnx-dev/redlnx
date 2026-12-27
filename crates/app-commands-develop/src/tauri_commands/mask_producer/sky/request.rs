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

use super::super::admission::MaskJob;
use super::super::commit::{
    SOURCE_IDENTITY_PENDING, commit_staged_rasters, pass_is_current, persist_produced_masks,
    prime_source_then, restore_from_collateral, session_geometry_key,
};
use super::super::input::{InputSource, SubjectInput, session_base};
use super::super::job::JobPiece;
use super::super::{
    edge_tails, raster_store_is_current, retry_latest_producers, set_producer_status,
    short_failure_reason, wanted_landscape_kinds, wants_sky_rasters,
};
use super::SKY_PRODUCER_CANCELLED;
use super::edges::start_sky_edge;
use super::inference::run_sky_producer;
use super::people::take_people_out_of_sky;
use crate::state::AppState;
use crate::tauri_commands::manual_edit::MaskProducerStatus;
use redlnx_common::DevelopSettings;
use redlnx_engine::mask_producer::SUBJECT_PRODUCER_CANCELLED;
use redlnx_engine::raster_store::RasterStore;
use redlnx_render::operators::masks_semantic::{MaskRasterSource, SemanticMaskKind};
use tauri::{AppHandle, Manager};

/// Sky counterpart of [`super::super::maybe_start_subject_producer`]: same
/// trigger and Governor job kind, its own once-per-photo gate and model cache.
/// A photo wanting both runs two serialized GPU jobs.
pub(crate) fn maybe_start_sky_producer(app: &AppHandle, adjustments: &DevelopSettings) {
    let wanted = wanted_landscape_kinds(&adjustments.masks);
    if wanted.is_empty() {
        return;
    }

    let Some(request) = capture_sky_request(app, adjustments, wanted) else {
        return;
    };
    let app = app.clone();
    // The people by the sky read the whole base again, behind the sky; the
    // sky's edge matte reads the producer's input.
    let native_input = request.source.clone();
    let edge_input = request.source.clone();
    let geometry = request.source.geometry.clone();
    let people_geometry = geometry.clone();
    let edge_geometry = geometry.clone();
    let followups = SkyFollowups {
        native_input,
        edge_input,
        people_geometry,
        edge_geometry,
    };
    tauri::async_runtime::spawn(run_sky_job(app, request, geometry, followups));
}

pub(super) fn sky_request_is_current(
    state: &AppState,
    store: &std::sync::Arc<RasterStore>,
) -> bool {
    raster_store_is_current(state, store)
        && state
            .last_develop_state
            .lock()
            .ok()
            .and_then(|state| {
                state
                    .as_ref()
                    .map(|state| wants_sky_rasters(&state.adjustments.masks))
            })
            .unwrap_or(false)
}

struct SkyIdentity {
    photo_path: std::path::PathBuf,
    store: std::sync::Arc<RasterStore>,
    producer_status: std::sync::Arc<std::sync::Mutex<MaskProducerStatus>>,
    owner: Option<uuid::Uuid>,
}

struct SkyRequest {
    identity: SkyIdentity,
    source: InputSource,
    orientation: u16,
    wanted: Vec<SemanticMaskKind>,
}

struct SkyFollowups {
    native_input: InputSource,
    edge_input: InputSource,
    people_geometry: String,
    edge_geometry: String,
}

struct SkyOutcome {
    produced: redlnx_engine::mask_producer::ProducedSkyMask,
    people: Option<super::people::PeopleBySky>,
}

fn capture_sky_request(
    app: &AppHandle,
    adjustments: &DevelopSettings,
    wanted: Vec<SemanticMaskKind>,
) -> Option<SkyRequest> {
    let state = app.state::<AppState>();
    let (photo_path, store, source, orientation, producer_status, owner) = {
        let Ok(guard) = state.manual_edit.0.lock() else {
            return None;
        };
        let session = guard.as_ref()?;
        let Ok(mut producer_status) = session.sky_producer_status.lock() else {
            return None;
        };
        // Ready runs again only for a region the last pass did not bind (a
        // mask added after a sky-only model served the sky).
        if !matches!(
            *producer_status,
            MaskProducerStatus::NotStarted | MaskProducerStatus::Ready
        ) {
            return None;
        }
        let snapshot = session.raster_store.snapshot();
        if wanted
            .iter()
            .all(|kind| snapshot.raster("", *kind).is_some())
        {
            return None;
        }
        let base = session_base(session)?;
        *producer_status = MaskProducerStatus::InFlight;
        let geometry = match session_geometry_key(
            session,
            &adjustments.lens_corrections,
            &adjustments.film_negative,
        ) {
            Ok(key) => key,
            Err(error) if error == SOURCE_IDENTITY_PENDING => {
                drop(producer_status);
                let status = session.sky_producer_status.clone();
                prime_source_then(app, session, status, retry_latest_producers);
                return None;
            }
            Err(error) => {
                *producer_status = MaskProducerStatus::Failed { reason: error };
                return None;
            }
        };
        (
            session.photo_path.clone(),
            session.raster_store.clone(),
            InputSource::new(
                session,
                base,
                &adjustments.lens_corrections,
                &adjustments.film_negative,
                geometry,
            ),
            base.exif_orientation.unwrap_or(1),
            session.sky_producer_status.clone(),
            session.active_mask_owner,
        )
    };

    Some(SkyRequest {
        identity: SkyIdentity {
            photo_path,
            store,
            producer_status,
            owner,
        },
        source,
        orientation,
        wanted,
    })
}

async fn run_sky_job(
    app: AppHandle,
    request: SkyRequest,
    geometry: String,
    followups: SkyFollowups,
) {
    let SkyRequest {
        identity,
        source,
        orientation,
        wanted,
    } = request;
    let photo_path = &identity.photo_path;
    let store = &identity.store;
    let producer_status = &identity.producer_status;
    let owner = identity.owner;
    if restore_from_collateral(
        &app,
        store,
        photo_path,
        owner,
        &geometry,
        &wanted,
        &[SemanticMaskKind::People, SemanticMaskKind::SkyEdge],
    )
    .await
    {
        set_producer_status(producer_status, MaskProducerStatus::Ready);
        tracing::info!(
            target: "redlnx_app::mask_producer",
            photo = %photo_path.display(),
            "sky rasters bound from the photo collateral"
        );
        crate::tauri_commands::render_session::republish_after_raster_bind(&app, photo_path);
        // A sky saved without its edge matte (skipped, or drawn before
        // its model was here) is matted now, once.
        if store.kind_binding(SemanticMaskKind::SkyEdge).is_none() {
            start_sky_edge(
                &app,
                store,
                followups.edge_geometry,
                photo_path,
                followups.edge_input,
            );
        }
        return;
    }
    // The UperNet a landscape's subject loads first stays loaded for this pass.
    let mut piece = JobPiece::enter(
        store,
        photo_path,
        redlnx_app::runtime_setup::resolve_sky_mask_model_path()
            .into_iter()
            .collect(),
    );
    // The host input is read back and lens-corrected before the GPU
    // token, so the renders waiting for the token do not wait for it.
    let prepared = tauri::async_runtime::spawn_blocking(move || {
        Ok::<_, String>((source.model_input(SKY_PRODUCER_CANCELLED)?, orientation))
    })
    .await
    .map_err(|e| format!("sky mask-producer task panicked: {e}"))
    .and_then(|r| r);
    let quota = redlnx_app::governor::governor()
        .acquire(redlnx_app::governor::JobKind::MaskProducer)
        .await;
    let t_total = std::time::Instant::now();
    if !sky_request_is_current(&app.state::<AppState>(), store) {
        set_producer_status(producer_status, MaskProducerStatus::NotStarted);
        return;
    }
    piece.consume();

    let worker_app = app.clone();
    let worker_store = std::sync::Arc::clone(store);
    let produced = quota
        .spawn_blocking("sky-mask", move |quota| {
            produce_sky_rasters(
                &worker_app,
                &worker_store,
                &geometry,
                prepared,
                &wanted,
                quota,
            )
        })
        .await
        .map_err(|e| format!("sky mask-producer task panicked: {e}"))
        .and_then(|r| r);

    finish_sky_job(&app, &identity, followups, produced, t_total).await;
}

fn produce_sky_rasters(
    worker_app: &AppHandle,
    store: &std::sync::Arc<RasterStore>,
    geometry: &str,
    prepared: Result<(SubjectInput, u16), String>,
    wanted: &[SemanticMaskKind],
    quota: &mut redlnx_app::governor::Quota,
) -> Result<SkyOutcome, String> {
    let is_cancelled = || {
        let state = worker_app.state::<AppState>();
        !sky_request_is_current(&state, store) || !pass_is_current(&state, store, geometry)
    };
    if is_cancelled() {
        return Err(SKY_PRODUCER_CANCELLED.to_string());
    }
    let (base_image, orientation) = prepared?;
    let staging = RasterStore::new();
    let mut job = MaskJob::stepwise(quota);
    let produced = run_sky_producer(
        &base_image,
        orientation,
        &staging,
        &job,
        wanted,
        is_cancelled,
    )?;
    let people = take_people_out_of_sky(&base_image, orientation, &staging, &mut job, is_cancelled)
        .map_err(sky_error)?;
    commit_staged_rasters(
        &worker_app.state::<AppState>(),
        store,
        &staging,
        geometry,
        &produced.kinds,
        &[],
    )
    .map_err(sky_error)?;
    Ok(SkyOutcome { produced, people })
}

fn sky_error(error: String) -> String {
    if error == SUBJECT_PRODUCER_CANCELLED {
        SKY_PRODUCER_CANCELLED.to_string()
    } else {
        error
    }
}

async fn finish_sky_job(
    app: &AppHandle,
    identity: &SkyIdentity,
    followups: SkyFollowups,
    produced: Result<SkyOutcome, String>,
    t_total: std::time::Instant,
) {
    let SkyFollowups {
        native_input,
        edge_input,
        people_geometry,
        edge_geometry,
    } = followups;
    let photo_path = &identity.photo_path;
    let store = &identity.store;
    let producer_status = &identity.producer_status;
    match produced {
        Ok(SkyOutcome { produced, people }) => {
            if !sky_request_is_current(&app.state::<AppState>(), store) {
                set_producer_status(producer_status, MaskProducerStatus::NotStarted);
                return;
            }
            // Its commit left the in-flight status to this pass.
            set_producer_status(producer_status, MaskProducerStatus::Ready);
            redlnx_common::trace_event!(
                "sky_mask",
                "photo={} raster={} sky_coverage={} inference_ms={} refine_ms={} upload_ms={} total_ms={}",
                photo_path.display(),
                format!("{}x{}", produced.raster_width, produced.raster_height),
                produced.sky_coverage,
                produced.inference_ms,
                produced.refine_ms,
                produced.upload_ms,
                t_total.elapsed().as_millis() as u64
            );
            crate::tauri_commands::render_session::republish_after_raster_bind(app, photo_path);
            if let Some(people) = people {
                edge_tails::start_sky_people(
                    app.clone(),
                    store.clone(),
                    people_geometry,
                    photo_path.clone(),
                    native_input,
                    people,
                );
            }
            start_sky_edge(app, store, edge_geometry, photo_path, edge_input);
            persist_produced_masks(app, store, photo_path, false).await;
        }
        Err(error) if error == SKY_PRODUCER_CANCELLED => {
            set_producer_status(producer_status, MaskProducerStatus::NotStarted);
            retry_latest_producers(app);
        }
        Err(error) => {
            set_producer_status(
                producer_status,
                MaskProducerStatus::Failed {
                    reason: short_failure_reason(&error),
                },
            );
            tracing::error!(
                target: "redlnx_app::mask_producer",
                photo = %photo_path.display(),
                error = %error,
                "sky mask producer failed — the Sky mask keeps the raster-less skip"
            );
        }
    }
}
