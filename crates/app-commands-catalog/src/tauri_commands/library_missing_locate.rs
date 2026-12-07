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

//! Finding missing photos without making the photographer point at each folder.
//!
//! One search, cheapest evidence first, each stage only on what is still
//! missing:
//! 1. remap — the same path below another mounted volume (a Windows drive
//!    letter that changed, a renamed `/Volumes` or `/media` disk): a few stats
//!    per photo;
//! 2. learned — a folder found elsewhere teaches the move (`old/prefix` →
//!    `new/prefix`) and every other missing photo under that prefix is tried
//!    there: one stat per photo;
//! 3. nearby — the closest ancestor that still exists is indexed and matched
//!    like a manual relocate, content fallback included;
//! 4. volumes — every mounted volume is walked once, in parallel. A folder
//!    named like a missing folder is checked when the walk reaches it, and the
//!    walk ends once nothing is left to find. Other files are kept only when
//!    their name is wanted, and matched after the learned moves.
//!
//! No stage trusts a name or a path alone: a hit must also carry the photo's
//! size or EXIF capture instant ([`corroborates`]).
//!
//! The search reports progress, stops on request keeping what it found, and
//! leaves a volume that stops answering behind. The result is a preview:
//! nothing is written until it is applied, and the apply re-checks every pick.

use std::collections::{HashMap, HashSet};
use std::ops::ControlFlow;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use redlnx_catalog::{CatalogFileTarget, Store, WalkOptions};
use serde::{Deserialize, Serialize};
use tauri::Emitter;
use uuid::Uuid;

use super::job_control::JobControl;
use super::library::library_pool;
use super::library_file_ops::{
    CatalogMutationReport, RelocateMatch, RelocatePreview, apply_relocation, corroborates,
    exclude_owned, name_index, parse_asset_ids, plan_relocation_in, split_owned,
};

const LOCATE_EVENT: &str = "library-missing-locate-progress";
/// How long a volume may go without yielding a single entry before the search
/// leaves it behind: long enough for a sleeping disk to spin up, short enough
/// that a mount that stopped answering does not hold the whole search.
const VOLUME_STALL: Duration = Duration::from_secs(20);
const PROGRESS_EVERY: Duration = Duration::from_millis(250);
/// Photos matched between two stop checks once the walk is over: each may cost
/// an EXIF read per same-named file.
const LOOSE_BATCH: usize = 32;

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum LocateScope {
    Auto,
    Directory { path: String },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocatedPick {
    pub asset_id: String,
    pub new_path: String,
}

/// Where the search is, for the panel's status line.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocateProgress {
    /// `quick`, `nearby`, `volumes` (also a chosen folder) or `checking`.
    pub stage: String,
    pub found: usize,
    pub total: usize,
    /// Folders the volume walk has visited.
    pub folders: usize,
    /// Volumes the walk is still in.
    pub volumes: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocateReport {
    #[serde(flatten)]
    pub preview: RelocatePreview,
    /// Stopped by the photographer: what was found is kept, the rest was not
    /// looked for everywhere.
    pub cancelled: bool,
    /// Volumes that stopped answering and were left behind.
    pub unanswered: Vec<String>,
    /// Photos found as files another photo of the catalog already is: a copy
    /// that was deleted, or a folder registered again under a new name. Never
    /// relinked (two photos on one file); listed so the review can say so.
    pub catalogued: Vec<RelocateMatch>,
    /// The same, known from the catalog alone before any disk was searched,
    /// with the twin a merge would fold them into.
    pub twins: Vec<redlnx_catalog::Twin>,
}

fn locate_control() -> &'static JobControl<LocateProgress> {
    static CONTROL: JobControl<LocateProgress> = JobControl::new();
    &CONTROL
}

fn cancelled() -> bool {
    locate_control().cancel_requested()
}

/// One search at a time; the flag clears however the search ends.
struct Running;

impl Running {
    fn acquire() -> Result<Self, String> {
        let control = locate_control();
        if control.set_running(true) {
            return Err("a search for missing photos is already running".to_string());
        }
        control.clear_cancel();
        Ok(Self)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let control = locate_control();
        control.clear_cancel();
        control.set_running(false);
    }
}

#[derive(Clone)]
struct Reporter {
    app: tauri::AppHandle,
    total: usize,
}

