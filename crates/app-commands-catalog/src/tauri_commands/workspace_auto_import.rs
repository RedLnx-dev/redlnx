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

//! Auto import: a workspace folder marked for it is watched with its
//! subfolders, by the missing-files check's rule (list a folder only when its
//! own modification time moved, `folder_check`, migration 0036) applied to
//! every directory of the tree: a tick stats the directories the last pass
//! listed and lists only those whose time moved, and the new subfolders under
//! them. The tree is kept in the catalog (`auto_import_dir`, migration 0066),
//! so the first tick of a session lists only what moved while the app was
//! closed. Hidden directories are skipped, as by the import scan, and so are
//! the folders RedLnx writes into. New photos enter the catalog in place,
//! through the same registration as "add folder in place", and the
//! workspace's import collection, except the files of the photos the user
//! removed from the catalog; previews, fingerprints and embeddings then follow
//! their own policies.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use chrono::{DateTime, SubsecRound, Utc};
use redlnx_catalog::fileops_journal::{InFlightPaths, inflight_paths};
use redlnx_catalog::{
    CollateralPlacement, Store, canonical_path_of, collateral_dir_of, file_stat, is_ingress_photo,
    register_paths,
};
use tauri::AppHandle;
use uuid::Uuid;

use super::library_mutations::{LibraryMutationPayload, emit_library_mutation};

/// A file written this recently may still be copying: the folder is listed
/// again on the next tick instead.
const SETTLE: Duration = Duration::from_secs(5);

/// A directory of a watched tree as the last complete pass found it.
struct Listed {
    modified: DateTime<Utc>,
    subdirs: Vec<PathBuf>,
}

/// A watched folder's directories, the folder included.
type Tree = BTreeMap<PathBuf, Listed>;

/// Each watched folder's tree, by folder, as the last complete pass of this
/// session listed it. The first tick of a session starts from the tree the
/// catalog kept, or lists the tree whole when it kept none.
static TREES: Mutex<BTreeMap<String, Tree>> = Mutex::new(BTreeMap::new());

/// Directories touched by a completed file operation that must be re-listed on
/// the next tick even if their filesystem modification time did not advance.
static FORCE_RESCAN: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Serializes scheduled ticks and post-fileops rescans so two passes never
/// register the same file concurrently.
static TICK_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn trees() -> std::sync::MutexGuard<'static, BTreeMap<String, Tree>> {
    TREES.lock().unwrap_or_else(|error| error.into_inner())
}

fn dir_key(dir: &Path) -> String {
    let text = canonical_path_of(dir);
    #[cfg(any(windows, target_os = "macos"))]
    let text = text.to_lowercase();
    text
}

/// Mark folders touched by a committed, resumed, or undone file operation for
/// immediate re-listing on the next auto-import scan.
pub(super) fn invalidate_folders(dirs: &[PathBuf]) {
    if dirs.is_empty() {
        return;
    }
    let mut pending = FORCE_RESCAN
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    for dir in dirs {
        pending.insert(dir_key(dir));
    }
}

/// One pass over the watched folders. Runs on every scheduler tick, the app
/// in the foreground included: a photo dropped in the folder shows up while
/// the user works.
pub async fn auto_import_tick(app: &AppHandle) -> Result<(), String> {
    let _guard = TICK_LOCK.lock().await;
    // A tick never boots the store: with no catalog open there is nothing to
    // import into.
    let Some(pool) = super::library::library_pool_if_open() else {
        return Ok(());
    };
    let store = super::library_workspaces::workspace_store().await?;
    let folders = store
        .auto_import_folders()
        .await
        .map_err(|error| error.to_string())?;
    if folders.is_empty() {
        return Ok(());
    }
    let skip = Skip::now(&store).await?;
    let inflight = inflight_paths(&super::library_fileops_apply::journal_dir());
    let force_rescan: BTreeSet<String> = FORCE_RESCAN
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let mut rescanned_keys = Vec::new();
    for folder in folders {
        let cached = trees().remove(&folder.dir);
        let known = match cached {
            Some(tree) => tree,
            None => kept_tree(
                store
                    .auto_import_dirs(&folder.dir)
                    .await
                    .map_err(|error| error.to_string())?,
            ),
        };
        let root = Path::new(&folder.dir);
        let Some(scan) = scan_tree(root, &known, &skip, &inflight, &force_rescan) else {
            trees().insert(folder.dir.clone(), known);
            continue;
        };
        if !scan.photos.is_empty() {
            import_new(app, &store, &pool, &folder, scan.photos).await?;
        }
        if moved(&scan.tree, &known) && !on_timeless_volume(root) {
            let (dirs, mtimes): (Vec<String>, Vec<DateTime<Utc>>) = scan
                .tree
                .iter()
                .map(|(dir, listed)| (canonical_path_of(dir), listed.modified))
                .unzip();
            store
                .set_auto_import_dirs(&folder.dir, &dirs, &mtimes)
                .await
                .map_err(|error| error.to_string())?;
        }
        for dir in scan.tree.keys() {
            rescanned_keys.push(dir_key(dir));
        }
        trees().insert(folder.dir.clone(), scan.tree);
    }
    if !rescanned_keys.is_empty() {
        let mut pending = FORCE_RESCAN
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        for key in rescanned_keys {
            pending.remove(&key);
        }
    }
    Ok(())
}

