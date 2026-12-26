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

//! Photo-processing tauri commands (discovery, thumbnails, cull analysis,
//! rating save); helpers live in sibling modules:
//!
//! - [`config`] — `PipelineConfig` assembly from runtime settings + options
//! - [`progress`] — `cull-progress` events
//! - [`cull_batch`] — blocking cull-analysis worker
//! - [`cull_models`] — lazy cull-model loading

pub(crate) mod config;
mod cull_batch;
pub(crate) use redlnx_app::command_support::cull_models;
pub(crate) mod previews;
mod progress;

pub use previews::load_photo_previews;

use redlnx_app::command_support::security_block::{self, Feature};
use redlnx_catalog::import::flags;
use redlnx_common::PipelineConfig;
use redlnx_core::photo_files::discover_photos_in_inputs;
use redlnx_engine::pipeline::ProcessingPipeline;
use redlnx_xmp::XmpWriter;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use tauri::State;

use crate::state::AppState;
use crate::types::{CullBatchAnalysisResult, CullChoiceInput, CullRatingUpdate};

use config::current_runtime_settings;
use cull_batch::analyze_cull_batch_impl;

pub(crate) fn processing_pipeline(config: PipelineConfig) -> Result<ProcessingPipeline, String> {
    let feature_cache = redlnx_app::profiling_core::load_processing_feature_cache();
    ProcessingPipeline::new_required_scene_classifier(config)
        .map(|pipeline| pipeline.with_image_feature_cache(feature_cache))
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn find_photos_in_folders(folder_paths: Vec<String>) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || discover_photos_in_inputs(folder_paths))
        .await
        .map_err(|error| format!("photo discovery task panicked: {error}"))?
}

#[tauri::command]
pub async fn analyze_cull_batch(
    photos: Vec<String>,
    state: State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<CullBatchAnalysisResult, String> {
    let runtime_settings = current_runtime_settings(&state)?;
    // Persisted evidence and SigLIP embeddings for the selection (best-effort:
    // without a library every photo is measured now and series group without
    // embeddings).
    let store = super::library::library_pool()
        .await
        .ok()
        .map(redlnx_catalog::Store::new);
    let (persisted, embeddings) = match &store {
        Some(store) => (
            store
                .semantic_scores_by_paths(&photos)
                .await
                .unwrap_or_default(),
            cull_embeddings(store, &photos).await,
        ),
        None => (Vec::new(), HashMap::new()),
    };
    let (result, measured) = tauri::async_runtime::spawn_blocking(move || {
        analyze_cull_batch_impl(photos, runtime_settings, persisted, embeddings, app)
    })
    .await
    .map_err(|error| format!("Cull analysis task failed: {error}"))??;
    if let Some(store) = store {
        persist_cull_evidence(&store, measured).await;
    }
    Ok(result)
}

/// The SigLIP embeddings the catalog holds for `photos`, keyed by path; the
/// cull groups without them when the query fails.
pub(crate) async fn cull_embeddings(
    store: &redlnx_catalog::Store,
    photos: &[String],
) -> HashMap<String, Vec<f32>> {
    store
        .embeddings_for_paths(photos, redlnx_ml::clip::DEFAULT_CLIP_MODEL)
        .await
        .unwrap_or_else(|error| {
            tracing::warn!(%error, "cull series group without SigLIP embeddings");
            HashMap::new()
        })
}

/// Cache the evidence a cull session measured for the photos the catalog
/// knows, so the next session and the Library auto-cull reuse it. The verdict
/// is already delivered; a failure here only costs a later re-measure.
async fn persist_cull_evidence(
    store: &redlnx_catalog::Store,
    measured: Vec<(String, redlnx_engine::cull::CullEvidence)>,
) {
    let paths: Vec<String> = measured.iter().map(|(path, _)| path.clone()).collect();
    let assets = match store.asset_ids_for_paths(&paths).await {
        Ok(assets) => assets,
        Err(error) => {
            tracing::warn!(%error, "cull evidence not cached: asset lookup failed");
            return;
        }
    };
    for (path, evidence) in measured {
        let (Some(asset_id), Ok(evidence)) = (assets.get(&path), serde_json::to_value(&evidence))
        else {
            continue;
        };
        if let Err(error) = store.upsert_cull_evidence(*asset_id, &evidence).await {
            tracing::warn!(%path, %error, "cull evidence not cached");
        }
    }
}

/// What a grading save left: the photos whose grading is saved, in the
/// sidecar or, while the sidecar cannot take it, in the catalog alone.
#[derive(Debug, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GradingSave {
    saved: Vec<String>,
    /// Saved photos whose file is not reachable (drive not connected): their
    /// sidecar is owed until it is.
    offline: usize,
    /// The folders of those photos.
    offline_folders: Vec<String>,
    /// Saved photos whose sidecar refused the write, listed in System status.
    unwritten: usize,
}

