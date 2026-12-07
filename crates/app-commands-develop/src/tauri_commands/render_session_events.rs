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

use super::{AppState, BackendTimings, CancelToken, DevelopEditState, DevelopFrame};
use crate::tauri_commands::develop_frame_payload::{
    DevelopFrameDelivery, admits_collateral, deliver,
};
use redlnx_common::DevelopSettings;
use redlnx_engine::render_session::{
    EmitResult, RenderKind, RenderOutcome, RenderTerminal, SessionEvent,
};
use serde::Serialize;
use tauri::AppHandle;
use tauri::{Emitter, Manager};

/// `render-session://error` event payload: an error carries its generation,
/// and the session stays alive.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RenderErrorPayload {
    pub(super) photo_id: String,
    pub(super) generation: u64,
    pub(super) message: String,
    /// Stable id the client localizes instead of showing `message`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) code: Option<&'static str>,
}

/// `render-session://refine-start` event payload: a quality pass of the edit
/// on screen just reached the backend — the idle refine after an edit or a
/// viewport asking another region or density. It drives the footer indicator,
/// which names what the pass covers.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RefineStartPayload {
    pub(super) photo_id: String,
    pub(super) generation: u64,
    /// Only the visible rectangle of the canvas, not the whole photo.
    pub(super) region: bool,
    /// At the photo's native density, not an intermediate whole-frame tier.
    pub(super) native: bool,
}

impl RefineStartPayload {
    pub(super) fn of(photo_id: &str, generation: u64, state: &DevelopEditState) -> Self {
        Self {
            photo_id: photo_id.to_string(),
            generation,
            region: state.refine_region.is_some(),
            // The render's own tier rule: no target means the native long side,
            // and the plan marks a target that reaches it as `full_res`.
            native: state.full_res || state.refine_max_dim.is_none(),
        }
    }
}

pub(super) fn emit_session_event(
    app: &AppHandle,
    photo_id: &str,
    event: SessionEvent<DevelopFrame>,
) -> EmitResult {
    match event {
        SessionEvent::Frame {
            generation,
            edit_id,
            frame,
        } => {
            let emit_started_at = std::time::Instant::now();
            let DevelopFrame {
                payload,
                width,
                height,
                full_res,
                warning,
                denoise_unavailable,
                max_dim,
                region,
                pending_collateral,
                scope_readout,
                nr_pending,
                provisional,
                producer_adjustments,
                baseline,
            } = frame;
            let delivered = deliver(
                app,
                DevelopFrameDelivery {
                    photo_id,
                    generation,
                    coherence_id: edit_id,
                    width,
                    height,
                    full_res,
                    max_dim,
                    region,
                    nr_pending,
                    provisional,
                    baseline,
                    payload,
                },
            );
            let admitted = admits_collateral(&delivered);
            if admitted && let Some(adjustments) = producer_adjustments.as_ref() {
                crate::tauri_commands::mask_producer::maybe_start_subject_producer(
                    app,
                    adjustments,
                );
                crate::tauri_commands::mask_producer::maybe_start_sky_producer(app, adjustments);
                crate::tauri_commands::depth_map::maybe_start_depth_producer(app, adjustments);
                crate::tauri_commands::selection_producer::maybe_start_selection_producer(
                    app,
                    adjustments,
                );
            }
            if admitted && let Some(pending) = pending_collateral.as_deref() {
                redlnx_app::collateral_jobs::schedule(pending);
            }
            // Admitted like the collateral: a frame that never reached the
            // viewer has no read-out. This is the compressed fallback's path;
            // the native path publishes its buckets inside `deliver`.
            if admitted && let Some(readout) = scope_readout {
                app.state::<AppState>()
                    .scopes
                    .publish(crate::tauri_commands::scope_readout::PendingReadout { readout });
            }
            let result = EmitResult {
                dispatch_us: emit_started_at.elapsed().as_micros(),
                failed: delivered.is_err(),
                completed_at: Some(std::time::Instant::now()),
            };
            if let Some(message) = warning {
                let _ = app.emit(
                    "render-session://error",
                    RenderErrorPayload {
                        photo_id: photo_id.to_string(),
                        generation,
                        message,
                        code: None,
                    },
                );
            }
            if denoise_unavailable {
                let _ = app.emit(
                    "render-session://error",
                    RenderErrorPayload {
                        photo_id: photo_id.to_string(),
                        generation,
                        message: "AI Denoise could not run on this photo: shown without it".into(),
                        code: Some("aiDenoiseUnavailable"),
                    },
                );
            }
            result
        }
        SessionEvent::Error {
            generation,
            message,
        } => {
            let payload = RenderErrorPayload {
                photo_id: photo_id.to_string(),
                generation,
                message,
                code: None,
            };
            let emit_started_at = std::time::Instant::now();
            let emitted = app.emit("render-session://error", payload);
            EmitResult {
                dispatch_us: emit_started_at.elapsed().as_micros(),
                failed: emitted.is_err(),
                completed_at: Some(std::time::Instant::now()),
            }
        }
        // The backend announces every quality pass with its coverage; the
        // actor's timer event would announce the idle refine a second time.
        SessionEvent::RefineStarted { .. } => EmitResult::default(),
    }
}

