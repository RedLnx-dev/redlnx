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

//! The trash edge: the `trash` crate on one side, the delete policy
//! ([`redlnx_catalog::fileops_trash`]) on the other.
//!
//! This module does the platform work (trash, list, restore, purge) and
//! decides nothing: what leaves with a photo, which shared rasters stay, what
//! is ours and what is expired are the catalog's decisions.
//!
//! The system trash is the only register of what can come back: it already
//! holds the original location and deletion time, and a copy of ours would
//! diverge when the desktop empties it. The purge filters `os_limited::list()`
//! by [`TrashOwnership`]; without that filter it would erase other users'
//! documents.

use std::path::{Path, PathBuf};

use redlnx_app::governor::{JobKind, governor};
use redlnx_catalog::{
    CatalogFileTarget, DeleteMode, DeletePlan, DeleteStop, PhotoRecord, RawPair, Store,
    TRASH_EXPIRY_WARNING_DAYS, TRASH_TTL_DAYS, TrashOwnership, TrashedItem, collaterals_of,
    delete_planned, erased_assets, is_ingress_photo, keep_partner_xmp, ours, ours_older_than,
    plan_delete, register_paths, restore_journal, trash_roots, write_journal,
};
use tauri::Manager;
use uuid::Uuid;

use super::library::{exif_probe, library_pool};
use super::library_file_ops::parse_asset_ids;
use super::library_fileops_apply::{foreground_lease, journal_dir};
use super::library_fileops_plan::plan_inputs;

/// `trash::os_limited`, the only way to read the desktop trash back, exists on
/// Windows and non-Apple unix only (`trash-5.2.6/src/lib.rs:346`, predicate
/// mirrored below). macOS has no API to enumerate its trash, hence no ownership
/// filter: the commands return an error there, since an empty listing would
/// let a selector pass over a trash it cannot see.
#[cfg(any(
    target_os = "windows",
    all(
        unix,
        not(target_os = "macos"),
        not(target_os = "ios"),
        not(target_os = "android")
    )
))]
use trash::os_limited;

#[cfg(not(any(
    target_os = "windows",
    all(
        unix,
        not(target_os = "macos"),
        not(target_os = "ios"),
        not(target_os = "android")
    )
)))]
mod os_limited {
    use trash::{Error, TrashItem, TrashItemMetadata};

    fn unsupported() -> Error {
        Error::Unknown {
            description: "reading the system trash is not supported on this platform".to_string(),
        }
    }

    pub fn list() -> Result<Vec<TrashItem>, Error> {
        Err(unsupported())
    }

    pub fn metadata(_item: &TrashItem) -> Result<TrashItemMetadata, Error> {
        Err(unsupported())
    }

    pub fn restore_all<I>(_items: I) -> Result<(), Error>
    where
        I: IntoIterator<Item = TrashItem>,
    {
        Err(unsupported())
    }

    pub fn purge_all<I>(_items: I) -> Result<(), Error>
    where
        I: IntoIterator<Item = TrashItem>,
    {
        Err(unsupported())
    }
}

/// Idle-scheduled stage key for the auto-purge (policy default: enabled, idle).
pub const TRASH_PURGE_STAGE: &str = "trash_purge";

/// Restoring puts every item back at once, and one collision — a file already
/// sitting at the original path — refuses the whole batch. The colliding item is
/// dropped and the rest retried, bounded so a pathological trash cannot spin.
const RESTORE_COLLISION_RETRIES: usize = 64;

#[derive(Debug, Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetDiskUsage {
    pub assets: usize,
    pub files: usize,
    pub bytes: u64,
    /// Mask rasters a photo staying behind also references: they are left on
    /// disk, so they are not in `bytes`.
    pub shared_rasters_kept: usize,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogDeletionReport {
    pub op_id: Uuid,
    /// Catalog rows removed — only for photos whose every file left.
    pub removed_assets: u64,
    pub deleted_files: usize,
    pub freed_bytes: u64,
    /// Where the delete stopped and why. A volume with no recycle bin lands
    /// here: nothing after it was touched, and the UI offers the permanent
    /// delete as its own confirmation instead of it happening silently.
    pub stopped: Option<DeleteStop>,
    pub permanent: bool,
}

