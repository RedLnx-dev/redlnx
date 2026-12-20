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

//! Persistent WebP preview store: one managed root, uuid fanout, presence on
//! disk is the state (no table). Two tiers per asset: a permanent grid thumb
//! (`t360`) generated at ingest, and a large viewer preview (`plarge`) under an
//! LRU cap. Purged files regenerate.
//!
//! LRU touches mtime on serve (atime is unreliable on Windows). The root is
//! always a parameter, never a global.
//!
//! Sizing the large tier takes a full walk, one directory enumeration per
//! asset, so eviction does not run per write: [`enforce_lru_amortized`] keeps
//! the last measured size plus the bytes written since and walks only when
//! that sum can exceed the cap, at most one walk per root at a time. See
//! [`SWEEP_SLACK_DIVISOR`] for the cost.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::SystemTime;

use image::DynamicImage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    Thumb,
    Large,
    /// A face's square crop, by its detection's id, in a store of its own
    /// (the people's lists): never mixed with an asset's two tiers.
    Face,
}

impl Tier {
    /// What a stored file's name ends with; the asset id is everything before
    /// it.
    fn file_suffix(self) -> &'static str {
        match self {
            Tier::Thumb => "-t360.webp",
            Tier::Large => "-plarge.webp",
            Tier::Face => "-face.webp",
        }
    }
}

const TIERS: [Tier; 2] = [Tier::Thumb, Tier::Large];

/// `<root>/ab/cd/<id>-<tier>.webp`, fanout from the last two hex pairs of the
/// asset uuid. Not the head: uuid v7 starts with a timestamp, and a head
/// fanout put 231 057 files of a real store in one leaf.
pub fn tier_path(root: &Path, id: &str, tier: Tier) -> PathBuf {
    let (a, b) = fanout_dirs(id);
    root.join(a)
        .join(b)
        .join(format!("{id}{}", tier.file_suffix()))
}

/// The two directory levels: the id's last four hex digits, left-padded when it
/// carries fewer (an id is not required to be a uuid).
fn fanout_dirs(id: &str) -> (String, String) {
    let mut tail: Vec<char> = id
        .chars()
        .filter(char::is_ascii_hexdigit)
        .rev()
        .take(4)
        .collect();
    while tail.len() < 4 {
        tail.push('0');
    }
    tail.reverse();
    (tail[0..2].iter().collect(), tail[2..4].iter().collect())
}

/// The tier's file, when it is on disk. Every read goes through this.
pub fn stored_path(root: &Path, id: &str, tier: Tier) -> Option<PathBuf> {
    let path = tier_path(root, id, tier);
    path.is_file().then_some(path)
}

pub fn has(root: &Path, id: &str, tier: Tier) -> bool {
    stored_path(root, id, tier).is_some()
}

/// Encode a `DynamicImage` to lossy WebP and write it atomically (tmp + rename)
/// at the tier path, creating the fanout dirs. Returns the written path.
pub fn write_webp(
    root: &Path,
    id: &str,
    tier: Tier,
    image: &DynamicImage,
    quality: f32,
) -> std::io::Result<PathBuf> {
    write_encoded(root, id, tier, &encode_webp(image, quality)?)
}

/// A `DynamicImage` as lossy WebP, the store's encoding.
pub fn encode_webp(image: &DynamicImage, quality: f32) -> std::io::Result<Vec<u8>> {
    // WebP accepts RGB8/RGBA8 only. Quantize at the cache boundary without
    // altering full-resolution source/develop buffers or copying 8-bit previews.
    let image = if matches!(
        image,
        DynamicImage::ImageRgb8(_) | DynamicImage::ImageRgba8(_)
    ) {
        std::borrow::Cow::Borrowed(image)
    } else {
        std::borrow::Cow::Owned(DynamicImage::ImageRgba8(image.to_rgba8()))
    };
    let encoder = webp::Encoder::from_image(&image)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error.to_string()))?;
    Ok(encoder.encode(quality).to_vec())
}

