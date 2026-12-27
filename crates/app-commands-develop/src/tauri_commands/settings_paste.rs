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

// SPDX-License-Identifier: AGPL-3.0-only
//
// Copy/paste develop settings over `redlnx_engine::settings_paste` and the
// local clipboard history:
//   - `settings_clipboard`: snapshot history and the selectable control schema;
//   - `read_photo_settings`: the copy source for the library grid (parsed
//     sidecar, or the fresh develop base when the photo has none; a virtual
//     copy reads its own develop record);
//   - `merge_paste_settings`: pure partial merge for the open photo, which the
//     store commits as a normal edit;
//   - `paste_settings_batch`: paste onto a selection through the batch apply
//     (paste plan, PG batch journal, `commit_batch` writes) and return its
//     per-photo recap. Virtual copies have no sidecar: their develop record is
//     merged instead.

use std::collections::HashMap;
use std::path::PathBuf;

use redlnx_common::{DevelopSettings, FilmNegativeSettings};
use redlnx_engine::batch_commit::{
    BatchJournal, BatchReport, CommitOutcome, CommitStamp, JournalEntry, JournalError,
    PhotoCommitReport, commit_batch, committed_adjustments,
};
use redlnx_engine::settings_paste::{PastePhoto, paste_plan, paste_settings};
use serde::Deserialize;
use tauri::State;

use super::library::library_database_url;
use super::manual_edit::{fresh_develop_base, parse_variant_id};
use crate::state::AppState;

#[derive(serde::Serialize)]
pub struct ClipboardResponse {
    history: crate::settings_clipboard::ClipboardHistory,
    controls: Vec<redlnx_engine::settings_paste::PasteControl>,
}

#[tauri::command]
pub async fn settings_clipboard(
    action: Option<crate::settings_clipboard::ClipboardAction>,
) -> Result<ClipboardResponse, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = crate::state::default_app_data_dir().join("settings-clipboard.json");
        Ok(ClipboardResponse {
            history: crate::settings_clipboard::transact(&path, action)?,
            controls: redlnx_engine::settings_paste::paste_controls(),
        })
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Current develop state of one photo: the parsed sidecar, or the manual-edit
/// cold start when it has none. An unreadable sidecar is an error, so no edit
/// is silently dropped.
pub fn photo_settings(
    raw_path: &std::path::Path,
    imported: Option<redlnx_catalog::ImportedDevelop>,
) -> Result<DevelopSettings, String> {
    photo_develop(raw_path, imported).map(|(adjustments, _)| adjustments)
}

/// [`photo_settings`] with the render version that develop was saved under.
fn photo_develop(
    raw_path: &std::path::Path,
    imported: Option<redlnx_catalog::ImportedDevelop>,
) -> Result<(DevelopSettings, Option<u32>), String> {
    let xmp_path = redlnx_core::files::get_xmp_path(raw_path);
    let sidecar = redlnx_catalog::ImportedDevelop::load_sidecar(imported.as_ref(), &xmp_path);
    let render_version = redlnx_catalog::ImportedDevelop::saved_render_version(
        imported.as_ref(),
        &sidecar,
        &xmp_path,
    );
    let adjustments = match sidecar {
        redlnx_xmp::XmpLoadState::Parsed(adjustments) => *adjustments,
        redlnx_xmp::XmpLoadState::Absent => imported
            .map(|develop| develop.adjustments)
            .unwrap_or_else(fresh_develop_base),
        redlnx_xmp::XmpLoadState::Invalid(error) => {
            return Err(format!(
                "unreadable sidecar {}: {error}",
                xmp_path.display()
            ));
        }
    };
    Ok((adjustments, render_version))
}

/// Copy source for the library grid: the photo's current develop state, or
/// the virtual copy's when `variant_id` names one.
#[tauri::command]
pub async fn read_photo_settings(
    state: State<'_, AppState>,
    path: String,
    variant_id: Option<String>,
) -> Result<DevelopSettings, String> {
    let pool = super::library::library_pool().await?;
    let store = redlnx_catalog::Store::new(pool);
    if let Some(variant_id) = variant_id {
        let store = store.with_collateral_placement(state.collateral_placement()?);
        return Ok(variant_record(&store, &path, &variant_id)
            .await?
            .adjustments);
    }
    let fallback = store
        .imported_master_develop_for_path(&path)
        .await
        .map_err(|error| error.to_string())?;
    photo_settings(&PathBuf::from(path), fallback)
}

