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

use super::drawing::draw;
use super::query::{drawable_selections, pending};
use super::{IN_FLIGHT, NOT_DRAWN, PRIMING, requested_device};
use crate::state::AppState;
use redlnx_common::{DevelopSettings, SubjectMask, SubjectSelection};
use redlnx_engine::raster_store::RasterStore;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Manager};

/// Draw, one job at a time, the selections the open edit still lacks.
pub(crate) fn maybe_start_selection_producer(app: &AppHandle, adjustments: &DevelopSettings) {
    if drawable_selections(adjustments).is_empty() {
        return;
    }
    let state = app.state::<AppState>();
    let Ok(device) = requested_device(&state) else {
        return;
    };
    let Some(request) = capture_selection_request(app, &state, adjustments) else {
        return;
    };
    tauri::async_runtime::spawn(run_selection_job(app.clone(), request, device));
}

fn retry_latest(app: &AppHandle) {
    let latest = super::super::mask_producer::latest_adjustments(app);
    if let Some(latest) = latest {
        maybe_start_selection_producer(app, &latest);
    }
}

struct SelectionRequest {
    photo_path: std::path::PathBuf,
    store: std::sync::Arc<RasterStore>,
    input: super::super::mask_producer::InputSource,
    orientation: u16,
    pending: Vec<SubjectMask>,
}

fn capture_selection_request(
    app: &AppHandle,
    state: &AppState,
    adjustments: &DevelopSettings,
) -> Option<SelectionRequest> {
    let job = {
        let Ok(guard) = state.manual_edit.0.lock() else {
            return None;
        };
        let session = guard.as_ref()?;
        let pending = pending(&session.raster_store, adjustments);
        if pending.is_empty() {
            return None;
        }
        let base = super::super::mask_producer::session_base(session)?;
        let geometry = match super::super::mask_producer::session_geometry_key(
            session,
            &adjustments.lens_corrections,
            &adjustments.film_negative,
        ) {
            Ok(geometry) => geometry,
            Err(error) if error == super::super::mask_producer::SOURCE_IDENTITY_PENDING => {
                if !PRIMING.swap(true, Ordering::AcqRel) {
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        let primed = super::super::mask_producer::prime_session_source(&app).await;
                        PRIMING.store(false, Ordering::Release);
                        if primed.is_ok() {
                            retry_latest(&app);
                        }
                    });
                }
                return None;
            }
            Err(_) => return None,
        };
        if IN_FLIGHT.swap(true, Ordering::AcqRel) {
            return None;
        }
        (
            session.photo_path.clone(),
            session.raster_store.clone(),
            super::super::mask_producer::InputSource::new(
                session,
                base,
                &adjustments.lens_corrections,
                &adjustments.film_negative,
                geometry,
            ),
            session.orientation_for(&adjustments.transform),
            pending,
        )
    };
    let (photo_path, store, input, orientation, pending) = job;
    Some(SelectionRequest {
        photo_path,
        store,
        input,
        orientation,
        pending,
    })
}

async fn run_selection_job(app: AppHandle, request: SelectionRequest, device: String) {
    let store = request.store.clone();
    let photo_path = request.photo_path.clone();
    let quota = redlnx_app::governor::governor()
        .acquire(redlnx_app::governor::JobKind::MaskProducer)
        .await;
    let worker_app = app.clone();
    let drawn = quota
        .spawn_blocking("drawn-selection", move |quota| {
            draw_pending(&worker_app, request, &device, quota)
        })
        .await
        .unwrap_or(0);
    IN_FLIGHT.store(false, Ordering::Release);
    if drawn > 0
        && super::super::mask_producer::raster_store_is_current(&app.state::<AppState>(), &store)
    {
        super::super::render_session::republish_after_raster_bind(&app, &photo_path);
    }
    // Another photo may have been opened while this job ran.
    retry_latest(&app);
}

fn draw_pending(
    worker_app: &AppHandle,
    request: SelectionRequest,
    device: &str,
    quota: &mut redlnx_app::governor::Quota,
) -> usize {
    let SelectionRequest {
        photo_path: worker_photo,
        store: worker_store,
        input,
        orientation,
        pending,
    } = request;
    let is_cancelled = || {
        !super::super::mask_producer::raster_store_is_current(
            &worker_app.state::<AppState>(),
            &worker_store,
        )
    };
    let Some(preview) = input.base.upgrade() else {
        return 0;
    };
    let source = super::super::face_parts::FaceSource {
        base: &preview,
        lens_profile: input.lens_profile.as_ref(),
        lens: &input.lens_corrections,
        film_negative: &input.film_negative,
    };
    // The face parser declares only its own buffers; the people
    // pass holds the input like the face-part command. EfficientSAM
    // admits its own peak, so objects run after this is released.
    let mut input_memory = pending
        .iter()
        .any(|subject| subject.selection == SubjectSelection::People)
        .then(|| {
            super::super::mask_producer::admit_input(
                preview.image.width,
                preview.image.height,
                redlnx_render::operators::masks_edge::PLACEMENT_LONG_SIDE,
                is_cancelled,
            )
        });
    // `preview` holds the base: an input that cannot be drawn from
    // it fails the same way again, so it is latched like a failed
    // draw. A base the session dropped before (above) is a stale
    // input, which the retry reads anew.
    let base = match input.model_input("mask request belongs to a closed edit session") {
        Ok(base) => base,
        Err(reason) => {
            tracing::warn!(%reason, "selection input could not materialize the preview base");
            if !is_cancelled() {
                for subject in &pending {
                    worker_store
                        .mark_mask_unavailable(&subject.id, format!("{NOT_DRAWN}: {reason}"));
                }
            }
            return 0;
        }
    };
    let job = super::super::mask_producer::MaskJob::stepwise(quota);
    let mut ordered: Vec<&SubjectMask> = pending.iter().collect();
    ordered.sort_by_key(|subject| subject.selection != SubjectSelection::People);
    let mut drawn = 0;
    for subject in ordered {
        if is_cancelled() {
            break;
        }
        if subject.selection != SubjectSelection::People {
            drop(input_memory.take());
        }
        let staging = RasterStore::new();
        let outcome = draw(
            subject,
            (&worker_store, &staging),
            (&base, source),
            orientation,
            device,
            &job,
            &is_cancelled,
        )
        .and_then(|()| {
            super::super::mask_producer::commit_staged_rasters(
                &worker_app.state::<AppState>(),
                &worker_store,
                &staging,
                &input.geometry,
                &super::super::mask_producer::produced_subject_kinds(&staging),
                &[&subject.id],
            )
        });
        match outcome {
            Ok(()) => drawn += 1,
            Err(reason)
                if is_cancelled()
                    || reason == redlnx_engine::mask_producer::SUBJECT_PRODUCER_CANCELLED =>
            {
                break;
            }
            Err(reason) => {
                tracing::warn!(
                    target: "redlnx_app::selection_producer",
                    photo = %worker_photo.display(),
                    mask_id = %subject.id,
                    %reason,
                    "selection could not be drawn; the mask applies nothing"
                );
                worker_store.mark_mask_unavailable(&subject.id, format!("{NOT_DRAWN}: {reason}"));
            }
        }
    }
    drawn
}