#[derive(Debug, Clone, Copy, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashStatus {
    /// Items in the system trash that came out of this catalog.
    pub items: usize,
    pub bytes: u64,
    /// Of those, the ones inside [`TRASH_EXPIRY_WARNING_DAYS`] of the purge.
    pub expiring: usize,
}

#[derive(Debug, Clone, Copy, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashRestoreReport {
    pub restored_files: usize,
    pub registered_photos: usize,
    /// Items left in the trash because a file is back at their original path.
    pub collisions: usize,
}

#[derive(Debug, Clone, Copy, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashPurgeReport {
    pub purged: usize,
    pub bytes: u64,
}

pub(super) fn send_to_trash(path: &Path) -> Result<(), String> {
    trash::delete(path).map_err(|error| error.to_string())
}

fn erase_permanently(path: &Path) -> Result<(), String> {
    std::fs::remove_file(path).map_err(|error| error.to_string())
}

/// The plan the dialog states and the delete carries out (one function, so the
/// approved bytes are the bytes that leave), and the RAW + JPEG pairs it touches.
async fn delete_plan(
    app: &tauri::AppHandle,
    asset_ids: &[String],
) -> Result<(DeletePlan, Vec<RawPair>), String> {
    let ids = parse_asset_ids(asset_ids)?;
    let placement = app
        .state::<crate::state::AppState>()
        .collateral_placement()?;
    // The primary file per asset, once: the resolver derives the rest, and an
    // imported XMP with a row of its own would otherwise be planned twice.
    let store = Store::new(library_pool().await?);
    let targets = store
        .catalog_file_targets(&ids)
        .await
        .map_err(|error| error.to_string())?;
    let pairs = store
        .raw_pairs(&ids)
        .await
        .map_err(|error| error.to_string())?;
    let inputs = plan_inputs(&targets);
    tauri::async_runtime::spawn_blocking(move || {
        let mut plan = plan_delete(&inputs, &placement).map_err(|error| error.to_string())?;
        keep_partner_xmp(&mut plan, &pairs, &ids);
        Ok((plan, pairs))
    })
    .await
    .map_err(|error| format!("delete plan task failed: {error}"))?
}

/// Disk occupied by the given assets, photo and owned collateral included; the
/// destructive dialog states it before the second confirmation.
#[tauri::command]
pub async fn library_asset_disk_usage(
    app: tauri::AppHandle,
    asset_ids: Vec<String>,
) -> Result<AssetDiskUsage, String> {
    let (plan, _) = delete_plan(&app, &asset_ids).await?;
    Ok(AssetDiskUsage {
        assets: plan.totals.photos,
        files: plan.totals.files,
        bytes: plan.totals.bytes,
        shared_rasters_kept: plan.totals.shared_rasters_kept,
    })
}