/// The photo's develop records, master and copies; empty until it has a copy.
async fn variant_records(
    store: &redlnx_catalog::Store,
    path: &str,
) -> Result<Vec<redlnx_catalog::PhotoVariantRecord>, String> {
    let photo = std::path::Path::new(path);
    let imported = store
        .imported_master_develop_for_path(path)
        .await
        .map_err(|error| error.to_string())?;
    // An unreadable master sidecar leaves imported copies as they were rather
    // than failing a read or paste that does not need the master.
    if let Ok((master, render_version)) = photo_develop(photo, imported) {
        store
            .adopt_catalog_photo_variants(photo, master, render_version, chrono::Utc::now())
            .await
            .map_err(|error| format!("failed to adopt imported photo variants: {error}"))?;
    }
    store
        .photo_variants_for_path(photo)
        .await
        .map_err(|error| format!("failed to inspect photo variants: {error}"))
}

pub(super) async fn variant_record(
    store: &redlnx_catalog::Store,
    path: &str,
    variant_id: &str,
) -> Result<redlnx_catalog::PhotoVariantRecord, String> {
    let variant_id = parse_variant_id(variant_id)?;
    variant_records(store, path)
        .await?
        .into_iter()
        .find(|record| record.variant_id == variant_id)
        .ok_or_else(|| "photo variant no longer exists".to_string())
}

/// Merge the pasted groups into one develop record: a virtual copy, or the
/// master of a photo that has copies. Resolves to its id when the inversion of
/// the film changed.
async fn paste_onto_record(
    store: &redlnx_catalog::Store,
    path: &str,
    record: redlnx_catalog::PhotoVariantRecord,
    src: &DevelopSettings,
    groups: &[String],
) -> Result<Option<uuid::Uuid>, String> {
    let facts = super::mood_jobs::known_facts(path);
    let merged = paste_settings(&record.adjustments, src, groups, facts.as_ref())?;
    let turned = merged.film_negative != record.adjustments.film_negative;
    store
        .save_photo_variant(
            std::path::Path::new(path),
            record.variant_id,
            merged,
            chrono::Utc::now(),
        )
        .await
        .map(|_| turned.then_some(record.variant_id))
        .map_err(|error| format!("failed to save photo variant: {error}"))
}

/// Once a photo has copies, Develop opens its master from the master record
/// rather than from the sidecar, so a pasted master is merged there too.
async fn paste_onto_master_record(
    store: &redlnx_catalog::Store,
    path: &str,
    src: &DevelopSettings,
    groups: &[String],
) -> Result<Option<uuid::Uuid>, String> {
    let master = variant_records(store, path)
        .await?
        .into_iter()
        .find(|record| record.kind == "master");
    match master {
        Some(record) => paste_onto_record(store, path, record, src, groups).await,
        None => Ok(None),
    }
}

/// Pure partial merge (manual-edit single-photo paste): only the fields of the
/// chosen groups move from `src` onto `dest`, the photo at `path`; the caller
/// dispatches the result through the normal store commit.
#[tauri::command]
pub fn merge_paste_settings(
    dest: DevelopSettings,
    src: DevelopSettings,
    groups: Vec<String>,
    path: Option<String>,
) -> Result<DevelopSettings, String> {
    let facts = path.as_deref().and_then(super::mood_jobs::known_facts);
    paste_settings(&dest, &src, &groups, facts.as_ref())
}

#[derive(Debug, Deserialize)]
pub struct PasteTarget {
    pub id: String,
    pub path: String,
    /// Set for a virtual copy, whose develop is not the photo's sidecar.
    #[serde(default)]
    pub variant_id: Option<String>,
}

/// The engine's sync `BatchJournal` port over the library PG rows. Owns a
/// current-thread runtime and a pool connected on it: sqlx pins connection
/// workers to their creating runtime (same wiring as
/// `crates/catalog/tests/batch_journal.rs`, behind `spawn_blocking`).
pub struct LibraryJournal {
    runtime: tokio::runtime::Runtime,
    store: redlnx_catalog::Store,
}