impl Reporter {
    fn emit(&self, stage: &str, found: usize, folders: usize, volumes: Vec<String>) {
        let progress = LocateProgress {
            stage: stage.to_string(),
            found,
            total: self.total,
            folders,
            volumes,
        };
        let _ = self.app.emit(LOCATE_EVENT, &progress);
    }
}

/// What the strategies found so far, one candidate per photo.
#[derive(Default)]
struct Found {
    by_asset: HashMap<Uuid, RelocateMatch>,
}

impl Found {
    fn absorb(&mut self, matches: Vec<RelocateMatch>) {
        for matched in matches {
            self.by_asset.entry(matched.asset_id).or_insert(matched);
        }
    }

    fn len(&self) -> usize {
        self.by_asset.len()
    }

    fn pending(&self, targets: &[CatalogFileTarget]) -> Vec<CatalogFileTarget> {
        targets
            .iter()
            .filter(|target| !self.by_asset.contains_key(&target.asset_id))
            .cloned()
            .collect()
    }

    /// Two photos claiming one file is a guess, not a match: both stay missing.
    fn into_preview(self, targets: &[CatalogFileTarget]) -> RelocatePreview {
        let mut claims = HashMap::<String, usize>::new();
        for matched in self.by_asset.values() {
            *claims.entry(claim_key(&matched.new_path)).or_default() += 1;
        }
        let mut matches = Vec::new();
        let mut unmatched = Vec::new();
        for target in targets {
            match self.by_asset.get(&target.asset_id) {
                Some(matched) if claims[&claim_key(&matched.new_path)] == 1 => {
                    matches.push(matched.clone());
                }
                _ => unmatched.push(target.path.clone()),
            }
        }
        RelocatePreview { matches, unmatched }
    }
}

fn located(target: &CatalogFileTarget, path: &Path, kind: &str) -> RelocateMatch {
    RelocateMatch {
        asset_id: target.asset_id,
        old_path: target.path.clone(),
        new_path: path.to_string_lossy().into_owned(),
        match_kind: kind.to_string(),
    }
}

