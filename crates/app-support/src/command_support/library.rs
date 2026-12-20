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

//! Shared desktop catalog lifetime and viewer preview access.
//!
//! [`library_pool`] opens the catalog's store on its first call, which at
//! startup is the launcher warmup's `catalog` step; with no catalog it
//! returns `NO_CATALOG` and creates nothing.
use super::library_lifecycle::{OpenLifecycle, ShutdownOutcome};
use crate::logging::{log_error, log_info, log_warn};
use redlnx_catalog::{Catalog, Store};
use redlnx_core::previews::{
    DEFAULT_WEBP_QUALITY, PreviewPixels, PreviewPurpose, PreviewSource, PreviewStoreSource, resolve,
};
use std::path::PathBuf;

/// The open library store. `Catalog::open`'s future is not `Send`, so the
/// catalog lives on a dedicated thread with its own single-thread runtime;
/// commands share only the `PgPool`. On [`shutdown_library`] the thread drops
/// the catalog so the embedded server stops with the app.
///
/// The exit hook waits on `stopped`, bounded by [`SHUTDOWN_GRACE`], not on a
/// thread join, so a stalled `pg_ctl stop` cannot hold the process open. A
/// cluster left behind is reclaimed at the next launch
/// (`redlnx_catalog::lifecycle::reclaim_orphaned_cluster`).
#[derive(Debug)]
struct LibraryHandle {
    pool: redlnx_catalog::PgPool,
    url: String,
}

/// How long the exit hook waits for the embedded server to stop. A fast
/// shutdown of this cluster takes well under a second; the margin covers a
/// checkpoint under AV load.
const SHUTDOWN_GRACE: std::time::Duration = std::time::Duration::from_secs(10);

/// The part of [`SHUTDOWN_GRACE`] the pool gets to hand its connections back
/// before the server's fast stop closes them.
const POOL_CLOSE_GRACE: std::time::Duration = std::time::Duration::from_secs(2);

/// How often the open catalog's folder is looked for while the app runs: a
/// disk unplugged or ejected under the store is reported within this time.
const PRESENCE_POLL: std::time::Duration = std::time::Duration::from_secs(5);

static LIBRARY: std::sync::LazyLock<OpenLifecycle<LibraryHandle>> =
    std::sync::LazyLock::new(OpenLifecycle::new);
pub fn library_store_dir() -> PathBuf {
    crate::catalog_dir::library_dir()
}

pub fn previews_root() -> PathBuf {
    crate::catalog_dir::previews_dir()
}

/// Stop the embedded library server, if it was ever opened, after native
/// render and collateral work has drained during app shutdown.
pub fn shutdown_library() {
    let started = std::time::Instant::now();
    match LIBRARY.shutdown(SHUTDOWN_GRACE) {
        ShutdownOutcome::Stopped => {
            log_info(format!(
                "embedded library stopped in {} ms",
                started.elapsed().as_millis()
            ));
        }
        ShutdownOutcome::TimedOut => {
            log_error(format!(
                "embedded library did not stop within {} s; exiting anyway (the next launch reclaims the cluster)",
                SHUTDOWN_GRACE.as_secs()
            ));
        }
        ShutdownOutcome::NotStarted | ShutdownOutcome::AlreadyRequested => {}
    }
}

/// The pool only if the library is already up: optional bookkeeping must not
/// boot the server or migrate a store the user never opened.
pub fn library_pool_if_open() -> Option<redlnx_catalog::PgPool> {
    LIBRARY
        .ready()
        .and_then(Result::ok)
        .map(|handle| handle.pool.clone())
}

pub fn library_open_failed() -> bool {
    matches!(LIBRARY.ready(), Some(Err(_)))
}

pub async fn library_pool() -> Result<redlnx_catalog::PgPool, String> {
    // No catalog open: nothing is created in its place; the UI asks for one.
    let Some(catalog) = crate::catalog_dir::root() else {
        return Err(super::library_failure::NO_CATALOG.to_string());
    };
    let handle = library_handle(&LIBRARY, catalog).await.map_err(|error| {
        super::library_failure::publish(&error);
        super::library_failure::ERROR_CODE.to_string()
    })?;
    // The develop-open pool connects once the library is up, on the Tauri
    // runtime where the opens run (sqlx pins connections to their runtime).
    static WARMED: std::sync::Once = std::sync::Once::new();
    WARMED.call_once(|| {
        let url = handle.url.clone();
        tauri::async_runtime::spawn(async move {
            let _ = develop_open_pool_at(&url).await;
        });
    });
    Ok(handle.pool.clone())
}

