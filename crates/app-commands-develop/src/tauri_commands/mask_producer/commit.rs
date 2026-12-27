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
// Binding produced rasters into the open session: the geometry they are
// bound to, the commit of a job's staging store, the photo's mask collateral
// written at the end of each producer chain, and the bindings an edit's
// geometry no longer matches.

use redlnx_engine::raster_store::RasterStore;
use redlnx_render::operators::masks_semantic::SemanticMaskKind;
use tauri::{AppHandle, Manager};

use super::{needs_mask_geometry, raster_store_is_current, set_producer_status};
use crate::state::AppState;
use crate::tauri_commands::manual_edit::{EditSession, MaskProducerStatus};

pub(crate) use redlnx_app::mask_source::{MaskSourceFingerprint, MaskSourceIdentity};

pub(crate) const SOURCE_IDENTITY_PENDING: &str = "mask source identity is not read yet";

/// Callers hold the manual-edit lock, so only a cached source identity is used;
/// [`prime_session_source`] or [`prime_source_then`] read the file beforehand.
pub(crate) fn session_geometry_key(
    session: &EditSession,
    lens: &redlnx_common::LensCorrections,
    film_negative: &redlnx_common::FilmNegativeSettings,
) -> Result<String, String> {
    let source = session
        .mask_source_fingerprint
        .cached()
        .ok_or(SOURCE_IDENTITY_PENDING)?;
    Ok(redlnx_engine::mask_geometry::geometry_key(
        &source,
        lens,
        film_negative,
        session.lens_profile.as_ref(),
    ))
}

/// Read the open photo's source identity outside the manual-edit lock.
pub(crate) async fn prime_session_source(app: &AppHandle) -> Result<(), String> {
    let (photo, source) = {
        let state = app.state::<AppState>();
        let guard = state
            .manual_edit
            .0
            .lock()
            .map_err(|_| "manual-edit session lock poisoned")?;
        let Some(session) = guard.as_ref() else {
            return Ok(());
        };
        (
            session.photo_path.clone(),
            session.mask_source_fingerprint.clone(),
        )
    };
    if source.cached().is_some() {
        return Ok(());
    }
    tauri::async_runtime::spawn_blocking(move || source.fingerprint(&photo).map(|_| ()))
        .await
        .map_err(|error| format!("mask source identity task failed: {error}"))?
}

/// Frame-path producers hold the session lock when they find the identity
/// missing: the file is read on a blocking worker, then `retry` runs again.
pub(crate) fn prime_source_then(
    app: &AppHandle,
    session: &EditSession,
    status: std::sync::Arc<std::sync::Mutex<MaskProducerStatus>>,
    retry: fn(&AppHandle),
) {
    let app = app.clone();
    let photo = session.photo_path.clone();
    let source = session.mask_source_fingerprint.clone();
    tauri::async_runtime::spawn(async move {
        let primed = tauri::async_runtime::spawn_blocking(move || source.fingerprint(&photo))
            .await
            .map_err(|error| format!("mask source identity task failed: {error}"))
            .and_then(|result| result);
        match primed {
            Ok(_) => {
                set_producer_status(&status, MaskProducerStatus::NotStarted);
                retry(&app);
            }
            Err(reason) => set_producer_status(&status, MaskProducerStatus::Failed { reason }),
        }
    });
}

/// A pass drawing for `geometry` still serves the open edit on `store`: a
/// distortion or profile drag moves the geometry at every sample, and a pass
/// of an old one stops at its next seam rather than drawing to the end and
/// failing at its commit. The locks are taken one after the other, never held
/// together.
pub(crate) fn pass_is_current(
    state: &AppState,
    store: &std::sync::Arc<RasterStore>,
    geometry: &str,
) -> bool {
    let Some((lens, film_negative)) = state.last_develop_state.lock().ok().and_then(|latest| {
        latest.as_ref().map(|edit| {
            (
                edit.adjustments.lens_corrections.clone(),
                edit.adjustments.film_negative,
            )
        })
    }) else {
        return false;
    };
    state.manual_edit.0.lock().ok().is_some_and(|guard| {
        guard
            .as_ref()
            .filter(|session| std::sync::Arc::ptr_eq(&session.raster_store, store))
            .is_some_and(|session| {
                session_geometry_key(session, &lens, &film_negative)
                    .is_ok_and(|key| key == geometry)
            })
    })
}

