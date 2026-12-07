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
// Extracted look preview: the looks block of `alter_ego.json` and the `.cube`
// files beside it (written by the look extraction). The loaded look lives
// in AppState, global across photo swaps; each photo's native `(axis, value)`
// key picks its cube, applied after the adjustments via
// `apply_3d_lut_weighted` at the LookLayer weight. A key without a LookLayer
// is a no-op.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use redlnx_common::{AlterEgo, LookLayer, StyleSemanticSignature, native_look_key};
use redlnx_engine::style_extract::phase;
use redlnx_ml::clip::{ClipVisual, DEFAULT_CLIP_MODEL};
use redlnx_render::{LinearImage, Lut3D, apply_3d_lut_weighted, read_cube};
use serde::Serialize;
use tauri::State;

use crate::state::AppState;

/// AppState slot for the loaded LOOK (global; `None` = no style loaded).
pub type StyleLookState = Mutex<Option<LoadedLook>>;

/// The loaded look: the looks block of `alter_ego.json` plus
/// the cubes resolved next to it. Keyed by the native `"axis:value"` look key
/// (e.g. `"event:wedding"`). Cheap to clone (small maps + `Arc`-shared cubes)
/// so the render path can snapshot it off the lock.
#[derive(Clone, Default)]
pub struct LoadedLook {
    /// The `alter_ego.json` path the user picked (for the UI summary).
    pub source_path: String,
    /// native look key → LookLayer (lut_ref + weight), from the document.
    pub layers: BTreeMap<String, LookLayer>,
    /// native look key → resolved cube. Only keys whose `.cube` read OK appear
    /// here; a missing/garbled cube leaves the key as a no-op (surfaced in the UI).
    pub luts: BTreeMap<String, Arc<Lut3D>>,
    /// Phase prototypes carried by the pack, by look key. Empty on every pack
    /// written before the phase layer and on every scene-keyed source.
    pub prototypes: BTreeMap<String, StyleSemanticSignature>,
}

impl LoadedLook {
    /// The key this photo's look resolves to: the phase when the pack carries
    /// that look, the scene otherwise. One resolution point for the preview,
    /// the thumbnails and the export.
    fn resolved_key<'a>(&self, phase: Option<&'a str>, event: &'a str) -> &'a str {
        match phase.filter(|key| self.layers.contains_key(*key)) {
            Some(key) => key,
            None => event,
        }
    }

    /// Apply the look for this photo to `image` in place, after the
    /// adjustments. False when nothing applied (no key in the looks, or its
    /// cube failed to load).
    pub fn apply_for_scene(
        &self,
        image: &mut LinearImage,
        phase: Option<&str>,
        event: &str,
    ) -> bool {
        let key = self.resolved_key(phase, event);
        match (self.layers.get(key), self.luts.get(key)) {
            (Some(layer), Some(lut)) => {
                apply_3d_lut_weighted(image, lut, layer.weight);
                true
            }
            _ => false,
        }
    }

    /// The look key this photo resolves to and its layer, when the key's cube
    /// loaded: the pair [`Self::post_lut_for_scene`] turns into a `PostLut`, so
    /// a readout names exactly the table the render applies.
    pub fn active_layer(&self, phase: Option<&str>, event: &str) -> Option<(String, LookLayer)> {
        let key = self.resolved_key(phase, event);
        let layer = self.layers.get(key)?;
        self.luts
            .contains_key(key)
            .then(|| (key.to_string(), layer.clone()))
    }

    /// The look for this photo as a render-tail `PostLut` (same lut + weight
    /// `apply_for_scene` applies), for the export path. `None` = no-op key.
    pub fn post_lut_for_scene(
        &self,
        phase: Option<&str>,
        event: &str,
    ) -> Option<redlnx_render::PostLut> {
        let key = self.resolved_key(phase, event);
        match (self.layers.get(key), self.luts.get(key)) {
            (Some(layer), Some(lut)) => Some(redlnx_render::PostLut {
                lut: lut.clone(),
                weight: layer.weight,
            }),
            _ => None,
        }
    }

    /// The serialisable summary the develop UI shows after a load.
    pub fn info(&self) -> StyleLookInfo {
        let scenes: Vec<StyleLookScene> = self
            .layers
            .iter()
            .map(|(scene, layer)| StyleLookScene {
                scene: scene.clone(),
                lut_ref: layer.lut_ref.clone(),
                weight: layer.weight,
                cube_loaded: self.luts.contains_key(scene),
            })
            .collect();
        StyleLookInfo {
            path: self.source_path.clone(),
            scene_count: scenes.len(),
            scenes,
        }
    }
}

/// One scene row of the "loaded style" summary.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct StyleLookScene {
    pub scene: String,
    pub lut_ref: String,
    pub weight: f32,
    /// False when the referenced `.cube` could not be read (the look still
    /// loads; this one scene is a no-op).
    pub cube_loaded: bool,
}