/// Opens the store of the `catalog` folder, then lets the store learn where
/// the folder is (`Store::adopt_catalog_root`) before any command sees a path.
async fn library_handle(
    lifecycle: &OpenLifecycle<LibraryHandle>,
    catalog: PathBuf,
) -> Result<std::sync::Arc<LibraryHandle>, String> {
    lifecycle
        .open(|completion, shutdown_rx, stopped_tx| {
            let thread_completion = completion.clone();
            let thread_stopped = stopped_tx.clone();
            let spawned = std::thread::Builder::new()
                .name("library-store".to_string())
                .spawn(move || {
                    let timing = super::library_timing::PhaseTimer::start("pool_open");
                    let runtime = match tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                    {
                        Ok(runtime) => runtime,
                        Err(error) => {
                            thread_completion.finish(Err(format!("library runtime: {error}")));
                            let _ = thread_stopped.send(());
                            return;
                        }
                    };
                    let opened = runtime.block_on(async {
                        let store = Catalog::open(Some(catalog.join("library"))).await?;
                        let moved = Store::new(store.pool().clone())
                            .with_collections_dir(Some(crate::catalog_dir::collections_dir()))
                            .adopt_catalog_root(&catalog)
                            .await?;
                        if let Some(from) = &moved.from {
                            log_info(format!(
                                "catalog moved from '{from}' to '{}': {} photo paths and {} other paths followed",
                                catalog.display(),
                                moved.files,
                                moved.paths
                            ));
                        }
                        Ok::<_, redlnx_catalog::CatalogError>(store)
                    });
                    // The open only: the thread lives as long as the catalog does.
                    drop(timing);
                    match opened {
                        Ok(opened_catalog) => {
                            std::thread::spawn(crate::catalog_dir::remove_left_behind);
                            let (catalog, root) = (opened_catalog, catalog);
                            thread_completion.finish(Ok(LibraryHandle {
                                pool: catalog.pool().clone(),
                                url: catalog.database_url().to_string(),
                            }));
                            // The wait keeps this runtime driven: the pool's
                            // connections are this runtime's sockets, and a
                            // command handed one would otherwise hang.
                            let _ = runtime.block_on(runtime.spawn_blocking(move || {
                                watch_until_shutdown(&shutdown_rx, &root)
                            }));
                            // Close the pool on the runtime that owns the
                            // connection workers, or the sockets are only
                            // reaped at process exit. The close waits for
                            // checked-out connections up to the grace; past it
                            // the server's fast stop ends them.
                            let closed = runtime.block_on(async {
                                tokio::time::timeout(POOL_CLOSE_GRACE, catalog.pool().close())
                                    .await
                                    .is_ok()
                            });
                            if !closed {
                                log_warn(format!(
                                    "library pool still had connections after {} s; stopping the server",
                                    POOL_CLOSE_GRACE.as_secs()
                                ));
                            }
                            let entered = runtime.enter();
                            drop(catalog);
                            drop(entered);
                            let _ = thread_stopped.send(());
                        }
                        Err(error) => {
                            let refused = super::security_block::record(
                                super::security_block::Feature::Catalog,
                                None,
                                &catalog,
                                &error,
                            );
                            if refused || error.is_server_unreadable() {
                                super::library_failure::mark_blocked_catalog();
                            }
                            if error.is_newer_schema() {
                                super::library_failure::mark_newer_catalog();
                            }
                            if error.is_busy() {
                                super::library_failure::mark_busy_catalog();
                            }
                            if error.is_foreign_owner() {
                                super::library_failure::mark_foreign_catalog();
                            }
                            if error.is_out_of_space() {
                                super::library_failure::mark_full_disk_catalog();
                            }
                            thread_completion
                                .finish(Err(format!("Failed opening library store: {error}")));
                            let _ = thread_stopped.send(());
                        }
                    }
                });
            if let Err(error) = spawned {
                completion.finish(Err(format!("library thread: {error}")));
                let _ = stopped_tx.send(());
            }
        })
        .await
}

/// Waits for the shutdown of the open catalog, looking for its folder every
/// [`PRESENCE_POLL`]: a folder gone under the running store (a disk unplugged
/// or ejected) is reported once. The server then fails its writes and the
/// next start recovers the cluster from its log.
fn watch_until_shutdown(shutdown: &std::sync::mpsc::Receiver<()>, root: &std::path::Path) {
    let mut reported = false;
    while let Err(std::sync::mpsc::RecvTimeoutError::Timeout) = shutdown.recv_timeout(PRESENCE_POLL)
    {
        if !reported && !root.is_dir() {
            reported = true;
            super::library_failure::publish_disconnected(root);
        }
    }
}