/// Write encoded WebP bytes atomically (tmp + rename) at the tier path,
/// creating the fanout dirs. Returns the written path.
pub fn write_encoded(
    root: &Path,
    id: &str,
    tier: Tier,
    encoded: &[u8],
) -> std::io::Result<PathBuf> {
    let path = tier_path(root, id, tier);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // Unique per writer: the background pass, an on-demand backfill and a
    // develop publish can write the same asset at once, and a shared tmp name
    // would interleave their bytes before the rename.
    static WRITE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = WRITE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = path.with_extension(format!("webp.{}-{seq}.tmp", std::process::id()));
    std::fs::write(&tmp, encoded)?;
    if let Err(error) = std::fs::rename(&tmp, &path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(error);
    }
    Ok(path)
}

/// Read the tier's bytes if present. `touch` refreshes the mtime first (the LRU
/// serve signal) — pass `true` only for the LRU-capped large tier.
pub fn read_bytes(root: &Path, id: &str, tier: Tier, touch_on_serve: bool) -> Option<Vec<u8>> {
    let path = stored_path(root, id, tier)?;
    if touch_on_serve {
        touch(&path);
    }
    std::fs::read(&path).ok()
}

/// Remove the thumb and large tiers of one id, if present on disk.
pub fn remove(root: &Path, id: &str) {
    for tier in TIERS {
        let path = tier_path(root, id, tier);
        let _ = std::fs::remove_file(path);
    }
}

/// Copy any stored thumb/large tiers of `from_id` to `to_id` atomically.
pub fn copy_tiers(root: &Path, from_id: &str, to_id: &str) {
    for tier in TIERS {
        if let Some(bytes) = read_bytes(root, from_id, tier, false) {
            let _ = write_encoded(root, to_id, tier, &bytes);
        }
    }
}

fn touch(path: &Path) {
    if let Ok(file) = std::fs::OpenOptions::new().write(true).open(path) {
        let _ = file.set_modified(SystemTime::now());
    }
}

fn walk_files(root: &Path) -> impl Iterator<Item = PathBuf> {
    walkdir::WalkDir::new(root)
        .into_iter()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_type().is_file())
        .map(|entry| entry.into_path())
}

fn tier_files(root: &Path, tier: Tier) -> Vec<PathBuf> {
    let needle = tier.file_suffix();
    walk_files(root)
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .map(|name| name.ends_with(needle))
                .unwrap_or(false)
        })
        .collect()
}

/// The ids that hold `tier` under `root`.
pub fn tier_ids(root: &Path, tier: Tier) -> Vec<String> {
    tier_files(root, tier)
        .iter()
        .filter_map(|path| {
            let name = path.file_name()?.to_str()?;
            Some(name.strip_suffix(tier.file_suffix())?.to_string())
        })
        .collect()
}

/// On-disk bytes of the thumb, large and face tiers from one walk of `root`
/// and what lies under it. On Windows the walk's entries carry the sizes: no
/// stat per file.
pub fn tier_sizes(root: &Path) -> (u64, u64, u64) {
    let (mut thumb, mut large, mut face) = (0, 0, 0);
    for entry in walkdir::WalkDir::new(root)
        .into_iter()
        .filter_map(|entry| entry.ok())
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let Some(name) = entry.file_name().to_str() else {
            continue;
        };
        let total = if name.ends_with(Tier::Thumb.file_suffix()) {
            &mut thumb
        } else if name.ends_with(Tier::Large.file_suffix()) {
            &mut large
        } else if name.ends_with(Tier::Face.file_suffix()) {
            &mut face
        } else {
            continue;
        };
        *total += entry.metadata().map(|meta| meta.len()).unwrap_or(0);
    }
    (thumb, large, face)
}

/// Delete one tier (or both when `None`). Returns how many files were removed.
pub fn purge(root: &Path, tier: Option<Tier>) -> u64 {
    let tiers: &[Tier] = match tier {
        Some(Tier::Thumb) => &[Tier::Thumb],
        Some(Tier::Large) => &[Tier::Large],
        Some(Tier::Face) => &[Tier::Face],
        None => &TIERS,
    };
    let mut removed = 0;
    for tier in tiers {
        for path in tier_files(root, *tier) {
            if std::fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        }
    }
    removed
}