/// Remove the assets from the catalog and send their files away: the
/// destructive twin of `library_remove_from_catalog`. Order is journal, files,
/// rows, so a crash leaves the catalog pointing at what is left. `permanent` is
/// an explicit user choice, never the fallback for a missing recycle bin.
///
/// Takes the foreground lease like a move: an export or training pass reads
/// `file.path` and then opens the file.
#[tauri::command]
pub async fn library_delete_from_disk(
    app: tauri::AppHandle,
    asset_ids: Vec<String>,
    permanent: bool,
) -> Result<CatalogDeletionReport, String> {
    let (plan, pairs) = delete_plan(&app, &asset_ids).await?;
    let _lease = foreground_lease()?;

    let dir = journal_dir();
    let carry_dir = dir.clone();
    let mode = if permanent {
        DeleteMode::Permanent
    } else {
        DeleteMode::Trash
    };
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        let remove: fn(&Path) -> Result<(), String> = match mode {
            DeleteMode::Trash => send_to_trash,
            DeleteMode::Permanent => erase_permanently,
        };
        delete_planned(&plan, mode, &carry_dir, remove).map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| format!("delete task failed: {error}"))??;

    let mut journal = outcome.journal;
    let erased = erased_assets(&journal);
    let mut removed_assets = 0;
    if !erased.is_empty() {
        let collections = super::library_collections::collections_dir();
        let store = Store::new(library_pool().await?)
            .with_collections_dir(Some(collections.clone()))
            .with_folder_work(
                app.state::<crate::state::AppState>()
                    .collateral_placement()?,
            );
        let holding = store
            .collections_holding(&erased)
            .await
            .map_err(|error| error.to_string())?;
        removed_assets = store
            .retire_deleted_assets(&erased)
            .await
            .map_err(|error| error.to_string())?;
        store
            .dissolve_raw_pairs(&pairs, &erased)
            .await
            .map_err(|error| error.to_string())?;
        store
            .emit_collection_files(&collections, &holding)
            .await
            .map_err(|error| error.to_string())?;
    }
    redlnx_catalog::mark_phase(&mut journal, redlnx_catalog::FileOpPhase::CatalogDone, &dir)
        .map_err(|error| error.to_string())?;
    redlnx_catalog::mark_phase(&mut journal, redlnx_catalog::FileOpPhase::Committed, &dir)
        .map_err(|error| error.to_string())?;
    super::library_file_ops::forget_missing(&erased);

    Ok(CatalogDeletionReport {
        op_id: journal.op_id,
        removed_assets,
        deleted_files: outcome.deleted_files,
        freed_bytes: outcome.freed_bytes,
        stopped: outcome.stopped,
        permanent,
    })
}

/// Everything the desktop trash holds, paired with the handles the platform
/// needs to act on it. The two vectors are index-aligned: the catalog's
/// selectors answer with indices, because a trash item's id is opaque and
/// per-platform and must never become a key of ours.
fn listed_trash() -> Result<(Vec<trash::TrashItem>, Vec<TrashedItem>), String> {
    let items = os_limited::list().map_err(|error| error.to_string())?;
    let described = items
        .iter()
        .map(|item| TrashedItem {
            original_path: item.original_path(),
            deleted_at: deleted_at(item),
        })
        .collect();
    Ok((items, described))
}

/// An item whose deletion time cannot be read counts as deleted now, so the
/// purge never erases it on an unknown age.
fn deleted_at(item: &trash::TrashItem) -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::from_timestamp(item.time_deleted, 0).unwrap_or_else(chrono::Utc::now)
}

/// What an entry point reads the trash against: the directories a delete of ours
/// can have come out of, plus the journals when the scope is the whole catalog.
/// `directory` narrows to one shoot, and that shoot is then the entire scope —
/// a journalled path outside it is another folder's business.
async fn trash_scope(
    app: &tauri::AppHandle,
    directory: Option<String>,
) -> Result<(Vec<PathBuf>, Option<PathBuf>), String> {
    let placement = app
        .state::<crate::state::AppState>()
        .collateral_placement()?;
    let (dirs, journals) = match directory {
        Some(directory) => (vec![PathBuf::from(directory)], None),
        None => (
            Store::new(library_pool().await?)
                .folder_summary()
                .await
                .map_err(|error| error.to_string())?
                .into_iter()
                .map(|folder| PathBuf::from(folder.dir))
                .collect(),
            Some(journal_dir()),
        ),
    };
    Ok((trash_roots(&dirs, &placement), journals))
}

/// Built inside the blocking task of each entry point: it walks the journal
/// directory, once per listing rather than once per item.
fn scope_ownership((roots, journals): (Vec<PathBuf>, Option<PathBuf>)) -> TrashOwnership {
    TrashOwnership::new(roots, journals.as_deref())
}

fn item_bytes(item: &trash::TrashItem) -> u64 {
    os_limited::metadata(item)
        .ok()
        .and_then(|meta| meta.size.size())
        .unwrap_or(0)
}