/// Dedicated connections for opening a photo in develop: library load and
/// indexing can hold the whole shared pool (measured 6.2 s queued).
const DEVELOP_OPEN_CONNECTIONS: u32 = 2;

pub async fn develop_open_pool() -> Result<redlnx_catalog::PgPool, String> {
    develop_open_pool_at(&library_database_url().await?).await
}

async fn develop_open_pool_at(url: &str) -> Result<redlnx_catalog::PgPool, String> {
    static POOL: tokio::sync::OnceCell<redlnx_catalog::PgPool> = tokio::sync::OnceCell::const_new();
    POOL.get_or_try_init(|| async {
        redlnx_catalog::connect_pool(url, DEVELOP_OPEN_CONNECTIONS)
            .await
            .map_err(|error| format!("develop open pool: {error}"))
    })
    .await
    .cloned()
}

/// Connection URL of the open library server, for workers that must own a
/// pool on their own runtime (sqlx 0.9 pins connection workers to the
/// runtime they were created on — see `Catalog::database_url`).
pub async fn library_database_url() -> Result<String, String> {
    library_pool().await?;
    Ok(LIBRARY
        .ready()
        .expect("library handle just initialized")
        .map_err(|_| super::library_failure::ERROR_CODE.to_string())?
        .url
        .clone())
}

/// The face crops' store: the preview store's layout and encoding, in a
/// folder of its own under the previews root.
pub fn face_crops_root() -> PathBuf {
    previews_root().join("faces")
}

/// The faces whose crop is in the store already.
pub fn cut_face_crops() -> Vec<uuid::Uuid> {
    redlnx_core::preview_store::tier_ids(&face_crops_root(), redlnx_core::preview_store::Tier::Face)
        .iter()
        .filter_map(|id| id.parse().ok())
        .collect()
}

/// Side of a face crop, and how much of the head and shoulders round the box
/// it shows (the crop's side over the box's longer side).
const FACE_CROP_SIDE: u32 = 256;
const FACE_CROP_SPAN: f32 = 2.0;

/// A square crop of a detected face, WebP as the previews are. It is cut from
/// what the catalog has stored and never sends a list of faces to the photos'
/// disks: the kept crop, else the viewer preview, else the grid preview,
/// coarse but at hand. The photo itself is read in two cases only:
/// `from_photo`, for the one face the user chose as a cover, cut again sharp
/// over whatever was kept, and a developed photo, whose stored previews show
/// the developed frame while the box is on the camera's. A crop that cost a
/// read of the photo is always kept; one from a stored preview when
/// `Store::face_crop_source` says so. No bytes when nothing stored can show
/// the face.
pub async fn library_face_crop_bytes(
    detection_id: uuid::Uuid,
    from_photo: bool,
) -> Result<Vec<u8>, String> {
    use redlnx_core::preview_store::{self, Tier};
    let crops = face_crops_root();
    let id = detection_id.to_string();
    let (root, key) = (crops.clone(), id.clone());
    if !from_photo
        && let Some(bytes) = tauri::async_runtime::spawn_blocking(move || {
            preview_store::read_bytes(&root, &key, Tier::Face, false)
        })
        .await
        .map_err(|error| format!("face crop task failed: {error}"))?
    {
        return Ok(bytes);
    }
    let source = Store::new(library_pool().await?)
        .face_crop_source(detection_id)
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("no face {detection_id}"))?;
    let root = previews_root();
    tauri::async_runtime::spawn_blocking(move || {
        // A develop replaced the stored previews with the developed frame,
        // which the box is not on.
        let stored = |tier| {
            (!source.developed)
                .then(|| preview_store::stored_path(&root, &source.asset_id.to_string(), tier))
                .flatten()
                .and_then(|stored| image::open(stored).ok())
                .map(|image| image.into_rgb8())
        };
        let (image, keep) = if let Some(image) = stored(Tier::Large) {
            (image, source.keeps)
        } else if from_photo || source.developed {
            let path = source.path.as_deref().ok_or("asset has no file")?;
            let image = crate::library_faces::decode_preview(std::path::Path::new(path))
                .ok_or("face preview: the photo did not decode")?;
            (image, true)
        } else if let Some(image) = stored(Tier::Thumb) {
            (image, source.keeps)
        } else {
            return Ok(Vec::new());
        };
        let crop =
            face_square(&image, &source.bbox_norm).ok_or_else(|| "bad face box".to_string())?;
        let bytes = preview_store::encode_webp(
            &image::DynamicImage::ImageRgb8(crop),
            redlnx_core::previews::DEFAULT_WEBP_QUALITY,
        )
        .map_err(|error| format!("face crop: {error}"))?;
        if keep {
            let _ = preview_store::write_encoded(&crops, &id, Tier::Face, &bytes);
        }
        Ok(bytes)
    })
    .await
    .map_err(|error| format!("face crop task failed: {error}"))?
}

