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

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, RwLock, mpsc};

use chrono::{DateTime, Utc};
use redlnx_app::volume_kind::{VolumeKind, classify, classify_unlisted};
use redlnx_catalog::availability::{
    VOLUME_PROBE_TIMEOUT, VolumeProbe, VolumeState, availability_volume, photos_per_volume,
    volume_root,
};
use redlnx_catalog::media_watcher::VolumeInfo;
use redlnx_catalog::{
    CatalogFilePath, CatalogFileTarget, CatalogRelocation, FolderChecked, MissingFile, Store,
};
use serde::Serialize;
use tauri::Emitter;
use uuid::Uuid;

use super::job_control::JobControl;
use super::library::library_pool;

static KNOWN_MISSING: LazyLock<RwLock<HashSet<Uuid>>> =
    LazyLock::new(|| RwLock::new(HashSet::new()));

/// Grouped result of the last catalog-wide pass, kept beside [`KNOWN_MISSING`].
/// Built by the scan, the only walk over every registered path, so reading it
/// needs no second census.
static MISSING_GROUPS: LazyLock<RwLock<Vec<MissingGroup>>> =
    LazyLock::new(|| RwLock::new(Vec::new()));

const MISSING_SCAN_EVENT: &str = "library-missing-scan-progress";
/// Photos covered between two progress emits. Small enough that the bar moves,
/// large enough that the event stream does not become the cost of the pass.
const MISSING_SCAN_BATCH: usize = 512;
fn missing_control() -> &'static JobControl<MissingScanProgress> {
    static CONTROL: JobControl<MissingScanProgress> = JobControl::new();
    &CONTROL
}

/// Whether the catalog-wide probe is running (jobs panel / footer).
pub(crate) fn is_missing_scan_running() -> bool {
    missing_control().is_running()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum AvailabilityState {
    Available,
    Missing,
    Offline,
}

#[derive(Debug, Clone, Serialize)]
pub struct AssetAvailability {
    pub asset_id: Uuid,
    pub path: String,
    pub state: AvailabilityState,
    pub volume: String,
}

/// Live state of the catalog-wide probe. `phase` is the contract the UI reads:
/// `running` while the pass walks, then exactly one of `done` / `cancelled` /
/// `error`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MissingScanProgress {
    pub phase: String,
    pub checked: usize,
    pub total: usize,
    pub missing: usize,
    /// Files on a volume that is not mounted: offline, NOT missing — an
    /// unplugged archive drive must never look like lost work.
    pub offline: usize,
    /// Files on a volume whose root did not answer inside
    /// [`VOLUME_PROBE_TIMEOUT`]: a powered-down NAS, not lost photos.
    pub unreachable: usize,
    pub message: Option<String>,
}

