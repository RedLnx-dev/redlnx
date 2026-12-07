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

use super::interaction::BaseBuild;
use super::timing::timed_clone;
use super::{AppState, BackendTimings, CancelToken, EditSession};
use crate::tauri_commands::checkpoint_slots::{CheckpointSlot, TonescaleCheckpointSlot};
use std::sync::Arc;

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) struct CheckpointContext {
    pub(super) session_id: u64,
    pub(super) revision: u64,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) struct TonescaleCacheIdentity {
    pub(super) params_hash: u64,
    pub(super) max_dim: u32,
    pub(super) context: CheckpointContext,
}

pub(super) struct CachedTonescale {
    pub(super) identity: TonescaleCacheIdentity,
    pub(super) checkpoint: redlnx_render::preview::PreviewCheckpoint,
    pub(super) local_curves: Option<Arc<redlnx_render::LocalCurveSelections>>,
    /// The full-canvas regional analysis resolved from this checkpoint, if a
    /// regional request already paid for it. A pan of the same canvas reuses it.
    pub(super) analysis: Option<Arc<redlnx_render::pipeline::RegionAnalysis>>,
    #[cfg(feature = "gpu")]
    pub(super) device_twin: Option<redlnx_render::TonescaleDeviceCheckpoint>,
}

impl CachedTonescale {
    pub(super) fn matches(&self, expected: TonescaleCacheIdentity) -> bool {
        self.identity == expected
    }
}

/// The same edit's tonescale canvas at the largest tier below `max_dim`: the
/// reference a zoom region measures its display analysis on when the canvas
/// itself was never developed whole. The tier a base change kept counts too.
pub(super) fn reference_tonescale(
    session: &EditSession,
    max_dim: u32,
    params_hash: u64,
) -> Option<CachedTonescale> {
    let (tier, slot) = session
        .tonescale
        .iter()
        .chain(session.tonescale.kept())
        .filter(|(tier, slot)| {
            *tier < max_dim && slot.params_hash == params_hash && slot.checkpoint.is_available()
        })
        .max_by_key(|(tier, _)| *tier)?;
    Some(cached_slot(session, tier, slot))
}

/// The haze ambient the largest tier below `max_dim` measured on the same
/// dehaze input: what a zoom region of a canvas never developed whole takes.
/// The tier a base change kept counts too.
#[cfg(feature = "gpu")]
pub(super) fn reference_dehaze_ambient(
    session: &EditSession,
    max_dim: u32,
    input_hash: u64,
) -> Option<redlnx_render::operators::basic::dehaze::DehazeAmbient> {
    session
        .checkpoint
        .iter()
        .chain(session.checkpoint.kept())
        .filter(|(tier, _)| *tier < max_dim)
        .filter_map(|(tier, slot)| Some((tier, slot.checkpoint.dehaze_ambient_for(input_hash)?)))
        .max_by_key(|(tier, _)| *tier)
        .map(|(_, ambient)| ambient)
}

/// Point-in-time view of the tonescale slot of `max_dim`: Arcs only, no pixels.
pub(super) fn cached_tonescale(session: &EditSession, max_dim: u32) -> Option<CachedTonescale> {
    Some(cached_slot(
        session,
        max_dim,
        session.tonescale.get(max_dim)?,
    ))
}

pub(super) fn cached_slot(
    session: &EditSession,
    max_dim: u32,
    checkpoint: &TonescaleCheckpointSlot,
) -> CachedTonescale {
    CachedTonescale {
        identity: TonescaleCacheIdentity {
            params_hash: checkpoint.params_hash,
            max_dim,
            context: CheckpointContext::from_session(session),
        },
        checkpoint: checkpoint.checkpoint.clone(),
        local_curves: checkpoint.local_curves.clone(),
        analysis: checkpoint.analysis.clone(),
        #[cfg(feature = "gpu")]
        device_twin: checkpoint.device_twin.clone(),
    }
}

impl CheckpointContext {
    pub(super) fn from_session(session: &EditSession) -> Self {
        Self {
            session_id: session.session_id,
            revision: session.checkpoint_context_revision,
        }
    }

    pub(super) fn is_current(self, session: &EditSession) -> bool {
        session.session_id == self.session_id
            && session.checkpoint_context_revision == self.revision
    }
}

#[derive(Clone, Copy)]
pub(super) enum CheckpointTier {
    Economic,
    Spatial,
}

/// Commit one fully-computed cache seam, even when a newer edit generation has
/// arrived: RenderSession runs one render at a time, so no newer render wrote
/// a competing slot, and `(max_dim, params_hash)` still gates reuse.
///
/// Session-side changes (lens or base replacement, raster rebind) bump
/// `CheckpointContext::revision`, which discards this commit instead of
/// resurrecting an invalidated slot.
pub(super) fn cache_completed_checkpoint(
    state: &AppState,
    context: CheckpointContext,
    tier: CheckpointTier,
    max_dim: u32,
    params_hash: u64,
    checkpoint: redlnx_render::preview::PreviewCheckpoint,
) {
    let Ok(mut guard) = state.manual_edit.0.lock() else {
        return;
    };
    let Some(session) = guard.as_mut() else {
        return;
    };
    if !context.is_current(session) || !checkpoint.is_available() {
        return;
    }

    let slot = CheckpointSlot {
        params_hash,
        checkpoint,
    };
    match tier {
        CheckpointTier::Economic => session.economic.insert(max_dim, slot),
        CheckpointTier::Spatial => session.checkpoint.insert(max_dim, slot),
    }
    session.enforce_cache_budget();
}