#[tauri::command]
pub async fn save_cull_ratings(
    app: tauri::AppHandle,
    items: Vec<CullRatingUpdate>,
) -> Result<GradingSave, String> {
    let store = super::library::library_pool()
        .await
        .ok()
        .map(redlnx_catalog::Store::new);
    let gradings = grading_writes().lock().await;
    let items = match &store {
        Some(store) => with_owed_axes(store, items).await?,
        None => items,
    };
    let (save, written) = save_gradings(items, store.as_ref()).await?;
    drop(gradings);
    flush_owed_beside(&written);
    let paths = save.saved.clone();
    super::library_mutations::emit_library_mutation_after(&app, Ok(save), move |_| {
        let mut payload =
            super::library_mutations::LibraryMutationPayload::new("cull-ratings-saved");
        payload.paths = paths;
        payload.timeline = true;
        payload
    })
}

/// Writes into each sidecar still owed a grading what the catalog holds now.
/// Sidecars listed for a change that was refused outright stay listed.
#[tauri::command]
pub async fn retry_unwritten_metadata() -> Result<(), String> {
    tried_folders()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clear();
    let store = redlnx_catalog::Store::new(super::library::library_pool().await?);
    let photos: Vec<String> = security_block::listed(Feature::Metadata)
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    let left = flush_owed(&store, &photos).await?;
    if left > 0 {
        return Err(format!("{left} sidecars still not written"));
    }
    Ok(())
}

/// Log the burst photos of one Cull save: proposal beside choice, for later
/// preference measurement, also kept in each photo's sidecar. Needs an open
/// library; nothing else reads it yet.
#[tauri::command]
pub async fn record_cull_choices(
    state: State<'_, AppState>,
    items: Vec<CullChoiceInput>,
) -> Result<usize, String> {
    if items.is_empty() {
        return Ok(0);
    }
    let pool = super::library::library_pool().await?;
    let choices: Vec<redlnx_catalog::cull_choice::CullChoice> = items
        .into_iter()
        .map(|item| redlnx_catalog::cull_choice::CullChoice {
            burst: item.burst,
            path: item.raw_path,
            suggested_rating: i16::from(item.suggested_rating.clamp(0, 5)),
            final_rating: i16::from(item.final_rating.clamp(0, 5)),
            final_pick: item.final_pick.map(|pick| i16::from(pick.clamp(-1, 1))),
            engine_pick: item.engine_pick,
            quality_score: item.quality_score,
            evidence_schema: redlnx_catalog::CULL_EVIDENCE_SCHEMA,
        })
        .collect();
    redlnx_catalog::Store::new(pool)
        .with_collateral_placement(state.collateral_placement()?)
        .record_cull_choices(&choices)
        .await
        .map_err(|error| error.to_string())?;
    Ok(choices.len())
}