pub(super) fn emit_terminal_cost(terminal: RenderTerminal) {
    let line = format_terminal_cost_line(&terminal);
    redlnx_common::trace_event!("edit_cost", "{line}");
    let scheduler = format_scheduler_line(&terminal);
    redlnx_common::trace_event!("render_scheduler", "{scheduler}");
}

pub(super) fn format_scheduler_line(terminal: &RenderTerminal) -> String {
    let pass_in_flight = match terminal.kind {
        RenderKind::Provisional => "provisional",
        RenderKind::Interactive => "interactive",
        RenderKind::Reference => "reference",
        RenderKind::Full => "full",
        RenderKind::DenoisePlane => "denoise-plane",
    };
    let operator = terminal
        .backend
        .operator_timings
        .last()
        .map_or(terminal.backend.cut, |(name, _)| *name);
    let timestamp = |value: Option<u128>| {
        value
            .map(|us| us.to_string())
            .unwrap_or_else(|| "none".to_string())
    };
    format!(
        "generation={} tier={} operator={} pass_in_flight={} cancel_requested_at={} cancel_observed_at={} queue_wait_ms={:.3} operator_residue_ms={:.3} admission_decision={}",
        terminal.generation,
        terminal.backend.max_dim,
        operator,
        pass_in_flight,
        timestamp(terminal.cancel_requested_at_us),
        timestamp(terminal.cancel_observed_at_us),
        terminal.submit_to_start_us as f64 / 1000.0,
        terminal.operator_residue_us as f64 / 1000.0,
        terminal.admission_decision,
    )
}

pub(super) fn outcome_wire_name(outcome: RenderOutcome) -> &'static str {
    match outcome {
        RenderOutcome::Emitted => "emitted",
        RenderOutcome::CompletedWithoutFrame => "completed_without_frame",
        RenderOutcome::SupersededBeforeBackend => "superseded_before_backend",
        RenderOutcome::SupersededInBackend => "superseded_in_backend",
        RenderOutcome::DroppedAtEmitGate => "dropped_at_emit_gate",
        RenderOutcome::Error => "error",
    }
}

pub(super) fn format_terminal_cost_line(terminal: &RenderTerminal) -> String {
    use redlnx_render::edit_cost::{EditCost, EditEnvelope, EditKind, format_line};

    let kind = match terminal.kind {
        RenderKind::Provisional => EditKind::Provisional,
        RenderKind::Interactive => EditKind::Interactive,
        RenderKind::Reference => EditKind::Reference,
        RenderKind::Full => EditKind::Full {
            trigger: FULL_RES_TRIGGER,
            dt_ms: terminal.backend.refine_dt_ms,
        },
        RenderKind::DenoisePlane => EditKind::Full {
            trigger: "denoise-plane",
            dt_ms: terminal.backend.refine_dt_ms,
        },
    };
    let outcome = outcome_wire_name(terminal.outcome);
    let changed = if terminal.backend.changed.is_empty() {
        "unknown"
    } else {
        &terminal.backend.changed
    };
    format_line(
        &EditCost {
            id: terminal.edit_id,
            kind,
            changed,
            cut: terminal.backend.cut,
            base: terminal.backend.base,
            max_dim: terminal.backend.max_dim,
        },
        &terminal.backend.operator_timings,
        &EditEnvelope {
            generation: terminal.generation,
            outcome,
            coalesced_before_start: terminal.coalesced_before_start,
            submit_to_start_us: terminal.submit_to_start_us,
            manual_lock_wait_us: terminal.backend.manual_lock_wait_us,
            manual_lock_held_us: terminal.backend.manual_lock_held_us,
            base_clone_us: terminal.backend.base_clone_us,
            derived_clone_us: terminal.backend.derived_clone_us,
            checkpoint_clone_us: terminal.backend.checkpoint_clone_us,
            base_prepare_us: terminal.backend.base_prepare_us,
            develop_chain_us: terminal.backend.develop_chain_us,
            look_classify_us: terminal.backend.look_classify_us,
            display_cm_us: terminal.backend.display_cm_us,
            jpeg_encode_us: terminal.backend.jpeg_encode_us,
            backend_total_us: terminal.backend_total_us,
            emit_dispatch_us: terminal.emit_dispatch_us,
            end_to_end_us: terminal.end_to_end_us,
        },
    )
}

pub(super) const FULL_RES_TRIGGER: &str = "refine-or-zoom";

/// Attach the existing edit-cost diff/refine context to the actor-owned
/// identity. Logging waits until the actor knows the terminal outcome and the
/// Tauri dispatch has returned.
pub(super) fn record_edit_cost_context(
    state: &AppState,
    adjustments: &DevelopSettings,
    cancel: &CancelToken,
    timings: &mut BackendTimings,
) {
    use redlnx_render::edit_cost::AdjustmentsSnapshot;

    let Ok(mut guard) = state.manual_edit.0.lock() else {
        return;
    };
    let Some(session) = guard.as_mut() else {
        return;
    };
    let trail = &mut session.edit_cost;
    let snapshot = AdjustmentsSnapshot::of(adjustments);
    timings.changed = snapshot.changed_since(trail.previous.as_ref());
    trail.id = cancel.edit_id();
    if cancel.kind() == RenderKind::Full {
        timings.refine_dt_ms = trail
            .interactive_at
            .map_or(0, |at| at.elapsed().as_millis() as u64);
    } else {
        trail.previous = Some(snapshot);
        trail.interactive_at = Some(std::time::Instant::now());
    }
}
