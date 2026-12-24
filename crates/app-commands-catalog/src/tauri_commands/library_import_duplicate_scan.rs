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

//! Duplicate detection for import candidates after the stat-only scan. A
//! candidate whose size the catalog holds is looked up by its end signature
//! (`redlnx_core::content_identity::ends_signature`), so a card of photos
//! already imported is checked without being read whole.
//!
//! The catalog first signs, once, the unsigned files a candidate could
//! repeat: every file of its size while the reading stays within a budget
//! proportional to the card (a copy renamed on import is found), only its
//! namesakes past it (a camera writing every file at one size would otherwise
//! have the whole catalog read).
//!
//! Catalog files are touched only on volumes that answer (`VolumeProbe`): a
//! photo on an unplugged or silent volume is in the catalog, never moved.
//! Full-file identity decides when a catalog copy is gone from a volume that
//! answers (a moved photo is relinked on the full hash, never on a signature)
//! and when a file the candidate could repeat could not be signed. Cache writes
//! are cancellable at every batch boundary.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use chrono::{DateTime, Utc};
use redlnx_catalog::availability::{VolumeProbe, VolumeState};
use redlnx_catalog::{FileRecord, Store};
use serde::Serialize;
use tauri::Emitter;
use uuid::Uuid;

use super::library_import::PREFLIGHTS;

const PROGRESS_EVENT: &str = "library-import-duplicate-progress";
const BATCH_SIZE: usize = 200;
/// Catalog files the scan may sign per candidate photo: room for a size the
/// catalog holds twice (an earlier duplicate, a coincidence) while the reading
/// stays proportional to the card.
const SIGNING_PER_CANDIDATE: usize = 2;

type Stat = (Option<i64>, Option<DateTime<Utc>>);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ImportDuplicateProgress {
    preflight_id: String,
    done: usize,
    total: usize,
    hashed: usize,
    duplicates: usize,
    /// Matches whose registered file is gone: re-linked, not duplicates.
    moved: usize,
    duplicate_paths: Vec<String>,
}

fn emit_progress(app: &tauri::AppHandle, progress: ImportDuplicateProgress) {
    let _ = app.emit(PROGRESS_EVENT, progress);
}