impl MissingScanProgress {
    fn started(total: usize) -> Self {
        Self {
            phase: "running".to_string(),
            checked: 0,
            total,
            missing: 0,
            offline: 0,
            unreachable: 0,
            message: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MissingScanStatus {
    pub running: bool,
    pub progress: Option<MissingScanProgress>,
    /// When the check last ran, kept across restarts.
    pub last_checked: Option<DateTime<Utc>>,
}

/// Why a registered path did not answer. Ordered so the grouped review lists
/// genuinely lost files before the ones a reconnected drive would bring back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BrokenState {
    Missing,
    Offline,
    Unreachable,
}

/// One actionable unit of the missing review: a directory, and the reason its
/// files did not answer. `asset_ids` is the exact input `library_relocate_*`
/// wants, so the review never has to re-query the catalog to act.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MissingGroup {
    pub volume: String,
    pub directory: String,
    pub state: BrokenState,
    pub count: usize,
    pub asset_ids: Vec<Uuid>,
}

#[derive(Debug, Clone, Serialize)]
pub struct VolumeAvailability {
    pub volume: String,
    pub online: bool,
    pub photo_count: i64,
}

/// Capacity and identity of the volume that holds one sidebar root.
///
/// The root and its mount differ: a Windows root is a drive
/// letter, but on macOS/Linux a sidebar root is just a path segment
/// (`/Volumes`, `/home`) that can sit on a different mount than its children,
/// so the mount is resolved from the mount table instead of assumed.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VolumeSpace {
    pub path: String,
    pub mount: String,
    pub label: String,
    pub kind: VolumeKind,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub online: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct RelocateMatch {
    pub asset_id: Uuid,
    pub old_path: String,
    pub new_path: String,
    pub match_kind: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RelocatePreview {
    pub matches: Vec<RelocateMatch>,
    pub unmatched: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CatalogMutationReport {
    pub operation_id: Uuid,
    pub changed: u64,
}

pub(super) fn parse_asset_ids(values: &[String]) -> Result<Vec<Uuid>, String> {
    values
        .iter()
        .map(|value| {
            value
                .parse()
                .map_err(|error| format!("bad asset id: {error}"))
        })
        .collect()
}

fn classify_path(path: &Path) -> (AvailabilityState, String) {
    let volume = availability_volume(path);
    if path.try_exists().unwrap_or(false) {
        (AvailabilityState::Available, volume)
    } else if volume_root(&volume).try_exists().unwrap_or(false) {
        (AvailabilityState::Missing, volume)
    } else {
        (AvailabilityState::Offline, volume)
    }
}

fn remember_availability(rows: &[AssetAvailability]) {
    let Ok(mut known) = KNOWN_MISSING.write() else {
        return;
    };
    for row in rows {
        if row.state == AvailabilityState::Missing {
            known.insert(row.asset_id);
        } else {
            known.remove(&row.asset_id);
        }
    }
}

pub(crate) fn known_missing_asset_ids() -> Vec<Uuid> {
    KNOWN_MISSING
        .read()
        .map(|known| known.iter().copied().collect())
        .unwrap_or_default()
}

/// Roll broken paths up into the units a photographer can act on: one entry per
/// directory, split by the reason.
///
/// The key is the full directory path, not its last segment: same-named shoots
/// on two drives need two relocates. The reason is part of the key because an
/// unplugged volume and a lost file need different actions.
fn group_broken(rows: &[(Uuid, String, BrokenState)]) -> Vec<MissingGroup> {
    let mut groups: BTreeMap<(BrokenState, String), MissingGroup> = BTreeMap::new();
    for (asset_id, path, state) in rows {
        let path = Path::new(path);
        let directory = path
            .parent()
            .map(|dir| dir.to_string_lossy().into_owned())
            .unwrap_or_default();
        let group = groups
            .entry((*state, directory.clone()))
            .or_insert_with(|| MissingGroup {
                volume: availability_volume(path),
                directory,
                state: *state,
                count: 0,
                asset_ids: Vec::new(),
            });
        group.count += 1;
        group.asset_ids.push(*asset_id);
    }
    let mut grouped: Vec<MissingGroup> = groups.into_values().collect();
    grouped.sort_by(|left, right| {
        left.state
            .cmp(&right.state)
            .then_with(|| right.count.cmp(&left.count))
            .then_with(|| left.directory.cmp(&right.directory))
    });
    grouped
}

/// Drop assets the catalog no longer holds from the missing set: a row that is
/// gone cannot be missing, and the `missing` facet counts what it finds here.
///
/// The grouped review is pruned too, so a partial relocate leaves only the
/// unmatched remainder on screen.
pub(crate) fn forget_missing(asset_ids: &[Uuid]) {
    if let Ok(mut known) = KNOWN_MISSING.write() {
        for id in asset_ids {
            known.remove(id);
        }
    }
    if let Ok(mut groups) = MISSING_GROUPS.write() {
        let dropped: HashSet<&Uuid> = asset_ids.iter().collect();
        for group in groups.iter_mut() {
            group.asset_ids.retain(|id| !dropped.contains(id));
            group.count = group.asset_ids.len();
        }
        groups.retain(|group| group.count > 0);
    }
}

pub use redlnx_app::command_support::source_error::source_missing_error;

/// Grading of one variant. A copy has no file of its own, so this never touches
/// the photo's XMP: it writes the row-level flags the card query prefers over
/// the photo's when they exist.
#[tauri::command]
pub async fn library_set_variant_grading(
    variant_id: String,
    rating: Option<i32>,
    pick_status: Option<i32>,
    color_label: Option<i32>,
) -> Result<(), String> {
    use redlnx_catalog::import::flags::{COLOR_LABEL_SHIFT, PICK_BIT, RATING_MASK, REJECT_BIT};
    let id: Uuid = variant_id
        .parse()
        .map_err(|error| format!("bad variant id: {error}"))?;
    let mut flags = rating.unwrap_or(0).clamp(0, 5) & RATING_MASK;
    match pick_status.unwrap_or(0) {
        1 => flags |= PICK_BIT,
        -1 => flags |= REJECT_BIT,
        _ => {}
    }
    flags |= color_label.unwrap_or(0).clamp(0, 6) << COLOR_LABEL_SHIFT;
    Store::new(library_pool().await?)
        .set_variant_ratings_flags(id, flags)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn library_asset_availability(
    asset_ids: Vec<String>,
) -> Result<Vec<AssetAvailability>, String> {
    let ids = parse_asset_ids(&asset_ids)?;
    let targets = Store::new(library_pool().await?)
        .catalog_file_targets(&ids)
        .await
        .map_err(|error| error.to_string())?;
    let rows = tauri::async_runtime::spawn_blocking(move || {
        // Each volume is probed once under the timeout before any path is
        // stat'ed: a powered-down NAS must answer "offline", not hang the grid.
        let mut volumes = VolumeProbe::default();
        targets
            .into_iter()
            .map(|target| {
                let path = Path::new(&target.path);
                let volume = availability_volume(path);
                let online = volumes.state_of(path) == VolumeState::Online;
                let (state, volume) = if online {
                    classify_path(path)
                } else {
                    (AvailabilityState::Offline, volume)
                };
                AssetAvailability {
                    asset_id: target.asset_id,
                    path: target.path,
                    state,
                    volume,
                }
            })
            .collect::<Vec<_>>()
    })
    .await
    .map_err(|error| format!("availability task failed: {error}"))?;
    // A photo the kept answer holds as missing and that is back in place: the
    // review and the next restart must not list it.
    let known: HashSet<Uuid> = known_missing_asset_ids().into_iter().collect();
    let recovered: Vec<Uuid> = rows
        .iter()
        .filter(|row| row.state == AvailabilityState::Available && known.contains(&row.asset_id))
        .map(|row| row.asset_id)
        .collect();
    remember_availability(&rows);
    if !recovered.is_empty() {
        forget_missing(&recovered);
        Store::new(library_pool().await?)
            .clear_missing_assets(&recovered)
            .await
            .map_err(|error| error.to_string())?;
    }
    Ok(rows)
}

/// Rebuild the missing set over every registered primary file, as a
/// cancellable background job. [`library_asset_availability`] only covers the
/// assets the grid asked for.
///
/// Runs on its own thread, never inside a UI invoke: hundreds of thousands of
/// paths, many on network volumes. Each volume is probed once under a timeout
/// and classified online / offline / unreachable.
///
/// The pass lists each folder once instead of stat'ing each photo, and skips a
/// folder whose modification time matches the last listing (`folder_check`);
/// adding, deleting or renaming an entry changes that time. The answer is kept
/// in `file_missing`, so it survives a restart.
#[tauri::command]
pub async fn library_missing_scan_start(app: tauri::AppHandle) -> Result<(), String> {
    let control = missing_control();
    if control.set_running(true) {
        return Err("missing scan already running".to_string());
    }
    control.clear_cancel();

    let loaded = async {
        let pool = library_pool().await?;
        let store = Store::new(pool.clone());
        let rows = store
            .catalog_file_paths()
            .await
            .map_err(|error| error.to_string())?;
        let known_times = store
            .folder_check_times()
            .await
            .map_err(|error| error.to_string())?;
        Ok::<_, String>((pool, rows, known_times))
    }
    .await;
    let (pool, rows, known_times) = match loaded {
        Ok(loaded) => loaded,
        Err(error) => {
            control.set_running(false);
            return Err(error);
        }
    };

    std::thread::Builder::new()
        .name("library-missing-scan".to_string())
        .spawn(move || {
            let control = missing_control();
            // Held for the whole pass: the Governor counts it as an active
            // background job so nothing else believes it owns the machine.
            let _quota = redlnx_app::governor::governor()
                .acquire_blocking(redlnx_app::governor::JobKind::MissingScan);
            let mut progress = MissingScanProgress::started(rows.len());
            let timeless = timeless_mounts();
            let FolderScan {
                checked,
                unavailable,
                catalog_dirs,
            } = scan_folders(
                &rows,
                &known_times,
                &timeless,
                &mut progress,
                || control.cancel_requested(),
                |progress| {
                    control.set_last(progress.clone());
                    let _ = app.emit(MISSING_SCAN_EVENT, progress);
                },
            );

            // Kept on cancel: the reached folders are answered, `phase` marks
            // it partial, unreached folders keep the last run's answer.
            let cancelled = control.cancel_requested();
            let store = Store::new(pool);
            let kept = tauri::async_runtime::block_on(async {
                store
                    .record_missing_check(&checked, (!cancelled).then_some(catalog_dirs.as_slice()))
                    .await?;
                store.missing_files().await
            });
            match kept {
                Ok(missing) => {
                    progress.missing = install_missing(missing, unavailable);
                    progress.phase = if cancelled { "cancelled" } else { "done" }.to_string();
                }
                Err(error) => {
                    progress.phase = "error".to_string();
                    progress.message = Some(error.to_string());
                }
            }
            control.set_last(progress.clone());
            let _ = app.emit(MISSING_SCAN_EVENT, &progress);
            control.clear_cancel();
            control.set_running(false);
        })
        .map_err(|error| {
            control.set_running(false);
            format!("missing scan thread: {error}")
        })?;
    Ok(())
}

/// What one pass over the catalog's folders found.
struct FolderScan {
    /// The folders that were listed, with what the listing held.
    checked: Vec<FolderChecked>,
    /// Photos on a volume that did not answer, with why: not missing.
    unavailable: Vec<(Uuid, String, BrokenState)>,
    /// Every folder the catalog holds a photo in.
    catalog_dirs: Vec<String>,
}

/// One pass over the folders of `rows`, each volume asked once. A folder on a
/// volume that is not mounted or does not answer is not listed: its photos are
/// `unavailable`, never missing. `progress` counts as it goes and `on_batch`
/// sees it every [`MISSING_SCAN_BATCH`] photos; a stop request ends the pass at
/// the next folder.
fn scan_folders(
    rows: &[CatalogFilePath],
    known_times: &HashMap<String, DateTime<Utc>>,
    timeless: &[PathBuf],
    progress: &mut MissingScanProgress,
    cancel_requested: impl Fn() -> bool,
    mut on_batch: impl FnMut(&MissingScanProgress),
) -> FolderScan {
    let mut folders: BTreeMap<String, Vec<&CatalogFilePath>> = BTreeMap::new();
    for row in rows {
        let dir = Path::new(&row.path)
            .parent()
            .map(|dir| dir.to_string_lossy().into_owned())
            .unwrap_or_default();
        folders.entry(dir).or_default().push(row);
    }
    let mut volumes = VolumeProbe::default();
    let mut unavailable: Vec<(Uuid, String, BrokenState)> = Vec::new();
    let mut checked: Vec<FolderChecked> = Vec::new();
    let mut next_emit = MISSING_SCAN_BATCH;

    for (dir, files) in &folders {
        if cancel_requested() {
            break;
        }
        let state = volumes.state_of(Path::new(&files[0].path));
        let unavailable_as = match state {
            VolumeState::Online => None,
            VolumeState::Offline => {
                progress.offline += files.len();
                Some(BrokenState::Offline)
            }
            VolumeState::Unreachable => {
                progress.unreachable += files.len();
                Some(BrokenState::Unreachable)
            }
        };
        if let Some(broken) = unavailable_as {
            unavailable.extend(
                files
                    .iter()
                    .map(|file| (file.asset_id, file.path.clone(), broken)),
            );
        } else if let Some(folder) = check_folder(
            dir,
            files,
            known_times.get(dir),
            !timeless
                .iter()
                .any(|mount| Path::new(dir).starts_with(mount)),
        ) {
            progress.missing += folder.missing.len();
            checked.push(folder);
        }
        progress.checked += files.len();
        if progress.checked >= next_emit {
            next_emit = progress.checked + MISSING_SCAN_BATCH;
            on_batch(progress);
        }
    }
    FolderScan {
        checked,
        unavailable,
        catalog_dirs: folders.into_keys().collect(),
    }
}

/// Mount points whose file system does not keep folder modification times
/// (FAT and exFAT, the memory cards): their folders are listed every run.
pub(super) fn timeless_mounts() -> Vec<PathBuf> {
    redlnx_catalog::media_watcher::mounted_volume_info()
        .into_iter()
        .filter(|volume| {
            matches!(
                volume.file_system.to_ascii_lowercase().as_str(),
                "fat" | "fat12" | "fat16" | "fat32" | "vfat" | "msdos" | "exfat"
            )
        })
        .map(|volume| volume.mount_path)
        .collect()
}

/// Windows and default macOS volumes ignore case in names; Linux does not.
fn name_key(name: &str) -> String {
    if cfg!(any(windows, target_os = "macos")) {
        name.to_lowercase()
    } else {
        name.to_string()
    }
}

/// One folder against the catalogued files it should hold. `None` when its
/// modification time matches the last listing: nothing in it changed. A name
/// the listing does not show is stat'ed before it counts as missing, so a
/// spelling the listing normalises differently (Unicode forms on macOS) is not
/// a lost photo.
fn check_folder(
    dir: &str,
    files: &[&CatalogFilePath],
    known: Option<&DateTime<Utc>>,
    times_kept: bool,
) -> Option<FolderChecked> {
    let Ok(metadata) = std::fs::metadata(dir) else {
        return Some(FolderChecked {
            dir: dir.to_string(),
            dir_mtime: None,
            missing: files.iter().map(|file| file.file_id).collect(),
            present: Vec::new(),
        });
    };
    // Read before the listing: a change racing it moves the time again.
    let dir_mtime = times_kept
        .then(|| metadata.modified().ok())
        .flatten()
        .map(DateTime::<Utc>::from)
        .and_then(|time| DateTime::from_timestamp_micros(time.timestamp_micros()));
    if dir_mtime.is_some() && dir_mtime.as_ref() == known {
        return None;
    }
    let names: HashSet<String> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| name_key(&entry.file_name().to_string_lossy()))
                .collect()
        })
        .unwrap_or_default();
    let (present, missing): (Vec<&&CatalogFilePath>, Vec<&&CatalogFilePath>) =
        files.iter().partition(|file| {
            let path = Path::new(&file.path);
            path.file_name()
                .is_some_and(|name| names.contains(&name_key(&name.to_string_lossy())))
                || path.try_exists().unwrap_or(false)
        });
    Some(FolderChecked {
        dir: dir.to_string(),
        dir_mtime,
        missing: missing.iter().map(|file| file.file_id).collect(),
        present: present.iter().map(|file| file.file_id).collect(),
    })
}

/// Whether this session has taken over the kept answer yet.
static MISSING_RESTORED: AtomicBool = AtomicBool::new(false);

/// Make the kept answer the live one: the `missing` facet and the grouped
/// review read it. A photo on a volume this run found unavailable is listed
/// under that reason only. Returns how many photos are missing.
fn install_missing(
    missing: Vec<MissingFile>,
    mut broken: Vec<(Uuid, String, BrokenState)>,
) -> usize {
    let unavailable: HashSet<Uuid> = broken.iter().map(|(asset_id, ..)| *asset_id).collect();
    let mut known = HashSet::new();
    for row in missing {
        if !unavailable.contains(&row.asset_id) && known.insert(row.asset_id) {
            broken.push((row.asset_id, row.path, BrokenState::Missing));
        }
    }
    let count = known.len();
    if let Ok(mut set) = KNOWN_MISSING.write() {
        *set = known;
    }
    if let Ok(mut groups) = MISSING_GROUPS.write() {
        *groups = group_broken(&broken);
    }
    MISSING_RESTORED.store(true, Ordering::SeqCst);
    count
}

/// Cooperative stop at the next folder.
#[tauri::command]
pub fn library_missing_scan_cancel() {
    missing_control().request_cancel();
}

/// The grouped answer of the last pass, the kept one after a restart. Cheap:
/// one entry per broken folder, not per file.
#[tauri::command]
pub async fn library_missing_groups() -> Result<Vec<MissingGroup>, String> {
    if !MISSING_RESTORED.load(Ordering::SeqCst) && !missing_control().is_running() {
        let missing = Store::new(library_pool().await?)
            .missing_files()
            .await
            .map_err(|error| error.to_string())?;
        install_missing(missing, Vec::new());
    }
    Ok(MISSING_GROUPS
        .read()
        .map(|groups| groups.clone())
        .unwrap_or_default())
}

#[tauri::command]
pub async fn library_missing_scan_progress() -> MissingScanStatus {
    let control = missing_control();
    let last_checked = match library_pool().await {
        Ok(pool) => Store::new(pool).last_missing_check().await.ok().flatten(),
        Err(_) => None,
    };
    MissingScanStatus {
        running: control.is_running(),
        progress: control.last_cloned(),
        last_checked,
    }
}

#[tauri::command]
pub async fn library_volume_availability() -> Result<Vec<VolumeAvailability>, String> {
    let folders = Store::new(library_pool().await?)
        .folder_summary()
        .await
        .map_err(|error| error.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        photos_per_volume(&folders)
            .into_iter()
            .map(|(volume, photo_count)| VolumeAvailability {
                online: volume_root(&volume).try_exists().unwrap_or(false),
                volume,
                photo_count,
            })
            .collect()
    })
    .await
    .map_err(|error| format!("volume probe failed: {error}"))
}