/// The square round the face box (`[x, y, w, h]`), a little below its centre
/// for the shoulders, moved inside the frame.
fn face_square(image: &image::RgbImage, bbox: &[f32]) -> Option<image::RgbImage> {
    let [x, y, w, h] = <[f32; 4]>::try_from(bbox).ok()?;
    let (width, height) = (image.width() as f32, image.height() as f32);
    let side = ((w * width).max(h * height) * FACE_CROP_SPAN)
        .min(width)
        .min(height)
        .max(1.0);
    let centre_x = (x + w / 2.0) * width;
    let centre_y = (y + h * 0.65) * height;
    let left = (centre_x - side / 2.0).clamp(0.0, width - side);
    let top = (centre_y - side / 2.0).clamp(0.0, height - side);
    let crop = image::imageops::crop_imm(image, left as u32, top as u32, side as u32, side as u32)
        .to_image();
    Some(if crop.width() > FACE_CROP_SIDE {
        image::imageops::resize(
            &crop,
            FACE_CROP_SIDE,
            FACE_CROP_SIDE,
            image::imageops::FilterType::Triangle,
        )
    } else {
        crop
    })
}

/// The encoded viewer preview of `asset_id`, as the library viewer shows it.
pub async fn library_preview_large_bytes(asset_id: String) -> Result<Vec<u8>, String> {
    library_preview_large_bytes_for(asset_id, None).await
}

/// Like [`library_preview_large_bytes`], serving a virtual copy's own stored
/// preview when `variant_id` names one and falling back to the master when the
/// copy has not been published yet.
pub async fn library_preview_large_bytes_for(
    asset_id: String,
    variant_id: Option<String>,
) -> Result<Vec<u8>, String> {
    let root = previews_root();
    if let Some(variant_id) = variant_id.filter(|id| !id.is_empty()) {
        let variant_uuid: uuid::Uuid = variant_id
            .parse()
            .map_err(|error| format!("bad variant id: {error}"))?;
        let vid = variant_uuid.to_string();
        let copy_root = root.clone();
        if let Some(bytes) = tauri::async_runtime::spawn_blocking(move || {
            use redlnx_core::preview_store::{self, Tier};
            // If the copy's large tier was evicted by LRU while its thumb is
            // still present, serve the copy's thumb rather than the master's
            // large preview.
            preview_store::read_bytes(&copy_root, &vid, Tier::Large, true)
                .or_else(|| preview_store::read_bytes(&copy_root, &vid, Tier::Thumb, false))
        })
        .await
        .map_err(|error| format!("preview task failed: {error}"))?
        {
            return Ok(bytes);
        }
    }
    let pool = library_pool().await?;
    let asset_id: uuid::Uuid = asset_id
        .parse()
        .map_err(|error| format!("bad asset id: {error}"))?;
    let path = Store::new(pool.clone())
        .primary_path(asset_id)
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "asset has no file".to_string())?;
    let id = asset_id.to_string();
    let max_dim = super::library_previews::configured_large_target();
    let large_cap_bytes = super::library_previews::configured_cap_bytes();
    tauri::async_runtime::spawn_blocking(move || {
        let source =
            PreviewSource::new(std::path::Path::new(&path)).with_store(PreviewStoreSource {
                root: &root,
                asset_id: &id,
                quality: DEFAULT_WEBP_QUALITY,
                large_cap_bytes,
            });
        let PreviewPixels::Encoded { bytes, .. } =
            resolve(source, PreviewPurpose::Viewer { max_dim })
                .map_err(|error| error.to_string())?
        else {
            return Err("stored viewer preview resolved to unencoded pixels".to_string());
        };
        Ok(bytes)
    })
    .await
    .map_err(|error| format!("preview task failed: {error}"))?
}
