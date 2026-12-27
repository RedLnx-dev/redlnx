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
// Edited photos reach the library. The preview store keys a file by asset id
// and tier only, so the grid, the filmstrip and the viewer serve whatever sits
// there; this writes the settled develop frame over the camera rendition. The
// pixels come from the frame already on screen: its display tail reruns on the
// resident tonescale checkpoint with the photo's own film, both sizes are
// fitted on the device and read back once each, two WebP encodes, on a
// background CPU quota. A photo Mood develops without opening it is published
// the same way from its own tonescale checkpoint (`publish_asset`).
//
// Nothing renders while a photo is on screen: an edit marks the session dirty,
// and the previews are written once, when the session is left. An edit left
// before its frame settled is not published: its save is newer than the stored
// files, so the next open finds them stale. Opening an edited photo only checks
// whether its stored files already are its develop (the `develop_preview`
// stage mark, then the file dates against the develop history) and, when not,
// marks the session dirty too, which heals a purged cache, a first run or a
// lost publish on the next leave.

use std::sync::OnceLock;

use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::state::AppState;

pub const LIBRARY_PREVIEW_UPDATED_EVENT: &str = "library-preview-updated";

/// The picture handed to a view that keeps it only while it shows it.
#[cfg(feature = "gpu")]
const SHOWN_JPEG_QUALITY: u8 = 90;

static APP: OnceLock<AppHandle> = OnceLock::new();

