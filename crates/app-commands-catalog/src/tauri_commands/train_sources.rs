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

//! Train-from-library commands. One resolver classifies the flagged catalog
//! develops and XMP sidecars for both pre-flight counts and trainer inputs.
//!
//! The whole Review plan (counters, genre, mono/mask shares, stable samples)
//! comes from one pass over the develops' metadata; no pixel is decoded here,
//! previews are a separate frontend request.

use chrono::{DateTime, Utc};
use redlnx_catalog::train_sources::ScoredJobPhoto;
use redlnx_catalog::{NativeDevelopEnvelope, Store, TrainSourceDevelop, TrainSourceRow};
use redlnx_common::{DevelopSettings, StyleProfile};
use redlnx_engine::adaptive_model::{covers, kind_scores};
use redlnx_engine::genre::detect_genre_from_texts;
use redlnx_engine::profiling::analysis::{
    analyze_adjustment_masks, is_training_neutral_adjustments,
};
use redlnx_engine::profiling::catalog_source::preview_sample_rank;
use redlnx_ml::scene_labels::{scene_label_for_type, scene_type_from_axes};
use redlnx_ml::scene_multiaxis::prediction_from_flat;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use tauri::Manager;
use uuid::Uuid;

/// How many stable RAW samples a source offers the Review.
const LIBRARY_PLAN_SAMPLES: usize = 4;

async fn store() -> Result<Store, String> {
    Ok(Store::new(super::library::library_pool().await?))
}

/// The stable identity of a Library source across runs (display names change
/// and collide): plan rows, genre edits and collection requests use it.
pub fn library_source_id(kind: &str, key: &str) -> String {
    format!("library:{kind}:{key}")
}

#[derive(serde::Serialize)]
pub struct LibraryTrainSource {
    pub id: String,
    pub kind: String,
    pub key: String,
    pub name: String,
    pub total: i64,
    pub with_develop: i64,
    pub eligible: i64,
    pub native: i64,
    pub lrcat: i64,
    pub xmp: i64,
    pub excluded: i64,
    pub estimated_items: i64,
    pub suggested_genre: String,
    pub recommended_style_name: String,
    /// Share of the eligible corpus, 0..1. `None` when nothing is eligible:
    /// unknown, not zero.
    pub monochrome_ratio: Option<f32>,
    pub mask_usage_ratio: Option<f32>,
    /// RAW paths, never sidecars: each sample is its asset's RAW-first photo
    /// file, so `IMG_0001.xmp` shows `IMG_0001.ARW`.
    pub sample_paths: Vec<String>,
}

#[derive(Debug)]
enum ResolvedDevelop {
    Catalog(Box<redlnx_app::profiling_core::CatalogDevelopInput>),
    /// An eligible sidecar, with the edit it carries.
    Xmp {
        path: String,
        adjustments: Box<DevelopSettings>,
    },
    ExcludedBridge,
    Excluded,
    Missing,
}

#[tauri::command]
pub async fn library_train_include_set(
    kind: String,
    key: String,
    included: bool,
) -> Result<(), String> {
    let store = store().await?;
    match kind.as_str() {
        redlnx_catalog::TRAIN_SOURCE_COLLECTION => {
            let id: Uuid = key.parse().map_err(|e| format!("bad id: {e}"))?;
            store
                .collection_set_train_include(id, included)
                .await
                .map_err(|e| e.to_string())
        }
        redlnx_catalog::TRAIN_SOURCE_FOLDER => store
            .folder_set_train_include(&key, included)
            .await
            .map_err(|e| e.to_string()),
        other => Err(format!("unknown train source kind '{other}'")),
    }
}

fn catalog_input(
    row: &TrainSourceDevelop,
    adjustments: DevelopSettings,
    saved_at: Option<DateTime<Utc>>,
    source: &str,
) -> ResolvedDevelop {
    ResolvedDevelop::Catalog(Box::new(redlnx_app::profiling_core::CatalogDevelopInput {
        raw_path: row.raw_path.clone(),
        content_fingerprint: row
            .content_fingerprint
            .as_ref()
            .map(|value| format!("blake3:{value}")),
        adjustments,
        saved_at,
        source: source.to_string(),
    }))
}

