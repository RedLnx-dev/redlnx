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

use super::super::commit::persist_produced_masks;
use super::super::input::InputSource;
use super::super::{edge_tails, retry_latest_producers, set_producer_status, short_failure_reason};
use super::request::{SubjectIdentity, subject_request_is_current};
use super::worker::ProducedSubject;
use crate::state::AppState;
use crate::tauri_commands::manual_edit::MaskProducerStatus;
use redlnx_engine::mask_producer::SUBJECT_PRODUCER_CANCELLED;
use tauri::{AppHandle, Manager};

pub(super) async fn finish_subject_job(
    app: &AppHandle,
    identity: &SubjectIdentity,
    matte_geometry: String,
    native_input: InputSource,
    produced: Result<ProducedSubject, String>,
    prepare_ms: u64,
    queue_ms: u64,
) {
    let session_id = identity.session_id;
    let photo_path = &identity.photo_path;
    let producer_status = &identity.producer_status;
    let matte_store = &identity.store;
    let request_started = identity.request_started;
    match produced {
        Ok(ProducedSubject {
            produced,
            matte,
            hr,
        }) => {
            if let Some(model) = hr {
                edge_tails::start_subject_hr(
                    app.clone(),
                    matte_store.clone(),
                    matte_geometry.clone(),
                    photo_path.clone(),
                    model,
                    native_input,
                );
            }
            if let Some((model, rgb)) = matte {
                edge_tails::start_subject_matte(
                    app.clone(),
                    matte_store.clone(),
                    matte_geometry,
                    photo_path.clone(),
                    model,
                    rgb,
                );
            }
            if !subject_request_is_current(&app.state::<AppState>(), session_id) {
                set_producer_status(producer_status, MaskProducerStatus::NotStarted);
                tracing::info!(
                    target: "redlnx_app::mask_producer",
                    session_id,
                    photo = %photo_path.display(),
                    "completed subject mask belongs to a stale request; repaint skipped"
                );
                return;
            }
            redlnx_common::trace_event!(
                "subject_mask",
                "session_id={} photo={} raster={} subject_coverage={} prepare_ms={} queue_ms={} inference_ms={} upload_ms={} total_ms={}",
                session_id,
                photo_path.display(),
                format!("{}x{}", produced.raster_width, produced.raster_height),
                produced.subject_coverage,
                prepare_ms,
                queue_ms,
                produced.inference_ms,
                produced.upload_ms,
                request_started.elapsed().as_millis() as u64
            );
            crate::tauri_commands::render_session::republish_after_raster_bind(app, photo_path);
            persist_produced_masks(app, matte_store, photo_path, false).await;
        }
        Err(error) if error == SUBJECT_PRODUCER_CANCELLED => {
            set_producer_status(producer_status, MaskProducerStatus::NotStarted);
            redlnx_common::trace_event!(
                "subject_mask",
                "session_id={} photo={} queue_ms={} total_ms={}",
                session_id,
                photo_path.display(),
                queue_ms,
                request_started.elapsed().as_millis() as u64
            );
            retry_latest_producers(app);
        }
        Err(error) => {
            set_producer_status(
                producer_status,
                MaskProducerStatus::Failed {
                    reason: short_failure_reason(&error),
                },
            );
            // The gate stays closed for this photo-generation: a broken
            // model/runtime must not retry on every slider move. Reopening
            // the photo retries.
            tracing::error!(
                target: "redlnx_app::mask_producer",
                photo = %photo_path.display(),
                error = %error,
                "subject mask producer failed — semantic masks keep the raster-less skip"
            );
        }
    }
}