/// Capacity for a root the mount table does not cover — on Windows every
/// mapped network drive, since `sysinfo` enumerates only fixed and removable
/// disks. `statvfs` on a drive whose server is down blocks inside the OS, so
/// the call runs on a detached thread and only its answer is awaited, as in
/// [`redlnx_catalog::availability::probe_volume`].
fn probe_unlisted(path: &str) -> VolumeSpace {
    let (sender, receiver) = mpsc::channel();
    let target = PathBuf::from(path);
    std::thread::Builder::new()
        .name("volume-space".to_string())
        .spawn(move || {
            let stats = fs4::statvfs(&target)
                .ok()
                .map(|stats| (stats.total_space(), stats.available_space()));
            let _ = sender.send(stats);
        })
        .ok();
    let mount = volume_root(&redlnx_catalog::dedup::volume_key(Path::new(path)));
    match receiver.recv_timeout(VOLUME_PROBE_TIMEOUT) {
        Ok(Some((total_bytes, free_bytes))) => VolumeSpace {
            path: path.to_string(),
            mount: mount.to_string_lossy().into_owned(),
            label: String::new(),
            kind: classify_unlisted(&mount),
            total_bytes,
            free_bytes,
            online: true,
        },
        _ => VolumeSpace {
            path: path.to_string(),
            mount: mount.to_string_lossy().into_owned(),
            label: String::new(),
            kind: classify_unlisted(&mount),
            total_bytes: 0,
            free_bytes: 0,
            online: false,
        },
    }
}

