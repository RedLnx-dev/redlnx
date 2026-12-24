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

use super::DevelopBackend;
use super::events::{emit_session_event, emit_terminal_cost};
use crate::state::AppState;
use crate::tauri_commands::manual_edit::{
    EditPhotoMetadata, PreparedEditSource, build_edit_session, prepare_edit_source,
};
use crate::tauri_commands::{library, library_file_ops, mask_producer};
use redlnx_catalog::PgPool;
use redlnx_core::RawLinearFrame;
use redlnx_engine::render_session::RenderSession;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Manager, State};

pub(super) async fn open(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<Option<EditPhotoMetadata>, String> {
    let opened_at = std::time::Instant::now();
    let path_buf = std::path::PathBuf::from(&path);
    redlnx_common::trace::switch_begin(&path_buf);
    check_openable(&path_buf)?;
    #[cfg(feature = "gpu")]
    state.native_preview.begin_photo(&path);
    #[cfg(feature = "gpu")]
    state.scopes.attach_notifier(app.clone());
    // A read-out of the photo being left behind would be drawn under the new
    // one: the slot carries no photo id precisely because it is emptied here.
    state.scopes.clear();
    let navigation = state.develop_navigation.claim();
    let Some(_open_turn) = state.develop_navigation.wait_turn(&navigation).await else {
        return Ok(superseded_open(&path_buf, "turn"));
    };

    let previous = state
        .render_session
        .lock()
        .map_err(|_| "render-session slot poisoned")?
        .take();
    let closed_at = std::time::Instant::now();
    if let Some(session) = previous {
        session.close().await;
    }
    let close_ms = closed_at.elapsed().as_millis() as u64;
    // The photo being left takes its last settled frame to the library.
    crate::tauri_commands::develop_preview::publish_if_dirty(&state);

    // The close above always runs (the previous actor must stop before this
    // one starts); a newer navigation can supersede the open from here on.
    if navigation.is_stale() {
        return Ok(superseded_open(&path_buf, "decode"));
    }

    let source_at = std::time::Instant::now();
    // The job's kept scene scores key the look with the photo's own: read
    // with the source, whether a look is loaded now or later in the session,
    // so a photo's key never depends on which read lands first.
    let job_scores = crate::tauri_commands::mood_look::read_job_scores(&path);
    // The open's own pool: library indexing can hold the shared one.
    let source = read_edit_source(&state, library::develop_open_pool(), &path);
    let ((decoded, prepared), job_scores) = tokio::join!(source, job_scores);
    // Both source readers finish before their inputs can become a session.
    if navigation.is_stale() {
        // The decode is done: a step back to this photo takes it instead of
        // decoding the RAW again.
        if let Ok((frame, _, source, _)) = decoded {
            state
                .develop_prefetch
                .offer(path_buf.clone(), frame, source);
        }
        return Ok(superseded_open(&path_buf, "session"));
    }
    let (frame, frame_source, source_fingerprint, decode_ms) = decoded?;
    let (prepared, catalog_develop, catalog_ms, metadata_ms) = prepared?;
    source_fingerprint.validate(&path_buf)?;
    let source_ms = source_at.elapsed().as_millis() as u64;
    let session_at = std::time::Instant::now();
    let (mut edit_session, metadata) =
        build_edit_session(&state, path.clone(), prepared, frame, source_fingerprint)?;
    edit_session.catalog_develop = catalog_develop;
    edit_session.job_scores = job_scores;
    let session_ms = session_at.elapsed().as_millis() as u64;
    if navigation.is_stale() {
        return Ok(superseded_open(&path_buf, "install"));
    }

    let emitter_app = app.clone();
    #[cfg(feature = "gpu")]
    let terminal_app = app.clone();
    let session = RenderSession::open(
        Arc::new(DevelopBackend {
            app: app.clone(),
            photo_id: path.clone(),
        }),
        move |event| emit_session_event(&emitter_app, &path, event),
        move |terminal| {
            #[cfg(feature = "gpu")]
            {
                let state = terminal_app.state::<AppState>();
                if let Some(follow_up) = state.native_preview.finish_region(&terminal) {
                    super::submit_viewport_demand(
                        &state,
                        false,
                        follow_up == crate::native_preview_presenter::ViewportFollowUp::WholeFrame,
                    );
                }
            }
            emit_terminal_cost(terminal);
        },
    );
    // A save that landed during this open's decode marked the photo being
    // replaced after the check above: catch it before the session goes.
    crate::tauri_commands::develop_preview::publish_if_dirty(&state);
    let left = state
        .manual_edit
        .0
        .lock()
        .map_err(|_| "manual-edit session lock poisoned")?
        .replace(edit_session);
    // The photo left stays decoded for a step back. A frame decoded for a
    // camera profile is not the one an open decodes.
    if let Some(left) = left.filter(|left| left.active_dcp_path.is_none()) {
        crate::tauri_commands::develop_prefetch::install(&app);
        state.develop_prefetch.keep(
            left.photo_path.clone(),
            (*left.frame).clone(),
            left.mask_source_fingerprint.clone(),
        );
    }
    *state
        .render_session
        .lock()
        .map_err(|_| "render-session slot poisoned")? = Some(session);
    prepare_auto_face_detector(app.clone());

    redlnx_common::trace_event!(
        "edit_cost",
        "open-cost frame={frame_source} close_ms={close_ms} decode_ms={decode_ms} catalog_ms={catalog_ms} metadata_ms={metadata_ms} source_ms={source_ms} session_ms={session_ms} total_ms={} photo={}",
        opened_at.elapsed().as_millis(),
        path_buf.file_name().unwrap_or_default().to_string_lossy()
    );
    Ok(Some(metadata))
}

/// Refuses a path Develop must not open.
pub(crate) fn check_openable(path_buf: &std::path::Path) -> Result<(), String> {
    if !path_buf.is_file() {
        return Err(library_file_ops::source_missing_error(path_buf));
    }
    // Develop would load and autosave the RAW's sidecar. The UI matches the
    // code to tell the photographer which file to open.
    if redlnx_core::photo_files::RawSidecarOwners::default().owns_sidecar_of(path_buf) {
        return Err(format!(
            "RAW_TWIN_SIDECAR: a RAW beside {} owns its XMP sidecar",
            path_buf.display()
        ));
    }
    Ok(())
}

/// What the decode of a photo gives the session: the frame, where it came
/// from, the identity of the file and the time it took.
pub(crate) type DecodedSource = (
    RawLinearFrame,
    &'static str,
    mask_producer::MaskSourceFingerprint,
    u64,
);

/// What the catalog, the sidecar and the EXIF say of a photo: the prepared
/// source, whether the catalog holds a develop, the catalog and total times.
pub(crate) type ReadMetadata = (PreparedEditSource, bool, u64, u64);

/// Reads a photo's pixels and, beside them, what is saved about it. A sidecar
/// changed elsewhere since the last save enters the history on the way.
pub(crate) async fn read_edit_source(
    state: &AppState,
    catalog: impl Future<Output = Result<PgPool, String>>,
    path: &str,
) -> (Result<DecodedSource, String>, Result<ReadMetadata, String>) {
    let path_buf = std::path::PathBuf::from(path);
    let decode = async {
        let decode_at = std::time::Instant::now();
        let (frame, frame_source, source_fingerprint) =
            match state.develop_prefetch.take_after_decode(&path_buf).await {
                Some((frame, source)) => (frame, "prefetch", source),
                None => {
                    let decode_path = path_buf.clone();
                    let (frame, source) = tauri::async_runtime::spawn_blocking(move || {
                        let source = mask_producer::MaskSourceIdentity::for_decoded(&decode_path)?;
                        let frame = redlnx_render::nonraw::decode_photo_frame(
                            &decode_path,
                            None,
                            Default::default(),
                        )
                        .map_err(|e| e.to_string())?;
                        source.validate(&decode_path)?;
                        Ok::<_, String>((frame, source))
                    })
                    .await
                    .map_err(|error| format!("RAW decode task panicked: {error}"))?
                    .map_err(|error| format!("failed to decode RAW: {error}"))?;
                    (frame, "decode", source)
                }
            };
        let decode_ms = decode_at.elapsed().as_millis() as u64;
        redlnx_common::trace_event!(
            "switch",
            "stage=decoded source={frame_source} decode_ms={decode_ms}"
        );
        Ok::<_, String>((frame, frame_source, source_fingerprint, decode_ms))
    };
    let metadata = async {
        let metadata_at = std::time::Instant::now();
        let catalog_at = std::time::Instant::now();
        let pool = catalog.await;
        let imported_fallback = redlnx_catalog::Store::new(pool.clone()?)
            .imported_master_develop_for_path(path)
            .await
            .map_err(|error| error.to_string())?;
        let catalog_ms = catalog_at.elapsed().as_millis() as u64;
        let catalog_develop = imported_fallback.is_some();
        let metadata_path = path_buf.clone();
        let mut prepared = tauri::async_runtime::spawn_blocking(move || {
            prepare_edit_source(&metadata_path, imported_fallback)
        })
        .await
        .map_err(|error| format!("source metadata task panicked: {error}"))?;
        // A sidecar changed elsewhere after a RedLnx save enters the history
        // before the panel reads it; the photo stays on its RedLnx version.
        use redlnx_catalog::SidecarChange;
        match std::mem::replace(&mut prepared.external, SidecarChange::Unchanged) {
            SidecarChange::External(adjustments, changed_at) => {
                record_external_edit(state, pool?, &path_buf, *adjustments, changed_at).await;
            }
            SidecarChange::Restamp(stamp) => restamp_sidecar(pool?, &path_buf, stamp).await,
            SidecarChange::Unchanged => {}
        }
        Ok::<_, String>((
            prepared,
            catalog_develop,
            catalog_ms,
            metadata_at.elapsed().as_millis() as u64,
        ))
    };
    tokio::join!(decode, metadata)
}

/// The Auto's face detector is being prepared.
static PREPARING_AUTO_FACES: AtomicBool = AtomicBool::new(false);

/// Prepare the Auto's face detector once the open photo's renders settle, in
/// the Auto's own Governor turn, so the first Auto finds it ready. It stays
/// loaded from then until the app exits.
fn prepare_auto_face_detector(app: AppHandle) {
    redlnx_engine::face_light::keep_detector(true);
    if redlnx_engine::face_light::detector_resident()
        || PREPARING_AUTO_FACES.swap(true, Ordering::AcqRel)
    {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let develop_open = || {
            app.state::<AppState>()
                .render_session
                .lock()
                .is_ok_and(|slot| slot.is_some())
        };
        if crate::tauri_commands::develop_prefetch::render_quiet_for(&develop_open).await
            && !redlnx_engine::face_light::detector_resident()
        {
            let quota = redlnx_app::governor::governor()
                .acquire(redlnx_app::governor::JobKind::InteractiveInference)
                .await;
            if develop_open() {
                let _ = quota
                    .spawn_blocking("auto face detector", |_| {
                        redlnx_engine::face_light::prepare_detector()
                    })
                    .await;
            }
        }
        PREPARING_AUTO_FACES.store(false, Ordering::Release);
    });
}

