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

use super::{AppState, DevelopEditState, preview_memory};
use redlnx_common::resource_budget::need;
use redlnx_engine::render_session::{CancelToken, RenderKind};
use std::borrow::Cow;

pub(super) fn prepare_frame_source(
    state: &AppState,
    source_edit: &mut Cow<'_, DevelopEditState>,
    cancel: &CancelToken,
    denoise_placement: &mut Option<redlnx_catalog::CollateralPlacement>,
) -> Result<Option<u128>, String> {
    let edit = source_edit.as_ref();
    let provisional = cancel.kind() == RenderKind::Provisional;
    let sensor_nr = edit.adjustments.ai_denoise.model != redlnx_common::AiDenoiseModel::RawNind;
    let mut requested_dcp =
        redlnx_app::camera_looks::resolve_imported_dcp(&edit.adjustments.camera_profile);
    // Building the NR plan can wait on the ncnn probe: not under the lock.
    let nr_plan = state.nr_plan();

    // Phase 1: decide RAW replacement under the lock, perform the expensive
    // decode without it, then commit only to the same session/revision.
    let decode_snapshot = {
        let mut guard = state
            .manual_edit
            .0
            .lock()
            .map_err(|_| "manual-edit session lock poisoned")?;
        let session = guard
            .as_mut()
            .ok_or_else(|| "no photo loaded — open a render session first".to_string())?;
        // A hand change to Sensor Denoise is the user's go: the hold ends. The
        // before/after baseline renders other adjustments and says nothing.
        if !source_edit.baseline_hold
            && session
                .denoise_held
                .is_some_and(|held| held != source_edit.adjustments.ai_denoise)
        {
            session.denoise_held = None;
        }
        if session.frame.is_rendered_source() {
            let bound = source_edit.to_mut();
            bound.adjustments =
                redlnx_render::nonraw::bind_source_adjustments(&bound.adjustments, true)
                    .into_owned();
            requested_dcp = None;
        }
        if session.frame.skips_sensor_denoise() || session.denoise_held.is_some() {
            source_edit.to_mut().denoise_strength = 0.0;
            *denoise_placement = None;
        }
        let edit = source_edit.as_ref();
        let denoise_strength = if edit.drag.as_deref() == Some("ai_denoise_strength") {
            session
                .preview_base
                .as_ref()
                .map_or(0.0, |base| base.denoise_strength)
        } else {
            (edit.denoise_strength / 100.0).clamp(0.0, 1.0)
        };
        let source_present = session.frame.bayer_model_source().is_some();
        let route_requests_bayer = !sensor_nr
            && redlnx_render::operators::ai_denoise_bayer::source_requested(
                denoise_strength,
                Some(nr_plan.as_ref()),
            );
        let source_supported = session.frame.supports_bayer_model_source();
        let enrich_now = bayer_source_wanted(
            cancel.kind(),
            denoise_strength,
            route_requests_bayer,
            source_supported,
        );
        (
            bayer_source_action(
                session.active_dcp_path != requested_dcp,
                enrich_now,
                provisional
                    || bayer_source_retained(
                        denoise_strength,
                        route_requests_bayer,
                        source_supported,
                    ),
                source_present,
            ),
            session.session_id,
            session.checkpoint_context_revision,
            session.photo_path.clone(),
            session.frame.clone(),
        )
    };
    let dcp_prepare_started_at = std::time::Instant::now();
    match decode_snapshot.0 {
        BayerSourceAction::Decode { enriched } => {
            let pixels =
                (decode_snapshot.4.width as u64).saturating_mul(decode_snapshot.4.height as u64);
            let Some(_decode_memory) =
                preview_memory().acquire(pixels.saturating_mul(need::DECODE), || cancel.is_stale())
            else {
                return Ok(None);
            };
            let frame = redlnx_render::nonraw::decode_photo_frame(
                &decode_snapshot.3,
                requested_dcp.as_deref(),
                redlnx_core::RawDecodeOptions {
                    bayer_model_source: enriched,
                },
            )
            .map_err(|error| format!("camera-profile RAW decode failed: {error}"))?;
            if cancel.is_stale() {
                return Ok(None);
            }
            let mut guard = state
                .manual_edit
                .0
                .lock()
                .map_err(|_| "manual-edit session lock poisoned")?;
            let Some(session) = guard.as_mut() else {
                return Ok(None);
            };
            if session.session_id != decode_snapshot.1
                || session.checkpoint_context_revision != decode_snapshot.2
                || cancel.is_stale()
            {
                return Ok(None);
            }
            session.replace_frame(frame, requested_dcp.clone());
            if enriched {
                session.bayer_source_decode_count += 1;
            }
        }
        BayerSourceAction::Drop => {
            // `RawLinearFrame::clone` shares the ordinary RAW buffer, so detach
            // the optional Bayer plane outside the session lock as well. A
            // racing older render may still hold the Arc; the commit gate
            // below prevents this snapshot from replacing newer state.
            let mut frame = decode_snapshot.4;
            std::sync::Arc::make_mut(&mut frame).drop_bayer_model_source();
            if cancel.is_stale() {
                return Ok(None);
            }
            let mut guard = state
                .manual_edit
                .0
                .lock()
                .map_err(|_| "manual-edit session lock poisoned")?;
            if let Some(session) = guard.as_mut()
                && session.session_id == decode_snapshot.1
                && session.checkpoint_context_revision == decode_snapshot.2
            {
                session.replace_frame(
                    std::sync::Arc::unwrap_or_clone(frame),
                    requested_dcp.clone(),
                );
            }
        }
        BayerSourceAction::Keep => {}
    }
    Ok(Some(dcp_prepare_started_at.elapsed().as_micros()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BayerSourceAction {
    Keep,
    Drop,
    Decode { enriched: bool },
}

fn bayer_source_action(
    dcp_changed: bool,
    enrich_now: bool,
    retain_source: bool,
    source_present: bool,
) -> BayerSourceAction {
    if dcp_changed {
        BayerSourceAction::Decode {
            enriched: enrich_now,
        }
    } else if enrich_now && !source_present {
        BayerSourceAction::Decode { enriched: true }
    } else if !retain_source && source_present {
        BayerSourceAction::Drop
    } else {
        BayerSourceAction::Keep
    }
}

fn bayer_source_wanted(
    kind: RenderKind,
    strength: f32,
    route_requests_bayer: bool,
    source_supported: bool,
) -> bool {
    strength > 0.0 && kind == RenderKind::DenoisePlane && route_requests_bayer && source_supported
}

fn bayer_source_retained(
    strength: f32,
    route_requests_bayer: bool,
    source_supported: bool,
) -> bool {
    strength > 0.0 && route_requests_bayer && source_supported
}