/// Capacity and kind for the sidebar roots the UI is showing.
///
/// The mount table is read once per batch, and each root takes the deepest
/// mount that is a prefix of it, so a nested mount wins over its parent. A root
/// with no match falls back to [`probe_unlisted`].
#[tauri::command]
pub async fn library_volume_space(paths: Vec<String>) -> Result<Vec<VolumeSpace>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mounts = redlnx_catalog::media_watcher::mounted_volume_info();
        paths
            .iter()
            .map(|path| match holding_volume(&mounts, path) {
                Some(volume) => VolumeSpace {
                    path: path.clone(),
                    mount: volume.mount_path.to_string_lossy().into_owned(),
                    label: volume.label.clone(),
                    kind: classify(&volume.mount_path, volume.removable, &volume.file_system),
                    total_bytes: volume.total_bytes,
                    free_bytes: volume.available_bytes,
                    online: true,
                },
                None => probe_unlisted(path),
            })
            .collect()
    })
    .await
    .map_err(|error| format!("volume space probe failed: {error}"))
}

/// The mounted volume that holds `path`. `mounted_volume_info` is already
/// deepest-first, so the first prefix match is the right one.
fn holding_volume<'a>(mounts: &'a [VolumeInfo], path: &str) -> Option<&'a VolumeInfo> {
    let target = PathBuf::from(path);
    mounts
        .iter()
        .find(|volume| target.starts_with(&volume.mount_path))
}

