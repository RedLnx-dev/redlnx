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

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

use crate::error::Result;
use crate::store::{FolderCount, Store};

/// The relocation statement, on the caller's transaction: the other
/// path-holders a move repoints ([`crate::fileops_repoint`]) must land with it.
pub(crate) async fn relocate_files(
    tx: &mut PgConnection,
    relocations: &[CatalogRelocation],
) -> Result<u64> {
    // One statement updates a row once: a file relocated twice takes its
    // last relocation.
    let mut seen = std::collections::HashSet::new();
    let last: Vec<&CatalogRelocation> = relocations
        .iter()
        .rev()
        .filter(|relocation| seen.insert(relocation.file_id))
        .collect();
    let file_ids: Vec<Uuid> = last.iter().map(|relocation| relocation.file_id).collect();
    let paths: Vec<String> = last
        .iter()
        .map(|relocation| crate::path_text::canonical_path_text(&relocation.path))
        .collect();
    let bytes: Vec<Option<i64>> = last.iter().map(|relocation| relocation.bytes).collect();
    let mtimes: Vec<Option<DateTime<Utc>>> =
        last.iter().map(|relocation| relocation.mtime).collect();
    let updated = sqlx::query(
        "UPDATE file f SET path = r.path, bytes = r.bytes, mtime = r.mtime \
         FROM unnest($1::uuid[], $2::text[], $3::bigint[], $4::timestamptz[]) \
             AS r(id, path, bytes, mtime) \
         WHERE f.id = r.id",
    )
    .bind(&file_ids)
    .bind(&paths)
    .bind(&bytes)
    .bind(&mtimes)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    // A file the catalog now points somewhere else is no longer the missing
    // one the last check recorded.
    sqlx::query("DELETE FROM file_missing WHERE file_id = ANY($1)")
        .bind(&file_ids)
        .execute(&mut *tx)
        .await?;
    Ok(updated)
}