/// How much of ours the trash still holds, and how much of it is about to go.
#[tauri::command]
pub async fn library_trash_status(
    app: tauri::AppHandle,
    directory: Option<String>,
) -> Result<TrashStatus, String> {
    let scope = trash_scope(&app, directory).await?;
    tauri::async_runtime::spawn_blocking(move || {
        let ownership = scope_ownership(scope);
        let (items, described) = listed_trash()?;
        let mine = ours(&described, &ownership);
        let expiring = ours_older_than(
            &described,
            &ownership,
            chrono::Utc::now(),
            TRASH_TTL_DAYS - TRASH_EXPIRY_WARNING_DAYS,
        );
        Ok(TrashStatus {
            items: mine.len(),
            bytes: mine.iter().map(|index| item_bytes(&items[*index])).sum(),
            expiring: expiring.len(),
        })
    })
    .await
    .map_err(|error| format!("trash status task failed: {error}"))?
}

/// Put our trashed files back and re-register the photos among them.
///
/// The catalog rows went with the delete, so a restored photo is registered
/// afresh; its develop, history and masks come back with the sidecars that were
/// trashed beside it, which is where they live.
#[tauri::command]
pub async fn library_trash_restore(
    app: tauri::AppHandle,
    directory: Option<String>,
) -> Result<TrashRestoreReport, String> {
    let scope = trash_scope(&app, directory).await?;
    let placement = app
        .state::<crate::state::AppState>()
        .collateral_placement()?;
    let _lease = foreground_lease()?;

    let (restored, collisions) = tauri::async_runtime::spawn_blocking(move || {
        let ownership = scope_ownership(scope);
        let (items, described) = listed_trash()?;
        let mine: Vec<trash::TrashItem> = ours(&described, &ownership)
            .into_iter()
            .map(|index| items[index].clone())
            .collect();
        restore_items(mine)
    })
    .await
    .map_err(|error| format!("restore task failed: {error}"))??;

    let photos: Vec<PathBuf> = restored
        .iter()
        .filter(|path| is_ingress_photo(path))
        .cloned()
        .collect();
    let pool = library_pool().await?;
    register_paths(&pool, &photos, exif_probe, |_, _| {})
        .await
        .map_err(|error| error.to_string())?;
    super::library::drop_warm_results();
    super::library::invalidate_facet_vocab();

    let collections = super::library_collections::collections_dir();
    let targets = find_restored(pool, &photos, &placement, &collections).await?;
    let dir = journal_dir();
    let journal = restore_journal(restore_records(&targets, &placement));
    write_journal(&dir, &journal).map_err(|error| error.to_string())?;

    Ok(TrashRestoreReport {
        restored_files: restored.len(),
        registered_photos: targets.len(),
        collisions,
    })
}

/// The catalog half of a restore, once the photos are registered again: their
/// rows, and the collection memberships they held when they were deleted.
async fn find_restored(
    pool: redlnx_catalog::PgPool,
    photos: &[PathBuf],
    placement: &redlnx_catalog::CollateralPlacement,
    collections: &Path,
) -> Result<Vec<CatalogFileTarget>, String> {
    let store = Store::new(pool)
        .with_collections_dir(Some(collections.to_path_buf()))
        .with_folder_work(placement.clone());
    let paths: Vec<String> = photos
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    let targets = store
        .file_targets_for_paths(&paths)
        .await
        .map_err(|error| error.to_string())?;
    let restored_assets: Vec<Uuid> = targets.iter().map(|target| target.asset_id).collect();
    if store
        .revive_tombstoned_memberships(&restored_assets)
        .await
        .map_err(|error| error.to_string())?
        > 0
    {
        // Only the collections the restored photos came back into changed.
        let holding = store
            .collections_holding(&restored_assets)
            .await
            .map_err(|error| error.to_string())?;
        store
            .emit_collection_files(collections, &holding)
            .await
            .map_err(|error| error.to_string())?;
    }
    Ok(targets)
}

/// `restore_all` refuses the whole batch when one item's original path is taken
/// and returns the unrestored items; the colliding one is dropped and the rest
/// retried, the documented recovery.
fn restore_items(items: Vec<trash::TrashItem>) -> Result<(Vec<PathBuf>, usize), String> {
    restore_with(items, os_limited::restore_all)
}