fn candidate_index(root: &Path) -> HashMap<String, Vec<PathBuf>> {
    let (paths, _) = redlnx_catalog::discover_photo_paths(&[root.to_path_buf()]);
    name_index(paths)
}

/// Paths keyed by lowercase file name, the shape [`plan_relocation_in`] reads.
pub(super) fn name_index(
    paths: impl IntoIterator<Item = PathBuf>,
) -> HashMap<String, Vec<PathBuf>> {
    let mut index = HashMap::<String, Vec<PathBuf>>::new();
    for path in paths {
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        index.entry(name.to_lowercase()).or_default().push(path);
    }
    index
}

/// A file at `candidate` with this photo's size, or any file when the catalog
/// never learned the size.
fn sized_like(target: &CatalogFileTarget, candidate: &Path) -> bool {
    candidate.metadata().is_ok_and(|metadata| {
        metadata.is_file()
            && target
                .bytes
                .is_none_or(|expected| i64::try_from(metadata.len()).ok() == Some(expected))
    })
}

/// Whether the file at `candidate` is this photo by everything short of its
/// content: the catalogued size and EXIF capture instant, when known. A name
/// alone is no evidence (cameras restart at `DSCF0001`), so a photo with
/// neither is matched only by fingerprint.
pub(super) fn corroborates(target: &CatalogFileTarget, candidate: &Path) -> bool {
    if target.bytes.is_none() && target.capture_ts.is_none() {
        return false;
    }
    sized_like(target, candidate)
        && target.capture_ts.is_none_or(|expected| {
            super::ingest_probe::probe_capture_ts(candidate)
                .is_some_and(|actual| redlnx_catalog::availability::same_capture(expected, actual))
        })
}

