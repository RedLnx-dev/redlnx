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

//! Resume state of one import job: every item's outcome, so a job stopped by a
//! pause, a crash or a closed window restarts against what reached the catalog.
//!
//! Per-item outcomes append one line to a sidecar journal, replayed on read;
//! the manifest is rewritten whole only at job boundaries. Rewriting it per
//! item is quadratic in bytes: 1761 items cost 1.1 GB, the journal 1.3 MB.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::library_import::ImportMode;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(super) enum ImportItemState {
    Pending,
    Registered,
    Skipped,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ImportManifestItem {
    #[serde(default)]
    pub(super) grading: redlnx_app::import_grading::ImportGrading,
    #[serde(default)]
    pub(super) source_removed: bool,
    #[serde(default)]
    pub(super) collaterals: Vec<super::import_transfer::ImportCollateral>,
    pub(super) source: String,
    pub(super) target: String,
    #[serde(default)]
    pub(super) fingerprint: Option<String>,
    pub(super) bytes: u64,
    pub(super) existing_asset_id: Option<Uuid>,
    pub(super) state: ImportItemState,
    pub(super) error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ImportManifest {
    pub(super) id: Uuid,
    pub(super) mode: ImportMode,
    #[serde(default)]
    pub(super) source_disposal: redlnx_catalog::SourceDisposal,
    pub(super) collection_id: Option<Uuid>,
    pub(super) skip_duplicates: bool,
    pub(super) items: Vec<ImportManifestItem>,
    pub(super) completed: bool,
    /// The RedLnx work the imported folders carry, adopted at the end.
    #[serde(default)]
    pub(super) work: super::import_work::ImportWorkPlan,
}

/// The fields the worker mutates per item. An entry states them in full, so a
/// replay in order leaves each item on the last entry written for it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImportJournalEntry {
    index: usize,
    #[serde(default)]
    source_removed: bool,
    #[serde(default)]
    collaterals: Vec<super::import_transfer::ImportCollateral>,
    state: ImportItemState,
    bytes: u64,
    fingerprint: Option<String>,
    error: Option<String>,
}

fn manifest_dir() -> PathBuf {
    redlnx_app::catalog_dir::import_jobs_dir()
}

fn manifest_path(dir: &Path, id: Uuid) -> PathBuf {
    dir.join(format!("{id}.json"))
}

fn journal_path(dir: &Path, id: Uuid) -> PathBuf {
    dir.join(format!("{id}.jsonl"))
}

/// The newest job with photos it never reached (a pause, a quit mid-run).
/// A photo that failed stays pending with its error and does not count: that
/// job ended, it did not stop.
pub(super) fn newest_unfinished() -> Option<ImportManifest> {
    newest_unfinished_in(&manifest_dir())
}

fn newest_unfinished_in(dir: &Path) -> Option<ImportManifest> {
    let mut jobs: Vec<(std::time::SystemTime, Uuid)> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if path.extension()?.to_str()? != "json" {
                return None;
            }
            let id = path.file_stem()?.to_str()?.parse().ok()?;
            Some((entry.metadata().ok()?.modified().ok()?, id))
        })
        .collect();
    jobs.sort_by_key(|job| std::cmp::Reverse(job.0));
    jobs.into_iter()
        .filter_map(|(_, id)| read_manifest_from_dir(id, dir).ok())
        .find(|manifest| {
            !manifest.completed
                && manifest
                    .items
                    .iter()
                    .any(|item| item.state == ImportItemState::Pending && item.error.is_none())
        })
}

pub(super) fn write_manifest(manifest: &ImportManifest) -> Result<(), String> {
    write_manifest_to_dir(manifest, &manifest_dir())
}

/// Write the whole state and drop the journal it now contains. In this order:
/// a crash in between replays entries the manifest already holds, which lands
/// on the same values, while the reverse order would lose them.
pub(super) fn write_manifest_to_dir(manifest: &ImportManifest, dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|error| format!("import manifest: {error}"))?;
    let bytes = serde_json::to_vec(manifest).map_err(|error| error.to_string())?;
    redlnx_common::canonical_io::atomic_write_canonical(&manifest_path(dir, manifest.id), &bytes)
        .map_err(|error| format!("import manifest: {error}"))?;
    let _ = std::fs::remove_file(journal_path(dir, manifest.id));
    Ok(())
}

pub(super) fn record_item(manifest: &ImportManifest, index: usize) -> Result<(), String> {
    record_item_in_dir(manifest, index, &manifest_dir())
}

/// Group commit: the outcomes of `indices` reach the journal under ONE fsync.
pub(super) fn record_items(manifest: &ImportManifest, indices: &[usize]) -> Result<(), String> {
    record_items_in_dir(manifest, indices, &manifest_dir())
}

/// Persist ONE item's outcome. The append is fsync'd: resume needs the item
/// durable, not the manifest complete.
pub(super) fn record_item_in_dir(
    manifest: &ImportManifest,
    index: usize,
    dir: &Path,
) -> Result<(), String> {
    record_items_in_dir(manifest, &[index], dir)
}

/// Entries are appended in `indices` order, so a replay leaves an item named
/// twice on its last entry.
fn record_items_in_dir(
    manifest: &ImportManifest,
    indices: &[usize],
    dir: &Path,
) -> Result<(), String> {
    if indices.is_empty() {
        return Ok(());
    }
    let mut lines = Vec::new();
    for &index in indices {
        let item = manifest
            .items
            .get(index)
            .ok_or_else(|| "import journal: item out of range".to_string())?;
        serde_json::to_writer(
            &mut lines,
            &ImportJournalEntry {
                index,
                source_removed: item.source_removed,
                collaterals: item.collaterals.clone(),
                state: item.state,
                bytes: item.bytes,
                fingerprint: item.fingerprint.clone(),
                error: item.error.clone(),
            },
        )
        .map_err(|error| error.to_string())?;
        lines.push(b'\n');
    }
    std::fs::create_dir_all(dir).map_err(|error| format!("import journal: {error}"))?;
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(journal_path(dir, manifest.id))
        .map_err(|error| format!("import journal: {error}"))?;
    file.write_all(&lines)
        .map_err(|error| format!("import journal: {error}"))?;
    file.sync_data()
        .map_err(|error| format!("import journal: {error}"))
}

pub(super) fn read_manifest(id: Uuid) -> Result<ImportManifest, String> {
    read_manifest_from_dir(id, &manifest_dir())
}

pub(super) fn read_manifest_from_dir(id: Uuid, dir: &Path) -> Result<ImportManifest, String> {
    let bytes = std::fs::read(manifest_path(dir, id)).map_err(|error| error.to_string())?;
    let mut manifest: ImportManifest =
        serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
    replay_journal(&mut manifest, dir);
    Ok(manifest)
}

fn replay_journal(manifest: &mut ImportManifest, dir: &Path) {
    let Ok(bytes) = std::fs::read(journal_path(dir, manifest.id)) else {
        return;
    };
    for line in bytes.split(|byte| *byte == b'\n') {
        if line.is_empty() {
            continue;
        }
        // Only the last append can be torn, so an unparsable line ends the
        // replay; skipping it would apply outcomes recorded before it out of
        // order with the one it truncates.
        let Ok(entry) = serde_json::from_slice::<ImportJournalEntry>(line) else {
            return;
        };
        let Some(item) = manifest.items.get_mut(entry.index) else {
            continue;
        };
        item.state = entry.state;
        item.source_removed = entry.source_removed;
        item.collaterals = entry.collaterals;
        item.bytes = entry.bytes;
        item.fingerprint = entry.fingerprint;
        item.error = entry.error;
    }
}
