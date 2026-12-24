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

//! Import discovery is stat-priced so the workspace can render before content
//! identity is known. Full-file identity is paid during duplicate filtering
//! only for catalogued byte sizes, or while import already reads the source.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use rayon::prelude::*;
use redlnx_catalog::{
    CatalogFileTarget, CatalogRelocation, PhotoMeta, Store, WalkOptions, register_paths,
    walk_photo_paths,
};
use redlnx_common::fingerprint::{parse_fingerprint, tag_fingerprint};
use serde::{Deserialize, Serialize};
use tauri::{Emitter, Manager};
use uuid::Uuid;

use redlnx_app::governor::{JobKind, governor};
use redlnx_app::import_grading::{ImportGrading, apply_duplicate_grading, prepare_import_grading};

use super::import_manifest::{
    ImportItemState, ImportManifest, ImportManifestItem, read_manifest, record_item, record_items,
    write_manifest,
};
use super::import_page::{ImportSort, first_page};
use super::import_work::{ImportWork, ImportWorkReport};
use redlnx_catalog::availability::VolumeProbe;
use redlnx_catalog::folder_work::FolderWork;

const PROGRESS_EVENT: &str = "library-import-job-progress";
const SCAN_PROGRESS_EVENT: &str = "library-import-scan-progress";
const SCAN_PROGRESS_INTERVAL: Duration = Duration::from_millis(250);

/// Cadence of the running-phase job event. The library view refreshes on this
/// event, so it also paces how often an import in flight re-reads counts,
/// buckets and the open page; one event per photo would refresh per photo.
const JOB_PROGRESS_INTERVAL: Duration = Duration::from_secs(1);