#[tauri::command]
pub async fn library_import_duplicate_scan(
    app: tauri::AppHandle,
    preflight_id: String,
) -> Result<(), String> {
    let id: Uuid = preflight_id
        .parse()
        .map_err(|error| format!("bad preflight id: {error}"))?;
    let candidates = {
        let preflights = PREFLIGHTS
            .lock()
            .map_err(|_| "preflight cache unavailable".to_string())?;
        let Some(cache) = preflights.get(&id) else {
            return Ok(());
        };
        cache
            .items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                (
                    index,
                    PathBuf::from(&item.wire.path),
                    item.wire.path.clone(),
                    item.wire.bytes,
                    item.wire.available,
                )
            })
            .collect::<Vec<_>>()
    };
    let total = candidates.len();
    if total == 0 {
        emit_progress(
            &app,
            ImportDuplicateProgress {
                preflight_id,
                done: 0,
                total: 0,
                hashed: 0,
                duplicates: 0,
                moved: 0,
                duplicate_paths: Vec::new(),
            },
        );
        return Ok(());
    }
    let sizes: HashSet<i64> = candidates
        .iter()
        .filter(|(_, _, _, _, available)| *available)
        .filter_map(|(_, _, _, bytes, _)| i64::try_from(*bytes).ok())
        .collect();
    let pool = super::library::library_pool().await?;
    let store = Store::new(pool.clone());
    let existing_sizes = store
        .existing_file_sizes(&sizes.into_iter().collect::<Vec<_>>())
        .await
        .map_err(|error| error.to_string())?;
    let interest: Vec<(i64, String)> = candidates
        .iter()
        .filter(|(_, _, _, _, available)| *available)
        .filter_map(|(_, path, _, bytes, _)| {
            let size = i64::try_from(*bytes)
                .ok()
                .filter(|size| existing_sizes.contains(size))?;
            Some((size, file_key(path)?))
        })
        .collect();
    let volumes = Arc::new(Mutex::new(VolumeProbe::default()));
    let fallback = Arc::new(sign_catalog_files(&store, &interest, &volumes).await?);
    if !is_active(id)? {
        return Ok(());
    }

    let mut done = 0;
    let mut hashed = 0;
    let mut duplicates = 0;
    let mut moved_count = 0;
    // A match whose registered file is gone is a moved or renamed photo the
    // import re-links, not a duplicate. Only the first candidate claims it: an
    // identical second copy is a genuine duplicate of the first.
    let mut claimed_moves = HashSet::<Uuid>::new();
    for chunk in candidates.chunks(BATCH_SIZE) {
        if !is_active(id)? {
            return Ok(());
        }
        // A photo registered at its own path is that catalog photo: known by
        // the path, never read to be recognised.
        let registered = Store::new(pool.clone())
            .asset_ids_for_paths(
                &chunk
                    .iter()
                    .map(|(_, _, path_text, _, _)| path_text.clone())
                    .collect::<Vec<_>>(),
            )
            .await
            .map_err(|error| error.to_string())?;
        let inputs: Vec<_> = chunk
            .iter()
            .filter(|(_, _, path_text, bytes, available)| {
                *available
                    && !registered.contains_key(path_text)
                    && i64::try_from(*bytes).is_ok_and(|bytes| existing_sizes.contains(&bytes))
            })
            .map(|(index, path, path_text, bytes, _)| {
                (*index, path.clone(), path_text.clone(), *bytes)
            })
            .collect();
        let attempted = inputs.len();
        let signed = tauri::async_runtime::spawn_blocking(move || {
            inputs
                .into_iter()
                .filter_map(|(index, path, path_text, bytes)| {
                    let signature = redlnx_core::content_identity::ends_signature(&path).ok()?;
                    Some((index, path, path_text, bytes, signature))
                })
                .collect::<Vec<_>>()
        })
        .await
        .map_err(|error| format!("duplicate scan task failed: {error}"))?;
        let known = store
            .files_with_ends_signatures(
                &signed
                    .iter()
                    .map(|(_, _, _, _, signature)| signature.clone())
                    .collect::<Vec<_>>(),
            )
            .await
            .map_err(|error| error.to_string())?;
        let probe = Arc::clone(&volumes);
        let rules = Arc::clone(&fallback);
        let (recognised, results, reread) = tauri::async_runtime::spawn_blocking(move || {
            let mut recognised = Vec::new();
            let mut hashed = Vec::new();
            let mut reread = Vec::new();
            for (index, path, path_text, bytes, signature) in signed {
                let verdict = known
                    .get(&signature)
                    .map(|files| judge(&probe, files, &signature, &mut reread));
                let full_hash = match verdict {
                    Some(Verdict::Held(asset_id)) => {
                        recognised.push((index, path_text, asset_id));
                        continue;
                    }
                    Some(Verdict::Gone) => true,
                    Some(Verdict::Changed) | None => rules.needs_full_hash(bytes, &path),
                };
                if full_hash
                    && let Ok(fingerprint) = redlnx_core::content_identity::fingerprint_photo(&path)
                {
                    hashed.push((index, path_text, fingerprint));
                }
            }
            (recognised, hashed, reread)
        })
        .await
        .map_err(|error| format!("duplicate scan task failed: {error}"))?;
        for (file_id, stat, signature) in &reread {
            resign(&store, *file_id, *stat, signature.as_deref()).await?;
        }
        let fingerprints: Vec<Vec<u8>> = results
            .iter()
            .map(|(_, _, fingerprint)| fingerprint.clone())
            .collect();
        let matches = Store::new(pool.clone())
            .matching_fingerprints(&fingerprints)
            .await
            .map_err(|error| error.to_string())?;
        let matched_ids: Vec<Uuid> = matches.values().copied().collect();
        let targets = store
            .catalog_file_targets(&matched_ids)
            .await
            .map_err(|error| error.to_string())?;
        let probe = Arc::clone(&volumes);
        let moved_assets: HashSet<Uuid> = tauri::async_runtime::spawn_blocking(move || {
            let mut volumes = lock(&probe);
            targets
                .into_iter()
                .filter(|target| volumes.is_missing(Path::new(&target.path)))
                .map(|target| target.asset_id)
                .collect()
        })
        .await
        .map_err(|error| format!("duplicate scan task failed: {error}"))?;
        let mut duplicate_paths = Vec::new();
        {
            let mut preflights = PREFLIGHTS
                .lock()
                .map_err(|_| "preflight cache unavailable".to_string())?;
            let Some(cache) = preflights.get_mut(&id) else {
                return Ok(());
            };
            for (index, _, path_text, _, _) in chunk {
                if let Some(asset_id) = registered.get(path_text) {
                    let item = &mut cache.items[*index];
                    item.existing_asset_id = Some(*asset_id);
                    item.wire.duplicate = true;
                    duplicate_paths.push(path_text.clone());
                }
            }
            for (index, path, fingerprint) in results {
                let existing_asset_id = matches.get(&fingerprint).copied();
                let item = &mut cache.items[index];
                item.fingerprint = Some(fingerprint);
                item.existing_asset_id = existing_asset_id;
                let moved = existing_asset_id.is_some_and(|asset| {
                    moved_assets.contains(&asset) && claimed_moves.insert(asset)
                });
                moved_count += usize::from(moved);
                item.wire.duplicate = existing_asset_id.is_some() && !moved;
                if item.wire.duplicate {
                    duplicate_paths.push(path);
                }
            }
            for (index, path, asset_id) in recognised {
                let item = &mut cache.items[index];
                item.existing_asset_id = Some(asset_id);
                item.wire.duplicate = true;
                duplicate_paths.push(path);
            }
        }
        done += chunk.len();
        hashed += attempted;
        duplicates += duplicate_paths.len();
        emit_progress(
            &app,
            ImportDuplicateProgress {
                preflight_id: preflight_id.clone(),
                done,
                total,
                hashed,
                duplicates,
                moved: moved_count,
                duplicate_paths,
            },
        );
    }
    Ok(())
}