impl LibraryJournal {
    pub fn connect(url: &str) -> Result<Self, String> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| format!("journal runtime: {error}"))?;
        let pool = runtime
            .block_on(redlnx_catalog::PgPool::connect(url))
            .map_err(|error| format!("journal pool: {error}"))?;
        Ok(LibraryJournal {
            runtime,
            store: redlnx_catalog::Store::new(pool),
        })
    }

    fn db<T>(
        &self,
        fut: impl Future<Output = redlnx_catalog::Result<T>>,
    ) -> Result<T, JournalError> {
        self.runtime
            .block_on(fut)
            .map_err(|error| JournalError(error.to_string()))
    }
}

impl BatchJournal for LibraryJournal {
    fn record_pending(&mut self, entry: &JournalEntry) -> Result<(), JournalError> {
        let row = redlnx_catalog::batch_journal::BatchJournalRow {
            batch_id: entry.provenance.batch_id.clone(),
            asset_id: entry.asset_id.clone(),
            xmp_path: entry.xmp_path.to_string_lossy().into_owned(),
            prior_xmp: entry.prior_xmp.clone(),
            prior_state: entry.prior_state.clone(),
            applied_state: entry.applied_state.clone(),
            pack_id: entry.provenance.pack_id.clone(),
            pack_hash: entry.provenance.pack_hash.clone(),
            model_id: entry.provenance.model_id.clone(),
            seam_version: entry.provenance.seam_version.clone(),
            confidence: entry.provenance.confidence,
            ts: entry.provenance.ts.clone(),
            status: redlnx_catalog::batch_journal::JournalStatus::Pending,
            rolled_back_at: None,
        };
        self.db(self.store.journal_record_pending(&row))
    }

    fn mark_committed(&mut self, batch_id: &str, asset_id: &str) -> Result<(), JournalError> {
        self.db(self.store.journal_mark_committed(batch_id, asset_id))
    }

    fn mark_aborted(&mut self, batch_id: &str, asset_id: &str) -> Result<(), JournalError> {
        self.db(self.store.journal_mark_aborted(batch_id, asset_id))
    }

    fn entries(&mut self, batch_id: &str) -> Result<Vec<JournalEntry>, JournalError> {
        if self
            .db(self.store.journal_batch_pack_id(batch_id))?
            .as_deref()
            == Some(redlnx_app::gpx_geotag::GPX_PACK_ID)
        {
            return Err(JournalError(
                "GPX authoring requires its GPS-aware undo command".into(),
            ));
        }
        let rows = self.db(self.store.journal_entries(batch_id))?;
        Ok(rows
            .into_iter()
            .map(|row| JournalEntry {
                asset_id: row.asset_id,
                xmp_path: PathBuf::from(row.xmp_path),
                prior_xmp: row.prior_xmp,
                prior_state: row.prior_state,
                applied_state: row.applied_state,
                provenance: redlnx_common::AppliedByProvenance {
                    pack_id: row.pack_id,
                    pack_hash: row.pack_hash,
                    model_id: row.model_id,
                    seam_version: row.seam_version,
                    batch_id: row.batch_id,
                    ts: row.ts,
                    confidence: row.confidence,
                },
                status: match row.status {
                    redlnx_catalog::batch_journal::JournalStatus::Pending => {
                        redlnx_engine::batch_commit::JournalStatus::Pending
                    }
                    redlnx_catalog::batch_journal::JournalStatus::Committed => {
                        redlnx_engine::batch_commit::JournalStatus::Committed
                    }
                    redlnx_catalog::batch_journal::JournalStatus::Aborted => {
                        redlnx_engine::batch_commit::JournalStatus::Aborted
                    }
                },
                rolled_back_at: row.rolled_back_at,
            })
            .collect())
    }

    fn mark_rolled_back(
        &mut self,
        batch_id: &str,
        asset_id: &str,
        rolled_back_at: &str,
    ) -> Result<(), JournalError> {
        self.db(self
            .store
            .journal_mark_rolled_back(batch_id, asset_id, rolled_back_at))
    }
}

