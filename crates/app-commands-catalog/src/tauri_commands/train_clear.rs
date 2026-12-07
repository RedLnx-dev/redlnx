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

//! What is picked for Train, and unticking all of it as an operation that can
//! be undone.
//!
//! The picked sources are read from the catalog's flags, not from a sidebar:
//! a folder with no photo of its own is flagged in `train_folder` yet absent
//! from every folder listing. A clear first writes the cleared sources to a
//! journal beside the catalog (one JSON file per clear); Recent operations
//! lists it, and its undo ticks them back.

use redlnx_catalog::{Store, TrainFlagRow};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use uuid::Uuid;

use super::library::library_pool;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrainClearJournal {
    pub op_id: Uuid,
    pub ts: String,
    pub sources: Vec<TrainFlagRow>,
    pub restored: bool,
}

fn journal_dir() -> PathBuf {
    redlnx_app::catalog_dir::dir().join("train-clears")
}

fn journal_path(op_id: Uuid) -> PathBuf {
    journal_dir().join(format!("{op_id}.json"))
}

fn write_journal(journal: &TrainClearJournal) -> Result<(), String> {
    std::fs::create_dir_all(journal_dir()).map_err(|error| error.to_string())?;
    let bytes = serde_json::to_vec_pretty(journal).map_err(|error| error.to_string())?;
    std::fs::write(journal_path(journal.op_id), bytes).map_err(|error| error.to_string())
}

pub(super) fn read_journal(op_id: Uuid) -> Result<TrainClearJournal, String> {
    let bytes = std::fs::read(journal_path(op_id))
        .map_err(|_| "this clear is no longer recorded".to_string())?;
    serde_json::from_slice(&bytes).map_err(|error| error.to_string())
}

/// The recorded clears, newest first, at most `cap`. An unreadable file is
/// skipped: one damaged journal must not hide the others.
pub(super) fn recent_clears(cap: usize) -> Vec<TrainClearJournal> {
    let Ok(entries) = std::fs::read_dir(journal_dir()) else {
        return Vec::new();
    };
    let mut journals: Vec<TrainClearJournal> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
        .filter_map(|entry| std::fs::read(entry.path()).ok())
        .filter_map(|bytes| serde_json::from_slice(&bytes).ok())
        .collect();
    journals.sort_by(|left, right| right.ts.cmp(&left.ts));
    journals.truncate(cap);
    journals
}

async fn set_included(sources: &[TrainFlagRow], included: bool) -> Result<(), String> {
    for source in sources {
        super::train_sources::library_train_include_set(
            source.kind.clone(),
            source.key.clone(),
            included,
        )
        .await?;
    }
    Ok(())
}

/// Every source ticked for Train, by identity and name, without counting.
#[tauri::command]
pub async fn library_train_flags() -> Result<Vec<TrainFlagRow>, String> {
    Store::new(library_pool().await?)
        .list_train_flags()
        .await
        .map_err(|error| error.to_string())
}

/// Unticks every source picked for Train and records them; answers the
/// operation's id in Recent operations (`trainClear:<uuid>`).
#[tauri::command]
pub async fn library_train_clear() -> Result<String, String> {
    let sources = library_train_flags().await?;
    if sources.is_empty() {
        return Err("nothing is picked for training".to_string());
    }
    let journal = TrainClearJournal {
        op_id: Uuid::new_v4(),
        ts: chrono::Utc::now().to_rfc3339(),
        sources,
        restored: false,
    };
    // The journal goes first: a clear that stops halfway can still be undone.
    write_journal(&journal)?;
    set_included(&journal.sources, false).await?;
    Ok(format!("trainClear:{}", journal.op_id))
}

/// Ticks a recorded clear's sources back, once.
pub(super) async fn undo_clear(op_id: Uuid) -> Result<(), String> {
    let mut journal = read_journal(op_id)?;
    set_included(&journal.sources, true).await?;
    journal.restored = true;
    write_journal(&journal)
}