fn lrcat_adjustments(value: &serde_json::Value) -> Option<DevelopSettings> {
    (value.get("schema")?.as_str()? == "lightroom-adjustments-v1")
        .then(|| value.get("adjustments"))
        .flatten()
        .and_then(|adjustments| serde_json::from_value(adjustments.clone()).ok())
}

fn resolve_develop(row: &TrainSourceDevelop) -> ResolvedDevelop {
    let native = row
        .adjustments
        .clone()
        .and_then(NativeDevelopEnvelope::from_value);

    if let Some(native) = native {
        // A develop its writers made (a style, the Auto) says nothing of the
        // photographer until a lever is corrected; the develop's record tells.
        if redlnx_engine::develop_record::is_machine_only(&native.adjustments) {
            return ResolvedDevelop::ExcludedBridge;
        }
        if is_training_neutral_adjustments(&native.adjustments) {
            return ResolvedDevelop::Excluded;
        }
        return catalog_input(
            row,
            native.adjustments,
            Some(native.saved_at),
            redlnx_catalog::NATIVE_DEVELOP_SOURCE,
        );
    }

    // Develops imported from an lrcat have no trustworthy edit timestamp: they
    // are weighted without recency, under their own `lrcat` carrier label.
    if let Some(adjustments) = row.adjustments.as_ref().and_then(lrcat_adjustments) {
        // The version the photo opens on: an XMP written after the catalog's
        // last touch is the newer develop.
        if let Some(xmp) = row
            .xmp_path
            .as_deref()
            .filter(|path| xmp_outranks_lrcat(Path::new(path), row.lrcat_touched_unix))
        {
            return sidecar_develop(xmp.to_string());
        }
        if is_training_neutral_adjustments(&adjustments) {
            return ResolvedDevelop::Excluded;
        }
        return catalog_input(row, adjustments, None, "lrcat");
    }

    if let Some(xmp) = row.xmp_path.clone() {
        let resolved = sidecar_develop(xmp);
        if !matches!(resolved, ResolvedDevelop::Excluded) {
            return resolved;
        }
        return embedded_develop_row(row).unwrap_or(ResolvedDevelop::Excluded);
    }

    embedded_develop_row(row).unwrap_or(ResolvedDevelop::Missing)
}

/// Embedded XMP develop inside a DNG, TIFF or JPEG when no sidecar provides
/// one; returns `None` immediately for camera RAWs without opening disk.
fn embedded_develop_row(row: &TrainSourceDevelop) -> Option<ResolvedDevelop> {
    use redlnx_app::profiling_core::{SidecarExclusion, sidecar_exclusion};
    let (adjustments, ts) = redlnx_xmp::load_embedded_training_develop(Path::new(&row.raw_path))?;
    let saved_at = ts.and_then(|secs| DateTime::from_timestamp(secs, 0));
    Some(match sidecar_exclusion(&adjustments) {
        None => catalog_input(row, adjustments, saved_at, "xmp"),
        Some(SidecarExclusion::BridgeApplied) => ResolvedDevelop::ExcludedBridge,
        Some(_) => ResolvedDevelop::Excluded,
    })
}

/// The develop a sidecar carries; one the hygiene rejects excludes the row
/// like a neutral catalog develop, our own uncorrected write as such.
fn sidecar_develop(path: String) -> ResolvedDevelop {
    use redlnx_app::profiling_core::{SidecarExclusion, sidecar_exclusion};
    let Ok(adjustments) = redlnx_xmp::parse_xmp(Path::new(&path)) else {
        return ResolvedDevelop::Excluded;
    };
    match sidecar_exclusion(&adjustments) {
        None => ResolvedDevelop::Xmp {
            path,
            adjustments: Box::new(adjustments),
        },
        Some(SidecarExclusion::BridgeApplied) => ResolvedDevelop::ExcludedBridge,
        Some(_) => ResolvedDevelop::Excluded,
    }
}

/// The opening rule (`redlnx_xmp::foreign_sidecar_yields`) for a photo with a
/// develop imported from an lrcat. A file last written before the touch cannot
/// outrank it, so most sidecars are never read.
fn xmp_outranks_lrcat(path: &Path, touched_unix: Option<i64>) -> bool {
    let Ok(modified) = std::fs::metadata(path).and_then(|meta| meta.modified()) else {
        return false;
    };
    let modified = DateTime::<Utc>::from(modified).timestamp();
    if touched_unix.is_some_and(|touched| modified <= touched) {
        return false;
    }
    std::fs::read_to_string(path)
        .is_ok_and(|content| !redlnx_xmp::foreign_sidecar_yields(&content, touched_unix))
}