/// Paste the copied settings onto a selection: per-photo merge of the chosen
/// groups over each destination's current sidecar state, committed through the
/// journaled batch writer. Virtual copies, outside the batch journal, are
/// merged into their develop records and appended to the commit's recap.
/// `films`, by path: the photos that get levels of their own, not the source's.
#[tauri::command]
pub async fn paste_settings_batch(
    state: State<'_, AppState>,
    photos: Vec<PasteTarget>,
    src: DevelopSettings,
    groups: Vec<String>,
    films: Option<HashMap<String, FilmNegativeSettings>>,
) -> Result<BatchReport, String> {
    let films = films.unwrap_or_default();
    // Tauri builds a command's future on the main thread (1 MB on Windows);
    // this one measured 356 KB there: it lives on the heap.
    Box::pin(paste_settings_batch_boxed(
        state, photos, src, groups, films,
    ))
    .await
}

async fn paste_settings_batch_boxed(
    state: State<'_, AppState>,
    photos: Vec<PasteTarget>,
    src: DevelopSettings,
    groups: Vec<String>,
    films: HashMap<String, FilmNegativeSettings>,
) -> Result<BatchReport, String> {
    let (copies, photos): (Vec<_>, Vec<_>) = photos
        .into_iter()
        .partition(|target| target.variant_id.is_some());
    let masters: Vec<(String, String)> = photos
        .iter()
        .map(|target| (target.id.clone(), target.path.clone()))
        .collect();
    let (mut report, mut written_develops, mut turned) = if photos.is_empty() {
        let stamp = CommitStamp::generate();
        let report = BatchReport {
            batch_id: stamp.batch_id,
            ts: stamp.ts,
            applied: 0,
            skipped_stale: 0,
            skipped_abstain: 0,
            failed: 0,
            overlapped: 0,
            warnings: Vec::new(),
            photos: Vec::new(),
        };
        (report, HashMap::new(), Vec::new())
    } else {
        paste_photos_batch(photos, &src, &groups, films.clone()).await?
    };
    let pool = super::library::library_pool().await?;
    let store =
        redlnx_catalog::Store::new(pool).with_collateral_placement(state.collateral_placement()?);
    let applied: HashMap<String, usize> = report
        .photos
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.outcome == CommitOutcome::Applied)
        .map(|(index, entry)| (entry.photo.clone(), index))
        .collect();
    let written: Vec<_> = masters
        .iter()
        .filter_map(|(id, path)| {
            let entry = &report.photos[*applied.get(id)?];
            Some((
                path.clone(),
                PathBuf::from(&entry.xmp_path),
                written_develops.remove(id),
            ))
        })
        .collect();
    if let Err(error) = store.take_batch_develops(written, chrono::Utc::now()).await {
        tracing::warn!(%error, "paste written to the XMP, not to the catalog develop");
        report
            .warnings
            .push(format!("catalog develop not updated: {error}"));
    }
    // Only a photo with copies keeps its master in a develop record.
    let master_paths: Vec<String> = masters.iter().map(|(_, path)| path.clone()).collect();
    let with_copies = store
        .mood_photos_by_paths(&master_paths)
        .await
        .map_err(|error| format!("failed to inspect photo variants: {error}"));
    for (id, path) in masters {
        let Some(&index) = applied.get(&id) else {
            continue;
        };
        let result = match &with_copies {
            Ok(photos) if !photos.get(&path).is_some_and(|photo| photo.has_copies) => continue,
            Ok(_) => {
                let mut src = src.clone();
                src.film_negative = films.get(&path).copied().unwrap_or(src.film_negative);
                paste_onto_master_record(&store, &path, &src, &groups).await
            }
            Err(error) => Err(error.clone()),
        };
        if let Err(error) = result {
            let entry = &mut report.photos[index];
            report.applied -= 1;
            report.failed += 1;
            entry.outcome = CommitOutcome::Failed {
                error,
                published: true,
                durability_uncertain: false,
            };
        }
    }
    for target in copies {
        let variant_id = target.variant_id.as_deref().unwrap_or_default();
        let result = match variant_record(&store, &target.path, variant_id).await {
            Ok(record) => paste_onto_record(&store, &target.path, record, &src, &groups).await,
            Err(error) => Err(error),
        };
        let outcome = match result {
            Ok(film) => {
                turned.extend(film.map(|copy| (target.path.clone(), Some(copy))));
                report.applied += 1;
                CommitOutcome::Applied
            }
            Err(error) => {
                report.failed += 1;
                CommitOutcome::Failed {
                    error,
                    published: false,
                    durability_uncertain: false,
                }
            }
        };
        report.photos.push(PhotoCommitReport {
            photo: target.id,
            xmp_path: target.path,
            outcome,
            overlapped_batch: None,
        });
    }
    super::develop_preview::refresh_rewritten(turned);
    Ok(report)
}