/// Generation of the interactive scan. Starting or cancelling a scan, closing
/// the modal or the window bumps it; the walk checks it at every entry and
/// abandons a stale generation. It is the only stop for a recursive walk, and
/// the window cannot finish closing until the walk stops.
static SCAN_GENERATION: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportSourceGroup {
    pub path: String,
    pub count: usize,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportCandidate {
    pub path: String,
    pub name: String,
    pub folder: String,
    pub bytes: u64,
    /// The day the photo was taken, as the catalog keeps it: epoch ms of its
    /// wall clock spelled as UTC. The scan sets the file's modification time,
    /// read on this computer's clock; [`super::import_dates`] puts the EXIF
    /// capture time in its place.
    pub taken_at: Option<i64>,
    pub duplicate: bool,
    pub available: bool,
    /// An online-only cloud file: importing it downloads it.
    pub cloud_only: bool,
    pub error: Option<String>,
}

/// The answer to one scan: the aggregates in full, the candidates up to the
/// first page. The rest is paged through [`super::import_page`].
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreflight {
    pub id: String,
    pub sources: Vec<ImportSourceGroup>,
    pub items: Vec<ImportCandidate>,
    pub available_count: usize,
    pub total_bytes: u64,
    pub duplicate_count: usize,
    pub failed_count: usize,
    /// Available candidates that are online-only cloud files.
    pub cloud_only_count: usize,
    pub duplicates_pending: bool,
    /// The RedLnx work the scanned folders carry.
    pub work: ImportWork,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ImportScanProgress {
    found: usize,
    skipped: usize,
}

#[derive(Debug, Clone)]
pub(super) struct CachedCandidate {
    pub(super) wire: ImportCandidate,
    pub(super) fingerprint: Option<Vec<u8>>,
    target_name: PathBuf,
    pub(super) existing_asset_id: Option<Uuid>,
}

#[derive(Debug, Clone)]
pub(super) struct PreflightCache {
    pub(super) items: Vec<CachedCandidate>,
    /// Available items in the order last asked for, as indices into `items`.
    /// Kept beside the vector rather than sorted into it: the duplicate scan
    /// addresses items by their scan index while it runs.
    pub(super) order: Option<(ImportSort, Vec<usize>)>,
    work: Vec<FolderWork>,
}

pub(super) static PREFLIGHTS: LazyLock<Mutex<HashMap<Uuid, PreflightCache>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImportMode {
    Copy,
    Move,
    InPlace,
}

/// The selection as state rather than a path list: `all` means every available
/// candidate except `exceptions`. The grid is paged, so "select all" covers
/// photos the frontend never received. `folder` narrows `all` to one directory,
/// the scan's top level included.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportSelection {
    pub all: bool,
    #[serde(default)]
    pub folder: Option<String>,
    pub exceptions: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportStartRequest {
    #[serde(default)]
    pub grading: HashMap<String, ImportGrading>,
    pub preflight_id: String,
    pub selection: ImportSelection,
    pub mode: ImportMode,
    pub destination: Option<String>,
    pub collection_id: Option<String>,
    pub skip_duplicates: bool,
    /// `incomingId`s of the scan's workspace clashes the photographer agreed
    /// to fuse; any other clash comes in as a workspace of its own.
    #[serde(default)]
    pub merge_workspaces: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportJobProgress {
    pub job_id: Option<String>,
    pub phase: String,
    pub done: usize,
    pub pending: usize,
    pub total: usize,
    pub failed: usize,
    pub skipped: usize,
    pub bytes_done: u64,
    pub total_bytes: u64,
    pub paused: bool,
    pub current_file: Option<String>,
    /// With the last event of a job: the RedLnx work it adopted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub work: Option<ImportWorkReport>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportJobStatus {
    pub running: bool,
    pub progress: ImportJobProgress,
}

struct ImportControl {
    running: AtomicBool,
    pause: Arc<AtomicBool>,
    progress: Mutex<ImportJobProgress>,
    last_job: Mutex<Option<Uuid>>,
}

fn control() -> &'static ImportControl {
    static CONTROL: OnceLock<ImportControl> = OnceLock::new();
    CONTROL.get_or_init(|| ImportControl {
        running: AtomicBool::new(false),
        pause: Arc::new(AtomicBool::new(false)),
        progress: Mutex::new(ImportJobProgress::default()),
        last_job: Mutex::new(None),
    })
}

pub(crate) fn is_running() -> bool {
    control().running.load(Ordering::SeqCst)
}

/// Destination name of one imported photo: the file name only. Copy/Move land
/// photos directly in the chosen folder without rebuilding the source tree
/// (no `DCIM\100_FUJI\` under it). Collisions go through [`unique_target`],
/// never an overwrite.
fn target_name(path: &Path) -> PathBuf {
    path.file_name()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(Uuid::now_v7().to_string()))
}

/// Abandon every scan in flight. Called by the modal and the window close
/// path: a walk outliving the webview would hold the process open.
pub fn cancel_import_scans() {
    SCAN_GENERATION.fetch_add(1, Ordering::SeqCst);
}

#[tauri::command]
pub fn library_import_scan_cancel() {
    cancel_import_scans();
}

/// A new interactive walk: the ones in flight are superseded, and it is in
/// turn by the next one or a cancel.
pub(super) fn begin_scan() -> u64 {
    SCAN_GENERATION.fetch_add(1, Ordering::SeqCst) + 1
}

pub(super) fn scan_superseded(generation: u64) -> bool {
    SCAN_GENERATION.load(Ordering::SeqCst) != generation
}

/// `Ok(None)` = this scan was superseded or cancelled: it wrote nothing and the
/// caller keeps whatever it had.
#[tauri::command]
pub async fn library_import_scan(
    app: tauri::AppHandle,
    paths: Vec<String>,
    sort: Option<String>,
) -> Result<Option<ImportPreflight>, String> {
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    if inputs.is_empty() {
        return Err("no import source selected".to_string());
    }
    let generation = begin_scan();
    let sort = ImportSort::parse(sort.as_deref());
    let started = Instant::now();
    tracing::info!(paths = %describe_inputs(&inputs), "import scan start");
    let work_inputs = inputs.clone();
    let scan_app = app.clone();
    let discovered = tauri::async_runtime::spawn_blocking(move || {
        let mut emitted = Instant::now() - SCAN_PROGRESS_INTERVAL;
        let mut on_entry = |found, skipped| {
            if emitted.elapsed() < SCAN_PROGRESS_INTERVAL {
                return;
            }
            emitted = Instant::now();
            let _ = scan_app.emit(SCAN_PROGRESS_EVENT, ImportScanProgress { found, skipped });
        };
        let walk = walk_photo_paths(
            &inputs,
            WalkOptions {
                skip_hidden_dirs: true,
                cancelled: &|| scan_superseded(generation),
                on_entry: &mut on_entry,
            },
        );
        if walk.cancelled {
            return (Vec::new(), walk.report, true);
        }
        let _ = scan_app.emit(
            SCAN_PROGRESS_EVENT,
            ImportScanProgress {
                found: walk.candidates.len(),
                skipped: walk.report.skipped_kind,
            },
        );
        let candidates: Vec<_> = walk
            .candidates
            .into_iter()
            .map(|path| {
                let stat = std::fs::metadata(&path)
                    .and_then(|metadata| {
                        Ok((
                            metadata.len(),
                            metadata.modified()?,
                            redlnx_app::job_runner::cloud_only_metadata(&metadata),
                        ))
                    })
                    .map_err(|error| error.to_string());
                (path, stat)
            })
            .collect();
        (candidates, walk.report, scan_superseded(generation))
    })
    .await
    .map_err(|error| format!("import scan task failed: {error}"))?;

    if discovered.2 {
        redlnx_common::trace_event!(
            "import_scan",
            "found={} ms={}",
            discovered.0.len(),
            started.elapsed().as_millis()
        );
        return Ok(None);
    }

    let mut groups: HashMap<String, (usize, u64)> = HashMap::new();
    let mut cached = Vec::with_capacity(discovered.0.len());
    let mut failed_count = discovered.1.failed;
    let skipped_count = discovered.1.skipped_kind;
    for (path, stat) in discovered.0 {
        let path_text = path.to_string_lossy().to_string();
        let folder = path
            .parent()
            .map(|parent| parent.to_string_lossy().to_string())
            .unwrap_or_default();
        let bytes = stat.as_ref().map(|(bytes, _, _)| *bytes).unwrap_or(0);
        let cloud_only = stat.as_ref().is_ok_and(|(_, _, cloud)| *cloud);
        let taken_at = stat.as_ref().ok().map(|(_, modified, _)| {
            chrono::DateTime::<chrono::Local>::from(*modified)
                .naive_local()
                .and_utc()
                .timestamp_millis()
        });
        let group = groups.entry(folder.clone()).or_default();
        group.0 += 1;
        group.1 += bytes;
        let (available, error) = match stat {
            Ok(_) => (true, None),
            Err(error) => {
                failed_count += 1;
                (false, Some(error))
            }
        };
        cached.push(CachedCandidate {
            wire: ImportCandidate {
                name: path
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_else(|| path_text.clone()),
                path: path_text,
                folder,
                bytes,
                taken_at,
                duplicate: false,
                available,
                cloud_only,
                error,
            },
            fingerprint: None,
            target_name: target_name(&path),
            existing_asset_id: None,
        });
    }
    let id = Uuid::now_v7();
    let total_bytes = cached
        .iter()
        .filter(|item| item.wire.available)
        .map(|item| item.wire.bytes)
        .sum();
    let cloud_only_count = cached.iter().filter(|item| item.wire.cloud_only).count();
    let photo_folders: std::collections::BTreeSet<PathBuf> =
        groups.keys().map(PathBuf::from).collect();
    let work = tauri::async_runtime::spawn_blocking(move || {
        super::import_work::find_work(&work_inputs, &photo_folders)
    })
    .await
    .map_err(|error| format!("import work scan failed: {error}"))?;
    let work_summary = super::import_work::summary(&work);
    let mut sources: Vec<ImportSourceGroup> = groups
        .into_iter()
        .map(|(path, (count, bytes))| ImportSourceGroup { path, count, bytes })
        .collect();
    sources.sort_by(|a, b| a.path.cmp(&b.path));
    let mut preflights = PREFLIGHTS
        .lock()
        .map_err(|_| "preflight cache unavailable".to_string())?;
    if scan_superseded(generation) {
        redlnx_common::trace_event!(
            "import_scan",
            "found={} ms={}",
            cached.len(),
            started.elapsed().as_millis()
        );
        return Ok(None);
    }
    preflights.clear();
    let cache = preflights.entry(id).or_insert(PreflightCache {
        items: cached,
        order: None,
        work,
    });
    let (items, available_count) = first_page(cache, sort);
    redlnx_common::trace_event!(
        "import_scan",
        "found={} available={} skipped={} failed={} ms={}",
        cache.items.len(),
        available_count,
        skipped_count,
        failed_count,
        started.elapsed().as_millis()
    );
    Ok(Some(ImportPreflight {
        id: id.to_string(),
        sources,
        items,
        available_count,
        total_bytes,
        duplicate_count: 0,
        failed_count,
        cloud_only_count,
        duplicates_pending: true,
        work: work_summary,
    }))
}

/// The scan's inputs for the log line: the paths themselves, since one bad root
/// (a home directory picked by accident) is the whole diagnosis.
fn describe_inputs(inputs: &[PathBuf]) -> String {
    inputs
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

/// The available candidates a selection names, in scan order. Unavailable
/// candidates are never selected, whatever the state says: an unreadable file
/// has no import to run.
fn selected_candidates(
    items: Vec<CachedCandidate>,
    selection: &ImportSelection,
) -> Vec<CachedCandidate> {
    let exceptions: HashSet<&str> = selection.exceptions.iter().map(String::as_str).collect();
    items
        .into_iter()
        .filter(|candidate| candidate.wire.available)
        .filter(|candidate| {
            let scoped = selection.all
                && selection
                    .folder
                    .as_deref()
                    .is_none_or(|folder| folder == candidate.wire.folder);
            scoped != exceptions.contains(candidate.wire.path.as_str())
        })
        .collect()
}

fn unique_target(destination: &Path, relative: &Path, used: &mut HashSet<PathBuf>) -> PathBuf {
    let mut claim = |path: &Path| {
        let sidecar = redlnx_xmp::default_sidecar_path(path);
        if path.exists()
            || redlnx_xmp::existing_sidecar_path(path).is_some()
            || used.contains(path)
            || used.contains(&sidecar)
        {
            return false;
        }
        used.insert(path.to_path_buf());
        used.insert(sidecar);
        true
    };
    let target = destination.join(relative);
    if claim(&target) {
        return target;
    }
    let parent = target.parent().unwrap_or(destination);
    let stem = target
        .file_stem()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_else(|| "photo".to_string());
    let extension = target
        .extension()
        .map(|value| value.to_string_lossy().to_string());
    for index in 2.. {
        let name = match &extension {
            Some(extension) => format!("{stem}_{index}.{extension}"),
            None => format!("{stem}_{index}"),
        };
        let candidate = parent.join(name);
        if claim(&candidate) {
            return candidate;
        }
    }
    unreachable!()
}

/// One pending manifest item per selected candidate: copied or moved under
/// `destination` at a [`unique_target`], or left at its own path.
fn manifest_items(
    selected: Vec<CachedCandidate>,
    destination: Option<&Path>,
    grading: &HashMap<String, ImportGrading>,
) -> Vec<ImportManifestItem> {
    let mut used = HashSet::new();
    let mut items = Vec::new();
    for candidate in selected {
        let target = destination
            .map(|root| unique_target(root, &candidate.target_name, &mut used))
            .unwrap_or_else(|| PathBuf::from(&candidate.wire.path));
        items.push(ImportManifestItem {
            source_removed: false,
            collaterals: Vec::new(),
            grading: grading
                .get(&candidate.wire.path)
                .cloned()
                .unwrap_or_default(),
            source: candidate.wire.path,
            // The library path of the photo, as registered and as the
            // apply/cull flows look it up; canonical so the job reports the
            // same string the store holds.
            target: redlnx_catalog::canonical_path_of(&target),
            fingerprint: candidate.fingerprint.as_deref().map(tag_fingerprint),
            bytes: candidate.wire.bytes,
            existing_asset_id: candidate.existing_asset_id,
            state: ImportItemState::Pending,
            error: None,
        });
    }
    items
}

#[tauri::command]
pub async fn library_import_start(
    app: tauri::AppHandle,
    request: ImportStartRequest,
) -> Result<String, String> {
    for assignment in request.grading.values() {
        assignment.validate()?;
    }
    let preflight_id: Uuid = request
        .preflight_id
        .parse()
        .map_err(|error| format!("bad preflight id: {error}"))?;
    let cache = PREFLIGHTS
        .lock()
        .map_err(|_| "preflight cache unavailable".to_string())?
        .remove(&preflight_id)
        .ok_or_else(|| "preflight expired, scan the source again".to_string())?;
    let selected = selected_candidates(cache.items, &request.selection);
    if selected.is_empty() {
        return Err("select at least one photo".to_string());
    }
    let destination = match request.mode {
        ImportMode::Copy | ImportMode::Move => Some(
            request
                .destination
                .as_deref()
                .map(PathBuf::from)
                .filter(|path| !path.as_os_str().is_empty())
                .ok_or_else(|| "choose an import destination".to_string())?,
        ),
        ImportMode::InPlace => None,
    };
    let collection_id = request
        .collection_id
        .as_deref()
        .map(|id| {
            id.parse()
                .map_err(|error| format!("bad collection id: {error}"))
        })
        .transpose()?;
    let items = manifest_items(selected, destination.as_deref(), &request.grading);
    if items.is_empty() {
        return Err("selected photos are no longer available".to_string());
    }
    let manifest = ImportManifest {
        source_disposal: super::library_fileops_apply::source_disposal(&app)?,
        id: Uuid::now_v7(),
        mode: request.mode,
        collection_id,
        skip_duplicates: request.skip_duplicates,
        items,
        completed: false,
        work: super::import_work::plan(
            &cache.work,
            &request.merge_workspaces,
            destination.as_deref(),
        ),
    };
    if let Some(destination) = destination {
        tauri::async_runtime::spawn_blocking(move || {
            super::folder_access::check_destination(&destination)
        })
        .await
        .map_err(|error| error.to_string())??;
    }
    write_manifest(&manifest)?;
    let id = manifest.id;
    start_worker(app, manifest, super::library::library_database_url().await?)?;
    Ok(id.to_string())
}

/// Whether a fingerprint match is a moved photo rather than a duplicate to
/// skip: exactly when its registered path is no longer on disk.
/// A photo is moved only when its volume answers and the file is not there:
/// one on an unplugged or silent volume is still where the catalog says.
fn moved_asset_file(
    targets: Vec<CatalogFileTarget>,
    volumes: &Mutex<VolumeProbe>,
) -> Option<CatalogFileTarget> {
    let mut volumes = volumes.lock().unwrap_or_else(PoisonError::into_inner);
    targets
        .into_iter()
        .find(|target| volumes.is_missing(Path::new(&target.path)))
}

/// The asset one duplicate item should be re-linked onto, or `None` to skip it.
/// Requires a dead registered path and an unregistered live path: one file row
/// per path is the ingress idempotence key.
async fn moved_asset_for_item(
    pool: &redlnx_catalog::PgPool,
    volumes: &Mutex<VolumeProbe>,
    asset_id: Uuid,
    target: &str,
) -> Result<Option<CatalogFileTarget>, String> {
    let store = Store::new(pool.clone());
    let moved = store
        .catalog_file_targets(&[asset_id])
        .await
        .map(|targets| moved_asset_file(targets, volumes))
        .map_err(|error| error.to_string())?;
    let Some(moved) = moved else {
        return Ok(None);
    };
    let registered = store
        .asset_ids_for_paths(std::slice::from_ref(&target.to_string()))
        .await
        .map_err(|error| error.to_string())?;
    Ok(registered.is_empty().then_some(moved))
}

/// Repoint an existing asset at the live file this import placed (or found in
/// place) instead of registering a second asset: the content-addressed re-link.
/// The asset id is kept, so edits, masks,
/// collections and embeddings follow the photo. Collection membership is left
/// to the batch.
async fn relink_item(
    pool: &redlnx_catalog::PgPool,
    item: &ImportManifestItem,
    moved: &CatalogFileTarget,
) -> Result<Uuid, String> {
    let path = PathBuf::from(&item.target);
    let source = PathBuf::from(&item.source);
    // Moving only the photo may leave its canonical sidecar at the old path.
    // Seed from that file only when the live source has no sidecar of its own.
    let seed = if redlnx_xmp::existing_sidecar_path(&source).is_some() {
        source
    } else {
        PathBuf::from(&moved.path)
    };
    let sidecar = prepare_import_grading(Some(seed), path.clone(), item.grading.clone()).await?;
    let (bytes, mtime) = redlnx_catalog::file_stat(&path);
    let relocated = Store::new(pool.clone())
        .relocate_catalog_files(&[CatalogRelocation {
            file_id: moved.file_id,
            path: item.target.clone(),
            bytes,
            mtime,
        }])
        .await
        .map_err(|error| error.to_string())?;
    if relocated == 0 {
        return Err(format!("catalog re-link failed: {}", path.display()));
    }
    sidecar.index(pool, moved.asset_id).await?;
    tracing::info!(
        asset_id = %moved.asset_id,
        from = %moved.path,
        to = %item.target,
        "import re-linked a moved photo onto its existing asset"
    );
    Ok(moved.asset_id)
}

/// Register a batch of new photos, one result per entry in order. Each entry
/// holds its sidecar's write lock until its round is registered, and a RAW and
/// its JPEG share one sidecar: entries that share one go in successive rounds,
/// or the second would wait forever on the lock the first holds.
async fn register_batch(
    pool: &redlnx_catalog::PgPool,
    workers: &rayon::ThreadPool,
    entries: &[(&ImportManifestItem, Option<&[u8]>)],
) -> Vec<Result<Uuid, String>> {
    let mut outcomes: Vec<Option<Result<Uuid, String>>> = vec![None; entries.len()];
    let mut pending: Vec<usize> = (0..entries.len()).collect();
    while !pending.is_empty() {
        let mut held = HashSet::new();
        let (round, later): (Vec<usize>, Vec<usize>) = pending.into_iter().partition(|&index| {
            let sidecar = redlnx_xmp::resolve_sidecar_path(Path::new(&entries[index].0.target));
            held.insert(
                redlnx_common::canonical_io::canonical_path_key(&sidecar).unwrap_or(sidecar),
            )
        });
        let round_entries: Vec<_> = round.iter().map(|&index| entries[index]).collect();
        for (index, outcome) in round
            .iter()
            .zip(register_round(pool, workers, &round_entries).await)
        {
            outcomes[*index] = Some(outcome);
        }
        pending = later;
    }
    outcomes
        .into_iter()
        .map(|outcome| outcome.unwrap_or_else(|| Err("photo left unregistered".to_string())))
        .collect()
}

/// One round of [`register_batch`], no two entries sharing a sidecar: one
/// ingress call and one path lookup. Registration is idempotent per path, so
/// an entry already in the catalog (a resumed item) resolves to its asset.
async fn register_round(
    pool: &redlnx_catalog::PgPool,
    workers: &rayon::ThreadPool,
    entries: &[(&ImportManifestItem, Option<&[u8]>)],
) -> Vec<Result<Uuid, String>> {
    let started = Instant::now();
    let mut sidecars = Vec::with_capacity(entries.len());
    for (item, _) in entries {
        sidecars.push(
            prepare_import_grading(
                Some(PathBuf::from(&item.source)),
                PathBuf::from(&item.target),
                item.grading.clone(),
            )
            .await,
        );
    }
    let ready: Vec<&(&ImportManifestItem, Option<&[u8]>)> = entries
        .iter()
        .zip(&sidecars)
        .filter(|(_, sidecar)| sidecar.is_ok())
        .map(|(entry, _)| entry)
        .collect();
    let paths: Vec<PathBuf> = ready
        .iter()
        .map(|(item, _)| PathBuf::from(&item.target))
        .collect();
    let fingerprints: HashMap<String, &[u8]> = ready
        .iter()
        .filter_map(|(item, fingerprint)| {
            fingerprint.map(|fingerprint| {
                (
                    redlnx_catalog::canonical_path_of(Path::new(&item.target)),
                    fingerprint,
                )
            })
        })
        .collect();
    let targets: Vec<String> = ready.iter().map(|(item, _)| item.target.clone()).collect();
    let graded = Instant::now();
    // The probe reads each file's EXIF and headers: on the import's workers,
    // after the grading above has written the sidecars it also reads. A path
    // the catalog already holds is never probed by the registration.
    let known = Store::new(pool.clone())
        .asset_ids_for_paths(&targets)
        .await
        .unwrap_or_default();
    let unknown: Vec<&PathBuf> = paths
        .iter()
        .zip(&targets)
        .filter(|(_, target)| !known.contains_key(*target))
        .map(|(path, _)| path)
        .collect();
    let probed: RefCell<HashMap<String, PhotoMeta>> = RefCell::new(workers.install(|| {
        unknown
            .par_iter()
            .map(|path| {
                let mut meta = super::library::exif_probe(path);
                meta.ends_signature = redlnx_core::content_identity::ends_signature(path).ok();
                (redlnx_catalog::canonical_path_of(path), meta)
            })
            .collect()
    }));
    let probed_at = Instant::now();
    let asset_ids = async {
        register_paths(
            pool,
            &paths,
            |path| {
                let mut meta = probed
                    .borrow_mut()
                    .remove(&redlnx_catalog::canonical_path_of(path))
                    .unwrap_or_else(|| super::library::exif_probe(path));
                meta.content_fingerprint = fingerprints
                    .get(&redlnx_catalog::canonical_path_of(path))
                    .map(|fingerprint| fingerprint.to_vec());
                meta
            },
            |_, _| {},
        )
        .await
        .map_err(|error| error.to_string())?;
        super::library::drop_warm_results();
        super::library::invalidate_facet_vocab();
        Store::new(pool.clone())
            .asset_ids_for_paths(&targets)
            .await
            .map_err(|error| error.to_string())
    }
    .await;
    let inserted = Instant::now();
    let mut outcomes = Vec::with_capacity(entries.len());
    for ((item, _), sidecar) in entries.iter().zip(sidecars) {
        let outcome = match (sidecar, &asset_ids) {
            (Err(error), _) => Err(error),
            (Ok(_), Err(error)) => Err(error.clone()),
            (Ok(sidecar), Ok(asset_ids)) => match asset_ids.get(&item.target) {
                Some(asset_id) => sidecar.index(pool, *asset_id).await.map(|()| *asset_id),
                None => Err(format!("catalog registration failed: {}", item.target)),
            },
        };
        outcomes.push(outcome);
    }
    redlnx_common::trace_event!(
        "import_register",
        "photos={} grading_ms={} probe_ms={} insert_ms={} index_ms={}",
        entries.len(),
        (graded - started).as_millis(),
        (probed_at - graded).as_millis(),
        (inserted - probed_at).as_millis(),
        inserted.elapsed().as_millis()
    );
    outcomes
}

fn progress_from_manifest(
    manifest: &ImportManifest,
    phase: &str,
    paused: bool,
    current_file: Option<String>,
) -> ImportJobProgress {
    let done = manifest
        .items
        .iter()
        .filter(|item| item.state == ImportItemState::Registered)
        .count();
    let skipped = manifest
        .items
        .iter()
        .filter(|item| item.state == ImportItemState::Skipped)
        .count();
    let failed = manifest
        .items
        .iter()
        .filter(|item| item.error.is_some())
        .count();
    let pending = manifest.items.len().saturating_sub(done + skipped);
    let bytes_done = manifest
        .items
        .iter()
        .filter(|item| item.state != ImportItemState::Pending)
        .map(|item| item.bytes)
        .sum();
    ImportJobProgress {
        job_id: Some(manifest.id.to_string()),
        phase: phase.to_string(),
        done,
        pending,
        total: manifest.items.len(),
        failed,
        skipped,
        bytes_done,
        total_bytes: manifest.items.iter().map(|item| item.bytes).sum(),
        paused,
        current_file,
        work: None,
    }
}

fn snapshot_progress(progress: ImportJobProgress) {
    if let Ok(mut current) = control().progress.lock() {
        *current = progress;
    }
}

fn publish_progress(app: &tauri::AppHandle, progress: ImportJobProgress) {
    snapshot_progress(progress.clone());
    let _ = app.emit(PROGRESS_EVENT, progress);
}

/// Rate limit for the per-item event. The snapshot is written on every item:
/// `library_import_job_progress` answers from it, so a suppressed emit must not
/// mean a stale reply. A phase change emits immediately.
struct ProgressCadence {
    emitted: Instant,
    phase: String,
}

impl ProgressCadence {
    fn new() -> Self {
        Self {
            emitted: Instant::now() - JOB_PROGRESS_INTERVAL,
            phase: String::new(),
        }
    }

    fn publish(&mut self, app: &tauri::AppHandle, progress: ImportJobProgress) {
        if self.phase == progress.phase && self.emitted.elapsed() < JOB_PROGRESS_INTERVAL {
            snapshot_progress(progress);
            return;
        }
        self.emitted = Instant::now();
        self.phase = progress.phase.clone();
        publish_progress(app, progress);
    }
}

/// A batch closes at this many photos or after this long, whichever comes
/// first. Catalog work and file publication are paid once per batch; the
/// window bounds how far progress lags the copy.
const BATCH_ITEMS: usize = 200;
const BATCH_WINDOW: Duration = Duration::from_millis(1500);

/// Membership rebuilds the whole collection file: it and the journal are
/// written at most this often, and at pause and end.
const SETTLE_WINDOW: Duration = Duration::from_secs(30);

/// A photo whose bytes are in place and whose catalog outcome waits for the
/// batch.
struct Transferred {
    index: usize,
    /// `None` for a Leave in place photo the import registers without reading.
    fingerprint: Option<Vec<u8>>,
    target_existed: bool,
    known_moved: Option<CatalogFileTarget>,
}

/// An item the batch decided, journaled once its collection membership landed.
struct Settled {
    index: usize,
    state: ImportItemState,
    /// The asset this item adds to the job's collection.
    asset_id: Uuid,
}

/// What the batches decided since the last membership write.
#[derive(Default)]
struct Settling {
    opened: Option<Instant>,
    /// Every item the batches touched: the entries of the journal group commit.
    touched: Vec<usize>,
    settled: Vec<Settled>,
}

#[derive(Default)]
struct ImportBatch {
    opened: Option<Instant>,
    touched: Vec<usize>,
    transferred: Vec<Transferred>,
    fingerprints: HashSet<Vec<u8>>,
    settled: Vec<Settled>,
    settling: Settling,
}

impl ImportBatch {
    fn touch(&mut self, index: usize) {
        self.opened.get_or_insert_with(Instant::now);
        self.touched.push(index);
    }

    fn is_due(&self) -> bool {
        self.touched.len() >= BATCH_ITEMS
            || self
                .opened
                .is_some_and(|opened| opened.elapsed() >= BATCH_WINDOW)
    }
}

struct BatchContext<'a> {
    runtime: &'a tokio::runtime::Runtime,
    pool: &'a redlnx_catalog::PgPool,
    placement: &'a redlnx_catalog::CollateralPlacement,
    /// The import's share of the cores (Governor quota): file reads, hashes
    /// and probes run here, never on the global pool.
    workers: &'a rayon::ThreadPool,
    /// Each volume asked once per job: a silent NAS costs one probe, not one
    /// per photo.
    volumes: Mutex<VolumeProbe>,
}

/// While the original is about to be removed (Move) each copy is synced and
/// re-read on the spot. Otherwise the original survives the job, and the batch
/// publishes its copies after one flush.
fn copy_durability(mode: ImportMode) -> redlnx_core::content_identity::CopyDurability {
    use redlnx_core::content_identity::CopyDurability;
    match mode {
        ImportMode::Move => CopyDurability::Immediate,
        ImportMode::Copy | ImportMode::InPlace => CopyDurability::Deferred,
    }
}

/// What the progress names the transfer: Leave in place copies nothing.
fn transfer_phase(mode: ImportMode) -> &'static str {
    match mode {
        ImportMode::Copy | ImportMode::Move => "importing",
        ImportMode::InPlace => "indexing",
    }
}

