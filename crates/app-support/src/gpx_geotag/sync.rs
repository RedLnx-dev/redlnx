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

//! The XMP sidecars follow the catalog. One worker brings every queued
//! sidecar level with its journal row (GPS written, or reverted after an
//! undo) as a background Governor job, a chunk at a time: the bytes each
//! sidecar holds are journaled for the whole chunk in one durable transaction
//! before any of them is replaced, then the chunk is published and marked.
//! Whatever an interruption leaves queued, the next pass finishes.
use super::{AUTHORING, content, hash, read_sidecar};
use crate::governor::{JobKind, governor};
use redlnx_catalog::{
    PgPool, Store,
    geotag::{GeotagPrior, GeotagSidecar, GpsProjection},
};
use redlnx_common::canonical_io::{
    CanonicalWriteGuard, atomic_write_canonical, lock_canonical_path, was_published,
};
use redlnx_xmp::xmp_writer::gps::{remove_gps, replace_gps};
use serde::Serialize;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
};

/// Sidecars per pair of transactions: bounds how long a new geotag or an
/// undo waits for the worker, and the prior bytes held at once.
const CHUNK: usize = 32;

type Key = (String, String);

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncProgress {
    pub done: usize,
    pub total: usize,
    pub failed: usize,
    /// The first failure. A sidecar not written stays queued for the next pass.
    pub error: Option<String>,
}

struct Worker {
    running: bool,
    again: bool,
    progress: SyncProgress,
}

static WORKER: Mutex<Worker> = Mutex::new(Worker {
    running: false,
    again: false,
    progress: SyncProgress {
        done: 0,
        total: 0,
        failed: 0,
        error: None,
    },
});

fn worker() -> MutexGuard<'static, Worker> {
    WORKER
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// While a pass runs, and after one that left sidecars behind.
pub fn progress() -> Option<SyncProgress> {
    let worker = worker();
    (worker.running || worker.progress.failed > 0).then(|| worker.progress.clone())
}

pub fn is_running() -> bool {
    worker().running
}

/// Clears `running` on every exit, a panic included.
struct Running;

impl Drop for Running {
    fn drop(&mut self) {
        worker().running = false;
    }
}

/// Bring the sidecars level with the catalog. Returns what the run did, or
/// `None` when a run is already going: it takes the new work before it ends.
pub async fn sync(pool: PgPool) -> Option<SyncProgress> {
    {
        let mut worker = worker();
        if worker.running {
            worker.again = true;
            return None;
        }
        worker.running = true;
        worker.again = false;
        worker.progress = SyncProgress::default();
    }
    let _running = Running;
    let _quota = governor().acquire(JobKind::Geotag).await;
    let store = Store::new(pool);
    let mut failed = HashSet::new();
    loop {
        if let Err(error) = pass(&store, &mut failed).await {
            tracing::error!(%error, "geotag sidecar pass stopped");
            worker().progress.error.get_or_insert(error);
        }
        let mut worker = worker();
        worker.progress.failed = failed.len();
        if !std::mem::take(&mut worker.again) {
            if !failed.is_empty() {
                tracing::warn!(
                    failed = failed.len(),
                    "geotag sidecars left queued for the next pass"
                );
            }
            return Some(worker.progress.clone());
        }
    }
}

enum Step {
    /// The sidecar already says what its row says.
    Level,
    /// Publish `bytes` under the held lock; `None` removes the sidecar.
    /// A GPS write carries the `prior` bytes to journal first.
    Write {
        guard: CanonicalWriteGuard,
        bytes: Option<Vec<u8>>,
        prior: Option<Option<Vec<u8>>>,
        revision: String,
    },
}

fn gps(value: Option<&serde_json::Value>) -> Result<Option<GpsProjection>, String> {
    value
        .filter(|value| !value.is_null())
        .cloned()
        .map(serde_json::from_value)
        .transpose()
        .map_err(|e| e.to_string())
}

fn write_step(row: &GeotagSidecar, revision: Option<&str>) -> Result<Step, String> {
    let photo = Path::new(
        row.photo_path
            .as_deref()
            .ok_or("the photo left the catalog")?,
    );
    let point = gps(row.applied_state.get("gps"))?
        .and_then(|gps| gps.location())
        .ok_or("the journal holds no point")?;
    let sidecar = redlnx_xmp::claim_sidecar(photo).map_err(|e| e.to_string())?;
    let guard = lock_canonical_path(&sidecar).map_err(|e| e.to_string())?;
    let current = read_sidecar(guard.path())?;
    if revision.is_some_and(|revision| hash(&current) == revision) {
        return Ok(Step::Level);
    }
    // A first sidecar starts from the packet inside the photo, as every
    // other first write does.
    let seed = current
        .is_none()
        .then(|| redlnx_xmp::xmp_writer::embedded_seed(guard.path()))
        .flatten();
    let updated = replace_gps(content(&current)?.or(seed.as_deref()), point)?;
    let updated = redlnx_xmp::xmp_writer::stating_photo(guard.path(), &updated).into_owned();
    Ok(Step::Write {
        revision: blake3::hash(updated.as_bytes()).to_hex().to_string(),
        guard,
        bytes: Some(updated.into_bytes()),
        prior: Some(current),
    })
}