/// Drop the economic and spatial checkpoints of `max_dim` whose pixels no
/// longer exist: a device-only checkpoint an external-compute pause revoked.
pub(super) fn forget_revoked_checkpoints(
    state: &AppState,
    context: CheckpointContext,
    max_dim: u32,
) {
    let Ok(mut guard) = state.manual_edit.0.lock() else {
        return;
    };
    let Some(session) = guard.as_mut() else {
        return;
    };
    if !context.is_current(session) {
        return;
    }
    for slots in [&mut session.economic, &mut session.checkpoint] {
        if slots
            .get(max_dim)
            .is_some_and(|slot| !slot.checkpoint.is_available())
        {
            slots.remove(max_dim);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn cache_completed_tonescale_checkpoint(
    state: &AppState,
    context: CheckpointContext,
    max_dim: u32,
    params_hash: u64,
    checkpoint: redlnx_render::preview::PreviewCheckpoint,
    local_curves: Option<redlnx_render::LocalCurveSelections>,
    #[cfg(feature = "gpu")] analysis: Option<Arc<redlnx_render::pipeline::RegionAnalysis>>,
    #[cfg(feature = "gpu")] device_twin: Option<redlnx_render::TonescaleDeviceCheckpoint>,
) {
    let Ok(mut guard) = state.manual_edit.0.lock() else {
        return;
    };
    let Some(session) = guard.as_mut() else {
        return;
    };
    if !context.is_current(session) || !checkpoint.is_available() {
        return;
    }

    // A revoked device mirror does not invalidate equivalent host pixels.
    #[cfg(feature = "gpu")]
    let device_twin = device_twin.filter(|twin| twin.resident_bytes() > 0);

    session.tonescale.insert(
        max_dim,
        TonescaleCheckpointSlot {
            params_hash,
            checkpoint,
            local_curves: local_curves.map(Arc::new),
            #[cfg(feature = "gpu")]
            analysis,
            #[cfg(not(feature = "gpu"))]
            analysis: None,
            #[cfg(feature = "gpu")]
            device_twin,
        },
    );
    session.enforce_cache_budget();
}

/// Ask the actor's next idle refine to build the tier's canvas checkpoints
/// (see `DevelopEditState::warm_checkpoints`).
#[cfg(feature = "gpu")]
pub(super) fn want_checkpoint_warm(state: &AppState, context: CheckpointContext) {
    if let Ok(mut guard) = state.manual_edit.0.lock()
        && let Some(session) = guard.as_mut()
        && context.is_current(session)
    {
        session.checkpoint_warm_wanted = true;
    }
}

pub(super) fn cache_native_detail_capture(
    state: &AppState,
    context: CheckpointContext,
    source_hash: u64,
    capture: &redlnx_render::operators::detail::sharpening_native::NativeDetailCapture,
) {
    let Ok(mut guard) = state.manual_edit.0.lock() else {
        return;
    };
    let Some(session) = guard.as_mut() else {
        return;
    };
    if !context.is_current(session) {
        return;
    }
    if session
        .sharpening_native
        .commit_capture(source_hash, capture)
    {
        session.enforce_cache_budget();
    }
}

/// `base=` values of the per-edit cost line: which tier served the preview
/// base. The two built tiers pay for a resize or base preparation, folded into
/// the line as a `preview_base` row.
pub(super) const BASE_HIT: &str = "hit";
pub(super) const BASE_DERIVED_HIT: &str = "derived-hit";
pub(super) const BASE_DERIVED_NEW: &str = "derived-new";
pub(super) const BASE_REBUILD: &str = "rebuild";
pub(super) const BASE_PREBUILT: &str = "prebuilt";

/// Make a freshly built base the session's own: every tier's checkpoints came
/// from the previous base and go. The largest tonescale tier below `max_dim`
/// of the edit `tonescale_hash` stays as a zoom region's reference only (see
/// [`reference_tonescale`]): a base superseded before its own tonescale must
/// not leave the next 1:1 without one. The largest spatial tier below
/// `max_dim` that measured a haze ambient stays for the same reason (see
/// [`reference_dehaze_ambient`]): a zoom that steps through a tier it never
/// develops would otherwise drop the ambient with that tier's base. `false` =
/// the session or its context moved on while the base was built.
pub(super) fn commit_built_base(
    state: &AppState,
    build: &BaseBuild,
    base: &Arc<redlnx_render::PreviewBase>,
    max_dim: u32,
    tonescale_hash: u64,
    cancel: &CancelToken,
    timings: &mut BackendTimings,
) -> Result<bool, String> {
    let cached = timed_clone(base, &mut timings.base_clone_us);
    let mut guard = state
        .manual_edit
        .0
        .lock()
        .map_err(|_| "manual-edit session lock poisoned")?;
    let Some(session) = guard.as_mut() else {
        return Ok(false);
    };
    if !build.matches_session(session) || session.checkpoint_context_revision != build.revision {
        return Ok(false);
    }
    session.invalidate_checkpoint_context();
    session.preview_base = Some(cached);
    session.current_base_max_dim = Some(max_dim);
    session.derived_bases.clear();
    session
        .checkpoint
        .clear_keeping(max_dim, |slot| slot.checkpoint.has_dehaze_ambient());
    session.economic.clear();
    session.tonescale.clear_keeping(max_dim, |slot| {
        slot.params_hash == tonescale_hash && slot.checkpoint.is_available()
    });
    session.sharpening_native.clear();
    session.enforce_cache_budget();
    if cancel.is_stale() {
        redlnx_common::trace_event!(
            "preview_base",
            "generation={} max_dim={}",
            cancel.generation(),
            max_dim
        );
    }
    Ok(true)
}