/// The file a transfer created for `target`, to be discarded when its photo
/// turns out to be a duplicate: a Copy is still unpublished.
fn created_file(mode: ImportMode, target: &Path) -> PathBuf {
    match mode {
        ImportMode::Copy => redlnx_core::content_identity::part_path(target),
        ImportMode::Move | ImportMode::InPlace => target.to_path_buf(),
    }
}

fn fingerprint_of(path: &Path) -> Result<Vec<u8>, String> {
    redlnx_core::content_identity::fingerprint_photo(path).map_err(|error| error.to_string())
}

/// The pending photos already registered at their own path, by canonical
/// path: registration resolves them by path, so they are neither read for a
/// duplicate check nor duplicates of themselves.
fn targets_in_catalog(
    ctx: &BatchContext<'_>,
    manifest: &ImportManifest,
) -> Result<HashSet<String>, String> {
    let targets: Vec<String> = manifest
        .items
        .iter()
        .filter(|item| item.state == ImportItemState::Pending)
        .map(|item| item.target.clone())
        .collect();
    Ok(ctx
        .runtime
        .block_on(Store::new(ctx.pool.clone()).asset_ids_for_paths(&targets))
        .map_err(|error| error.to_string())?
        .into_keys()
        .map(|target| redlnx_catalog::canonical_path_of(Path::new(&target)))
        .collect())
}

