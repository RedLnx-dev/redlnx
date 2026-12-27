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

use super::DEPTH_SUPERSEDED;
use super::request::prepare_for_session;
use crate::state::AppState;
use crate::tauri_commands::manual_edit::MaskProducerStatus;
use redlnx_render::operators::masks_semantic::SemanticMaskKind;
use tauri::{AppHandle, Manager};

pub(crate) fn maybe_start_depth_producer(
    app: &AppHandle,
    adjustments: &redlnx_common::DevelopSettings,
) {
    if !wants_depth_adjustments(adjustments) {
        return;
    }
    let state = app.state::<AppState>();
    let source_edit = (
        adjustments.lens_corrections.clone(),
        adjustments.film_negative,
    );
    let (lens, negative) = &source_edit;
    let (session_id, status) = {
        let Ok(guard) = state.manual_edit.0.lock() else {
            return;
        };
        let Some(session) = guard.as_ref() else {
            return;
        };
        if session.preview_base.is_none() && session.derived_bases.largest().is_none() {
            return;
        }
        let Ok(mut status) = session.depth_producer_status.lock() else {
            return;
        };
        let geometry =
            match super::super::mask_producer::session_geometry_key(session, lens, negative) {
                Ok(geometry) => geometry,
                Err(error) if error == super::super::mask_producer::SOURCE_IDENTITY_PENDING => {
                    if matches!(*status, MaskProducerStatus::InFlight) {
                        return;
                    }
                    *status = MaskProducerStatus::InFlight;
                    drop(status);
                    let status = session.depth_producer_status.clone();
                    super::super::mask_producer::prime_source_then(
                        app,
                        session,
                        status,
                        retry_latest_depth,
                    );
                    return;
                }
                Err(_) => return,
            };
        if !needs_production(
            &status,
            session
                .raster_store
                .kind_geometry_key(SemanticMaskKind::Depth)
                .as_deref(),
            &geometry,
        ) {
            return;
        }
        *status = MaskProducerStatus::InFlight;
        (session.session_id, session.depth_producer_status.clone())
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let result = prepare_for_session(app.clone(), Some(session_id), Some(source_edit)).await;
        let retry_latest = result.is_ok()
            || result
                .as_ref()
                .is_err_and(|error| error.as_str() == DEPTH_SUPERSEDED);
        if let Ok(mut status) = status.lock()
            && let Err(reason) = result
        {
            *status = if reason == DEPTH_SUPERSEDED {
                MaskProducerStatus::NotStarted
            } else {
                MaskProducerStatus::Failed { reason }
            };
        }
        if retry_latest {
            let same_session = app
                .state::<AppState>()
                .manual_edit
                .0
                .lock()
                .ok()
                .is_some_and(|guard| {
                    guard
                        .as_ref()
                        .is_some_and(|session| session.session_id == session_id)
                });
            if same_session {
                retry_latest_depth(&app);
            }
        }
    });
}

fn retry_latest_depth(app: &AppHandle) {
    let latest = super::super::mask_producer::latest_adjustments(app);
    if let Some(latest) = latest {
        maybe_start_depth_producer(app, &latest);
    }
}

fn wants_depth_adjustments(adjustments: &redlnx_common::DevelopSettings) -> bool {
    wants_depth(&adjustments.masks)
        || adjustments.lens_blur.as_ref().is_some_and(|blur| {
            blur.enabled && blur.depth_focus.is_some() && blur.blur_amount >= 0.5
        })
}

/// Once per photo, and again whenever the edit's lens corrections leave the
/// frame the bound depth was measured on: a stale depth blurs and selects
/// other pixels than the ones it describes.
fn needs_production(
    status: &MaskProducerStatus,
    produced_for: Option<&str>,
    geometry: &str,
) -> bool {
    match status {
        MaskProducerStatus::NotStarted => true,
        MaskProducerStatus::InFlight => false,
        MaskProducerStatus::Ready => produced_for != Some(geometry),
        MaskProducerStatus::Failed { .. } => {
            produced_for.is_some_and(|previous| previous != geometry)
        }
    }
}

fn wants_depth(masks: &[redlnx_common::Mask]) -> bool {
    masks.iter().any(|mask| match mask {
        redlnx_common::Mask::DepthRange(mask) => mask.enabled,
        redlnx_common::Mask::Combined(mask) => mask.enabled && wants_depth(&mask.components),
        _ => false,
    })
}