fn lock(volumes: &Mutex<VolumeProbe>) -> MutexGuard<'_, VolumeProbe> {
    volumes.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The lowercase file name a candidate shares with its catalog namesake.
fn file_key(path: &Path) -> Option<String> {
    Some(path.file_name()?.to_string_lossy().to_lowercase())
}

/// How a catalog file answers, its volume asked first.
enum Presence {
    /// On a volume that is unplugged or silent: not stat'ed.
    Unavailable,
    /// Not there on a volume that answers.
    Gone,
    Present(Stat),
}

fn presence(volumes: &Mutex<VolumeProbe>, path: &Path) -> Presence {
    if lock(volumes).state_of(path) != VolumeState::Online {
        return Presence::Unavailable;
    }
    let stat = redlnx_catalog::file_stat(path);
    if stat.0.is_none() {
        Presence::Gone
    } else {
        Presence::Present(stat)
    }
}

/// What the catalog files carrying a candidate's signature say of it.
enum Verdict {
    /// One of them holds the photo: unchanged since it was signed, or on a
    /// volume that cannot be asked.
    Held(Uuid),
    /// Gone from volumes that answer: the full hash decides whether it moved.
    Gone,
    /// Changed since signed, and no longer the candidate's content.
    Changed,
}

/// A file found changed is read again and collected in `reread` for
/// [`resign`].
fn judge(
    volumes: &Mutex<VolumeProbe>,
    files: &[FileRecord],
    signature: &[u8],
    reread: &mut Vec<(Uuid, Stat, Option<Vec<u8>>)>,
) -> Verdict {
    let mut gone = false;
    for file in files {
        let path = Path::new(&file.path);
        match presence(volumes, path) {
            Presence::Unavailable => return Verdict::Held(file.asset_id),
            Presence::Gone => gone = true,
            Presence::Present(stat) if !file.drifted(stat) => return Verdict::Held(file.asset_id),
            Presence::Present(stat) => {
                let current = redlnx_core::content_identity::ends_signature(path).ok();
                let same = current.as_deref() == Some(signature);
                reread.push((file.file_id, stat, current));
                if same {
                    return Verdict::Held(file.asset_id);
                }
            }
        }
    }
    if gone {
        Verdict::Gone
    } else {
        Verdict::Changed
    }
}