/// Windows and default macOS volumes ignore case in names; Linux does not.
fn same_name(a: &str, b: &str) -> bool {
    if cfg!(any(windows, target_os = "macos")) {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

fn claim_key(path: &str) -> String {
    if cfg!(any(windows, target_os = "macos")) {
        path.to_lowercase()
    } else {
        path.to_string()
    }
}

fn mounted_roots() -> Vec<PathBuf> {
    redlnx_catalog::media_watcher::mounted_volume_info()
        .into_iter()
        .map(|volume| volume.mount_path)
        .collect()
}

/// Leading folders a mount point may span: `X:/` holds none, `/Volumes/Disk`
/// and `/mnt/disk` two, `/media/user/disk` three, `/run/media/user/disk` four.
const MOUNT_DEPTH_MAX: usize = 4;

/// Strategy 1: the photo's path below its old mount, tried below every mounted
/// volume. The mount's own prefix differs per platform, so the shortest drop
/// that lands is taken; a drop that lands on two volumes is ambiguous and the
/// photo is left alone. At least a folder and the file name must remain.
fn remap(targets: &[CatalogFileTarget], roots: &[PathBuf]) -> Vec<RelocateMatch> {
    targets
        .iter()
        .take_while(|_| !cancelled())
        .filter_map(|target| {
            let old = Path::new(&target.path);
            let names: Vec<_> = old
                .components()
                .filter(|component| matches!(component, Component::Normal(_)))
                .collect();
            (0..=MOUNT_DEPTH_MAX.min(names.len().saturating_sub(2))).find_map(|drop| {
                let rest: PathBuf = names[drop..].iter().collect();
                let mut hits = roots
                    .iter()
                    .map(|root| root.join(&rest))
                    .filter(|candidate| {
                        candidate.as_path() != old && corroborates(target, candidate)
                    });
                let hit = hits.next()?;
                Some(
                    hits.next()
                        .is_none()
                        .then(|| located(target, &hit, "remap")),
                )
            })?
        })
        .collect()
}

/// The folder move a match reveals: drop the common tail of the two parent
/// directories, what is left on each side is the prefix that changed.
fn learned_rule(matched: &RelocateMatch) -> Option<(PathBuf, PathBuf)> {
    let old: Vec<_> = Path::new(&matched.old_path)
        .parent()?
        .components()
        .collect();
    let new: Vec<_> = Path::new(&matched.new_path)
        .parent()?
        .components()
        .collect();
    let common = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take_while(|(a, b)| {
            same_name(
                &a.as_os_str().to_string_lossy(),
                &b.as_os_str().to_string_lossy(),
            )
        })
        .count();
    let old_prefix: PathBuf = old[..old.len() - common].iter().collect();
    let new_prefix: PathBuf = new[..new.len() - common].iter().collect();
    (old_prefix != new_prefix && old_prefix.components().count() > 1)
        .then_some((old_prefix, new_prefix))
}

/// Strategy 2: replay every learned move on the photos still missing.
fn apply_learned(found: &Found, pending: &[CatalogFileTarget]) -> Vec<RelocateMatch> {
    let rules: HashSet<(PathBuf, PathBuf)> =
        found.by_asset.values().filter_map(learned_rule).collect();
    if rules.is_empty() {
        return Vec::new();
    }
    pending
        .iter()
        .take_while(|_| !cancelled())
        .filter_map(|target| {
            let path = Path::new(&target.path);
            rules.iter().find_map(|(old_prefix, new_prefix)| {
                let candidate = new_prefix.join(path.strip_prefix(old_prefix).ok()?);
                corroborates(target, &candidate).then(|| located(target, &candidate, "learned"))
            })
        })
        .collect()
}

/// The deepest existing folder above `path` that holds no mount point: a
/// volume root, `/Volumes` or `/media/user` would make this the volume walk,
/// which has its own stage.
fn nearest_ancestor(path: &Path, roots: &[PathBuf]) -> Option<PathBuf> {
    path.ancestors()
        .skip(1)
        .take_while(|ancestor| !roots.iter().any(|root| root.starts_with(ancestor)))
        .find(|ancestor| ancestor.is_dir())
        .map(Path::to_path_buf)
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| format!("locate failed: {error}"))
}

/// The photos under `root` by name, as far as the walk got before a stop.
fn index_until_cancelled(root: &Path) -> HashMap<String, Vec<PathBuf>> {
    let walk = redlnx_catalog::walk_photo_paths(
        &[root.to_path_buf()],
        WalkOptions {
            skip_hidden_dirs: false,
            cancelled: &cancelled,
            on_entry: &mut |_, _| {},
        },
    );
    name_index(walk.candidates)
}

/// Strategy 3: each closest surviving ancestor, indexed once, matched like a
/// manual relocate (the catalogued files there are known, so content counts).
async fn nearby(
    store: &Store,
    pending: Vec<CatalogFileTarget>,
    roots: &[PathBuf],
) -> Result<Vec<RelocateMatch>, String> {
    let mut by_ancestor = HashMap::<PathBuf, Vec<CatalogFileTarget>>::new();
    for target in pending {
        if let Some(ancestor) = nearest_ancestor(Path::new(&target.path), roots) {
            by_ancestor.entry(ancestor).or_default().push(target);
        }
    }
    let mut matches = Vec::new();
    for (ancestor, targets) in by_ancestor {
        if cancelled() {
            break;
        }
        let registered: HashSet<String> = store
            .folder_tree_file_targets(&redlnx_catalog::canonical_path_of(&ancestor))
            .await
            .map_err(|error| error.to_string())?
            .into_iter()
            .map(|row| row.path)
            .collect();
        let preview = blocking(move || {
            plan_relocation_in(
                &targets,
                &index_until_cancelled(&ancestor),
                Some(&registered),
            )
        })
        .await?;
        matches.extend(preview.matches);
    }
    Ok(matches)
}

/// The roots worth walking. macOS boots from a sealed, read-only system volume
/// (`/`) and mounts its helpers under `/System/Volumes`; only the data volume
/// holds photos, and it is walked through `/Users`, the spelling the catalog
/// stores, not the firmlink target.
fn search_roots(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut walked: Vec<PathBuf> = Vec::new();
    for root in roots {
        let root = if cfg!(target_os = "macos") && root == Path::new("/System/Volumes/Data") {
            PathBuf::from("/Users")
        } else if cfg!(target_os = "macos")
            && (root == Path::new("/") || root.starts_with("/System/Volumes"))
        {
            continue;
        } else {
            root.clone()
        };
        if !walked.contains(&root) {
            walked.push(root);
        }
    }
    walked
}

/// What the volume walkers share: the names worth stopping at and what they
/// found. A folder hit is resolved on the spot; a loose file is only kept.
struct Hunt {
    pending: Vec<CatalogFileTarget>,
    /// Lowercase names of the photos still missing.
    files: HashSet<String>,
    /// Lowercase folder name → each missing folder of that name, as the
    /// indices of its photos in `pending`.
    folders: HashMap<String, Vec<Vec<usize>>>,
    claimed: Mutex<HashMap<usize, PathBuf>>,
    loose: Mutex<Vec<PathBuf>>,
    remaining: AtomicUsize,
    visited: AtomicUsize,
    /// Nothing left to find: every walker ends at its next entry.
    done: AtomicBool,
}

impl Hunt {
    fn new(pending: Vec<CatalogFileTarget>) -> Self {
        let mut files = HashSet::new();
        let mut by_dir = HashMap::<PathBuf, Vec<usize>>::new();
        for (index, target) in pending.iter().enumerate() {
            let path = Path::new(&target.path);
            if let Some(name) = path.file_name() {
                files.insert(name.to_string_lossy().to_lowercase());
            }
            if let Some(dir) = path.parent() {
                by_dir.entry(dir.to_path_buf()).or_default().push(index);
            }
        }
        let mut folders = HashMap::<String, Vec<Vec<usize>>>::new();
        for (dir, members) in by_dir {
            if let Some(name) = dir.file_name() {
                folders
                    .entry(name.to_string_lossy().to_lowercase())
                    .or_default()
                    .push(members);
            }
        }
        Self {
            remaining: AtomicUsize::new(pending.len()),
            pending,
            files,
            folders,
            claimed: Mutex::default(),
            loose: Mutex::default(),
            visited: AtomicUsize::new(0),
            done: AtomicBool::new(false),
        }
    }

    fn visit(&self, path: &Path, is_dir: bool) -> ControlFlow<()> {
        if self.done.load(Ordering::Relaxed) || cancelled() {
            return ControlFlow::Break(());
        }
        let Some(name) = path
            .file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
        else {
            return ControlFlow::Continue(());
        };
        if is_dir {
            self.visited.fetch_add(1, Ordering::Relaxed);
            if let Some(groups) = self.folders.get(&name) {
                self.check_folder(path, groups);
            }
        } else if self.files.contains(&name)
            && let Ok(mut loose) = self.loose.lock()
        {
            loose.push(path.to_path_buf());
        }
        ControlFlow::Continue(())
    }

    /// A folder named like a missing one: each of its photos is looked for
    /// right there, one stat (and at most one EXIF read) apiece.
    fn check_folder(&self, dir: &Path, groups: &[Vec<usize>]) {
        for &index in groups.iter().flatten() {
            let target = &self.pending[index];
            let Some(name) = Path::new(&target.path).file_name() else {
                continue;
            };
            if self
                .claimed
                .lock()
                .map_or(true, |claimed| claimed.contains_key(&index))
            {
                continue;
            }
            let candidate = dir.join(name);
            if !corroborates(target, &candidate) {
                continue;
            }
            let fresh = self
                .claimed
                .lock()
                .is_ok_and(|mut claimed| claimed.insert(index, candidate).is_none());
            if fresh && self.remaining.fetch_sub(1, Ordering::Relaxed) == 1 {
                self.done.store(true, Ordering::Relaxed);
            }
        }
    }

    fn claimed_count(&self) -> usize {
        self.claimed.lock().map_or(0, |claimed| claimed.len())
    }
}

struct Walker {
    root: PathBuf,
    /// Milliseconds since the hunt started at the walker's last entry.
    beat: Arc<AtomicU64>,
    finished: Arc<AtomicBool>,
    left_behind: bool,
}

struct Hunted {
    claimed: Vec<RelocateMatch>,
    loose: Vec<PathBuf>,
    unanswered: Vec<String>,
}

fn millis_since(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// Strategy 4: every mounted volume walked in parallel, one filesystem at a
/// time (no mount is crossed, so none is walked twice), never hashed. A walker
/// that yields nothing for [`VOLUME_STALL`] is left behind: its thread ends on
/// its own once the call it is stuck in returns, and holds no lock meanwhile.
fn hunt_volumes(
    pending: Vec<CatalogFileTarget>,
    roots: Vec<PathBuf>,
    reporter: &Reporter,
    found_before: usize,
) -> Hunted {
    let hunt = Arc::new(Hunt::new(pending));
    let started = Instant::now();
    let mut walkers: Vec<Walker> = roots
        .into_iter()
        .filter_map(|root| {
            let beat = Arc::new(AtomicU64::new(0));
            let finished = Arc::new(AtomicBool::new(false));
            let (shared, walker_beat, walker_finished, walked) = (
                Arc::clone(&hunt),
                Arc::clone(&beat),
                Arc::clone(&finished),
                root.clone(),
            );
            std::thread::Builder::new()
                .name("missing-locate-walk".to_string())
                .spawn(move || {
                    redlnx_catalog::walk_volume(&walked, &mut |path, is_dir| {
                        walker_beat.store(millis_since(started), Ordering::Relaxed);
                        shared.visit(path, is_dir)
                    });
                    walker_finished.store(true, Ordering::Relaxed);
                })
                .ok()?;
            Some(Walker {
                root,
                beat,
                finished,
                left_behind: false,
            })
        })
        .collect();

    let stall = u64::try_from(VOLUME_STALL.as_millis()).unwrap_or(u64::MAX);
    loop {
        let now = millis_since(started);
        for walker in &mut walkers {
            if !walker.finished.load(Ordering::Relaxed)
                && now.saturating_sub(walker.beat.load(Ordering::Relaxed)) > stall
            {
                walker.left_behind = true;
            }
        }
        let walking: Vec<String> = walkers
            .iter()
            .filter(|walker| !walker.finished.load(Ordering::Relaxed) && !walker.left_behind)
            .map(|walker| walker.root.display().to_string())
            .collect();
        if walking.is_empty() {
            break;
        }
        reporter.emit(
            "volumes",
            found_before + hunt.claimed_count(),
            hunt.visited.load(Ordering::Relaxed),
            walking,
        );
        std::thread::sleep(PROGRESS_EVERY);
    }

    let claimed = hunt
        .claimed
        .lock()
        .map(|claimed| claimed.clone())
        .unwrap_or_default();
    Hunted {
        claimed: claimed
            .iter()
            .map(|(&index, path)| located(&hunt.pending[index], path, "folder"))
            .collect(),
        loose: hunt
            .loose
            .lock()
            .map(|loose| loose.clone())
            .unwrap_or_default(),
        unanswered: walkers
            .iter()
            .filter(|walker| walker.left_behind)
            .map(|walker| walker.root.display().to_string())
            .collect(),
    }
}

/// The files the walk kept by name, matched like a manual relocate in small
/// batches so a stop lands quickly.
fn resolve_loose(
    pending: &[CatalogFileTarget],
    loose: Vec<PathBuf>,
    reporter: &Reporter,
    found_before: usize,
) -> Vec<RelocateMatch> {
    let index = name_index(loose);
    let mut matches = Vec::new();
    for batch in pending.chunks(LOOSE_BATCH) {
        if cancelled() {
            break;
        }
        matches.extend(plan_relocation_in(batch, &index, None).matches);
        reporter.emit("checking", found_before + matches.len(), 0, Vec::new());
    }
    matches
}

async fn blocking_learned(
    found: &Found,
    pending: Vec<CatalogFileTarget>,
) -> Result<Vec<RelocateMatch>, String> {
    if pending.is_empty() || found.by_asset.is_empty() || cancelled() {
        return Ok(Vec::new());
    }
    let known = Found {
        by_asset: found.by_asset.clone(),
    };
    blocking(move || apply_learned(&known, &pending)).await
}

/// Propose where the missing photos among `asset_ids` are now. Read-only, one
/// search at a time, stopped by [`library_missing_locate_cancel`]; progress
/// goes out as `library-missing-locate-progress`.
#[tauri::command]
pub async fn library_missing_locate(
    app: tauri::AppHandle,
    asset_ids: Vec<String>,
    scope: LocateScope,
) -> Result<LocateReport, String> {
    let _running = Running::acquire()?;
    let ids = parse_asset_ids(&asset_ids)?;
    let store = Store::new(library_pool().await?);
    let mut reporter = Reporter {
        app,
        total: ids.len(),
    };
    // The catalog first: a photo it already holds as another photo needs no
    // disk at all, and searching for it would only find that photo's file.
    reporter.emit("quick", 0, 0, Vec::new());
    let twins = super::library_missing_twins::twins_of(&store, &ids, true).await?;
    let twinned: HashSet<Uuid> = twins.iter().map(|twin| twin.asset_id).collect();
    let checked = store
        .catalog_file_targets(&ids)
        .await
        .map_err(|error| error.to_string())?;
    let targets: Vec<CatalogFileTarget> = blocking(move || {
        let mut volumes = redlnx_catalog::availability::VolumeProbe::default();
        checked
            .into_iter()
            .filter(|target| {
                !twinned.contains(&target.asset_id) && volumes.is_missing(Path::new(&target.path))
            })
            .collect()
    })
    .await?;
    reporter.total = targets.len();
    let mut found = Found::default();
    let mut unanswered = Vec::new();

    match scope {
        LocateScope::Directory { path } => {
            reporter.emit("volumes", 0, 0, vec![path.clone()]);
            let registered: HashSet<String> = store
                .folder_tree_file_targets(&path)
                .await
                .map_err(|error| error.to_string())?
                .into_iter()
                .map(|row| row.path)
                .collect();
            let pending = targets.clone();
            let preview = blocking(move || {
                plan_relocation_in(
                    &pending,
                    &index_until_cancelled(Path::new(&path)),
                    Some(&registered),
                )
            })
            .await?;
            found.absorb(preview.matches);
        }
        LocateScope::Auto => {
            let roots = blocking(mounted_roots).await?;
            let (pending, cheap_roots) = (targets.clone(), roots.clone());
            found.absorb(blocking(move || remap(&pending, &cheap_roots)).await?);
            let learned = blocking_learned(&found, found.pending(&targets)).await?;
            found.absorb(learned);

            let pending = found.pending(&targets);
            if !pending.is_empty() && !cancelled() {
                reporter.emit("nearby", found.len(), 0, Vec::new());
                found.absorb(nearby(&store, pending, &roots).await?);
                let learned = blocking_learned(&found, found.pending(&targets)).await?;
                found.absorb(learned);
            }

            let pending = found.pending(&targets);
            if !pending.is_empty() && !cancelled() {
                let (walk_reporter, walk_roots, before) =
                    (reporter.clone(), search_roots(&roots), found.len());
                let hunted =
                    blocking(move || hunt_volumes(pending, walk_roots, &walk_reporter, before))
                        .await?;
                found.absorb(hunted.claimed);
                unanswered = hunted.unanswered;
                // A moved folder found by name teaches where its renamed
                // siblings went before any loose file is weighed.
                let learned = blocking_learned(&found, found.pending(&targets)).await?;
                found.absorb(learned);
                let pending = found.pending(&targets);
                if !pending.is_empty() && !cancelled() {
                    let (loose, loose_reporter, before) =
                        (hunted.loose, reporter.clone(), found.len());
                    found.absorb(
                        blocking(move || resolve_loose(&pending, loose, &loose_reporter, before))
                            .await?,
                    );
                }
            }
        }
    }
    let learned = blocking_learned(&found, found.pending(&targets)).await?;
    found.absorb(learned);
    let (mut preview, catalogued) = split_owned(&store, found.into_preview(&targets)).await?;
    preview
        .unmatched
        .extend(catalogued.iter().map(|matched| matched.old_path.clone()));
    Ok(LocateReport {
        preview,
        cancelled: cancelled(),
        unanswered,
        catalogued,
        twins,
    })
}

/// Stop the running search; it answers with what it found so far.
#[tauri::command]
pub fn library_missing_locate_cancel() {
    locate_control().request_cancel();
}

/// Repoint the photos onto the files the photographer accepted from
/// [`library_missing_locate`]. Every pick is checked again on disk: a file
/// that vanished or changed since the preview is skipped, not trusted.
#[tauri::command]
pub async fn library_relocate_apply_located(
    picks: Vec<LocatedPick>,
) -> Result<CatalogMutationReport, String> {
    let ids = parse_asset_ids(
        &picks
            .iter()
            .map(|pick| pick.asset_id.clone())
            .collect::<Vec<_>>(),
    )?;
    let store = Store::new(library_pool().await?);
    let targets = store
        .catalog_file_targets(&ids)
        .await
        .map_err(|error| error.to_string())?;
    let by_asset: HashMap<Uuid, &CatalogFileTarget> = targets
        .iter()
        .map(|target| (target.asset_id, target))
        .collect();
    let mut preview = RelocatePreview {
        matches: Vec::new(),
        unmatched: Vec::new(),
    };
    for (pick, id) in picks.iter().zip(&ids) {
        let Some(target) = by_asset.get(id) else {
            continue;
        };
        let path = PathBuf::from(&pick.new_path);
        if corroborates(target, &path) {
            preview.matches.push(located(target, &path, "located"));
        } else {
            preview.unmatched.push(target.path.clone());
        }
    }
    let preview = exclude_owned(&store, preview).await?;
    apply_relocation(targets, preview).await
}