fn matching_candidate(
    target: &CatalogFileTarget,
    candidates: &[PathBuf],
) -> Option<(PathBuf, &'static str)> {
    if let Some(expected) = target.content_fingerprint.as_deref() {
        let matches: Vec<&PathBuf> = candidates
            .iter()
            .filter(|candidate| {
                sized_like(target, candidate)
                    && redlnx_core::content_identity::fingerprint_file(candidate)
                        .is_ok_and(|actual| actual == expected)
            })
            .collect();
        return (matches.len() == 1).then(|| (matches[0].clone(), "fingerprint"));
    }
    let matches: Vec<&PathBuf> = candidates
        .iter()
        .filter(|candidate| corroborates(target, candidate))
        .collect();
    (matches.len() == 1).then(|| (matches[0].clone(), "filename"))
}

fn plan_relocation(
    targets: &[CatalogFileTarget],
    directory: &Path,
    registered: &HashSet<String>,
) -> RelocatePreview {
    plan_relocation_in(targets, &candidate_index(directory), Some(registered))
}

/// [`plan_relocation`] over an index already built. Without `registered` the
/// content fallback is skipped: hashing is only affordable inside a folder
/// whose catalogued files are known, never across a whole disk.
pub(super) fn plan_relocation_in(
    targets: &[CatalogFileTarget],
    candidates: &HashMap<String, Vec<PathBuf>>,
    registered: Option<&HashSet<String>>,
) -> RelocatePreview {
    // A renamed file keeps its bytes. Only for targets the name lookup misses:
    // size-equal candidates the catalog does not already hold (indexed once,
    // lazily) are fingerprinted, each at most once, and only a unique content
    // match counts. Skipping registered files keeps a deleted photo in a
    // same-size RAW shoot from hashing the whole folder.
    let mut by_size: Option<HashMap<i64, Vec<PathBuf>>> = None;
    let mut fingerprints = HashMap::<PathBuf, Option<Vec<u8>>>::new();
    let mut matches = Vec::new();
    let mut unmatched = Vec::new();
    for target in targets {
        let name = Path::new(&target.path)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
            .to_lowercase();
        let matched = candidates
            .get(&name)
            .and_then(|paths| matching_candidate(target, paths))
            .or_else(|| {
                let registered = registered?;
                let (bytes, expected) = (target.bytes?, target.content_fingerprint.as_deref()?);
                let sized = by_size
                    .get_or_insert_with(|| {
                        let mut index = HashMap::<i64, Vec<PathBuf>>::new();
                        for path in candidates.values().flatten().filter(|path| {
                            !registered.contains(&redlnx_catalog::canonical_path_of(path))
                        }) {
                            if let Some(len) = path
                                .metadata()
                                .ok()
                                .and_then(|m| i64::try_from(m.len()).ok())
                            {
                                index.entry(len).or_default().push(path.clone());
                            }
                        }
                        index
                    })
                    .get(&bytes)?;
                let found: Vec<&PathBuf> = sized
                    .iter()
                    .filter(|path| {
                        fingerprints
                            .entry((*path).clone())
                            .or_insert_with(|| {
                                redlnx_core::content_identity::fingerprint_file(path).ok()
                            })
                            .as_deref()
                            == Some(expected)
                    })
                    .collect();
                (found.len() == 1).then(|| (found[0].clone(), "fingerprint"))
            });
        if let Some((path, match_kind)) = matched {
            matches.push(RelocateMatch {
                asset_id: target.asset_id,
                old_path: target.path.clone(),
                new_path: path.to_string_lossy().into_owned(),
                match_kind: match_kind.to_string(),
            });
        } else {
            unmatched.push(target.path.clone());
        }
    }
    RelocatePreview { matches, unmatched }
}