/// Grading saves, one at a time: an owed grading written from the catalog
/// never lands after, and over, a newer save of the same photo.
fn grading_writes() -> &'static tokio::sync::Mutex<()> {
    static WRITES: std::sync::LazyLock<tokio::sync::Mutex<()>> =
        std::sync::LazyLock::new(Default::default);
    &WRITES
}

/// Folders whose owed gradings were written behind a landed sidecar: once per
/// folder until Retry, so a folder that takes some writes and refuses others
/// is not tried again at every grading.
fn tried_folders() -> &'static std::sync::Mutex<HashSet<PathBuf>> {
    static TRIED: std::sync::LazyLock<std::sync::Mutex<HashSet<PathBuf>>> =
        std::sync::LazyLock::new(Default::default);
    &TRIED
}

/// The grading the catalog holds for `raw_path`, every axis set; a custom
/// label has no name to write and stays as the sidecar has it.
fn catalog_grading(raw_path: String, encoded: i32) -> CullRatingUpdate {
    let grading = flags::decode(encoded);
    let label = ["", "Red", "Yellow", "Green", "Blue", "Purple"]
        .get(grading.color_label as usize)
        .copied();
    CullRatingUpdate {
        raw_path,
        rating: grading.rating as i8,
        label: label.map(str::to_owned),
        preserve_rating: false,
        preserve_label: label.is_none(),
        pick_status: Some(if grading.reject {
            -1
        } else {
            i8::from(grading.pick)
        }),
    }
}

/// The catalog grading of each of `photos` the catalog knows; sidecar paths
/// listed for other metadata match no photo.
async fn owed_gradings(
    store: &redlnx_catalog::Store,
    photos: &[String],
) -> Result<Vec<CullRatingUpdate>, String> {
    let assets = store
        .asset_ids_for_paths(photos)
        .await
        .map_err(|error| error.to_string())?;
    let ids: Vec<uuid::Uuid> = assets.values().copied().collect();
    let flags = store
        .ratings_flags_of(&ids)
        .await
        .map_err(|error| error.to_string())?;
    Ok(assets
        .into_iter()
        .map(|(path, id)| catalog_grading(path, flags.get(&id).copied().unwrap_or(0)))
        .collect())
}

/// A request for a photo whose sidecar is still owed carries the catalog's
/// other axes too, so the file does not keep the ones changed meanwhile.
async fn with_owed_axes(
    store: &redlnx_catalog::Store,
    items: Vec<CullRatingUpdate>,
) -> Result<Vec<CullRatingUpdate>, String> {
    let listed: HashSet<PathBuf> = security_block::listed(Feature::Metadata)
        .into_iter()
        .collect();
    let owed: Vec<String> = items
        .iter()
        .filter(|item| listed.contains(Path::new(&item.raw_path)))
        .map(|item| item.raw_path.clone())
        .collect();
    if owed.is_empty() {
        return Ok(items);
    }
    let mut catalog: HashMap<String, CullRatingUpdate> = owed_gradings(store, &owed)
        .await?
        .into_iter()
        .map(|grading| (grading.raw_path.clone(), grading))
        .collect();
    Ok(items
        .into_iter()
        .map(|item| match catalog.remove(&item.raw_path) {
            Some(held) => CullRatingUpdate {
                rating: if item.preserve_rating {
                    held.rating
                } else {
                    item.rating
                },
                preserve_rating: false,
                label: if item.preserve_label {
                    held.label
                } else {
                    item.label
                },
                preserve_label: item.preserve_label && held.preserve_label,
                pick_status: item.pick_status.or(held.pick_status),
                raw_path: item.raw_path,
            },
            None => item,
        })
        .collect())
}

