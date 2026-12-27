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

use super::super::commit::{
    SOURCE_IDENTITY_PENDING, is_subject_draft, prime_source_then, restore_from_collateral,
    session_geometry_key,
};
use super::super::input::{InputSource, SubjectInput, session_base};
use super::super::job::JobPiece;
use super::super::models::{cached_auto_plan_is_cpu, plan_model_files};
use super::super::{retry_latest_producers, set_producer_status, wants_subject_rasters};
use crate::state::AppState;
use crate::tauri_commands::manual_edit::MaskProducerStatus;
use redlnx_common::DevelopSettings;
use redlnx_engine::raster_store::RasterStore;
use redlnx_render::operators::masks_semantic::{MaskRasterSource, SemanticMaskKind};
use tauri::{AppHandle, Manager};

pub(super) struct SubjectIdentity {
    pub(super) session_id: u64,
    pub(super) photo_path: std::path::PathBuf,
    pub(super) store: std::sync::Arc<RasterStore>,
    pub(super) producer_status: std::sync::Arc<std::sync::Mutex<MaskProducerStatus>>,
    pub(super) owner: Option<uuid::Uuid>,
    pub(super) request_started: std::time::Instant,
}

struct SubjectRequest {
    identity: SubjectIdentity,
    source: InputSource,
    orientation: u16,
}

pub(super) type PreparedInput = Result<(std::sync::Arc<SubjectInput>, u16), String>;

/// Trigger at most one producer job for the open photo and its current state.
pub(crate) fn maybe_start_subject_producer(app: &AppHandle, adjustments: &DevelopSettings) {
    if !wants_subject_rasters(&adjustments.masks) {
        return;
    }
    let request_started = std::time::Instant::now();
    let Some(request) = capture_subject_request(app, adjustments, request_started) else {
        return;
    };
    tauri::async_runtime::spawn(run_subject_job(app.clone(), request));
}

fn capture_subject_request(
    app: &AppHandle,
    adjustments: &DevelopSettings,
    request_started: std::time::Instant,
) -> Option<SubjectRequest> {
    let state = app.state::<AppState>();
    let (session_id, photo_path, store, source, orientation, producer_status, owner) = {
        let Ok(guard) = state.manual_edit.0.lock() else {
            return None;
        };
        let session = guard.as_ref()?;
        let Ok(mut producer_status) = session.mask_producer_status.lock() else {
            return None;
        };
        if !matches!(*producer_status, MaskProducerStatus::NotStarted) {
            return None;
        }
        // Already drawn (the people draft is not): nothing to produce.
        if session
            .raster_store
            .snapshot()
            .raster("", SemanticMaskKind::Subject)
            .is_some()
            && !is_subject_draft(&session.raster_store)
        {
            return None;
        }
        // The producer input is the decoded preview base. Not built yet (first
        // frame in flight): the gate stays open and the next frame retries.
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
                let status = session.mask_producer_status.clone();
                prime_source_then(app, session, status, retry_latest_producers);
                return None;
            }
            Err(error) => {
                *producer_status = MaskProducerStatus::Failed { reason: error };
                return None;
            }
        };
        (
            session.session_id,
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
            session.mask_producer_status.clone(),
            session.active_mask_owner,
        )
    };

    Some(SubjectRequest {
        identity: SubjectIdentity {
            session_id,
            photo_path,
            store,
            producer_status,
            owner,
            request_started,
        },
        source,
        orientation,
    })
}

async fn run_subject_job(app: AppHandle, request: SubjectRequest) {
    let SubjectRequest {
        identity,
        source,
        orientation,
    } = request;
    let session_id = identity.session_id;
    let photo_path = &identity.photo_path;
    let store = &identity.store;
    let producer_status = &identity.producer_status;
    let owner = identity.owner;
    if restore_from_collateral(
        &app,
        store,
        photo_path,
        owner,
        &source.geometry,
        &[SemanticMaskKind::Subject, SemanticMaskKind::Background],
        &[],
    )
    .await
    {
        set_producer_status(producer_status, MaskProducerStatus::Ready);
        tracing::info!(
            target: "redlnx_app::mask_producer",
            session_id,
            photo = %photo_path.display(),
            "subject/background rasters bound from the photo collateral"
        );
        crate::tauri_commands::render_session::republish_after_raster_bind(&app, photo_path);
        return;
    }
    // The plan a pass of the photo loads first (the people by the sky) stays
    // loaded for this one.
    let mut piece = JobPiece::enter(store, photo_path, plan_model_files());
    // The producer is a Governor job holding the GPU token for the whole pass;
    // a CPU plan takes none. The device job queues before its input is
    // prepared and its people draft drawn, or the sky producer started after
    // it would take the token first for seconds. A CPU job queues after them,
    // since it would share their cores.
    let kind = if cached_auto_plan_is_cpu() {
        redlnx_app::governor::JobKind::InteractiveCpuInference
    } else {
        redlnx_app::governor::JobKind::MaskProducer
    };
    let queue = || async move {
        let queue_started = std::time::Instant::now();
        let quota = redlnx_app::governor::governor().acquire(kind).await;
        (quota, queue_started.elapsed().as_millis() as u64)
    };
    let queued = async {
        match kind {
            redlnx_app::governor::JobKind::MaskProducer => Some(queue().await),
            _ => None,
        }
    };
    // The edge at the photo's size reads the whole base later, behind the
    // subject.
    let native_input = source.clone();
    let geometry = source.geometry.clone();
    let prepare =
        super::draft::prepare_input_with_draft(&app, store, photo_path, source, orientation);
    let (queued, (prepared, prepare_ms)) = tokio::join!(queued, prepare);
    let (quota, queue_ms) = match queued {
        Some(queued) => queued,
        None => queue().await,
    };

    if !subject_request_is_current(&app.state::<AppState>(), session_id) {
        set_producer_status(producer_status, MaskProducerStatus::NotStarted);
        tracing::info!(
            target: "redlnx_app::mask_producer",
            session_id,
            photo = %photo_path.display(),
            queue_ms,
            "subject mask request became stale while queued; inference skipped"
        );
        return;
    }
    piece.consume();

    let worker_app = app.clone();
    let matte_geometry = geometry.clone();
    let worker_store = std::sync::Arc::clone(store);
    let produced = quota
        .spawn_blocking("subject-mask", move |quota| {
            super::worker::produce_subject_rasters(
                &worker_app,
                session_id,
                &worker_store,
                &geometry,
                prepared,
                quota,
            )
        })
        .await
        .map_err(|e| format!("mask-producer task panicked: {e}"))
        .and_then(|r| r);

    super::completion::finish_subject_job(
        &app,
        &identity,
        matte_geometry,
        native_input,
        produced,
        prepare_ms,
        queue_ms,
    )
    .await;
}

pub(super) fn subject_request_is_current(state: &AppState, session_id: u64) -> bool {
    let session_is_current = state
        .manual_edit
        .0
        .lock()
        .ok()
        .and_then(|guard| {
            guard
                .as_ref()
                .map(|session| session.session_id == session_id)
        })
        .unwrap_or(false);
    if !session_is_current {
        return false;
    }
    state
        .last_develop_state
        .lock()
        .ok()
        .and_then(|state| {
            state
                .as_ref()
                .map(|state| wants_subject_rasters(&state.adjustments.masks))
        })
        .unwrap_or(false)
}