async fn relocation_preview(
    asset_ids: &[String],
    directory: String,
) -> Result<(Vec<CatalogFileTarget>, RelocatePreview), String> {
    let ids = parse_asset_ids(asset_ids)?;
    let store = Store::new(library_pool().await?);
    let targets = store
        .catalog_file_targets(&ids)
        .await
        .map_err(|error| error.to_string())?;
    let preview_targets = targets.clone();
    let registered: HashSet<String> = store
        .folder_tree_file_targets(&directory)
        .await
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|row| row.path)
        .collect();
    let preview = tauri::async_runtime::spawn_blocking(move || {
        plan_relocation(&preview_targets, Path::new(&directory), &registered)
    })
    .await
    .map_err(|error| format!("relocate preview failed: {error}"))?;
    Ok((targets, exclude_owned(&store, preview).await?))
}

/// A file another asset already owns was re-imported, not relocated:
/// repointing onto it would leave two assets on one path. The relink sweep
/// folds those by fingerprint instead.
pub(super) async fn exclude_owned(
    store: &Store,
    preview: RelocatePreview,
) -> Result<RelocatePreview, String> {
    let (mut preview, owned) = split_owned(store, preview).await?;
    preview
        .unmatched
        .extend(owned.into_iter().map(|matched| matched.old_path));
    Ok(preview)
}

/// [`exclude_owned`] that hands the owned matches back: the photo IS in the
/// catalog already, as another asset, which is worth telling.
pub(super) async fn split_owned(
    store: &Store,
    mut preview: RelocatePreview,
) -> Result<(RelocatePreview, Vec<RelocateMatch>), String> {
    let new_paths: Vec<String> = preview.matches.iter().map(|m| m.new_path.clone()).collect();
    let owners: HashMap<String, Uuid> = store
        .file_targets_for_paths(&new_paths)
        .await
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|row| (row.path, row.asset_id))
        .collect();
    let (kept, owned): (Vec<_>, Vec<_>) = preview.matches.into_iter().partition(|matched| {
        owners
            .get(&redlnx_catalog::canonical_path_text(&matched.new_path))
            .is_none_or(|owner| *owner == matched.asset_id)
    });
    preview.matches = kept;
    Ok((preview, owned))
}

#[tauri::command]
pub async fn library_relocate_preview(
    asset_ids: Vec<String>,
    directory: String,
) -> Result<RelocatePreview, String> {
    relocation_preview(&asset_ids, directory)
        .await
        .map(|(_, preview)| preview)
}

/// A relocation as the per-photo journal records it. The file list is empty:
/// the bytes were already moved, so the phase is `FilesDone` and only the
/// catalog is behind.
fn relocate_journal(matches: &[RelocateMatch]) -> redlnx_catalog::FileOpJournal {
    redlnx_catalog::FileOpJournal {
        source_disposal: Default::default(),
        transfer_mode: Default::default(),
        op_id: Uuid::now_v7(),
        op: redlnx_catalog::FileOp::Relocate,
        photos: matches
            .iter()
            .map(|matched| {
                carried_record(
                    matched.asset_id,
                    PathBuf::from(&matched.old_path),
                    PathBuf::from(&matched.new_path),
                )
            })
            .collect(),
        folder: None,
    }
}

/// Dropping the rows and leaving every byte alone: the same shape, with source
/// and target the one path nothing moved away from.
fn remove_journal(targets: &[CatalogFileTarget]) -> redlnx_catalog::FileOpJournal {
    redlnx_catalog::FileOpJournal {
        source_disposal: Default::default(),
        transfer_mode: Default::default(),
        op_id: Uuid::now_v7(),
        op: redlnx_catalog::FileOp::RemoveFromCatalog,
        photos: targets
            .iter()
            .map(|target| {
                let path = PathBuf::from(&target.path);
                carried_record(target.asset_id, path.clone(), path)
            })
            .collect(),
        folder: None,
    }
}

/// A photo of an operation that carries no bytes. `FilesDone` is the phase that
/// says so: every file is already where the operation wants it, and only the
/// catalog is behind.
fn carried_record(asset_id: Uuid, source: PathBuf, target: PathBuf) -> redlnx_catalog::PhotoRecord {
    redlnx_catalog::PhotoRecord {
        asset_id,
        content_fingerprint: None,
        source,
        target,
        files: Vec::new(),
        crossed_volume: false,
        phase: redlnx_catalog::FileOpPhase::FilesDone,
        ts: chrono::Utc::now(),
        error: None,
    }
}