/// The tree as the catalog kept it, each directory under its parent.
fn kept_tree(rows: Vec<(String, DateTime<Utc>)>) -> Tree {
    let mut tree: Tree = rows
        .into_iter()
        .map(|(dir, modified)| {
            let subdirs = Vec::new();
            (PathBuf::from(dir), Listed { modified, subdirs })
        })
        .collect();
    let dirs: Vec<PathBuf> = tree.keys().cloned().collect();
    for dir in dirs {
        if let Some(listed) = dir.parent().and_then(|parent| tree.get_mut(parent)) {
            listed.subdirs.push(dir);
        }
    }
    tree
}

/// A directory added, gone or with another time. A directory's entries change
/// only with its time, so its subfolders need no comparing.
fn moved(tree: &Tree, known: &Tree) -> bool {
    tree.len() != known.len()
        || tree.iter().any(|(dir, listed)| {
            known
                .get(dir)
                .is_none_or(|kept| kept.modified != listed.modified)
        })
}

/// FAT and exFAT keep no folder times that move with their entries: a tree
/// there is not kept, and the first tick of a session lists it whole.
fn on_timeless_volume(root: &Path) -> bool {
    super::library_file_ops::timeless_mounts()
        .iter()
        .any(|mount| root.starts_with(mount))
}

/// The folders a watched tree leaves out, with what is under them: the ones
/// RedLnx writes into (the catalog folder, app data, the folders exports
/// wrote into) and each folder's collateral beside the photos. The watched
/// folder itself is never left out.
struct Skip(Vec<PathBuf>);

impl Skip {
    async fn now(store: &Store) -> Result<Skip, String> {
        let mut dirs: Vec<PathBuf> = store
            .export_destinations()
            .await
            .map_err(|error| error.to_string())?
            .into_iter()
            .map(PathBuf::from)
            .collect();
        dirs.push(redlnx_app::catalog_dir::dir());
        dirs.push(redlnx_app::app_paths::default_app_data_dir());
        Ok(Skip(dirs))
    }

    fn holds(&self, dir: &Path) -> bool {
        self.0.iter().any(|skipped| skipped == dir)
            || dir.parent().is_some_and(|parent| {
                collateral_dir_of(parent, &CollateralPlacement::BesidePhotos) == dir
            })
    }
}

/// Registers the photos of `files` the catalog does not hold yet, into the
/// folder's workspace import collection.
async fn import_new(
    app: &AppHandle,
    store: &Store,
    pool: &redlnx_catalog::PgPool,
    folder: &redlnx_catalog::AutoImportFolder,
    files: Vec<PathBuf>,
) -> Result<(), String> {
    let paths: Vec<String> = files
        .iter()
        .map(|path| redlnx_catalog::canonical_path_of(path))
        .collect();
    let known_paths = store
        .asset_ids_for_paths(&paths)
        .await
        .map_err(|error| error.to_string())?;
    // Only what the catalog does not hold yet: RedLnx's own XMP writes move
    // the folder's time too, and re-registering every photo then costs a
    // stat each (on a NAS) for nothing.
    let (new_files, new_paths): (Vec<PathBuf>, Vec<String>) = files
        .into_iter()
        .zip(paths)
        .filter(|(_, path)| !known_paths.contains_key(path))
        .unzip();
    if new_files.is_empty() {
        return Ok(());
    }
    // A photo the user removed from the catalog stays out while its file is
    // the one removed; an import the user starts takes it back.
    let removed = store
        .removed_files(&new_paths)
        .await
        .map_err(|error| error.to_string())?;
    let (new_files, new_paths): (Vec<PathBuf>, Vec<String>) = new_files
        .into_iter()
        .zip(new_paths)
        .filter(|(file, path)| {
            !removed
                .get(path)
                .is_some_and(|kept| still_removed(kept, file))
        })
        .unzip();
    // Re-check active file-operation journals right before registration so a
    // file moved or renamed while this scan ran is never imported as a twin.
    let inflight = inflight_paths(&super::library_fileops_apply::journal_dir());
    let (new_files, new_paths): (Vec<PathBuf>, Vec<String>) = new_files
        .into_iter()
        .zip(new_paths)
        .filter(|(file, _)| !inflight.contains(file))
        .unzip();
    if !new_files.is_empty() {
        let report = register_paths(pool, &new_files, super::library::exif_probe, |_, _| {})
            .await
            .map_err(|error| format!("auto import {}: {error}", folder.dir))?;
        if report.added > 0 {
            if let Some(collection_id) = folder.import_collection_id {
                let added: Vec<_> = asset_ids(store, &new_paths).await?.into_iter().collect();
                store
                    .collection_add_assets(collection_id, &added)
                    .await
                    .map_err(|error| error.to_string())?;
            }
            tracing::info!(dir = %folder.dir, added = report.added, "auto import");
            let mut payload = LibraryMutationPayload::new("auto-import");
            let folders: BTreeSet<String> = new_files
                .iter()
                .filter_map(|file| file.parent())
                .map(redlnx_catalog::canonical_path_of)
                .chain([folder.dir.clone()])
                .collect();
            payload.folder_paths = folders.into_iter().collect();
            payload.timeline = true;
            payload.browse = true;
            emit_library_mutation(app, payload);
            let database_url = super::library::library_database_url().await?;
            let _ = super::library_fingerprint::start_backfill(app.clone(), database_url);
        }
    }
    Ok(())
}