/// What one pass over a source's develops yields: the carrier counters plus
/// the eligible material the plan is derived from.
#[derive(Default)]
struct LibrarySourceSummary {
    native: i64,
    lrcat: i64,
    xmp: i64,
    excluded: i64,
    eligible: Vec<DevelopSettings>,
    eligible_raw_paths: Vec<String>,
}

impl LibrarySourceSummary {
    fn count(&mut self, raw_path: &str, resolved: ResolvedDevelop) {
        let adjustments = match resolved {
            ResolvedDevelop::Catalog(input) => {
                if input.source == redlnx_catalog::NATIVE_DEVELOP_SOURCE {
                    self.native += 1;
                } else if input.source == "lrcat" {
                    self.lrcat += 1;
                } else if input.source == "xmp" {
                    self.xmp += 1;
                }
                input.adjustments
            }
            ResolvedDevelop::Xmp { adjustments, .. } => {
                self.xmp += 1;
                *adjustments
            }
            ResolvedDevelop::ExcludedBridge | ResolvedDevelop::Excluded => {
                self.excluded += 1;
                return;
            }
            ResolvedDevelop::Missing => return,
        };
        self.eligible_raw_paths.push(raw_path.to_string());
        self.eligible.push(adjustments);
    }

    fn eligible_count(&self) -> i64 {
        self.eligible.len() as i64
    }

    /// Share of the eligible corpus matching `signal`, rounded like every other
    /// suggestion ratio. `None` on an empty corpus: unknown, not zero.
    fn eligible_share(&self, signal: impl Fn(&DevelopSettings) -> bool) -> Option<f32> {
        let total = self.eligible.len();
        if total == 0 {
            return None;
        }
        let matched = self.eligible.iter().filter(|value| signal(value)).count();
        Some(((matched as f32 / total as f32) * 1000.0).round() / 1000.0)
    }

    /// Stable sample RAWs: the deterministic preview rank, so two runs over an
    /// unchanged source show the same photos in the same order.
    fn sample_paths(&self, seed: &str, request_id: &str) -> Vec<String> {
        let mut ranked: Vec<(u64, &String)> = self
            .eligible_raw_paths
            .iter()
            .map(|path| (preview_sample_rank(seed, request_id, path), path))
            .collect();
        ranked.sort_unstable();
        ranked
            .into_iter()
            .take(LIBRARY_PLAN_SAMPLES)
            .map(|(_, path)| path.clone())
            .collect()
    }
}

fn summarize_source(develops: &[TrainSourceDevelop]) -> LibrarySourceSummary {
    let mut summary = LibrarySourceSummary::default();
    for row in develops {
        summary.count(&row.raw_path, resolve_develop(row));
    }
    summary
}

fn library_train_source(row: TrainSourceRow, summary: LibrarySourceSummary) -> LibraryTrainSource {
    let id = library_source_id(&row.kind, &row.key);
    let genre = detect_genre_from_texts(
        std::iter::once(row.name.as_str())
            .chain(summary.eligible_raw_paths.iter().map(|path| path.as_str())),
    );
    let sample_paths = summary.sample_paths(&row.key, &id);
    LibraryTrainSource {
        eligible: summary.eligible_count(),
        estimated_items: summary.eligible_count(),
        with_develop: summary.native + summary.lrcat + summary.xmp + summary.excluded,
        native: summary.native,
        lrcat: summary.lrcat,
        xmp: summary.xmp,
        excluded: summary.excluded,
        suggested_genre: genre.display_name().to_string(),
        recommended_style_name: row.name.clone(),
        monochrome_ratio: summary.eligible_share(DevelopSettings::is_blackwhite),
        mask_usage_ratio: summary
            .eligible_share(|value| analyze_adjustment_masks(value).has_any_masks),
        sample_paths,
        id,
        kind: row.kind,
        key: row.key,
        name: row.name,
        total: row.total,
    }
}