pub(crate) fn commit_staged_rasters(
    state: &AppState,
    store: &std::sync::Arc<RasterStore>,
    staging: &RasterStore,
    geometry: &str,
    kinds: &[SemanticMaskKind],
    exact_ids: &[&str],
) -> Result<(), String> {
    // Read from the model resolvers before the locks.
    let producers: Vec<String> = kinds.iter().map(|kind| kind_producer(*kind)).collect();
    let latest = state
        .last_develop_state
        .lock()
        .map_err(|_| "develop-state lock poisoned")?;
    let latest = latest.as_ref().ok_or("preview edit state is not ready")?;
    let guard = state
        .manual_edit
        .0
        .lock()
        .map_err(|_| "manual-edit session lock poisoned")?;
    let session = guard
        .as_ref()
        .filter(|session| std::sync::Arc::ptr_eq(&session.raster_store, store))
        .ok_or(redlnx_engine::mask_producer::SUBJECT_PRODUCER_CANCELLED)?;
    if session_geometry_key(
        session,
        &latest.adjustments.lens_corrections,
        &latest.adjustments.film_negative,
    )? != geometry
    {
        return Err(redlnx_engine::mask_producer::SUBJECT_PRODUCER_CANCELLED.into());
    }
    for &mask_id in exact_ids {
        let (id, _) = staging
            .bound_mask_entry(mask_id)
            .ok_or("produced click raster is unavailable")?;
        if store
            .bound_mask_entry(mask_id)
            .is_some_and(|(previous, _)| previous != id)
        {
            return Err("a changed click selection requires a new mask id".into());
        }
    }
    for (&kind, producer) in kinds.iter().zip(&producers) {
        let (id, entry) = staging
            .kind_binding(kind)
            .ok_or("produced raster is unavailable")?;
        store.import_raster(id.clone(), entry);
        store.set_producer(&id, producer);
        store.bind_kind_with_geometry(kind, id, geometry);
        let status = match kind {
            SemanticMaskKind::Subject | SemanticMaskKind::Background => {
                Some(&session.mask_producer_status)
            }
            kind if kind.is_landscape() => Some(&session.sky_producer_status),
            _ => None,
        };
        if let Some(status) = status {
            let mut status = status
                .lock()
                .map_err(|_| "mask producer status lock poisoned")?;
            // The sky a landscape's subject drew leaves a sky producer in
            // flight to mark itself: Ready here, its gate would start a second
            // pass for the regions still unbound.
            if !(kind.is_landscape() && matches!(*status, MaskProducerStatus::InFlight)) {
                *status = MaskProducerStatus::Ready;
            }
        }
    }
    for &mask_id in exact_ids {
        let (id, entry) = staging
            .bound_mask_entry(mask_id)
            .ok_or("produced click raster is unavailable")?;
        store.import_raster(id.clone(), entry);
        if let Some(producer) = staging.producer(&id) {
            store.set_producer(&id, &producer);
        }
        store.bind_mask_with_geometry(mask_id, id, geometry);
        store.require_exact_mask(mask_id);
    }
    Ok(())
}

/// The producer identity of a semantic layer this build draws: its family's.
pub(crate) fn kind_producer(kind: SemanticMaskKind) -> String {
    use redlnx_app::mask_selection::{ProducerFamily, producer_identity};
    producer_identity(match kind {
        SemanticMaskKind::Subject | SemanticMaskKind::Background => ProducerFamily::Subject,
        SemanticMaskKind::Depth => ProducerFamily::Depth,
        _ => ProducerFamily::Landscape,
    })
}

/// Before a producer pass: the session's layers `kinds` bound from the
/// photo's collateral where this build's producer already drew them for
/// `geometry` (a mask an undo or a history jump brings back). True when all
/// are bound, and no pass is needed.
pub(super) async fn restore_from_collateral(
    app: &AppHandle,
    store: &std::sync::Arc<RasterStore>,
    photo_path: &std::path::Path,
    owner: Option<uuid::Uuid>,
    geometry: &str,
    kinds: &[SemanticMaskKind],
    optional: &[SemanticMaskKind],
) -> bool {
    let Ok(placement) = app.state::<AppState>().collateral_placement() else {
        return false;
    };
    let (store, photo, geometry) = (store.clone(), photo_path.to_path_buf(), geometry.to_owned());
    let (kinds, optional) = (kinds.to_vec(), optional.to_vec());
    let restored = tauri::async_runtime::spawn_blocking(move || {
        let all = redlnx_app::mask_selection::restore_layers(
            &photo, &placement, &store, owner, &geometry, &kinds,
        )?;
        if all {
            redlnx_app::mask_selection::restore_layers(
                &photo, &placement, &store, owner, &geometry, &optional,
            )?;
        }
        Ok::<_, String>(all)
    })
    .await
    .map_err(|error| format!("mask collateral task panicked: {error}"))
    .and_then(|result| result);
    match restored {
        Ok(all) => all,
        Err(error) => {
            tracing::warn!(
                target: "redlnx_app::mask_producer",
                photo = %photo_path.display(),
                %error,
                "mask collateral unreadable before a producer pass; the producer runs"
            );
            false
        }
    }
}