/// The file still has the size and time it had when its photo was removed,
/// where the catalog knew them.
fn still_removed(kept: &(Option<i64>, Option<DateTime<Utc>>), file: &Path) -> bool {
    let (bytes, mtime) = file_stat(file);
    kept.0.is_none_or(|size| bytes == Some(size)) && kept.1.is_none_or(|time| mtime == Some(time))
}

/// A modification time at the precision the catalog keeps.
fn folder_time(modified: SystemTime) -> DateTime<Utc> {
    DateTime::<Utc>::from(modified).trunc_subsecs(6)
}

struct Scan {
    /// The photos of the directories listed.
    photos: Vec<PathBuf>,
    tree: Tree,
}

/// The tree under `root` as it is now, with the photos of each directory
/// whose time differs from `known` (every directory when `known` is empty),
/// `skip`'s folders left out. A directory's time is read before it is listed,
/// so a file added while it is listed moves it again for the next tick. `None`
/// when `root` cannot be read, or while one of those photos is still being
/// written.
fn scan_tree(
    root: &Path,
    known: &Tree,
    skip: &Skip,
    inflight: &InFlightPaths,
    force_rescan: &BTreeSet<String>,
) -> Option<Scan> {
    let now = SystemTime::now();
    let mut scan = Scan {
        photos: Vec::new(),
        tree: BTreeMap::new(),
    };
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        if dir != root && skip.holds(&dir) {
            continue;
        }
        // What a file operation still holds is skipped, not waited for: one that
        // could not finish would stop the import of everything else.
        if inflight.contains(&dir) {
            if dir == root {
                return None;
            }
            continue;
        }
        let Ok(modified) = std::fs::metadata(&dir).and_then(|metadata| metadata.modified()) else {
            if dir == root {
                return None;
            }
            // Removed since its parent was listed.
            continue;
        };
        let modified = folder_time(modified);
        let forced = force_rescan.contains(&dir_key(&dir));
        if !forced
            && let Some(listed) = known.get(&dir).filter(|listed| listed.modified == modified)
        {
            pending.extend(listed.subdirs.iter().cloned());
            let subdirs = listed.subdirs.clone();
            scan.tree.insert(dir, Listed { modified, subdirs });
            continue;
        }
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(_) if dir == root => return None,
            Err(error) => {
                // Kept with its time: listed again once that moves.
                tracing::warn!(dir = %dir.display(), %error, "auto import: folder unreadable");
                let subdirs = Vec::new();
                scan.tree.insert(dir, Listed { modified, subdirs });
                continue;
            }
        };
        let mut subdirs = Vec::new();
        for entry in entries.flatten() {
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if file_type.is_dir() {
                if !entry.file_name().to_string_lossy().starts_with('.') {
                    subdirs.push(path);
                }
                continue;
            }
            if !file_type.is_file() || !is_ingress_photo(&path) {
                continue;
            }
            if inflight.contains(&path) {
                continue;
            }
            if entry
                .metadata()
                .is_ok_and(|metadata| written_recently(&metadata, now))
            {
                return None;
            }
            scan.photos.push(path);
        }
        pending.extend(subdirs.iter().cloned());
        scan.tree.insert(dir, Listed { modified, subdirs });
    }
    Some(scan)
}

fn written_recently(metadata: &std::fs::Metadata, now: SystemTime) -> bool {
    metadata
        .modified()
        .ok()
        .and_then(|modified| now.duration_since(modified).ok())
        .is_some_and(|age| age < SETTLE)
}

/// The files directly in `dir`, or `None` while one of them is still being
/// written. Registration skips what the catalog already holds and what is
/// not a photo.
pub(super) fn settled_files(dir: &Path) -> Option<Vec<PathBuf>> {
    let now = SystemTime::now();
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if !metadata.is_file() {
            continue;
        }
        if written_recently(&metadata, now) {
            return None;
        }
        files.push(entry.path());
    }
    Some(files)
}

async fn asset_ids(store: &Store, paths: &[String]) -> Result<HashSet<Uuid>, String> {
    Ok(store
        .asset_ids_for_paths(paths)
        .await
        .map_err(|error| error.to_string())?
        .into_values()
        .collect())
}