pub fn install(app: AppHandle) {
    let _ = APP.set(app);
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryPreviewUpdated {
    pub asset_id: String,
    pub photo_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant_id: Option<String>,
}

/// Tell the library a photo's stored previews changed.
pub(crate) fn notify_library_preview(asset_id: &str, photo_path: &str) {
    notify_library_preview_variant(asset_id, photo_path, None);
}

/// Tell the library a photo's (or virtual copy's) stored previews changed.
pub(crate) fn notify_library_preview_variant(
    asset_id: &str,
    photo_path: &str,
    variant_id: Option<&str>,
) {
    if let Some(app) = APP.get() {
        let _ = app.emit(
            LIBRARY_PREVIEW_UPDATED_EVENT,
            LibraryPreviewUpdated {
                asset_id: asset_id.to_string(),
                photo_path: photo_path.to_string(),
                variant_id: variant_id.map(str::to_string),
            },
        );
    }
}

/// The open photo's master library previews are stale (a save landed, or the
/// open found them older than its develop): leaving it publishes them.
pub(crate) fn mark_dirty(state: &AppState, photo_path: &std::path::Path) {
    mark_dirty_for_owner(state, photo_path, None);
}

/// Mark the open session's active variant (`None` = master, `Some` = virtual
/// copy) dirty so leaving it or switching variants publishes its stored
/// previews in the background.
pub(crate) fn mark_dirty_for_owner(
    state: &AppState,
    photo_path: &std::path::Path,
    owner: Option<uuid::Uuid>,
) {
    if let Ok(mut guard) = state.manual_edit.0.lock()
        && let Some(session) = guard.as_mut()
        && session.photo_path == photo_path
        && session.active_mask_owner == owner
    {
        session.preview_dirty = true;
    }
}

/// The open session (or active variant) is being left: publish it in the
/// background if it is dirty. Takes only Arcs out of the session, so the
/// caller does not wait on the render. Returns the running publish for the
/// exit, which must see it finish before the catalog closes; a navigation
/// drops it and the publish runs on.
pub(crate) fn publish_if_dirty(state: &AppState) -> Option<tauri::async_runtime::JoinHandle<()>> {
    #[cfg(feature = "gpu")]
    {
        let large_dim = super::library_previews::configured_large_target();
        let (source, owner) = {
            let mut guard = state.manual_edit.0.lock().ok()?;
            let session = guard.as_mut().filter(|session| session.preview_dirty)?;
            session.preview_dirty = false;
            if !std::mem::take(&mut session.preview_settled) {
                return None;
            }
            (
                super::look_thumbs::source_from_session(session, large_dim),
                session.active_mask_owner,
            )
        };
        let source = source.ok()?;
        let pack = source.photo_pack(&state.pack_looks());
        Some(tauri::async_runtime::spawn(async move {
            if let Err(error) = publish(source, owner, pack, large_dim).await {
                tracing::warn!(%error, "develop preview publish on leave failed");
            }
        }))
    }
    #[cfg(not(feature = "gpu"))]
    {
        let _ = state;
        None
    }
}

/// The stored previews of `id` are the develop `sidecar` holds: written no
/// earlier than it, and both kept. The viewer tier is LRU-capped: an evicted
/// developed Large would come back from the camera while the grid still shows
/// the develop.
fn stored_is_current(root: &std::path::Path, id: &str, sidecar: &std::path::Path) -> bool {
    use redlnx_core::preview_store::{self, Tier};
    let modified = |path: &std::path::Path| {
        std::fs::metadata(path)
            .and_then(|meta| meta.modified())
            .ok()
    };
    let edited_at = modified(sidecar);
    preview_store::has(root, id, Tier::Large)
        && preview_store::stored_path(root, id, Tier::Thumb)
            .and_then(|thumb| modified(&thumb))
            .is_some_and(|written| edited_at.is_none_or(|edited| written >= edited))
}

/// Opening an edited photo (a catalog develop, an XMP develop, saved RedLnx
/// history, or a virtual copy): when its stored files are not that develop yet,
/// mark the session dirty so leaving it or switching variants publishes it.
/// Renders nothing. `true` = marked.
#[tauri::command]
pub async fn publish_develop_preview(
    state: State<'_, AppState>,
    photo_path: String,
) -> Result<bool, String> {
    let path = std::path::PathBuf::from(&photo_path);
    // An lrcat import's develop lives in the catalog, not in an XMP or in
    // RedLnx history: all three count as an edit.
    let (loaded_develop, owner) = {
        let guard = state
            .manual_edit
            .0
            .lock()
            .map_err(|_| "manual-edit session lock poisoned")?;
        match guard.as_ref() {
            Some(session) if session.photo_path == path => (
                session.xmp_loaded || session.catalog_develop,
                session.active_mask_owner,
            ),
            _ => return Ok(false),
        }
    };
    let placement = state.collateral_placement()?;
    let store = redlnx_catalog::Store::new(super::library::library_pool().await?);
    let ids = store
        .asset_ids_for_paths(std::slice::from_ref(&photo_path))
        .await
        .map_err(|error| error.to_string())?;
    let Some(asset_uuid) = ids.get(&photo_path).copied() else {
        return Ok(false);
    };
    let sidecar = redlnx_catalog::photo_sidecar_path(&path, &placement)
        .map_err(|error| format!("failed to resolve the sidecar path: {error}"))?;
    let root = super::library::previews_root();
    if let Some(variant_uuid) = owner {
        let vid = variant_uuid.to_string();
        let stale =
            tauri::async_runtime::spawn_blocking(move || !stored_is_current(&root, &vid, &sidecar))
                .await
                .map_err(|error| format!("preview freshness task panicked: {error}"))?;
        if stale {
            mark_dirty_for_owner(&state, &path, Some(variant_uuid));
        }
        return Ok(stale);
    }
    let developed = store
        .develop_preview_done(asset_uuid)
        .await
        .map_err(|error| error.to_string())?;
    let id = asset_uuid.to_string();
    let stale = tauri::async_runtime::spawn_blocking(move || {
        // Dates first: the history is parsed only when a publish is in question.
        if developed && stored_is_current(&root, &id, &sidecar) {
            return false;
        }
        loaded_develop
            || (sidecar.exists()
                && redlnx_catalog::read_history_file(&sidecar).is_ok_and(|steps| !steps.is_empty()))
    })
    .await
    .map_err(|error| format!("preview freshness task panicked: {error}"))?;
    if stale {
        mark_dirty_for_owner(&state, &path, None);
    }
    Ok(stale)
}

#[cfg(feature = "gpu")]
async fn publish(
    source: super::look_thumbs::SettledSource,
    owner: Option<uuid::Uuid>,
    pack: Option<redlnx_render::PostLut>,
    large_dim: u32,
) -> Result<Option<String>, String> {
    let photo_path = source.photo_path.to_string_lossy().into_owned();
    let store = redlnx_catalog::Store::new(super::library::library_pool().await?);
    let ids = store
        .asset_ids_for_paths(std::slice::from_ref(&photo_path))
        .await
        .map_err(|error| error.to_string())?;
    let Some(asset_uuid) = ids.get(&photo_path).copied() else {
        return Ok(None);
    };
    match owner {
        Some(variant_uuid) => {
            publish_variant(asset_uuid, variant_uuid, source, pack, large_dim).await?;
            Ok(Some(variant_uuid.to_string()))
        }
        None => publish_asset(&store, asset_uuid, source, pack, large_dim)
            .await
            .map(Some),
    }
}

/// Write a developed photo's viewer preview and thumbnail under `store_id`.
#[cfg(feature = "gpu")]
fn write_tiers(
    store_id: &str,
    large: &image::DynamicImage,
    thumb: &image::DynamicImage,
) -> Result<(), String> {
    use redlnx_core::preview_store::{self, Tier};
    use redlnx_core::previews::DEFAULT_WEBP_QUALITY;

    let root = super::library::previews_root();
    let written =
        preview_store::write_webp(&root, store_id, Tier::Large, large, DEFAULT_WEBP_QUALITY)
            .map_err(|error| format!("failed to write the viewer preview: {error}"))?;
    let bytes = std::fs::metadata(&written)
        .map(|meta| meta.len())
        .unwrap_or(0);
    let cap_bytes = super::library_previews::configured_cap_bytes();
    preview_store::enforce_lru_amortized(&root, cap_bytes, bytes);
    preview_store::write_webp(&root, store_id, Tier::Thumb, thumb, DEFAULT_WEBP_QUALITY)
        .map(|_| ())
        .map_err(|error| format!("failed to write the thumbnail: {error}"))
}

/// A settled develop at the two sizes the library stores.
#[cfg(feature = "gpu")]
fn tiers(
    source: super::look_thumbs::SettledSource,
    pack: Option<redlnx_render::PostLut>,
    large_dim: u32,
) -> Result<(image::DynamicImage, image::DynamicImage), String> {
    let sizes = [large_dim, redlnx_core::previews::THUMB_MAX_DIM];
    let mut fitted = super::look_thumbs::render_settled(source, pack, &sizes)?
        .into_iter()
        .map(|image| {
            image::DynamicImage::ImageRgb8(redlnx_render::pipeline::to_output_u8_dithered(
                &image,
                redlnx_render::color::OutputProfile::Srgb,
            ))
        });
    fitted
        .next()
        .zip(fitted.next())
        .ok_or_else(|| "develop preview not rendered".to_string())
}

#[cfg(feature = "gpu")]
async fn write_settled_tiers(
    store_id: String,
    source: super::look_thumbs::SettledSource,
    pack: Option<redlnx_render::PostLut>,
    large_dim: u32,
) -> Result<(), String> {
    let quota = redlnx_app::governor::governor()
        .acquire(redlnx_app::governor::JobKind::DevelopPreview)
        .await;
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let _quota = quota;
        let started = std::time::Instant::now();
        let (large, thumb) = tiers(source, pack, large_dim)?;
        write_tiers(&store_id, &large, &thumb)?;
        redlnx_common::trace_event!(
            "develop_preview",
            "total_ms={} large_dim={}",
            started.elapsed().as_millis() as u64,
            large_dim
        );
        Ok(())
    })
    .await
    .map_err(|error| format!("develop preview task panicked: {error}"))?
}