/// What the develop UI shows after "Load my style".
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct StyleLookInfo {
    pub path: String,
    pub scenes: Vec<StyleLookScene>,
    pub scene_count: usize,
}

/// Load the looks block of an `alter_ego.json`, resolve each look's `.cube`
/// beside it, and store the look globally for every develop photo. The
/// parametric block is not read here. A cube that fails to read is reported
/// (`cube_loaded = false`) without failing the load.
#[tauri::command]
pub fn load_style_look(state: State<'_, AppState>, path: String) -> Result<StyleLookInfo, String> {
    let json_path = PathBuf::from(&path);
    let base_dir = json_path
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_default();

    let doc = AlterEgo::load(&json_path)
        .map_err(|e| format!("read alter_ego.json (the canonical alter-ego document): {e}"))?;
    if doc.looks.is_empty() {
        return Err("alter_ego.json has no looks".to_string());
    }
    let layers: BTreeMap<String, LookLayer> = doc
        .looks
        .iter()
        .map(|entry| (entry.key(), entry.layer.clone()))
        .collect();
    let prototypes: BTreeMap<String, StyleSemanticSignature> = doc
        .looks
        .iter()
        .filter_map(|entry| Some((entry.key(), entry.prototype.clone()?)))
        .collect();

    let mut luts: BTreeMap<String, Arc<Lut3D>> = BTreeMap::new();
    for (key, layer) in &layers {
        // lut_ref is `extracted/<slug>`; the cube on disk is `<slug>.cube` in
        // the same folder as alter_ego.json, where the look extraction writes it.
        let stem = layer.lut_ref.rsplit('/').next().unwrap_or(&layer.lut_ref);
        let cube_path = base_dir.join(format!("{stem}.cube"));
        match File::open(&cube_path)
            .map_err(|e| e.to_string())
            .and_then(|f| read_cube(BufReader::new(f)).map_err(|e| e.to_string()))
        {
            Ok(lut) => {
                luts.insert(key.clone(), Arc::new(lut));
            }
            Err(e) => tracing::warn!(
                "look cube unreadable key='{key}' path='{}' err='{e}'",
                cube_path.display()
            ),
        }
    }

    let look = LoadedLook {
        source_path: path,
        layers,
        luts,
        prototypes,
    };
    let info = look.info();
    *state
        .mood_look
        .lock()
        .map_err(|_| "style-look lock poisoned")? = Some(look);
    Ok(info)
}

/// Forget the loaded look — develop renders return to mood-only (or plain).
#[tauri::command]
pub fn clear_style_look(state: State<'_, AppState>) -> Result<(), String> {
    *state
        .mood_look
        .lock()
        .map_err(|_| "style-look lock poisoned")? = None;
    Ok(())
}

/// The currently loaded look summary, or `None` if no style is loaded. The UI
/// calls this on screen open so a reload keeps showing the active style.
#[tauri::command]
pub fn get_style_look_info(state: State<'_, AppState>) -> Result<Option<StyleLookInfo>, String> {
    Ok(state
        .mood_look
        .lock()
        .map_err(|_| "style-look lock poisoned")?
        .as_ref()
        .map(LoadedLook::info))
}

/// Snapshot the loaded look for use off the lock (cheap clone). `None` when no
/// style is loaded → the render look step is a no-op.
pub fn snapshot(state: &AppState) -> Option<LoadedLook> {
    state.mood_look.lock().ok().and_then(|g| g.clone())
}

/// The scene model's scores the catalog keeps for a photo's job neighbours,
/// each `(axis, value, score)` as `ImageFeatures::axis_scores` holds them.
pub type JobScores = std::sync::Arc<Vec<Vec<(String, String, f32)>>>;

/// The scene scores the catalog keeps for the job neighbours of `path`
/// ([`redlnx_catalog::Store::job_neighbours`]), read at open beside the
/// decode. Empty when none has scores or the read fails: the look then keys
/// on the photo alone.
pub async fn read_job_scores(path: &str) -> JobScores {
    let limit = redlnx_engine::adaptive_model::JOB_NEIGHBOURS as i64;
    let read = async {
        let store = redlnx_catalog::Store::new(super::library::develop_open_pool().await?);
        let neighbours = store
            .job_neighbours(path, limit)
            .await
            .map_err(|error| error.to_string())?;
        store
            .axis_scores_by_paths(&neighbours)
            .await
            .map_err(|error| error.to_string())
    };
    match read.await {
        Ok(scores) => JobScores::new(scores),
        Err(error) => {
            tracing::warn!(%error, "look keyed on the photo alone");
            JobScores::default()
        }
    }
}