/// Where a volume named by [`availability_volume`] is mounted.
pub fn volume_root(volume: &str) -> PathBuf {
    #[cfg(windows)]
    {
        if volume.starts_with(r"\\") {
            return PathBuf::from(volume);
        }
        PathBuf::from(format!(r"{volume}\"))
    }
    #[cfg(not(windows))]
    {
        if volume.starts_with('/') {
            return PathBuf::from(volume);
        }
        PathBuf::from("/")
    }
}

/// The volume a registered path lives on, for availability. Windows keeps the
/// drive or UNC prefix. On macOS/Linux a removable disk is a directory under a
/// mount parent (`/Volumes/X`, `/media/<user>/X`, `/run/media/<user>/X`,
/// `/mnt/X`): naming that directory lets an unplugged disk read as offline
/// instead of its photos as missing.
pub fn availability_volume(path: &Path) -> String {
    #[cfg(windows)]
    {
        crate::dedup::volume_key(path)
    }
    #[cfg(not(windows))]
    {
        let parts: Vec<String> = path
            .components()
            .filter_map(|part| match part {
                std::path::Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
                _ => None,
            })
            .collect();
        let depth = match (
            parts.first().map(String::as_str),
            parts.get(1).map(String::as_str),
        ) {
            (Some("Volumes" | "mnt"), _) => 2,
            (Some("media"), _) => 3,
            (Some("run"), Some("media")) => 4,
            _ => 0,
        };
        if depth > 0 && parts.len() > depth {
            return format!("/{}", parts[..depth].join("/"));
        }
        "/".to_string()
    }
}

/// Photos per volume, from the photo count of each folder.
pub fn photos_per_volume(folders: &[FolderCount]) -> BTreeMap<String, i64> {
    let mut counts = BTreeMap::new();
    for folder in folders {
        // The volume of what the folder holds: a folder that is the root of a
        // disk would name the boot volume.
        let volume = availability_volume(&Path::new(&folder.dir).join("_"));
        *counts.entry(volume).or_default() += folder.count;
    }
    counts
}

/// How a volume answered: mounted, not mounted, or silent past the budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VolumeState {
    Online,
    Offline,
    Unreachable,
}

/// How long a volume root may take to answer before it counts as unreachable
/// (a powered-down NAS answers a stat in tens of seconds, or never).
pub const VOLUME_PROBE_TIMEOUT: Duration = Duration::from_secs(3);

/// Probe one volume root under [`VOLUME_PROBE_TIMEOUT`].
///
/// The stat runs on a detached thread and only the ANSWER is waited for: on
/// timeout the thread is left to finish on its own. It holds no lock, and a
/// [`VolumeProbe`] asks each volume once.
pub fn probe_volume(volume: &str) -> VolumeState {
    let (sender, receiver) = mpsc::channel();
    let root = volume_root(volume);
    std::thread::Builder::new()
        .name("volume-probe".to_string())
        .spawn(move || {
            let _ = sender.send(root.try_exists().unwrap_or(false));
        })
        .ok();
    match receiver.recv_timeout(VOLUME_PROBE_TIMEOUT) {
        Ok(true) => VolumeState::Online,
        Ok(false) => VolumeState::Offline,
        Err(_) => VolumeState::Unreachable,
    }
}

/// Volume answers for one pass, each volume asked once: every path check of
/// the pass goes through here, so a path on a silent or unplugged volume is
/// never stat'ed at all.
#[derive(Debug, Default)]
pub struct VolumeProbe {
    states: HashMap<String, VolumeState>,
}

impl VolumeProbe {
    pub fn state_of(&mut self, path: &Path) -> VolumeState {
        *self
            .states
            .entry(availability_volume(path))
            .or_insert_with_key(|volume| probe_volume(volume))
    }

    /// Gone from a volume that is there: missing, not unplugged or silent.
    pub fn is_missing(&mut self, path: &Path) -> bool {
        self.state_of(path) == VolumeState::Online && !path.try_exists().unwrap_or(true)
    }

    /// There, on a volume that answers.
    pub fn is_live(&mut self, path: &Path) -> bool {
        self.state_of(path) == VolumeState::Online && path.try_exists().unwrap_or(false)
    }
}

/// Windows and default macOS volumes ignore case in names; Linux does not.
pub fn same_file_name(a: &str, b: &str) -> bool {
    if cfg!(any(windows, target_os = "macos")) {
        a.to_lowercase() == b.to_lowercase()
    } else {
        a == b
    }
}

/// Whether two capture instants are the same moment. The catalog may hold the
/// instant in the zone the lrcat catalog recorded while a file's EXIF has only the wall
/// clock: a whole zone shift (quarter hours, at most 14 h) is still the same
/// moment.
pub fn same_capture(catalog: DateTime<Utc>, file: DateTime<Utc>) -> bool {
    let shift = (catalog - file).num_seconds().abs();
    shift % 900 == 0 && shift <= 14 * 3600
}

#[derive(Debug, Clone, FromRow)]
pub struct CatalogFileTarget {
    pub asset_id: Uuid,
    pub file_id: Uuid,
    pub path: String,
    pub content_fingerprint: Option<Vec<u8>>,
    pub bytes: Option<i64>,
    /// The capture instant as the file's EXIF states it: the imported one, not
    /// a correction applied since. Only [`Store::catalog_file_targets`] reads
    /// it; a relocate uses it to tell two shoots' `DSCF0001.jpg` apart.
    #[sqlx(default)]
    pub capture_ts: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone)]
pub struct CatalogRelocation {
    pub file_id: Uuid,
    pub path: String,
    pub bytes: Option<i64>,
    pub mtime: Option<DateTime<Utc>>,
}

/// One registered primary file, path only: the input of the catalog-wide
/// availability probe, fetched for every asset, so leaner than
/// [`CatalogFileTarget`].
#[derive(Debug, Clone, FromRow)]
pub struct CatalogFilePath {
    pub asset_id: Uuid,
    pub file_id: Uuid,
    pub path: String,
}