/// Write a developed virtual copy's viewer preview and thumbnail under its
/// `variant_id`, leaving the master's stored previews untouched.
#[cfg(feature = "gpu")]
async fn publish_variant(
    asset_uuid: uuid::Uuid,
    variant_uuid: uuid::Uuid,
    source: super::look_thumbs::SettledSource,
    pack: Option<redlnx_render::PostLut>,
    large_dim: u32,
) -> Result<(), String> {
    let photo_path = source.photo_path.to_string_lossy().into_owned();
    let asset_id = asset_uuid.to_string();
    let variant_id = variant_uuid.to_string();
    write_settled_tiers(variant_id.clone(), source, pack, large_dim).await?;
    notify_library_preview_variant(&asset_id, &photo_path, Some(&variant_id));
    Ok(())
}

/// Write a developed photo's viewer preview and thumbnail from its settled
/// source, both fitted on the device from one display tail, then mark them
/// as its develop and tell the library. Returns the asset id.
#[cfg(feature = "gpu")]
pub(crate) async fn publish_asset(
    store: &redlnx_catalog::Store,
    asset_uuid: uuid::Uuid,
    source: super::look_thumbs::SettledSource,
    pack: Option<redlnx_render::PostLut>,
    large_dim: u32,
) -> Result<String, String> {
    let photo_path = source.photo_path.to_string_lossy().into_owned();
    let asset_id = asset_uuid.to_string();
    write_settled_tiers(asset_id.clone(), source, pack, large_dim).await?;
    written(store, asset_uuid, &photo_path).await;
    Ok(asset_id)
}