/// Photos and virtual copies whose film a paste inverted, turned back or gave
/// other levels: their stored preview shows another picture.
type Turned = Vec<(String, Option<uuid::Uuid>)>;

async fn paste_photos_batch(
    photos: Vec<PasteTarget>,
    src: &DevelopSettings,
    groups: &[String],
    films: HashMap<String, FilmNegativeSettings>,
) -> Result<(BatchReport, HashMap<String, DevelopSettings>, Turned), String> {
    let url = library_database_url().await?;
    let pool = super::library::library_pool().await?;
    let store = redlnx_catalog::Store::new(pool);
    let paths: Vec<String> = photos.iter().map(|target| target.path.clone()).collect();
    let mut fallbacks = store
        .imported_master_develop_for_paths(&paths)
        .await
        .map_err(|error| error.to_string())?;
    // The facts a destination's Mood is worked out from again; unmeasured
    // photos take the recipes without them.
    let mut facts: std::collections::HashMap<String, redlnx_common::MoodFacts> = store
        .mood_photos_by_paths(&paths)
        .await
        .map_err(|error| error.to_string())?
        .into_iter()
        .filter_map(|(path, photo)| Some((path, photo.facts?)))
        .collect();
    let mut prepared = Vec::with_capacity(photos.len());
    for target in photos {
        let fallback = fallbacks.remove(&target.path);
        let known = facts
            .remove(&target.path)
            .or_else(|| super::mood_jobs::known_facts(&target.path));
        prepared.push((target, fallback, known));
    }
    let (src, groups) = (src.clone(), groups.to_vec());
    tauri::async_runtime::spawn_blocking(move || {
        let paste_photos = redlnx_engine::photo_threads::map(prepared.len(), |index| {
            let (target, fallback, known) = &prepared[index];
            let raw_path = PathBuf::from(&target.path);
            let base = photo_settings(&raw_path, fallback.clone())?;
            Ok::<_, String>(PastePhoto {
                id: target.id.clone(),
                raw_path,
                base,
                facts: known.clone(),
            })
        })
        .into_iter()
        .collect::<Result<Vec<_>, String>>()?;
        let mut plan = paste_plan(&paste_photos, &src, &groups)?;
        for entry in &mut plan.entries {
            if let Some(film) = films.get(&entry.raw_path) {
                entry.verdict.adjustments.film_negative = *film;
            }
        }
        let mut journal = LibraryJournal::connect(&url)?;
        let stamp = CommitStamp::generate();
        let report = commit_batch(&plan, &mut journal, &stamp);
        // The develop each applied photo's sidecar got, by photo id.
        let written: HashMap<_, _> = report
            .photos
            .iter()
            .zip(&plan.entries)
            .filter(|(photo, _)| photo.outcome == CommitOutcome::Applied)
            .map(|(photo, entry)| {
                (
                    photo.photo.clone(),
                    committed_adjustments(&plan, entry, &stamp),
                )
            })
            .collect();
        let turned = paste_photos
            .iter()
            .zip(&plan.entries)
            .filter(|(photo, entry)| {
                entry.verdict.adjustments.film_negative != photo.base.film_negative
                    && written.contains_key(&photo.id)
            })
            .map(|(_, entry)| (entry.raw_path.clone(), None))
            .collect();
        Ok((report, written, turned))
    })
    .await
    .map_err(|error| format!("paste task panicked: {error}"))?
}