/// A catalog file read under a stat other than its row's: the digest goes back
/// to the backfill (RT-1) and the row takes the signature of what is there now.
async fn resign(
    store: &Store,
    file_id: Uuid,
    stat: Stat,
    signature: Option<&[u8]>,
) -> Result<(), String> {
    store
        .requeue_drifted_file(file_id, stat)
        .await
        .map_err(|error| error.to_string())?;
    if let Some(signature) = signature {
        store
            .set_file_ends_signature(file_id, signature, stat)
            .await
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// Candidates the full hash still settles: every one of a size signed whole
/// where a file could not be signed, and the namesakes of one that could not.
#[derive(Default)]
struct Fallback {
    sizes: HashSet<i64>,
    names: HashSet<(i64, String)>,
}

impl Fallback {
    fn needs_full_hash(&self, bytes: u64, path: &Path) -> bool {
        let Ok(size) = i64::try_from(bytes) else {
            return false;
        };
        self.sizes.contains(&size)
            || file_key(path).is_some_and(|name| self.names.contains(&(size, name)))
    }
}

/// Signs the catalog's unsigned photo files an incoming photo could repeat.
/// Sizes are taken smallest group first and signed whole while the reading
/// stays within [`SIGNING_PER_CANDIDATE`] files per candidate; past it only the
/// namesakes of a size are read. A file is signed only where its volume
/// answers, under the stat it shows (a changed one is requeued first).
async fn sign_catalog_files(
    store: &Store,
    interest: &[(i64, String)],
    volumes: &Arc<Mutex<VolumeProbe>>,
) -> Result<Fallback, String> {
    let names: HashSet<(i64, String)> = interest.iter().cloned().collect();
    let sizes: HashSet<i64> = names.iter().map(|(size, _)| *size).collect();
    let mut by_size: HashMap<i64, Vec<FileRecord>> = HashMap::new();
    for file in store
        .unsigned_files_of_sizes(&sizes.into_iter().collect::<Vec<_>>())
        .await
        .map_err(|error| error.to_string())?
    {
        if let Some(bytes) = file.bytes {
            by_size.entry(bytes).or_default().push(file);
        }
    }
    let mut groups: Vec<(i64, Vec<FileRecord>)> = by_size.into_iter().collect();
    groups.sort_by_key(|(_, files)| files.len());
    let mut budget = interest.len() * SIGNING_PER_CANDIDATE;
    let mut work = Vec::new();
    for (size, files) in groups {
        let whole = files.len() <= budget;
        if whole {
            budget -= files.len();
        }
        for file in files {
            let key = (size, file_key(Path::new(&file.path)).unwrap_or_default());
            if whole || names.contains(&key) {
                work.push((file, key, whole));
            }
        }
    }
    let probe = Arc::clone(volumes);
    let read = tauri::async_runtime::spawn_blocking(move || {
        work.into_iter()
            .map(|(file, key, whole)| {
                let path = Path::new(&file.path);
                let signed = match presence(&probe, path) {
                    Presence::Present(stat) => redlnx_core::content_identity::ends_signature(path)
                        .ok()
                        .map(|signature| (stat, signature)),
                    Presence::Unavailable | Presence::Gone => None,
                };
                (file, key, whole, signed)
            })
            .collect::<Vec<_>>()
    })
    .await
    .map_err(|error| format!("catalog signature task failed: {error}"))?;
    let mut fallback = Fallback::default();
    for (file, key, whole, signed) in read {
        match signed {
            Some((stat, signature)) if file.drifted(stat) => {
                resign(store, file.file_id, stat, Some(&signature)).await?;
            }
            Some((stat, signature)) => store
                .set_file_ends_signature(file.file_id, &signature, stat)
                .await
                .map_err(|error| error.to_string())?,
            None if whole => {
                fallback.sizes.insert(key.0);
            }
            None => {
                fallback.names.insert(key);
            }
        }
    }
    Ok(fallback)
}

/// Whether the scan is still open: neither replaced by a newer one nor started.
pub(super) fn is_active(id: Uuid) -> Result<bool, String> {
    PREFLIGHTS
        .lock()
        .map(|preflights| preflights.contains_key(&id))
        .map_err(|_| "preflight cache unavailable".to_string())
}