/// Classify a developed RGB image to the native look key (`"event:<value>"`,
/// the keying the extractor's labeler writes, alter-ego contract D2): the
/// event the photo and its job's kept scores (`job`) score highest together,
/// as the Auto's Smart option reads a job; the photo's own event without
/// them. `None` when the scene model is unavailable or fails; the look is
/// then skipped.
pub fn classify_scene_label(
    img: &image::DynamicImage,
    job: &[Vec<(String, String, f32)>],
) -> Option<String> {
    let model_path = crate::runtime_setup::resolve_scene_classifier_model_path()?;
    // Looks are keyed on the native event axis, which only a multi-axis model
    // emits: without one the look is skipped with a warning.
    let loaded = match redlnx_ml::SceneClassifier::load_preferred_cached_multiaxis(&model_path) {
        Ok(loaded) => loaded,
        Err(error) => {
            tracing::warn!("look scene-conditioning skipped (no-op): {error}");
            return None;
        }
    };
    let axes = loaded.model.classify_with_axes(img).ok()?.1?;
    let event = if job.is_empty() {
        axes.prediction.event
    } else {
        use redlnx_engine::adaptive_model::{kind_scores, kind_top};
        let own = axes.flatten();
        let photos = std::iter::once(own.as_slice()).chain(job.iter().map(Vec::as_slice));
        kind_top(&kind_scores(photos), "event")
    }?;
    Some(native_look_key("event", &event))
}

/// The phase key this photo claims from the loaded pack's prototypes, or `None`
/// when the pack carries none, the CLIP model differs, or no prototype clears
/// [`phase::PHASE_MIN_COSINE`] — every one of which falls back to the scene key
/// and the look the pack already had.
///
/// `photo_path` lets an already-indexed Library embedding serve the query
/// instead of a second forward pass; a photo outside the Library is embedded
/// from the developed preview.
pub fn resolve_phase_key(
    img: &image::DynamicImage,
    look: &LoadedLook,
    photo_path: &std::path::Path,
) -> Option<String> {
    if look.prototypes.is_empty() {
        return None;
    }
    let started = std::time::Instant::now();
    let (embedding, source) = photo_embedding(img, photo_path)?;
    let candidates = look
        .prototypes
        .iter()
        .map(|(key, prototype)| (key.as_str(), prototype));
    let hit = phase::nearest_prototype(&embedding, candidates, DEFAULT_CLIP_MODEL);
    let elapsed_ms = started.elapsed().as_millis();
    match hit {
        Some((key, cosine)) => {
            redlnx_common::trace_event!(
                "look_key",
                "look key phase='{key}' cosine={cosine:.4} embedding={source} {elapsed_ms}ms"
            );
            Some(key.to_string())
        }
        None => {
            redlnx_common::trace_event!(
                "look_key",
                "look key phase=none (no prototype over {:.2}) embedding={source} {elapsed_ms}ms",
                phase::PHASE_MIN_COSINE
            );
            None
        }
    }
}

/// The photo's CLIP vector and its source: the Library index first, else the
/// develop preview embedded through the cached visual tower.
fn photo_embedding(
    img: &image::DynamicImage,
    photo_path: &std::path::Path,
) -> Option<(Vec<f32>, &'static str)> {
    let path = photo_path.to_string_lossy().into_owned();
    // The app's open pool, on the runtime its connections belong to; the
    // render path never opens the catalog itself.
    let indexed = match super::library::library_pool_if_open() {
        Some(pool) => tauri::async_runtime::block_on(
            redlnx_catalog::Store::new(pool)
                .embeddings_for_paths(std::slice::from_ref(&path), DEFAULT_CLIP_MODEL),
        )
        .map_err(|error| error.to_string()),
        None => Err("the catalog is not open".to_string()),
    };
    // Log why the index did not serve: a miss is normal, a refused query is not.
    match indexed {
        Ok(indexed) => match indexed.into_values().next() {
            Some(embedding) => return Some((embedding, "library")),
            None => tracing::info!(
                target: "redlnx_app::look",
                "look phase: no indexed embedding for '{path}' — embedding the preview"
            ),
        },
        Err(error) => tracing::warn!(
            target: "redlnx_app::look",
            "look phase: library index unavailable ({error}) — embedding the preview"
        ),
    }
    let sample = phase::clip_sample(img, 0);
    // A device lost under the embedding: its session reopens on the new
    // device and the embedding runs once more.
    let embedded = redlnx_common::resource_budget::retry_after_device_loss(|| {
        let visual = ClipVisual::load_accelerated_cached()?.model;
        let sample = sample.clone();
        let thread = redlnx_ml::spawn_onnx_inference_thread("look-phase-clip", move || {
            visual.embed_images(std::slice::from_ref(&sample))
        })
        .map_err(|error| error.to_string())?;
        thread
            .join()
            .map_err(|_| "look phase embed panicked".to_string())?
            .map_err(|error| error.to_string())
    });
    match embedded {
        Ok(mut embeddings) if !embeddings.is_empty() => Some((embeddings.remove(0), "preview")),
        Ok(_) => None,
        Err(error) => {
            tracing::warn!("look phase embed skipped (no-op): {error}");
            None
        }
    }
}