fn revert_step(row: &GeotagSidecar, revision: Option<&str>) -> Result<Step, String> {
    let guard = lock_canonical_path(Path::new(&row.xmp_path)).map_err(|e| e.to_string())?;
    let current = read_sidecar(guard.path())?;
    let write = |bytes| Step::Write {
        guard,
        bytes,
        prior: None,
        revision: String::new(),
    };
    // Untouched since the geotag: the journaled bytes come back exactly.
    if revision.is_some_and(|revision| hash(&current) == revision) {
        return Ok(if current == row.prior_xmp {
            Step::Level
        } else {
            write(row.prior_xmp.clone())
        });
    }
    // Never published, or no sidecar left to carry the point.
    let text = match content(&current)? {
        Some(text) if current != row.prior_xmp => text,
        _ => return Ok(Step::Level),
    };
    // Edited since: only its GPS goes back, every later edit stays.
    let reverted = match gps(row.prior_state.as_ref())?.and_then(|gps| gps.location()) {
        Some(prior) => replace_gps(Some(text), prior)?,
        None => remove_gps(text)?,
    };
    Ok(if reverted == text {
        Step::Level
    } else {
        write(Some(reverted.into_bytes()))
    })
}

/// One row's step. A folder found missing (a drive offline) is skipped for
/// the rest of the pass instead of probed photo by photo.
fn step(row: &GeotagSidecar, gone: &mut HashSet<PathBuf>) -> Result<Step, String> {
    let revision = row.applied_state.get("revision").and_then(|v| v.as_str());
    if row.undo {
        return revert_step(row, revision);
    }
    let photo = Path::new(row.photo_path.as_deref().unwrap_or_default());
    let folder = photo.parent().map(Path::to_path_buf).unwrap_or_default();
    if gone.contains(&folder) {
        return Err(format!("{}: folder not reachable", folder.display()));
    }
    if row.photo_path.is_some() && !photo.is_file() {
        if !folder.is_dir() {
            gone.insert(folder);
        }
        return Err(format!("{}: photo not found", photo.display()));
    }
    write_step(row, revision)
}

fn publish(guard: &CanonicalWriteGuard, bytes: Option<&[u8]>) -> Result<(), String> {
    match bytes {
        Some(bytes) => match atomic_write_canonical(guard.path(), bytes) {
            Ok(()) => Ok(()),
            Err(error) if was_published(&error) => {
                tracing::warn!(path = %guard.path().display(), %error, "sidecar published; directory durability uncertain");
                Ok(())
            }
            Err(error) => Err(error.to_string()),
        },
        None => match std::fs::remove_file(guard.path()) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.to_string()),
            _ => Ok(()),
        },
    }
}

async fn pass(store: &Store, failed: &mut HashSet<Key>) -> Result<(), String> {
    let queue = store
        .geotag_sidecar_queue()
        .await
        .map_err(|e| e.to_string())?;
    worker().progress.total += queue.len();
    let mut gone = HashSet::new();
    for keys in queue.chunks(CHUNK) {
        let _authoring = AUTHORING.lock().await;
        let rows = store
            .geotag_sidecars(keys)
            .await
            .map_err(|e| e.to_string())?;
        let (steps, left) = tokio::task::spawn_blocking(move || {
            let steps: Vec<(Key, Result<Step, String>)> = rows
                .iter()
                .map(|row| {
                    let key = (row.batch_id.clone(), row.asset_id.clone());
                    (key, step(row, &mut gone))
                })
                .collect();
            (steps, gone)
        })
        .await
        .map_err(|e| e.to_string())?;
        gone = left;
        let priors: Vec<GeotagPrior> = steps
            .iter()
            .filter_map(|((batch_id, asset_id), step)| match step {
                Ok(Step::Write {
                    guard,
                    prior: Some(prior),
                    revision,
                    ..
                }) => Some(GeotagPrior {
                    batch_id: batch_id.clone(),
                    asset_id: asset_id.clone(),
                    xmp_path: guard.path().to_string_lossy().into_owned(),
                    prior_xmp: prior.clone(),
                    revision: revision.clone(),
                }),
                _ => None,
            })
            .collect();
        let journaled = if priors.is_empty() {
            HashSet::new()
        } else {
            store
                .geotag_record_priors(&priors)
                .await
                .map_err(|e| e.to_string())?
        };
        // The locks stay held until the rows are marked.
        let (outcomes, _guards) = tokio::task::spawn_blocking(move || {
            let mut guards = Vec::new();
            let outcomes: Vec<(Key, Option<Result<(), String>>)> = steps
                .into_iter()
                .map(|(key, step)| {
                    let outcome = match step {
                        Err(error) => Some(Err(error)),
                        Ok(Step::Level) => Some(Ok(())),
                        // An undo took the row out after it was read.
                        Ok(Step::Write { prior: Some(_), .. }) if !journaled.contains(&key) => None,
                        Ok(Step::Write { guard, bytes, .. }) => {
                            let published = publish(&guard, bytes.as_deref());
                            guards.push(guard);
                            Some(published)
                        }
                    };
                    (key, outcome)
                })
                .collect();
            (outcomes, guards)
        })
        .await
        .map_err(|e| e.to_string())?;
        let mut level = Vec::new();
        for (key, outcome) in outcomes {
            match outcome {
                Some(Ok(())) => {
                    failed.remove(&key);
                    level.push(key);
                }
                Some(Err(error)) => {
                    worker().progress.error.get_or_insert(error);
                    failed.insert(key);
                }
                None => {}
            }
        }
        if !level.is_empty() {
            store
                .geotag_mark_published(&level)
                .await
                .map_err(|e| e.to_string())?;
        }
        let mut worker = worker();
        worker.progress.done += keys.len();
        worker.progress.failed = failed.len();
    }
    Ok(())
}