/// The session stores a pass still to come will bind into (the subject's
/// edge, the people by the sky), one entry per pass.
static FOLLOW_UPS: std::sync::Mutex<Vec<std::sync::Weak<RasterStore>>> =
    std::sync::Mutex::new(Vec::new());

pub(super) fn follow_up_started(store: &std::sync::Arc<RasterStore>) {
    if let Ok(mut pending) = FOLLOW_UPS.lock() {
        pending.retain(|entry| entry.strong_count() > 0);
        pending.push(std::sync::Arc::downgrade(store));
    }
}

/// A producer pass of the open photo ended, bound or skipped: the session's
/// masks are written to the photo's collateral, which a reopen restores
/// instead of running the producers. While a follow-up pass is to come its
/// end writes them: a subject written before its edge would reopen without it.
pub(super) async fn persist_produced_masks(
    app: &AppHandle,
    store: &std::sync::Arc<RasterStore>,
    photo_path: &std::path::Path,
    follow_up_ended: bool,
) {
    // A live entry keeps its allocation, so its address names this store.
    let same = |entry: &std::sync::Weak<RasterStore>| {
        std::ptr::eq(entry.as_ptr(), std::sync::Arc::as_ptr(store))
    };
    let pending = FOLLOW_UPS.lock().is_ok_and(|mut pending| {
        if follow_up_ended && let Some(at) = pending.iter().position(same) {
            pending.swap_remove(at);
        }
        pending.iter().any(same)
    });
    let state = app.state::<AppState>();
    if !pending && raster_store_is_current(&state, store) {
        crate::tauri_commands::manual_edit::persist_session_masks(&state, photo_path).await;
    }
}

/// Runs on every develop state push: no filesystem access and no mask error.
/// Bindings follow the edit's geometry; an exact selection that no longer
/// matches applies nothing until its geometry returns.
pub(crate) fn invalidate_geometry_for_edit(
    state: &AppState,
    adjustments: &redlnx_common::DevelopSettings,
) -> Result<(), String> {
    let mut guard = state
        .manual_edit
        .0
        .lock()
        .map_err(|_| "manual-edit session lock poisoned")?;
    let Some(session) = guard.as_mut() else {
        return Ok(());
    };
    if !needs_mask_geometry(adjustments) {
        return Ok(());
    }
    let store = &session.raster_store;
    let click_ids = redlnx_app::mask_selection::click_selection_ids(adjustments);
    // A mask that arrived after the photo opened (a pasted or re-read edit)
    // must not resolve to the shared subject layer meanwhile.
    for id in &click_ids {
        store.require_exact_mask(id);
    }
    // Nothing is bound to a geometry before the source identity is read.
    let Ok(geometry) = session_geometry_key(
        session,
        &adjustments.lens_corrections,
        &adjustments.film_negative,
    ) else {
        return Ok(());
    };
    let mut changed = false;
    for id in click_ids {
        if store
            .mask_geometry_key(&id)
            .is_some_and(|key| key != geometry)
        {
            store.mark_mask_unavailable(&id, redlnx_app::mask_selection::GEOMETRY_CHANGED);
            changed = true;
        } else if store.restore_held_mask(&id, &geometry) {
            changed = true;
        }
    }
    for kind in SemanticMaskKind::ALL {
        let status = match kind {
            SemanticMaskKind::Subject | SemanticMaskKind::Background => {
                &session.mask_producer_status
            }
            SemanticMaskKind::Depth => &session.depth_producer_status,
            _ => &session.sky_producer_status,
        };
        if store.kind_binding(kind).is_some()
            && store.kind_geometry_key(kind).as_deref() != Some(&geometry)
        {
            store.unbind_kind(kind);
            let mut status = status
                .lock()
                .map_err(|_| "mask producer status lock poisoned")?;
            if !matches!(*status, MaskProducerStatus::InFlight) {
                *status = MaskProducerStatus::NotStarted;
            }
            changed = true;
        }
    }
    if changed {
        session.invalidate_checkpoint_context();
        session.checkpoint.clear();
        session.economic.clear();
        session.tonescale.clear();
        session.sharpening_native.clear();
    }
    Ok(())
}

/// The session's subject is the people draft: committed without a geometry
/// key, which the producer's commit, the collateral restore and the export
/// always carry. A save skips it, and the subject model still draws over it.
pub(super) fn is_subject_draft(store: &RasterStore) -> bool {
    store.kind_binding(SemanticMaskKind::Subject).is_some()
        && store.kind_geometry_key(SemanticMaskKind::Subject).is_none()
}