impl Store {
    /// Every asset's primary file path, for the catalog-wide missing check
    /// ([`Self::catalog_file_targets`] takes explicit ids).
    pub async fn catalog_file_paths(&self) -> Result<Vec<CatalogFilePath>> {
        let rows = sqlx::query_as(
            "SELECT a.id AS asset_id, f.id AS file_id, f.path \
             FROM asset a JOIN file f ON f.id = a.primary_file_id",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    pub async fn catalog_file_targets(&self, asset_ids: &[Uuid]) -> Result<Vec<CatalogFileTarget>> {
        let rows = sqlx::query_as(
            "SELECT a.id AS asset_id, f.id AS file_id, f.path, \
                    f.content_fingerprint, f.bytes, \
                    COALESCE(c.original_capture_ts, a.capture_ts) AS capture_ts \
             FROM asset a JOIN file f ON f.id = a.primary_file_id \
             LEFT JOIN capture_time_correction c ON c.asset_id = a.id \
             WHERE a.id = ANY($1) ORDER BY a.id",
        )
        .bind(asset_ids)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    /// The same rows addressed by path, for a restore that re-registered files
    /// and needs their new assets.
    pub async fn file_targets_for_paths(&self, paths: &[String]) -> Result<Vec<CatalogFileTarget>> {
        let canonical: Vec<String> = paths
            .iter()
            .map(|path| crate::path_text::canonical_path_text(path))
            .collect();
        let rows = sqlx::query_as(
            "SELECT a.id AS asset_id, f.id AS file_id, f.path, \
                    f.content_fingerprint, f.bytes \
             FROM asset a JOIN file f ON f.id = a.primary_file_id \
             WHERE f.path = ANY($1) ORDER BY f.path",
        )
        .bind(&canonical)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    /// The same rows for every photo directly in `dir` (not nested folders):
    /// the folder selection a file operation plans over.
    pub async fn folder_file_targets(&self, dir: &str) -> Result<Vec<CatalogFileTarget>> {
        let rows = sqlx::query_as(
            "SELECT a.id AS asset_id, f.id AS file_id, f.path, \
                    f.content_fingerprint, f.bytes \
             FROM asset a JOIN file f ON f.id = a.primary_file_id \
             WHERE regexp_replace(f.path, '[/\\\\][^/\\\\]*$', '') = $1 \
             ORDER BY f.path",
        )
        .bind(crate::path_text::canonical_path_text(dir))
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    /// Primary photo rows anywhere below a folder. Folder-level operations use
    /// this only for reporting; the filesystem tree itself, including unknown
    /// files and empty directories, is carried independently.
    pub async fn folder_tree_file_targets(&self, dir: &str) -> Result<Vec<CatalogFileTarget>> {
        let dir = crate::path_text::canonical_path_text(dir);
        let prefix = format!("{}/", dir.trim_end_matches('/'));
        let rows = sqlx::query_as(
            "SELECT a.id AS asset_id, f.id AS file_id, f.path, \
                    f.content_fingerprint, f.bytes \
             FROM asset a JOIN file f ON f.id = a.primary_file_id \
             WHERE f.path = $1 OR left(f.path, char_length($2)) = $2 \
             ORDER BY f.path",
        )
        .bind(&dir)
        .bind(&prefix)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    pub async fn relocate_catalog_files(&self, relocations: &[CatalogRelocation]) -> Result<u64> {
        let mut tx = self.pool.begin().await?;
        let updated = relocate_files(&mut tx, relocations).await?;
        tx.commit().await?;
        Ok(updated)
    }

    /// Drop the photos from the catalog and leave their files alone. Each file
    /// is remembered with its size and time (`removed_file`, migration 0066):
    /// a watched folder that still holds it does not take it back.
    pub async fn remove_catalog_assets(&self, asset_ids: &[Uuid]) -> Result<u64> {
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "INSERT INTO removed_file (path, bytes, mtime) \
             SELECT DISTINCT ON (path) path, bytes, mtime FROM file WHERE asset_id = ANY($1) \
             ON CONFLICT (path) DO UPDATE SET bytes = EXCLUDED.bytes, mtime = EXCLUDED.mtime",
        )
        .bind(asset_ids)
        .execute(&mut *tx)
        .await?;
        let result = sqlx::query("DELETE FROM asset WHERE id = ANY($1)")
            .bind(asset_ids)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(result.rows_affected())
    }
}