/// The supersede arm of an open, logged in the `open-cost` line family so a
/// burst of superseded navigations stays visible in the log.
fn superseded_open(path: &std::path::Path, before: &str) -> Option<EditPhotoMetadata> {
    redlnx_common::trace_event!(
        "edit_cost",
        "open-superseded before={before} photo={}",
        path.file_name().unwrap_or_default().to_string_lossy()
    );
    None
}

/// Take a change made to the sidecar elsewhere into the photo's history and
/// stamp the file as seen, so the same change is not taken twice. A failure
/// leaves the photo opening as it would anyway.
async fn record_external_edit(
    state: &AppState,
    pool: PgPool,
    photo: &std::path::Path,
    adjustments: redlnx_common::DevelopSettings,
    changed_at: chrono::DateTime<chrono::Utc>,
) {
    let recorded = async {
        let store = redlnx_catalog::Store::new(pool)
            .with_collateral_placement(state.collateral_placement()?);
        store
            .append_external_history(photo, adjustments, changed_at)
            .await
            .map_err(|error| error.to_string())?;
        if let Some(stamp) = redlnx_catalog::XmpStamp::of(&redlnx_core::files::get_xmp_path(photo))
        {
            store
                .record_xmp_stamp(&photo.to_string_lossy(), stamp)
                .await
                .map_err(|error| error.to_string())?;
        }
        Ok::<_, String>(())
    }
    .await;
    if let Err(error) = recorded {
        tracing::warn!(photo = %photo.display(), %error, "external sidecar change not taken into the history");
    }
}

/// An XMP rewritten without a develop change (rating, keywords): its new
/// stamp is kept, so later opens stat it instead of parsing it again.
async fn restamp_sidecar(pool: PgPool, photo: &std::path::Path, stamp: redlnx_catalog::XmpStamp) {
    let recorded = async {
        redlnx_catalog::Store::new(pool)
            .record_xmp_stamp(&photo.to_string_lossy(), stamp)
            .await
            .map_err(|error| error.to_string())
    }
    .await;
    if let Err(error) = recorded {
        tracing::warn!(photo = %photo.display(), %error, "sidecar stamp not kept");
    }
}