/// The stored previews of `asset_uuid` were just written from its develop.
#[cfg(feature = "gpu")]
async fn written(store: &redlnx_catalog::Store, asset_uuid: uuid::Uuid, photo_path: &str) {
    super::scene_sample::published(photo_path);
    // The rebuild in Settings spares what this marks.
    if let Err(error) = store.mark_develop_preview_done(asset_uuid).await {
        tracing::warn!(%error, "develop preview mark failed");
    }
    notify_library_preview(&asset_uuid.to_string(), photo_path);
}

/// Bring a photo's stored previews up to its saved develop now, for a view that
/// must show what a render makes of it (the print sheet): the open photo from
/// its settled frame, any other developed here once the open photo's renders
/// are quiet. [`LIBRARY_PREVIEW_UPDATED_EVENT`] announces the new files.
///
/// The library shows the camera's picture of a RAW nobody developed, and holds
/// nothing of a photo outside the catalog: their develop comes back as a JPEG,
/// stored nowhere. The answer is empty for any other photo.
#[cfg(feature = "gpu")]
#[tauri::command]
pub async fn refresh_develop_preview(
    app: AppHandle,
    state: State<'_, AppState>,
    photo_path: String,
    variant_id: Option<String>,
) -> Result<tauri::ipc::Response, String> {
    let owner = variant_id
        .map(|id| {
            uuid::Uuid::parse_str(&id).map_err(|error| format!("photo variant {id}: {error}"))
        })
        .transpose()?;
    refresh(&app, &state, photo_path, owner, false)
        .await
        .map(tauri::ipc::Response::new)
}