/// The retry loop of [`restore_items`], with the platform's restore as a
/// parameter.
fn restore_with(
    items: Vec<trash::TrashItem>,
    restore_all: impl Fn(Vec<trash::TrashItem>) -> Result<(), trash::Error>,
) -> Result<(Vec<PathBuf>, usize), String> {
    let mut pending = items;
    let mut restored: Vec<PathBuf> = Vec::new();
    let mut collisions = 0usize;
    for _ in 0..RESTORE_COLLISION_RETRIES {
        if pending.is_empty() {
            return Ok((restored, collisions));
        }
        let attempted: Vec<PathBuf> = pending.iter().map(|item| item.original_path()).collect();
        match restore_all(pending.clone()) {
            Ok(()) => {
                restored.extend(attempted);
                return Ok((restored, collisions));
            }
            Err(trash::Error::RestoreCollision {
                path,
                remaining_items,
            }) => {
                collisions += 1;
                restored.extend(attempted.into_iter().filter(|candidate| {
                    !remaining_items
                        .iter()
                        .any(|item| item.original_path() == *candidate)
                }));
                pending = remaining_items;
                pending.retain(|item| item.original_path() != path);
            }
            Err(error) => return Err(error.to_string()),
        }
    }
    Err(format!(
        "restore gave up after {RESTORE_COLLISION_RETRIES} collisions"
    ))
}

fn restore_records(
    targets: &[CatalogFileTarget],
    placement: &redlnx_catalog::CollateralPlacement,
) -> Vec<PhotoRecord> {
    targets
        .iter()
        .map(|target| {
            let path = PathBuf::from(&target.path);
            let files = collaterals_of(&path, placement)
                .unwrap_or_default()
                .into_iter()
                .filter(|collateral| collateral.exists)
                .map(|collateral| redlnx_catalog::MovedFile {
                    kind: collateral.kind,
                    source: collateral.path.clone(),
                    target: collateral.path,
                })
                .collect();
            PhotoRecord {
                asset_id: target.asset_id,
                content_fingerprint: target
                    .content_fingerprint
                    .as_deref()
                    .map(redlnx_common::fingerprint::tag_fingerprint),
                source: path.clone(),
                target: path,
                files,
                crossed_volume: false,
                phase: redlnx_catalog::FileOpPhase::Committed,
                ts: chrono::Utc::now(),
                error: None,
            }
        })
        .collect()
}

/// Empty our share of the trash now, on the photographer's word.
#[tauri::command]
pub async fn library_trash_purge(
    app: tauri::AppHandle,
    directory: Option<String>,
) -> Result<TrashPurgeReport, String> {
    let scope = trash_scope(&app, directory).await?;
    tauri::async_runtime::spawn_blocking(move || {
        let ownership = scope_ownership(scope);
        let (items, described) = listed_trash()?;
        purge(&items, ours(&described, &ownership))
    })
    .await
    .map_err(|error| format!("purge task failed: {error}"))?
}

/// The auto-purge: everything of ours the TTL has outlived. Runs from the idle
/// scheduler under the Governor, with the same ownership predicate as the other
/// entry points.
pub(crate) async fn purge_expired(app: &tauri::AppHandle) -> Result<TrashPurgeReport, String> {
    let scope = trash_scope(app, None).await?;
    tauri::async_runtime::spawn_blocking(move || {
        let _quota = governor().acquire_blocking(JobKind::TrashPurge);
        let ownership = scope_ownership(scope);
        let (items, described) = listed_trash()?;
        let expired = ours_older_than(&described, &ownership, chrono::Utc::now(), TRASH_TTL_DAYS);
        purge(&items, expired)
    })
    .await
    .map_err(|error| format!("auto-purge task failed: {error}"))?
}

fn purge(items: &[trash::TrashItem], selected: Vec<usize>) -> Result<TrashPurgeReport, String> {
    let bytes = selected
        .iter()
        .map(|index| item_bytes(&items[*index]))
        .sum();
    let chosen: Vec<trash::TrashItem> =
        selected.iter().map(|index| items[*index].clone()).collect();
    let purged = chosen.len();
    os_limited::purge_all(chosen).map_err(|error| error.to_string())?;
    Ok(TrashPurgeReport { purged, bytes })
}