#[tauri::command]
pub async fn library_train_sources() -> Result<Vec<LibraryTrainSource>, String> {
    let store = store().await?;
    let rows: Vec<TrainSourceRow> = store
        .list_train_sources()
        .await
        .map_err(|e| e.to_string())?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let develops = store
            .train_source_develops(&row.kind, &row.key)
            .await
            .map_err(|e| e.to_string())?;
        // Resolving stats and parses sidecars: off the async workers.
        let source = tauri::async_runtime::spawn_blocking(move || {
            let summary = summarize_source(&develops);
            library_train_source(row, summary)
        })
        .await
        .map_err(|error| format!("train source task failed: {error}"))?;
        out.push(source);
    }
    Ok(out)
}

/// Photos corrected by hand in the jobs of one scene type no trained style
/// covers that make the Train page invite the photographer to train a style
/// on them. A starting value, not measured.
const INVITATION_PHOTOS: usize = 150;

/// The jobs of one scene type the Train page invites the photographer to
/// train a style on.
#[derive(serde::Serialize)]
pub struct TrainInvitation {
    /// Their scene type, spelled as [`scene_label_for_type`] spells it.
    pub scene: &'static str,
    /// Their photos corrected by hand, each counted once.
    pub count: usize,
    /// The jobs, by the source kind and key `library_train_include_set` takes.
    pub sources: Vec<LibrarySourceRef>,
}

/// Among the folders and collections whose kind no style trained on this
/// machine covers ([`covers`] on the [`kind_scores`] of their photos with
/// stored scene scores; one taken out of Auto smart covers too), the jobs of the
/// scene type ([`job_scene`]) whose photos corrected by hand are the most,
/// once they are [`INVITATION_PHOTOS`]. A folder counts every photo of it
/// once one has stored scene scores: the scores of a few of its photos tell
/// its scene (`scene_sample` in the develop commands). A collection counts
/// its photos with stored scene scores. A photo is corrected by hand when its
/// develop is one a training learns from ([`resolve_develop`]). No photo is
/// read; a develop kept only in a sidecar is read from it, as for the Train
/// sources. None while no catalog is open: there is no job to invite to.
#[tauri::command]
pub async fn train_invitation(app: tauri::AppHandle) -> Result<Option<TrainInvitation>, String> {
    let state = app.state::<crate::state::AppState>();
    let own =
        redlnx_app::profiling_core::pack::personal::stored(&state.style_library_path)?.own_packs;
    let trained = super::import_apply::own_trained_styles(&state, &own)?;
    let Some(pool) = super::library::library_pool_if_open() else {
        return Ok(None);
    };
    let photos = Store::new(pool)
        .scored_job_photos()
        .await
        .map_err(|error| error.to_string())?;
    tauri::async_runtime::spawn_blocking(move || invitation(&trained, &photos))
        .await
        .map_err(|error| format!("train invitation task failed: {error}"))
}

/// The scene type most of `members` with stored scores have, the type of
/// each photo projected from its stored scores by the scene model's own
/// projection ([`scene_type_from_axes`]); a tie goes to the label first in
/// alphabetical order.
fn job_scene(members: &[&ScoredJobPhoto]) -> Option<&'static str> {
    let mut counts: BTreeMap<&'static str, usize> = BTreeMap::new();
    for scores in members
        .iter()
        .filter_map(|photo| photo.axis_scores.as_deref())
    {
        let scene = scene_type_from_axes(&prediction_from_flat(scores));
        *counts.entry(scene_label_for_type(scene)).or_default() += 1;
    }
    counts
        .into_iter()
        .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(a.0)))
        .map(|(scene, _)| scene)
}