/// [`refresh_develop_preview`]. `rewritten`: the saved develop just changed,
/// whatever the dates of the stored files say.
#[cfg(feature = "gpu")]
async fn refresh(
    app: &AppHandle,
    state: &AppState,
    photo_path: String,
    owner: Option<uuid::Uuid>,
    rewritten: bool,
) -> Result<Vec<u8>, String> {
    // Whether the open photo, this one, has settled since its last edit; none
    // without an edit to publish.
    let edited = || -> Result<Option<bool>, String> {
        let guard = state
            .manual_edit
            .0
            .lock()
            .map_err(|_| "manual-edit session lock poisoned")?;
        Ok(guard
            .as_ref()
            .filter(|session| {
                session.preview_dirty
                    && session.photo_path == std::path::Path::new(&photo_path)
                    && session.active_mask_owner == owner
            })
            .map(|session| session.preview_settled))
    };
    let settled = loop {
        if let Some(settled) = edited()? {
            break settled;
        }
        let path = photo_path.clone();
        if let Some(picture) = refresh_closed(app, state, path, owner, rewritten).await? {
            return Ok(picture);
        }
    };
    if !settled {
        super::develop_prefetch::render_quiet_for(|| true).await;
    }
    if edited()? == Some(true)
        && let Some(publish) = publish_if_dirty(state)
    {
        publish
            .await
            .map_err(|error| format!("develop preview task panicked: {error}"))?;
    }
    Ok(Vec::new())
}

/// Bring the stored previews of photos and virtual copies up to the develop a
/// batch just gave them, in the background: one at a time, each behind the open
/// photo's renders.
#[cfg(feature = "gpu")]
pub fn refresh_rewritten(photos: Vec<(String, Option<uuid::Uuid>)>) {
    static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let Some(app) = APP.get().filter(|_| !photos.is_empty()) else {
        return;
    };
    tauri::async_runtime::spawn(async move {
        let state: State<'_, AppState> = tauri::Manager::state(app);
        let _turn = TURN.lock().await;
        for (photo_path, owner) in photos {
            // The app is closing.
            if super::library::library_pool_if_open().is_none_or(|pool| pool.is_closed()) {
                return;
            }
            if let Err(error) = refresh(app, &state, photo_path, owner, true).await {
                tracing::warn!(%error, "develop preview refresh after a batch failed");
            }
        }
    });
}

#[cfg(not(feature = "gpu"))]
pub fn refresh_rewritten(_photos: Vec<(String, Option<uuid::Uuid>)>) {}