fn mark_failed(journal: &mut redlnx_catalog::FileOpJournal, error: &str, journal_dir: &Path) {
    for record in &mut journal.photos {
        record.phase = redlnx_catalog::FileOpPhase::Failed;
        record.error = Some(error.to_string());
    }
    let _ = redlnx_catalog::write_journal(journal_dir, journal);
}

#[tauri::command]
pub async fn library_relocate_apply(
    asset_ids: Vec<String>,
    directory: String,
) -> Result<CatalogMutationReport, String> {
    let (targets, preview) = relocation_preview(&asset_ids, directory).await?;
    apply_relocation(targets, preview).await
}

/// Repoint the catalog onto the files a preview matched, journaled like any
/// other file operation so it can be undone.
pub(super) async fn apply_relocation(
    targets: Vec<CatalogFileTarget>,
    preview: RelocatePreview,
) -> Result<CatalogMutationReport, String> {
    let targets_by_asset: HashMap<Uuid, CatalogFileTarget> = targets
        .into_iter()
        .map(|target| (target.asset_id, target))
        .collect();
    let relocations: Vec<CatalogRelocation> = preview
        .matches
        .iter()
        .filter_map(|matched| {
            let target = targets_by_asset.get(&matched.asset_id)?;
            let (bytes, mtime) = redlnx_catalog::file_stat(Path::new(&matched.new_path));
            Some(CatalogRelocation {
                file_id: target.file_id,
                path: matched.new_path.clone(),
                bytes,
                mtime,
            })
        })
        .collect();
    let journal_dir = super::library_fileops_apply::journal_dir();
    let mut journal = relocate_journal(&preview.matches);
    let operation_id = journal.op_id;
    redlnx_catalog::write_journal(&journal_dir, &journal).map_err(|error| error.to_string())?;
    // The photo's XMP row and the batch rollback journal hold the old path too;
    // `repoint_move` carries them in the same transaction.
    let sidecars = preview
        .matches
        .iter()
        .map(|matched| {
            redlnx_catalog::PathChange::of(
                &redlnx_xmp::resolve_sidecar_path(Path::new(&matched.old_path)),
                &redlnx_xmp::resolve_sidecar_path(Path::new(&matched.new_path)),
            )
        })
        .collect();
    let store = Store::new(library_pool().await?);
    let repoint = redlnx_catalog::MoveRepoint {
        files: relocations,
        sidecars,
    };
    let changed = match store.repoint_move(&repoint).await {
        Ok(_) => preview.matches.len() as u64,
        Err(error) => {
            mark_failed(&mut journal, &error.to_string(), &journal_dir);
            return Err(error.to_string());
        }
    };
    redlnx_catalog::mark_phase(
        &mut journal,
        redlnx_catalog::FileOpPhase::CatalogDone,
        &journal_dir,
    )
    .map_err(|error| error.to_string())?;
    redlnx_catalog::mark_phase(
        &mut journal,
        redlnx_catalog::FileOpPhase::Committed,
        &journal_dir,
    )
    .map_err(|error| error.to_string())?;
    forget_missing(
        &preview
            .matches
            .iter()
            .map(|matched| matched.asset_id)
            .collect::<Vec<_>>(),
    );
    Ok(CatalogMutationReport {
        operation_id,
        changed,
    })
}

#[tauri::command]
pub async fn library_remove_from_catalog(
    asset_ids: Vec<String>,
) -> Result<CatalogMutationReport, String> {
    let ids = parse_asset_ids(&asset_ids)?;
    let store = Store::new(library_pool().await?)
        .with_collections_dir(Some(super::library_collections::collections_dir()))
        .with_folder_work(redlnx_app::collateral::saved_placement());
    let targets = store
        .catalog_file_targets(&ids)
        .await
        .map_err(|error| error.to_string())?;
    let holding = store
        .collections_holding(&ids)
        .await
        .map_err(|error| error.to_string())?;
    let journal_dir = super::library_fileops_apply::journal_dir();
    let mut journal = remove_journal(&targets);
    let operation_id = journal.op_id;
    redlnx_catalog::write_journal(&journal_dir, &journal).map_err(|error| error.to_string())?;
    let changed = match store.remove_catalog_assets(&ids).await {
        Ok(changed) => changed,
        Err(error) => {
            mark_failed(&mut journal, &error.to_string(), &journal_dir);
            return Err(error.to_string());
        }
    };
    store
        .emit_collection_files(&super::library_collections::collections_dir(), &holding)
        .await
        .map_err(|error| error.to_string())?;
    redlnx_catalog::mark_phase(
        &mut journal,
        redlnx_catalog::FileOpPhase::CatalogDone,
        &journal_dir,
    )
    .map_err(|error| error.to_string())?;
    redlnx_catalog::mark_phase(
        &mut journal,
        redlnx_catalog::FileOpPhase::Committed,
        &journal_dir,
    )
    .map_err(|error| error.to_string())?;
    forget_missing(&ids);
    Ok(CatalogMutationReport {
        operation_id,
        changed,
    })
}