/// [`purge`], sparing the files of the asset ids in `keep`.
pub fn purge_except(
    root: &Path,
    tier: Option<Tier>,
    keep: &std::collections::HashSet<String>,
) -> u64 {
    let tiers: &[Tier] = match tier {
        Some(Tier::Thumb) => &[Tier::Thumb],
        Some(Tier::Large) => &[Tier::Large],
        Some(Tier::Face) => &[Tier::Face],
        None => &TIERS,
    };
    let mut removed = 0;
    for tier in tiers {
        for path in tier_files(root, *tier) {
            let kept = path
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| name.strip_suffix(tier.file_suffix()))
                .is_some_and(|id| keep.contains(id));
            if !kept && std::fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        }
    }
    removed
}

/// Fraction of the cap (one over this) that may be written between two sweeps
/// while the store size is unknown. Cost: the tier can sit up to `cap/64` over
/// the cap, and a store already over cap at boot (cap lowered in Settings)
/// stays over until that much new data is written. Without it every cache-miss
/// viewer open would walk the whole store.
const SWEEP_SLACK_DIVISOR: u64 = 64;

/// Per-root sweep accounting kept across calls in place of re-walking. Keyed
/// by root, so the root stays a parameter.
#[derive(Default)]
struct SweepState {
    /// Large-tier bytes as of the last completed sweep; `None` until one ran.
    /// Deletions that bypass the sweep ([`purge`], [`remove`])
    /// leave it too high, never too low: at worst one corrective walk. Only
    /// [`write_webp`] grows the tier, called only by `backfill_store`.
    measured: Option<u64>,
    /// Large-tier bytes written since that measurement.
    debt: u64,
    /// A sweep is walking now; at most one per root.
    sweeping: bool,
}

fn sweep_states() -> MutexGuard<'static, HashMap<PathBuf, SweepState>> {
    static STATES: OnceLock<Mutex<HashMap<PathBuf, SweepState>>> = OnceLock::new();
    STATES
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Clears the in-flight flag even if the sweep unwinds — a leaked flag would
/// disable eviction for the rest of the process.
struct SweepClaim<'a> {
    root: &'a Path,
    claimed_debt: u64,
}

impl Drop for SweepClaim<'_> {
    fn drop(&mut self) {
        let mut states = sweep_states();
        let state = states.entry(self.root.to_path_buf()).or_default();
        state.sweeping = false;
        // Only the debt this claim measured is settled: bytes written by
        // another thread while the walk ran are still owed to the next sweep.
        state.debt = state.debt.saturating_sub(self.claimed_debt);
    }
}

/// Account `written_bytes` of freshly written large-tier data and sweep only if
/// the tier can now be over `cap_bytes`. The entry point for write paths; no-op
/// when `cap_bytes` is 0 (uncapped).
pub fn enforce_lru_amortized(root: &Path, cap_bytes: u64, written_bytes: u64) {
    if cap_bytes == 0 {
        return;
    }
    let slack = (cap_bytes / SWEEP_SLACK_DIVISOR).max(1);
    let claimed_debt = {
        let mut states = sweep_states();
        let state = states.entry(root.to_path_buf()).or_default();
        state.debt = state.debt.saturating_add(written_bytes);
        let worth_walking = match state.measured {
            Some(measured) => measured.saturating_add(state.debt) > cap_bytes,
            None => state.debt >= slack,
        };
        if !worth_walking || state.sweeping {
            return;
        }
        state.sweeping = true;
        state.debt
    };

    let claim = SweepClaim { root, claimed_debt };
    let measured = sweep(root, cap_bytes);
    sweep_states()
        .entry(root.to_path_buf())
        .or_default()
        .measured = Some(measured);
    drop(claim);
}

/// Walk the large tier, evict oldest-mtime first until under `cap_bytes`, and
/// return the bytes left behind.
fn sweep(root: &Path, cap_bytes: u64) -> u64 {
    let mut files: Vec<(PathBuf, u64, SystemTime)> = tier_files(root, Tier::Large)
        .into_iter()
        .filter_map(|path| {
            let meta = std::fs::metadata(&path).ok()?;
            let modified = meta.modified().ok()?;
            Some((path, meta.len(), modified))
        })
        .collect();
    let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
    if total <= cap_bytes {
        return total;
    }
    files.sort_by_key(|(_, _, modified)| *modified);
    for (path, size, _) in files {
        if total <= cap_bytes {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(size);
        }
    }
    total
}

#[cfg(test)]
#[path = "preview_store_tests.rs"]
mod tests;