/// Writes the catalog grading of the owed `photos` into their sidecars, a
/// few at a time under the grading lock, and returns how many stay owed.
async fn flush_owed(store: &redlnx_catalog::Store, photos: &[String]) -> Result<usize, String> {
    let mut left = 0;
    for chunk in photos.chunks(32) {
        let _gradings = grading_writes().lock().await;
        // A save since the listing may have written some of them already.
        let listed: HashSet<PathBuf> = security_block::listed(Feature::Metadata)
            .into_iter()
            .collect();
        let owed: Vec<String> = chunk
            .iter()
            .filter(|photo| listed.contains(Path::new(photo.as_str())))
            .cloned()
            .collect();
        let items = owed_gradings(store, &owed).await?;
        if items.is_empty() {
            continue;
        }
        let (save, _) = save_gradings(items, Some(store)).await?;
        left += save.offline + save.unwritten;
    }
    Ok(left)
}

/// A sidecar landed in these folders: the gradings they still owe are written
/// behind the save, off the command.
fn flush_owed_beside(written: &[String]) {
    let folders: HashSet<&Path> = written
        .iter()
        .filter_map(|path| Path::new(path).parent())
        .collect();
    let owed: Vec<PathBuf> = security_block::listed(Feature::Metadata)
        .into_iter()
        .filter(|path| path.parent().is_some_and(|folder| folders.contains(folder)))
        .collect();
    let fresh: HashSet<PathBuf> = {
        let mut tried = tried_folders()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let fresh: HashSet<PathBuf> = owed
            .iter()
            .filter_map(|path| path.parent())
            .filter(|folder| !tried.contains(*folder))
            .map(Path::to_path_buf)
            .collect();
        tried.extend(fresh.iter().cloned());
        fresh
    };
    let owed: Vec<String> = owed
        .iter()
        .filter(|path| path.parent().is_some_and(|folder| fresh.contains(folder)))
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    if owed.is_empty() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let flushed = match super::library::library_pool().await {
            Ok(pool) => flush_owed(&redlnx_catalog::Store::new(pool), &owed).await,
            Err(error) => Err(error),
        };
        match flushed {
            Ok(0) => {}
            Ok(left) => tracing::warn!(left, "owed rating sidecars still not written"),
            Err(error) => tracing::warn!(%error, "owed rating sidecars not written"),
        }
    });
}

/// Writes each item's grading into its sidecar, the canonical home of
/// rating/pick/label, then
/// indexes it in `ratings_flags`. A sidecar that cannot take it now (photo
/// not reachable, place read-only or refused) leaves the grading in the
/// catalog alone and the photo listed as owed in System status, written again
/// on Retry or once a sidecar lands in its folder. Without a library, or for
/// a photo the catalog has never seen, only the file can hold it.
///
/// Returns the save and the photos whose sidecar was written.
pub(crate) async fn save_gradings(
    items: Vec<CullRatingUpdate>,
    store: Option<&redlnx_catalog::Store>,
) -> Result<(GradingSave, Vec<String>), String> {
    let read_back = store.is_some();
    // The writes and their read-back touch the photo volume: off the async
    // workers.
    let published = tauri::async_runtime::spawn_blocking(move || write_ratings(items, read_back))
        .await
        .map_err(|error| format!("Rating write task failed: {error}"))??;
    let PublishedRatings {
        written,
        flags,
        offline,
        failed,
    } = published;

    let mut held: HashSet<String> = HashSet::new();
    if let Some(store) = store {
        index_written_ratings(store, &written, &flags)
            .await
            .map_err(|error| {
                format!(
                    "{} sidecars published; index not updated: {error}. Reconcile from sidecars; do not repeat the edit.",
                    written.len()
                )
            })?;
        let unwritten: Vec<&CullRatingUpdate> = offline
            .iter()
            .chain(failed.iter().map(|(item, _, _)| item))
            .collect();
        let paths: Vec<String> = unwritten.iter().map(|item| item.raw_path.clone()).collect();
        let assets = store
            .asset_ids_for_paths(&paths)
            .await
            .map_err(|error| error.to_string())?;
        for item in unwritten {
            let Some(asset_id) = assets.get(&item.raw_path) else {
                continue;
            };
            let (mask, encoded) = requested_flags(item);
            store
                .patch_ratings_flags(*asset_id, mask, encoded)
                .await
                .map_err(|error| format!("Rating not saved for {}: {error}", item.raw_path))?;
            held.insert(item.raw_path.clone());
        }
    }

    let offline_held: Vec<&CullRatingUpdate> = offline
        .iter()
        .filter(|item| held.contains(&item.raw_path))
        .collect();
    let offline_folders: HashSet<String> = offline_held
        .iter()
        .filter_map(|item| Path::new(&item.raw_path).parent())
        .map(|folder| folder.to_string_lossy().into_owned())
        .collect();
    let save = GradingSave {
        saved: written
            .iter()
            .cloned()
            .chain(held.iter().cloned())
            .collect(),
        offline: offline_held.len(),
        offline_folders: offline_folders.into_iter().collect(),
        unwritten: failed
            .iter()
            .filter(|(item, _, _)| held.contains(&item.raw_path))
            .count(),
    };
    // Listed behind the save, which does not wait on the list being saved
    // and sent.
    if !offline.is_empty() || !failed.is_empty() {
        tauri::async_runtime::spawn_blocking(move || list_owed(&held, &offline, &failed));
    }
    Ok((save, written))
}