fn invitation(trained: &[StyleProfile], photos: &[ScoredJobPhoto]) -> Option<TrainInvitation> {
    let mut jobs: BTreeMap<(&str, &str), Vec<&ScoredJobPhoto>> = BTreeMap::new();
    for photo in photos {
        jobs.entry((redlnx_catalog::TRAIN_SOURCE_FOLDER, photo.folder.as_str()))
            .or_default()
            .push(photo);
        if photo.axis_scores.is_none() {
            continue;
        }
        for (id, _) in photo.collections.iter() {
            jobs.entry((redlnx_catalog::TRAIN_SOURCE_COLLECTION, id.as_str()))
                .or_default()
                .push(photo);
        }
    }
    let mut corrected: HashMap<Uuid, bool> = HashMap::new();
    let mut scenes: BTreeMap<&'static str, (Vec<LibrarySourceRef>, HashSet<Uuid>)> =
        BTreeMap::new();
    for ((kind, key), members) in jobs {
        let scores = kind_scores(
            members
                .iter()
                .filter_map(|photo| photo.axis_scores.as_deref().map(Vec::as_slice)),
        );
        if trained.iter().any(|style| covers(style, &scores)) {
            continue;
        }
        let Some(scene) = job_scene(&members) else {
            continue;
        };
        let (sources, hand) = scenes.entry(scene).or_default();
        sources.push(LibrarySourceRef {
            kind: kind.to_string(),
            key: key.to_string(),
        });
        for photo in members {
            let id = photo.develop.asset_id;
            let by_hand = *corrected.entry(id).or_insert_with(|| {
                matches!(
                    resolve_develop(&photo.develop),
                    ResolvedDevelop::Catalog(_) | ResolvedDevelop::Xmp { .. }
                )
            });
            if by_hand {
                hand.insert(id);
            }
        }
    }
    scenes
        .into_iter()
        .map(|(scene, (sources, hand))| TrainInvitation {
            scene,
            count: hand.len(),
            sources,
        })
        .filter(|candidate| candidate.count >= INVITATION_PHOTOS)
        .max_by_key(|candidate| candidate.count)
}

/// Which flagged source a Library run declares: all the frontend sends, since
/// the corpus is read from the catalog.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibrarySourceRef {
    pub kind: String,
    pub key: String,
}

/// One declared source's membership in the corpus. Paths name the carrier (a
/// catalog develop by its RAW, a sidecar row by the sidecar); the pack adapter
/// resolves both to one photo identity.
pub struct LibraryCorpusSource {
    pub id: String,
    pub paths: Vec<String>,
}

/// A Library run's corpus, resolved from the Store once for the whole run.
#[derive(Default)]
pub struct LibraryCorpus {
    pub xmp_files: Vec<String>,
    pub catalog_develops: Vec<redlnx_app::profiling_core::CatalogDevelopInput>,
    pub excluded_bridge_applied: u32,
    pub sources: Vec<LibraryCorpusSource>,
}

impl LibraryCorpus {
    /// Take one asset's develop into the corpus: the path its sources list it
    /// by, `None` when it stays out.
    fn admit(&mut self, resolved: ResolvedDevelop) -> Option<String> {
        match resolved {
            ResolvedDevelop::Catalog(input) => {
                let path = input.raw_path.clone();
                self.catalog_develops.push(*input);
                Some(path)
            }
            ResolvedDevelop::Xmp { path, .. } => {
                self.xmp_files.push(path.clone());
                Some(path)
            }
            ResolvedDevelop::ExcludedBridge => {
                self.excluded_bridge_applied += 1;
                None
            }
            ResolvedDevelop::Excluded | ResolvedDevelop::Missing => None,
        }
    }

    /// One source's rows into the corpus: an asset a source before it took
    /// (`members`) is resolved and extracted once and belongs to both.
    fn add_source(
        &mut self,
        id: String,
        rows: &[TrainSourceDevelop],
        members: &mut std::collections::HashMap<Uuid, Option<String>>,
    ) {
        let mut paths = Vec::new();
        for row in rows {
            let member = members
                .entry(row.asset_id)
                .or_insert_with(|| self.admit(resolve_develop(row)));
            paths.extend(member.clone());
        }
        self.sources.push(LibraryCorpusSource { id, paths });
    }
}

/// Resolve the declared sources into one deduplicated corpus plus per-source
/// membership. An asset flagged in two sources is resolved and extracted once
/// and belongs to both; a develop the catalog holds wins, and the sidecar is
/// only the carrier for a row without one.
pub async fn resolve_library_corpus(refs: &[LibrarySourceRef]) -> Result<LibraryCorpus, String> {
    let store = store().await?;
    let mut members = std::collections::HashMap::new();
    let mut corpus = LibraryCorpus::default();
    for reference in refs {
        let rows = store
            .train_source_develops(&reference.kind, &reference.key)
            .await
            .map_err(|error| error.to_string())?;
        corpus.add_source(
            library_source_id(&reference.kind, &reference.key),
            &rows,
            &mut members,
        );
    }
    Ok(corpus)
}

#[cfg(test)]
#[path = "train_sources_tests.rs"]
mod tests;