/// The Leave in place photos whose identity the import needs: a duplicate or
/// moved photo must share its size with the catalog or the job, and a folder's
/// carried RedLnx work names collection members by identity. Every other photo
/// registers without reading its file; the idle identity backfill reads it
/// later and re-emits its collection files.
fn identities_needed(
    ctx: &BatchContext<'_>,
    manifest: &ImportManifest,
    in_catalog: &HashSet<String>,
) -> Result<HashSet<usize>, String> {
    let pending: Vec<usize> = (0..manifest.items.len())
        .filter(|&index| {
            let item = &manifest.items[index];
            item.state == ImportItemState::Pending
                && !in_catalog.contains(&redlnx_catalog::canonical_path_of(Path::new(&item.target)))
        })
        .collect();
    let work_folders: HashSet<String> = manifest
        .work
        .folders
        .iter()
        .map(|folder| redlnx_catalog::canonical_path_of(Path::new(folder)))
        .collect();
    let carries_work = |index: usize| {
        Path::new(&manifest.items[index].source)
            .parent()
            .is_some_and(|folder| work_folders.contains(&redlnx_catalog::canonical_path_of(folder)))
    };
    if !manifest.skip_duplicates {
        return Ok(pending
            .into_iter()
            .filter(|&index| carries_work(index))
            .collect());
    }
    let mut sizes: HashMap<u64, usize> = HashMap::new();
    for &index in &pending {
        *sizes.entry(manifest.items[index].bytes).or_default() += 1;
    }
    let wanted: Vec<i64> = sizes
        .keys()
        .filter_map(|bytes| i64::try_from(*bytes).ok())
        .collect();
    let catalogued = ctx
        .runtime
        .block_on(Store::new(ctx.pool.clone()).existing_file_sizes(&wanted))
        .map_err(|error| error.to_string())?;
    Ok(pending
        .into_iter()
        .filter(|&index| {
            let bytes = manifest.items[index].bytes;
            bytes == 0
                || carries_work(index)
                || sizes[&bytes] > 1
                || i64::try_from(bytes).is_ok_and(|bytes| catalogued.contains(&bytes))
        })
        .collect())
}