/// [`refresh_develop_preview`] of a photo, or of a virtual copy of it, with no
/// edit on screen. `None`, and nothing written, when its develop was saved
/// again meanwhile.
#[cfg(feature = "gpu")]
async fn refresh_closed(
    app: &AppHandle,
    state: &AppState,
    photo_path: String,
    owner: Option<uuid::Uuid>,
    rewritten: bool,
) -> Result<Option<Vec<u8>>, String> {
    let path = std::path::PathBuf::from(&photo_path);
    let placement = state.collateral_placement()?;
    let sidecar = redlnx_catalog::photo_sidecar_path(&path, &placement)
        .map_err(|error| format!("failed to resolve the sidecar path: {error}"))?;
    // Every save of a develop writes one of these files.
    let files = [sidecar, redlnx_core::files::get_xmp_path(&path)];
    let stamp = redlnx_catalog::XmpStamp::of;
    let stamps = move |[sidecar, xmp]: &[std::path::PathBuf; 2]| [stamp(sidecar), stamp(xmp)];
    let read = stamps(&files);
    let env = super::mood::MoodEnv::for_app(app, state).await?;
    let text = |error: redlnx_catalog::CatalogError| error.to_string();
    let asset = env
        .store
        .asset_ids_for_paths(std::slice::from_ref(&photo_path))
        .await
        .map_err(text)?
        .get(&photo_path)
        .copied();
    let (develop, published) = match (owner, asset) {
        (Some(variant), _) => {
            let record = super::settings_paste::variant_record(
                &env.store,
                &photo_path,
                &variant.to_string(),
            )
            .await?;
            let develop = redlnx_catalog::ImportedDevelop {
                adjustments: record.adjustments,
                lrcat_touched_unix: None,
                redlnx_saved: true,
                // The sidecar belongs to the photo: stamped as already read, it
                // stays out of the copy's develop.
                xmp_stamp: read[1],
                render_version: record.render_version,
            };
            (Some(develop), true)
        }
        (None, Some(asset)) => (
            env.store
                .imported_master_develop_for_path(&photo_path)
                .await
                .map_err(text)?,
            env.store.develop_preview_done(asset).await.map_err(text)?,
        ),
        (None, None) => (None, false),
    };
    let stored = owner.or(asset).map(|id| id.to_string());
    let (task_develop, task_stored) = (develop.clone(), stored.clone());
    let [sidecar, xmp] = files.clone();
    // The develop to show and whether somebody made it; none where the stored
    // previews already show it.
    let found = tauri::async_runtime::spawn_blocking(move || {
        let root = super::library::previews_root();
        if published
            && !rewritten
            && task_stored.is_some_and(|id| stored_is_current(&root, &id, &sidecar))
        {
            return Ok(None);
        }
        let develop = task_develop.as_ref();
        let edited = develop.is_some()
            || matches!(
                redlnx_catalog::ImportedDevelop::load_sidecar(develop, &xmp),
                redlnx_xmp::XmpLoadState::Parsed(_)
            );
        if !path.is_file() || !(edited || super::manual_edit::is_raw(&path)) {
            return Ok(None);
        }
        super::mood::resolve_develop(&path, develop)
            .map(|(adjustments, _)| Some((adjustments, edited)))
    })
    .await
    .map_err(|error| format!("develop read task panicked: {error}"))??;
    let Some((adjustments, edited)) = found else {
        return Ok(Some(Vec::new()));
    };
    let stored = stored.filter(|_| edited);
    let kept = stored.is_some();

    let large_dim = super::library_previews::configured_large_target();
    // Only a full render draws the masks a model makes.
    let settled = if super::recipe_master::uses_raster_masks(&adjustments) {
        super::develop_prefetch::render_quiet_for(|| true).await;
        None
    } else {
        let developed =
            super::mood_jobs::develop_when_quiet(&env, &photo_path, &adjustments, large_dim);
        Some(developed.await?)
    };
    let quota = redlnx_app::governor::governor()
        .acquire(redlnx_app::governor::JobKind::DevelopPreview)
        .await;
    let nr_plan = state.nr_plan();
    let (task_path, task_app) = (photo_path.clone(), app.clone());
    let picture = tauri::async_runtime::spawn_blocking(move || {
        let pool = super::mood_jobs::share_pool(&quota)?;
        let _quota = quota;
        let (large, thumb) = pool.install(|| match settled {
            Some((source, pack)) => tiers(source, pack, large_dim),
            None => super::print_sheet::developed_picture(
                &task_app, task_path, develop, &placement, &nr_plan, large_dim,
            )
            .map(|large| {
                let thumb = large.resize(
                    redlnx_core::previews::THUMB_MAX_DIM,
                    redlnx_core::previews::THUMB_MAX_DIM,
                    image::imageops::FilterType::Lanczos3,
                );
                (large, thumb)
            }),
        })?;
        if stamps(&files) != read {
            return Ok(None);
        }
        if let Some(id) = stored {
            return write_tiers(&id, &large, &thumb).map(|()| Some(Vec::new()));
        }
        let large = large.into_rgb8();
        redlnx_core::preview_jpeg::encode_rgb8(
            large.as_raw(),
            large.width(),
            large.height(),
            SHOWN_JPEG_QUALITY,
        )
        .map(Some)
        .map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| format!("develop preview task panicked: {error}"))??;
    if picture.is_none() {
        return Ok(None);
    }
    match (owner, asset.filter(|_| kept)) {
        (Some(variant), Some(asset)) => notify_library_preview_variant(
            &asset.to_string(),
            &photo_path,
            Some(&variant.to_string()),
        ),
        (None, Some(asset)) => written(&env.store, asset, &photo_path).await,
        _ => {}
    }
    Ok(picture)
}