/// The catalog bits a request sets: only the axes it carries.
fn requested_flags(item: &CullRatingUpdate) -> (i32, i32) {
    let mut mask = 0;
    if !item.preserve_rating {
        mask |= flags::RATING_MASK;
    }
    if !item.preserve_label {
        mask |= flags::COLOR_LABEL_MASK;
    }
    if item.pick_status.is_some() {
        mask |= flags::PICK_BIT | flags::REJECT_BIT;
    }
    (
        mask,
        flags::encode(Some(item.rating), item.pick_status, item.label.as_deref()),
    )
}

/// Lists in System status the sidecars this save did not write: by photo when
/// the catalog holds the grading (what Retry writes again), by sidecar when
/// nothing does.
fn list_owed(
    held: &HashSet<String>,
    offline: &[CullRatingUpdate],
    failed: &[(CullRatingUpdate, PathBuf, redlnx_common::PhotoStyleError)],
) {
    let unreachable = std::io::Error::new(
        std::io::ErrorKind::NotFound,
        "photo not found: drive not connected or file moved",
    );
    let mut writes: Vec<(&Path, &Path, &(dyn std::error::Error + 'static))> = offline
        .iter()
        .filter(|item| held.contains(&item.raw_path))
        .map(|item| {
            let photo = Path::new(&item.raw_path);
            (
                photo,
                photo,
                &unreachable as &(dyn std::error::Error + 'static),
            )
        })
        .collect();
    writes.extend(failed.iter().map(|(item, xmp_path, error)| {
        let listed = if held.contains(&item.raw_path) {
            Path::new(&item.raw_path)
        } else {
            xmp_path.as_path()
        };
        (
            listed,
            xmp_path.as_path(),
            error as &(dyn std::error::Error + 'static),
        )
    }));
    // One list update for the batch: a large offline or read-only save would
    // otherwise rewrite and resend the whole list once per photo.
    security_block::record_writes(Feature::Metadata, &writes);
}

/// What a rating write left on disk: the photos whose sidecar it published
/// with the flags each now holds, the photos not reachable, and the sidecars
/// that refused the write.
struct PublishedRatings {
    written: Vec<String>,
    flags: HashMap<String, i32>,
    offline: Vec<CullRatingUpdate>,
    failed: Vec<(CullRatingUpdate, PathBuf, redlnx_common::PhotoStyleError)>,
}

/// Write each reachable item's grading into its sidecar, past any failure,
/// then (with `read_back`) read the flags back from the published sidecars.
///
/// The flags come from the file, not the request: the writer preserves a pick
/// the request does not carry, so only the read-back keeps index and file equal.
fn write_ratings(
    items: Vec<CullRatingUpdate>,
    read_back: bool,
) -> Result<PublishedRatings, String> {
    let (reachable, offline): (Vec<_>, Vec<_>) = items
        .into_iter()
        .partition(|item| Path::new(&item.raw_path).exists());
    let targets: Vec<(CullRatingUpdate, PathBuf)> = reachable
        .into_iter()
        .map(|item| {
            let xmp_path = redlnx_xmp::writable_sidecar_path(Path::new(&item.raw_path));
            (item, xmp_path)
        })
        .collect();
    let mut destinations = HashSet::new();
    for (_, path) in &targets {
        let key = redlnx_common::canonical_io::canonical_path_key(path)
            .map_err(|error| error.to_string())?;
        if !destinations.insert(key) {
            return Err(format!("Duplicate rating destination: {}", path.display()));
        }
    }

    let writer = XmpWriter::new();
    let mut written: Vec<String> = Vec::new();
    let mut failed = Vec::new();
    let mut landed: Vec<PathBuf> = Vec::new();
    for (item, xmp_path) in targets {
        let result = redlnx_xmp::claim_sidecar(Path::new(&item.raw_path))
            .map_err(redlnx_common::PhotoStyleError::from)
            .and_then(|_| {
                writer.write_grading(
                    &xmp_path,
                    (!item.preserve_rating).then_some(item.rating.clamp(0, 5)),
                    (!item.preserve_label).then_some(item.label.as_deref()),
                    item.pick_status,
                )
            });
        match result {
            Err(error) if !matches!(&error, redlnx_common::PhotoStyleError::Io(io) if redlnx_common::canonical_io::was_published(io)) =>
            {
                failed.push((item, xmp_path, error));
                continue;
            }
            Err(error) => {
                tracing::warn!(path = %xmp_path.display(), %error, "rating sidecar published, durability uncertain");
            }
            Ok(()) => {}
        }
        written.push(item.raw_path);
        landed.push(xmp_path);
    }
    // Neither the photo nor its sidecar is owed any more; one list update for
    // the batch.
    let resolved: Vec<&Path> = written
        .iter()
        .map(Path::new)
        .chain(landed.iter().map(PathBuf::as_path))
        .collect();
    security_block::resolve_all(Feature::Metadata, &resolved);

    let flags = if read_back {
        written
            .iter()
            .filter_map(|raw_path| {
                super::ingest_probe::sidecar_ratings_flags(Path::new(raw_path))
                    .map(|flags| (raw_path.clone(), flags))
            })
            .collect()
    } else {
        HashMap::new()
    };
    Ok(PublishedRatings {
        written,
        flags,
        offline,
        failed,
    })
}

/// Mirror the flags read back from the published sidecars into
/// `ratings_flags`, in one statement.
async fn index_written_ratings(
    store: &redlnx_catalog::Store,
    raw_paths: &[String],
    flags: &HashMap<String, i32>,
) -> Result<(), String> {
    if raw_paths.is_empty() {
        return Ok(());
    }
    let assets = store
        .asset_ids_for_paths(raw_paths)
        .await
        .map_err(|error| error.to_string())?;
    let mut rows: HashMap<uuid::Uuid, i32> = HashMap::new();
    let mut unreadable = None;
    for (raw_path, asset_id) in assets {
        match flags.get(&raw_path) {
            Some(flags) => {
                rows.insert(asset_id, *flags);
            }
            None => {
                unreadable.get_or_insert(raw_path);
            }
        }
    }
    let rows: Vec<(uuid::Uuid, i32)> = rows.into_iter().collect();
    store
        .set_ratings_flags(&rows)
        .await
        .map_err(|error| error.to_string())?;
    match unreadable {
        Some(raw_path) => Err(format!("Cannot read published ratings for {raw_path}")),
        None => Ok(()),
    }
}