/// A photo registered in place whose identity the backfill has not read yet
/// matches nothing in the duplicate check. Before this job compares, the
/// catalog photos sharing a size with one of its photos are read now; a
/// photo of the job already registered at its own path is not a duplicate.
fn fill_catalog_identities(
    ctx: &BatchContext<'_>,
    manifest: &ImportManifest,
    in_catalog: &HashSet<String>,
) -> Result<(), String> {
    if !manifest.skip_duplicates {
        return Ok(());
    }
    let sizes: Vec<i64> = manifest
        .items
        .iter()
        .filter(|item| item.state == ImportItemState::Pending)
        .filter_map(|item| i64::try_from(item.bytes).ok())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let store = Store::new(ctx.pool.clone());
    let mut work = ctx
        .runtime
        .block_on(store.unfingerprinted_files_of_sizes(&sizes))
        .map_err(|error| error.to_string())?;
    work.retain(|file| {
        !in_catalog.contains(&redlnx_catalog::canonical_path_of(Path::new(&file.path)))
    });
    if work.is_empty() {
        return Ok(());
    }
    // Stat before the hash, as the backfill does: a file changing meanwhile
    // keeps a stale stat, and the next scan re-reads it.
    let hashed: Vec<_> = ctx.workers.install(|| {
        work.par_iter()
            .map(|file| {
                let path = Path::new(&file.path);
                let stat = redlnx_catalog::file_stat(path);
                (file.file_id, stat, fingerprint_of(path))
            })
            .collect()
    });
    for (file_id, stat, digest) in hashed {
        // A file gone or unreadable stays the backfill's to settle.
        if let Ok(digest) = digest {
            ctx.runtime
                .block_on(store.set_file_fingerprint(file_id, &digest, stat))
                .map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

/// A pending item whose source the transfer reads: in place only when its
/// identity is needed, never a duplicate the preflight already settled.
fn reads_ahead(manifest: &ImportManifest, needed: &HashSet<usize>, index: usize) -> bool {
    let item = &manifest.items[index];
    item.state == ImportItemState::Pending
        && (!matches!(manifest.mode, ImportMode::InPlace) || needed.contains(&index))
        && !(manifest.skip_duplicates && item.existing_asset_id.is_some())
}

type Hashed = (usize, Result<Vec<u8>, String>);

/// Photos a Copy or Move reads ahead, kept small so the page cache still holds
/// them when the copy comes.
const READ_AHEAD: usize = 2;

/// A producer reads the pending sources in loop order while the worker commits
/// the batches before them. Leave in place hashes one file per core past the
/// page cache; Copy and Move read one file at a time into it, so the source
/// drive keeps streaming during a commit, and their identity stays the one the
/// copy computes. The worker dropping its end stops the producer at its next
/// send.
struct ReadAhead {
    hashed: std::sync::mpsc::Receiver<Hashed>,
    ahead: Option<Hashed>,
}

impl ReadAhead {
    fn spawn(
        manifest: &ImportManifest,
        needed: &HashSet<usize>,
        workers: Arc<rayon::ThreadPool>,
    ) -> Result<Self, String> {
        let in_place = matches!(manifest.mode, ImportMode::InPlace);
        let window = if in_place {
            workers.current_num_threads() * 4
        } else {
            1
        };
        let sources: Vec<(usize, PathBuf)> = (0..manifest.items.len())
            .filter(|&index| reads_ahead(manifest, needed, index))
            .map(|index| (index, PathBuf::from(&manifest.items[index].source)))
            .collect();
        let capacity = if in_place { window * 2 } else { READ_AHEAD };
        let (sender, hashed) = std::sync::mpsc::sync_channel(capacity);
        std::thread::Builder::new()
            .name("library-import-read".to_string())
            .spawn(move || {
                for chunk in sources.chunks(window) {
                    let identities: Vec<Hashed> = if in_place {
                        workers.install(|| {
                            chunk
                                .par_iter()
                                .map(|(index, source)| (*index, fingerprint_of(source)))
                                .collect()
                        })
                    } else {
                        chunk
                            .iter()
                            .map(|(index, source)| {
                                let identity =
                                    redlnx_core::content_identity::fingerprint_file(source);
                                (*index, identity.map_err(|error| error.to_string()))
                            })
                            .collect()
                    };
                    for identity in identities {
                        if sender.send(identity).is_err() {
                            return;
                        }
                    }
                }
            })
            .map_err(|error| format!("import read-ahead thread: {error}"))?;
        Ok(Self {
            hashed,
            ahead: None,
        })
    }

    /// The identity read for `index`; `None` sends the item back to reading it
    /// itself. Items arrive in loop order, so one held-back entry suffices.
    fn take(&mut self, index: usize) -> Option<Result<Vec<u8>, String>> {
        loop {
            let (hashed, identity) = match self.ahead.take() {
                Some(entry) => entry,
                None => self.hashed.recv().ok()?,
            };
            if hashed == index {
                return Some(identity);
            }
            if hashed > index {
                self.ahead = Some((hashed, identity));
                return None;
            }
        }
    }
}

/// The transfer half of one item: a duplicate known up front is settled, any
/// other photo is copied (or fingerprinted in place) and queued for the batch.
/// In place, `prefetched` is the identity hashed ahead, and `identity_needed`
/// says whether the import must read it at all (see [`identities_needed`]).
fn transfer_item(
    ctx: &BatchContext<'_>,
    manifest: &mut ImportManifest,
    batch: &mut ImportBatch,
    index: usize,
    prefetched: Option<Result<Vec<u8>, String>>,
    identity_needed: bool,
) -> Result<(), String> {
    manifest.items[index].error = None;
    let known_duplicate = manifest.items[index]
        .existing_asset_id
        .filter(|_| manifest.skip_duplicates);
    let known_moved = match known_duplicate {
        Some(asset_id) => ctx.runtime.block_on(moved_asset_for_item(
            ctx.pool,
            &ctx.volumes,
            asset_id,
            &manifest.items[index].target,
        ))?,
        None => None,
    };
    // A failed index repair may already have placed/re-linked this job's
    // target. Resume that item as Registered, not as a discarded duplicate.
    let known_registered = if let Some(asset_id) = known_duplicate {
        ctx.runtime
            .block_on(
                Store::new(ctx.pool.clone())
                    .asset_ids_for_paths(std::slice::from_ref(&manifest.items[index].target)),
            )
            .map_err(|e| e.to_string())?
            .get(&manifest.items[index].target)
            == Some(&asset_id)
    } else {
        false
    };
    if let Some(asset_id) = known_duplicate.filter(|_| known_moved.is_none() && !known_registered) {
        match ctx.runtime.block_on(apply_duplicate_grading(
            ctx.pool,
            asset_id,
            &manifest.items[index].grading,
        )) {
            Ok(()) => batch.settled.push(Settled {
                index,
                state: ImportItemState::Skipped,
                asset_id,
            }),
            Err(error) => manifest.items[index].error = Some(error),
        }
        batch.touch(index);
        return Ok(());
    }
    let expected = manifest.items[index]
        .fingerprint
        .as_deref()
        .map(|fingerprint| {
            parse_fingerprint(fingerprint).ok_or_else(|| "invalid import fingerprint".to_string())
        })
        .transpose()?;
    let source = PathBuf::from(&manifest.items[index].source);
    let target = PathBuf::from(&manifest.items[index].target);
    let target_existed = target.exists();
    let transfer = match manifest.mode {
        ImportMode::InPlace => match prefetched {
            Some(identity) => identity.map(Some),
            None if identity_needed => fingerprint_of(&source).map(Some),
            None => Ok(None),
        }
        .and_then(|fingerprint| {
            if expected
                .as_deref()
                .zip(fingerprint.as_deref())
                .is_some_and(|(expected, fingerprint)| expected != fingerprint)
            {
                Err("source changed after duplicate scan".to_string())
            } else {
                Ok((manifest.items[index].bytes, fingerprint))
            }
        }),
        ImportMode::Copy | ImportMode::Move => redlnx_core::content_identity::copy_with_durability(
            &source,
            &target,
            expected.as_deref(),
            copy_durability(manifest.mode),
        )
        .map(|(bytes, fingerprint)| (bytes, Some(fingerprint))),
    };
    match transfer {
        Ok((bytes, fingerprint)) => {
            manifest.items[index].bytes = bytes;
            if let Some(fingerprint) = &fingerprint {
                manifest.items[index].fingerprint = Some(tag_fingerprint(fingerprint));
            }
            // The duplicate check of this photo must see an identical one in
            // the catalog, so identical content never shares a batch.
            if manifest.skip_duplicates
                && fingerprint
                    .as_ref()
                    .is_some_and(|fingerprint| batch.fingerprints.contains(fingerprint))
            {
                commit_batch(ctx, manifest, batch)?;
            }
            batch.fingerprints.extend(fingerprint.clone());
            batch.transferred.push(Transferred {
                index,
                fingerprint,
                target_existed,
                known_moved,
            });
        }
        Err(error) => manifest.items[index].error = Some(error),
    }
    batch.touch(index);
    Ok(())
}

/// What a transferred photo is relative to the catalog.
enum Classified {
    Register,
    Relink(CatalogFileTarget),
    Duplicate(Uuid),
}

/// Duplicate side effects (grading, discarding the copy) are applied here; the
/// membership and the state wait for the batch.
fn classify(
    ctx: &BatchContext<'_>,
    manifest: &ImportManifest,
    transferred: &Transferred,
    matches: &HashMap<Vec<u8>, Uuid>,
) -> Result<Classified, String> {
    let item = &manifest.items[transferred.index];
    let matched = match item.existing_asset_id {
        Some(asset_id) => Some(asset_id),
        None if manifest.skip_duplicates => transferred
            .fingerprint
            .as_ref()
            .and_then(|fingerprint| matches.get(fingerprint).copied()),
        None => None,
    };
    // A moved photo is re-linked whatever the duplicate policy: it is
    // the same asset at a new path, not a second copy.
    let duplicate_of = matched.filter(|_| manifest.skip_duplicates);
    let moved = match (&transferred.known_moved, matched) {
        (Some(moved), _) => Some(moved.clone()),
        (None, Some(asset_id)) => ctx.runtime.block_on(moved_asset_for_item(
            ctx.pool,
            &ctx.volumes,
            asset_id,
            &item.target,
        ))?,
        (None, None) => None,
    };
    if let Some(moved) = moved {
        return Ok(Classified::Relink(moved));
    }
    let Some(asset_id) = duplicate_of else {
        return Ok(Classified::Register);
    };
    let registered_target = ctx
        .runtime
        .block_on(
            Store::new(ctx.pool.clone()).asset_ids_for_paths(std::slice::from_ref(&item.target)),
        )
        .map_err(|e| e.to_string())?
        .get(&item.target)
        .copied();
    if registered_target == Some(asset_id) {
        return Ok(Classified::Register);
    }
    ctx.runtime
        .block_on(apply_duplicate_grading(ctx.pool, asset_id, &item.grading))?;
    if !transferred.target_existed && matches!(manifest.mode, ImportMode::Copy | ImportMode::Move) {
        std::fs::remove_file(created_file(manifest.mode, Path::new(&item.target)))
            .map_err(|error| format!("discard skipped duplicate: {error}"))?;
    }
    Ok(Classified::Duplicate(asset_id))
}

/// Settle every queued photo with set-based catalog work: duplicate lookup and
/// registration run once per batch, membership and journal at [`flush_settled`].
fn commit_batch(
    ctx: &BatchContext<'_>,
    manifest: &mut ImportManifest,
    batch: &mut ImportBatch,
) -> Result<(), String> {
    let settling = std::mem::take(&mut batch.settling);
    let ImportBatch {
        touched,
        transferred,
        mut settled,
        ..
    } = std::mem::replace(
        batch,
        ImportBatch {
            settling,
            ..ImportBatch::default()
        },
    );
    if touched.is_empty() {
        return Ok(());
    }
    let started = Instant::now();
    let wanted: Vec<Vec<u8>> = transferred
        .iter()
        .filter(|t| manifest.skip_duplicates && manifest.items[t.index].existing_asset_id.is_none())
        .filter_map(|t| t.fingerprint.clone())
        .collect();
    let matches = if wanted.is_empty() {
        Ok(HashMap::new())
    } else {
        ctx.runtime
            .block_on(Store::new(ctx.pool.clone()).matching_fingerprints(&wanted))
            .map_err(|error| error.to_string())
    };

    let mut registrations: Vec<&Transferred> = Vec::new();
    let mut relinks: Vec<(&Transferred, CatalogFileTarget)> = Vec::new();
    for transferred in &transferred {
        let classified = match &matches {
            Ok(matches) => classify(ctx, manifest, transferred, matches),
            Err(error) => Err(error.clone()),
        };
        match classified {
            Ok(Classified::Register) => registrations.push(transferred),
            Ok(Classified::Relink(moved)) => relinks.push((transferred, moved)),
            Ok(Classified::Duplicate(asset_id)) => settled.push(Settled {
                index: transferred.index,
                state: ImportItemState::Skipped,
                asset_id,
            }),
            Err(error) => manifest.items[transferred.index].error = Some(error),
        }
    }

    // Collaterals are journaled before the sidecar grading rewrites the
    // destination XMP: a resumed item must not recopy over a graded file.
    // A copy takes them too: the history, copies and masks travel with it.
    if matches!(manifest.mode, ImportMode::Move | ImportMode::Copy) {
        let mut copied = Vec::new();
        let mut keep = |transferred: &Transferred, manifest: &mut ImportManifest| {
            let item = &mut manifest.items[transferred.index];
            match super::import_transfer::copy_collaterals(item, ctx.placement) {
                Ok(()) => {
                    copied.push(transferred.index);
                    true
                }
                Err(error) => {
                    item.error = Some(error);
                    false
                }
            }
        };
        registrations.retain(|transferred| keep(transferred, manifest));
        relinks.retain(|(transferred, _)| keep(transferred, manifest));
        record_items(manifest, &copied)?;
    }

    // Copy: the batch's copies become durable and visible at their targets
    // before the catalog or the journal refers to them.
    if matches!(manifest.mode, ImportMode::Copy) {
        let targets: Vec<PathBuf> = registrations
            .iter()
            .map(|transferred| transferred.index)
            .chain(relinks.iter().map(|(transferred, _)| transferred.index))
            .map(|index| PathBuf::from(&manifest.items[index].target))
            .collect();
        if let Err(error) = redlnx_core::content_identity::publish_deferred(&targets) {
            let failed: Vec<usize> = registrations
                .drain(..)
                .map(|transferred| transferred.index)
                .chain(relinks.drain(..).map(|(transferred, _)| transferred.index))
                .collect();
            for index in failed {
                manifest.items[index].error = Some(error.clone());
            }
        }
    }

    let mut outcomes: Vec<(usize, Result<Uuid, String>)> = Vec::new();
    if !registrations.is_empty() {
        let entries: Vec<(&ImportManifestItem, Option<&[u8]>)> = registrations
            .iter()
            .map(|transferred| {
                (
                    &manifest.items[transferred.index],
                    transferred.fingerprint.as_deref(),
                )
            })
            .collect();
        let registering = Instant::now();
        let registered = ctx
            .runtime
            .block_on(register_batch(ctx.pool, ctx.workers, &entries));
        redlnx_common::trace_event!(
            "import_batch",
            "photos={} ms={}",
            entries.len(),
            registering.elapsed().as_millis()
        );
        outcomes.extend(
            registrations
                .iter()
                .map(|transferred| transferred.index)
                .zip(registered),
        );
    }
    for (transferred, moved) in &relinks {
        outcomes.push((
            transferred.index,
            ctx.runtime.block_on(relink_item(
                ctx.pool,
                &manifest.items[transferred.index],
                moved,
            )),
        ));
    }
    for (index, outcome) in outcomes {
        match outcome {
            Ok(asset_id) => settled.push(Settled {
                index,
                state: ImportItemState::Registered,
                asset_id,
            }),
            Err(error) => manifest.items[index].error = Some(error),
        }
    }
    for settled in &settled {
        manifest.items[settled.index].state = settled.state;
    }
    redlnx_common::trace_event!(
        "import_commit",
        "items={} ms={}",
        touched.len(),
        started.elapsed().as_millis()
    );
    let settling = &mut batch.settling;
    settling.opened.get_or_insert_with(Instant::now);
    settling.touched.extend(touched);
    settling.settled.extend(settled);
    if settling
        .opened
        .is_some_and(|opened| opened.elapsed() >= SETTLE_WINDOW)
    {
        flush_settled(ctx, manifest, settling)?;
    }
    Ok(())
}

/// One membership write for everything settled since the last flush, then the
/// journal, before any original of a Move is removed.
fn flush_settled(
    ctx: &BatchContext<'_>,
    manifest: &mut ImportManifest,
    settling: &mut Settling,
) -> Result<(), String> {
    let Settling {
        touched, settled, ..
    } = std::mem::take(settling);
    if touched.is_empty() {
        return Ok(());
    }
    let started = Instant::now();
    let membership = match manifest.collection_id {
        Some(collection_id) if !settled.is_empty() => {
            let asset_ids: Vec<Uuid> = settled.iter().map(|settled| settled.asset_id).collect();
            ctx.runtime
                .block_on(
                    Store::new(ctx.pool.clone())
                        .with_collections_dir(Some(super::library_collections::collections_dir()))
                        .with_folder_work(ctx.placement.clone())
                        .collection_add_assets(collection_id, &asset_ids),
                )
                .map(|_| ())
                .map_err(|error| error.to_string())
        }
        _ => Ok(()),
    };
    let mut registered_moves = Vec::new();
    for settled in settled {
        let item = &mut manifest.items[settled.index];
        if let Err(error) = &membership {
            item.error = Some(error.clone());
            item.state = ImportItemState::Pending;
            continue;
        }
        if settled.state == ImportItemState::Registered {
            super::import_transfer::record_target_identities(item)?;
            if matches!(manifest.mode, ImportMode::Move) {
                registered_moves.push(settled.index);
            }
        }
    }

    record_items(manifest, &touched)?;
    for &index in &registered_moves {
        release_originals(manifest, index);
    }
    record_items(manifest, &registered_moves)?;
    redlnx_common::trace_event!(
        "import_membership",
        "items={} ms={}",
        touched.len(),
        started.elapsed().as_millis()
    );
    Ok(())
}

/// The pass of one run over the manifest: a registered Move item gets its
/// originals released, every pending item is transferred, the batch is
/// committed when due and once more at the end. `is_paused` is asked before
/// each pending item; `on_item` hears the source of the one about to be
/// transferred. `Ok(true)` when it stopped on a pause.
fn transfer_pending(
    ctx: &BatchContext<'_>,
    manifest: &mut ImportManifest,
    batch: &mut ImportBatch,
    needed: &HashSet<usize>,
    reading: &mut ReadAhead,
    is_paused: impl Fn() -> bool,
    mut on_item: impl FnMut(&ImportManifest, String),
) -> Result<bool, String> {
    let mut paused = false;
    for index in 0..manifest.items.len() {
        if manifest.items[index].state == ImportItemState::Registered
            && matches!(manifest.mode, ImportMode::Move)
        {
            finish_import_move(manifest, index)?;
            continue;
        }
        if manifest.items[index].state != ImportItemState::Pending {
            continue;
        }
        if is_paused() {
            paused = true;
            break;
        }
        if batch.is_due() {
            commit_batch(ctx, manifest, batch)?;
        }
        on_item(manifest, manifest.items[index].source.clone());
        let fingerprint = reads_ahead(manifest, needed, index)
            .then(|| reading.take(index))
            .flatten();
        let identity_needed = needed.contains(&index);
        transfer_item(ctx, manifest, batch, index, fingerprint, identity_needed)?;
    }
    commit_batch(ctx, manifest, batch)?;
    Ok(paused)
}

fn run_worker(
    app: &tauri::AppHandle,
    mut manifest: ImportManifest,
    database_url: &str,
    lease: Option<&redlnx_app::governor::ForegroundLease>,
) -> Result<(), String> {
    let quota = governor().acquire_blocking_leased(JobKind::Import, lease)?;
    let workers = Arc::new(redlnx_app::job_runner::build_worker_pool(
        "library-import",
        quota.decode_workers,
    )?);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?;
    let pool = runtime
        .block_on(redlnx_catalog::PgPool::connect(database_url))
        .map_err(|error| error.to_string())?;
    let mut cadence = ProgressCadence::new();
    let placement = app
        .state::<crate::state::AppState>()
        .collateral_placement()?;
    let ctx = BatchContext {
        runtime: &runtime,
        pool: &pool,
        placement: &placement,
        workers: &workers,
        volumes: Mutex::default(),
    };
    let mut batch = ImportBatch::default();
    let in_catalog = targets_in_catalog(&ctx, &manifest)?;
    fill_catalog_identities(&ctx, &manifest, &in_catalog)?;
    let needed = match manifest.mode {
        ImportMode::InPlace => identities_needed(&ctx, &manifest, &in_catalog)?,
        ImportMode::Copy | ImportMode::Move => HashSet::new(),
    };
    redlnx_common::trace_event!(
        "import_identities",
        "photos={} read_now={}",
        manifest.items.len(),
        needed.len()
    );
    let mut reading = ReadAhead::spawn(&manifest, &needed, Arc::clone(&workers))?;
    let stopped = transfer_pending(
        &ctx,
        &mut manifest,
        &mut batch,
        &needed,
        &mut reading,
        || control().pause.load(Ordering::SeqCst),
        |manifest, current| {
            cadence.publish(
                app,
                progress_from_manifest(
                    manifest,
                    transfer_phase(manifest.mode),
                    false,
                    Some(current),
                ),
            );
        },
    );
    // What the batches settled reaches the collection and the journal even
    // when the job stopped on an error.
    let flushed = flush_settled(&ctx, &mut manifest, &mut batch.settling);
    if let (Err(_), Err(flush)) = (&stopped, &flushed) {
        tracing::warn!(%flush, "import could not journal its settled photos");
    }
    let paused = stopped?;
    flushed?;
    if paused {
        publish_progress(app, progress_from_manifest(&manifest, "paused", true, None));
        write_manifest(&manifest)?;
        runtime.block_on(pool.close());
        return Ok(());
    }
    let work = super::import_work::adopt_work(&runtime, &pool, &placement, &manifest);
    manifest.completed = manifest.items.iter().all(|item| {
        item.state != ImportItemState::Pending
            && item.error.is_none()
            && (!matches!(manifest.mode, ImportMode::Move)
                || item.state != ImportItemState::Registered
                || item.source_removed)
    });
    write_manifest(&manifest)?;
    // Before the event: the UI reloads the library on the terminal phase and
    // would otherwise keep a stale estimate.
    if manifest
        .items
        .iter()
        .any(|item| item.state == ImportItemState::Registered)
        && let Err(error) = runtime.block_on(Store::new(pool.clone()).refresh_asset_estimate())
    {
        tracing::warn!(%error, "import left the library total on a stale estimate");
    }
    let phase = if manifest.completed {
        "done"
    } else {
        "attention"
    };
    let mut progress = progress_from_manifest(&manifest, phase, false, None);
    progress.work = Some(work);
    publish_progress(app, progress);
    runtime.block_on(pool.close());
    Ok(())
}

/// Remove one registered item's originals (Move) without journaling it; the
/// caller records the outcome, alone or as a group.
fn release_originals(manifest: &mut ImportManifest, index: usize) {
    let item = &mut manifest.items[index];
    if item.source_removed {
        return;
    }
    match super::import_transfer::remove_originals(item, manifest.source_disposal) {
        Ok(()) => {
            item.source_removed = true;
            item.error = None;
        }
        Err(error) => item.error = Some(error),
    }
}

fn finish_import_move(manifest: &mut ImportManifest, index: usize) -> Result<(), String> {
    if manifest.items[index].source_removed {
        return Ok(());
    }
    release_originals(manifest, index);
    record_item(manifest, index)
}

fn start_worker(
    app: tauri::AppHandle,
    manifest: ImportManifest,
    database_url: String,
) -> Result<(), String> {
    let lease = if matches!(manifest.mode, ImportMode::Move) {
        Some(super::library_fileops_apply::foreground_lease()?)
    } else {
        None
    };
    let controller = control();
    if controller.running.swap(true, Ordering::SeqCst) {
        return Err("an import job is already running".to_string());
    }
    controller.pause.store(false, Ordering::SeqCst);
    if let Ok(mut last) = controller.last_job.lock() {
        *last = Some(manifest.id);
    }
    publish_progress(
        &app,
        progress_from_manifest(&manifest, "queued", false, None),
    );
    std::thread::Builder::new()
        .name("library-import".to_string())
        .spawn(move || {
            if let Err(error) = run_worker(&app, manifest, &database_url, lease.as_ref()) {
                tracing::error!(%error, "library import job failed");
                let mut progress = control()
                    .progress
                    .lock()
                    .map(|progress| progress.clone())
                    .unwrap_or_default();
                progress.phase = "error".to_string();
                progress.failed = progress.failed.max(1);
                publish_progress(&app, progress);
            }
            control().running.store(false, Ordering::SeqCst);
        })
        .map_err(|error| {
            controller.running.store(false, Ordering::SeqCst);
            error.to_string()
        })?;
    Ok(())
}

#[tauri::command]
pub fn library_import_pause() {
    control().pause.store(true, Ordering::SeqCst);
}

#[tauri::command]
pub async fn library_import_resume(
    app: tauri::AppHandle,
    job_id: Option<String>,
) -> Result<String, String> {
    let id = match job_id {
        Some(id) => id.parse().map_err(|error| format!("bad job id: {error}"))?,
        None => control()
            .last_job
            .lock()
            .map_err(|_| "import state unavailable".to_string())?
            .ok_or_else(|| "no import job to resume".to_string())?,
    };
    let manifest = read_manifest(id)?;
    if manifest.completed {
        return Err("import job is already complete".to_string());
    }
    start_worker(app, manifest, super::library::library_database_url().await?)?;
    Ok(id.to_string())
}

/// The registered photos of one import job, by library path (the copy/move
/// target, or the source for in-place imports): the set apply-on-import plans
/// over. Skipped duplicates and failures are excluded.
fn registered_photo_paths(manifest: &ImportManifest) -> Vec<String> {
    manifest
        .items
        .iter()
        .filter(|item| item.state == ImportItemState::Registered)
        .map(|item| item.target.clone())
        .collect()
}

#[tauri::command]
pub fn library_import_job_photos(job_id: String) -> Result<Vec<String>, String> {
    let id: Uuid = job_id
        .parse()
        .map_err(|error| format!("bad job id: {error}"))?;
    Ok(registered_photo_paths(&read_manifest(id)?))
}

/// A job paused or cut short by a quit lives on disk only once the app
/// restarts: the first status read takes the newest one back as paused, so the
/// import offers Resume instead of vanishing.
fn recover_unfinished_job() {
    static RECOVERED: std::sync::Once = std::sync::Once::new();
    RECOVERED.call_once(|| {
        if is_running() {
            return;
        }
        let Some(manifest) = super::import_manifest::newest_unfinished() else {
            return;
        };
        if let Ok(mut last) = control().last_job.lock() {
            last.get_or_insert(manifest.id);
        }
        snapshot_progress(progress_from_manifest(&manifest, "paused", true, None));
    });
}

#[tauri::command]
pub fn library_import_job_progress() -> ImportJobStatus {
    recover_unfinished_job();
    ImportJobStatus {
        running: is_running(),
        progress: control()
            .progress
            .lock()
            .map(|progress| progress.clone())
            .unwrap_or_default(),
    }
}

#[cfg(test)]
#[path = "library_import_tests.rs"]
mod tests;
