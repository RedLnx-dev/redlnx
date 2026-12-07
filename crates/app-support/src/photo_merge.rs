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

//! Shared job and publication lifecycle for the distinct RAW merge engines.

use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use redlnx_catalog::{AssetCard, PhotoMeta, Store};
use redlnx_engine::hdr_merge::HdrOptions;
use redlnx_engine::panorama_merge::{PanoramaOptions, PanoramaRegistration};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::command_support::job_control::JobControl;
use crate::governor::{JobKind, governor};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MergeKind {
    #[default]
    Hdr,
    Panorama,
}

impl MergeKind {
    pub fn role(self) -> &'static str {
        match self {
            Self::Hdr => "hdr",
            Self::Panorama => "panorama",
        }
    }

    fn suffix(self) -> &'static str {
        match self {
            Self::Hdr => "-HDR",
            Self::Panorama => "-Pano",
        }
    }
}

/// Engine options: a change invalidates the prepared merge.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default)]
pub struct MergeOptions {
    pub panorama: PanoramaOptions,
    pub hdr: HdrOptions,
}

#[derive(Clone, Default, Serialize)]
pub struct MergeStatus {
    pub kind: MergeKind,
    pub running: bool,
    pub phase: String,
    pub done: usize,
    pub total: usize,
    pub error: Option<String>,
    pub output: Option<String>,
    pub asset: Option<AssetCard>,
    pub preview_id: Option<Uuid>,
    pub summary: Option<MergeSummary>,
}

/// What the dialog shows about a prepared merge.
#[derive(Clone, Serialize)]
pub struct MergeSummary {
    pub width: u64,
    pub height: u64,
    /// HDR only, in source order: exposure in EV relative to the longest one.
    pub source_ev: Vec<f32>,
    /// The basic develop values Auto Tone applies.
    pub tone: serde_json::Value,
}

struct PreparedMerge {
    id: Uuid,
    kind: MergeKind,
    _directory: tempfile::TempDir,
    path: PathBuf,
    output: PathBuf,
    sources: Vec<AssetCard>,
    metadata: PhotoMeta,
    recipe: serde_json::Value,
    preview: redlnx_engine::merge_preview::MergePreview,
    published: AtomicBool,
}

static CONTROL: JobControl<MergeStatus> = JobControl::new();
static PREPARED: Mutex<Option<Arc<PreparedMerge>>> = Mutex::new(None);
/// Last panorama registration keyed by its ordered source paths, so changing
/// only the projection or crop skips decoding and matching.
static PANORAMA: Mutex<Option<(Vec<PathBuf>, Arc<PanoramaRegistration>)>> = Mutex::new(None);

pub fn status() -> MergeStatus {
    MergeStatus {
        running: CONTROL.is_running(),
        ..CONTROL.last_cloned().unwrap_or_default()
    }
}

pub fn cancel() {
    CONTROL.request_pause();
}

pub fn begin(kind: MergeKind) -> Result<(), String> {
    if CONTROL.set_running(true) {
        return Err("A photo merge is already running".into());
    }
    CONTROL.clear_pause();
    CONTROL.set_last(MergeStatus {
        kind,
        phase: "waiting".into(),
        total: 100,
        ..Default::default()
    });
    match PREPARED.lock() {
        Ok(mut prepared) => *prepared = None,
        Err(error) => {
            CONTROL.set_running(false);
            return Err(error.to_string());
        }
    }
    Ok(())
}

pub fn finish(result: Result<(), String>) {
    let mut last = status();
    if let Err(error) = result {
        last.phase = if CONTROL.pause_requested() {
            "cancelled"
        } else {
            "error"
        }
        .into();
        last.error = Some(error);
    }
    last.running = false;
    CONTROL.set_last(last);
    CONTROL.set_running(false);
}

fn check_cancelled() -> Result<(), String> {
    if CONTROL.pause_requested() {
        Err("Photo merge cancelled".into())
    } else {
        Ok(())
    }
}

pub async fn prepare(
    store: Store,
    ids: Vec<Uuid>,
    kind: MergeKind,
    options: MergeOptions,
    probe: fn(&Path) -> PhotoMeta,
    notify: impl Fn(MergeStatus) + Send + Sync + 'static,
) -> Result<(), String> {
    if ids.len() < 2 || ids.len() > 32 || ids.iter().collect::<HashSet<_>>().len() != ids.len() {
        return Err("Select between 2 and 32 distinct RAW photos".into());
    }
    let cards = store
        .asset_master_cards_by_ids(&ids)
        .await
        .map_err(|e| e.to_string())?;
    let sources = ids
        .iter()
        .map(|id| {
            cards
                .iter()
                .find(|card| card.asset_id == *id && matches!(card.kind.as_str(), "raw" | "dng"))
                .cloned()
                .ok_or_else(|| format!("Merge source {id} is missing or is not a RAW photo"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let prepared = tokio::task::spawn_blocking(move || {
        check_cancelled()?;
        let paths: Vec<PathBuf> = sources
            .iter()
            .map(|card| PathBuf::from(&card.path))
            .collect();
        for path in &paths {
            let metadata = path
                .metadata()
                .map_err(|e| format!("Cannot read merge source {}: {e}", path.display()))?;
            if !metadata.is_file() {
                return Err(format!("Merge source is not a file: {}", path.display()));
            }
        }
        // Collections can span directories. The first selected source owns the output.
        let first = &paths[0];
        let parent = first.parent().ok_or("Merge source has no parent folder")?;
        let stem = first.file_stem().ok_or("Merge source has no filename")?;
        let output = (1..1000)
            .map(|n| {
                let mut name = stem.to_os_string();
                name.push(kind.suffix());
                if n > 1 {
                    name.push(format!("-{n}"));
                }
                name.push(".dng");
                parent.join(name)
            })
            .find(|candidate| !candidate.exists())
            .ok_or("No free merge output name")?;
        let cache = crate::app_paths::default_app_data_dir().join("merge-previews");
        std::fs::create_dir_all(&cache).map_err(|e| e.to_string())?;
        let directory = tempfile::Builder::new()
            .prefix("merge-")
            .tempdir_in(&cache)
            .map_err(|e| e.to_string())?;
        let path = directory.path().join("merged.dng");
        let lease = governor().try_enter_foreground();
        let mut quota = governor().acquire_blocking_leased(JobKind::Export, lease.as_ref())?;
        let budget = crate::export_budget::plan(&paths, &[None], quota.decode_workers.max(1));
        if budget.photo_cost_bytes == 0 {
            return Err("Cannot estimate the merge source dimensions".into());
        }
        let memory_bytes = match kind {
            MergeKind::Hdr => budget.photo_cost_bytes,
            MergeKind::Panorama => budget
                .photo_cost_bytes
                .max(redlnx_engine::panorama_merge::working_memory_bytes(&paths)?),
        };
        let _memory =
            redlnx_common::resource_budget::ram(redlnx_common::resource_budget::Part::Render)
                .acquire(memory_bytes, || CONTROL.pause_requested())
                .ok_or("Photo merge cancelled")?;
        let pool = crate::job_runner::build_worker_pool("photo-merge", quota.decode_workers)?;
        let mut last_report = Instant::now();
        let mut last_stage = "";
        let mut progress = |stage: &'static str, fraction: f32| {
            if stage == last_stage
                && last_report.elapsed() < Duration::from_millis(250)
                && fraction < 1.0
            {
                return;
            }
            last_stage = stage;
            last_report = Instant::now();
            CONTROL.set_last(MergeStatus {
                kind,
                phase: stage.into(),
                done: (fraction * 100.0) as usize,
                total: 100,
                output: Some(output.display().to_string()),
                ..Default::default()
            });
            notify(status());
        };
        let (recipe, preview) = quota.run(|_| {
            pool.install(|| {
                let recipe = match kind {
                    MergeKind::Hdr => redlnx_engine::hdr_merge::merge_hdr(
                        &paths,
                        &path,
                        options.hdr,
                        &|| CONTROL.pause_requested(),
                        &mut |p| progress(p.stage, p.fraction),
                    )
                    .and_then(|result| serde_json::to_value(result).map_err(|e| e.to_string())),
                    MergeKind::Panorama => panorama_registration(&paths, &cache, &mut progress)
                        .and_then(|registration| {
                            registration.render(
                                &path,
                                options.panorama,
                                &|| CONTROL.pause_requested(),
                                &mut |p| progress(p.stage, p.fraction),
                            )
                        })
                        .and_then(|result| serde_json::to_value(result).map_err(|e| e.to_string())),
                }?;
                check_cancelled()?;
                progress("rendering", 1.0);
                // The develop base is built here, under the merge quota and memory budget.
                let preview = redlnx_engine::merge_preview::MergePreview::prepare(&path)?;
                Ok::<_, String>((recipe, preview))
            })
        })?;
        check_cancelled()?;
        let mut metadata = probe(&path);
        metadata.content_fingerprint = Some(
            redlnx_core::content_identity::fingerprint_file(&path).map_err(|e| e.to_string())?,
        );
        Ok::<_, String>(PreparedMerge {
            id: Uuid::now_v7(),
            kind,
            _directory: directory,
            path,
            output,
            sources,
            metadata,
            recipe,
            preview,
            published: AtomicBool::new(false),
        })
    })
    .await
    .map_err(|e| format!("Merge worker failed: {e}"))??;
    CONTROL.set_last(MergeStatus {
        kind,
        phase: "ready".into(),
        done: 100,
        total: 100,
        output: Some(prepared.output.display().to_string()),
        preview_id: Some(prepared.id),
        summary: Some(summary(&prepared)),
        ..Default::default()
    });
    *PREPARED.lock().map_err(|e| e.to_string())? = Some(Arc::new(prepared));
    Ok(())
}

fn panorama_registration(
    paths: &[PathBuf],
    cache: &Path,
    progress: &mut dyn FnMut(&'static str, f32),
) -> Result<Arc<PanoramaRegistration>, String> {
    {
        let mut cached = PANORAMA.lock().map_err(|e| e.to_string())?;
        if let Some((_, registration)) = cached.as_ref().filter(|(key, _)| key == paths) {
            return Ok(Arc::clone(registration));
        }
        // Free the stale sources and spools before decoding their replacement.
        *cached = None;
    }
    let registration = Arc::new(PanoramaRegistration::prepare(
        paths,
        cache,
        &|| CONTROL.pause_requested(),
        &mut |p| progress(p.stage, p.fraction),
    )?);
    *PANORAMA.lock().map_err(|e| e.to_string())? =
        Some((paths.to_vec(), Arc::clone(&registration)));
    Ok(registration)
}

fn release_panorama() {
    if let Ok(mut cached) = PANORAMA.lock() {
        *cached = None;
    }
}

fn summary(prepared: &PreparedMerge) -> MergeSummary {
    let recipe = &prepared.recipe;
    let (mut width, mut height) = (
        recipe["width"].as_u64().unwrap_or(0),
        recipe["height"].as_u64().unwrap_or(0),
    );
    let orientation = prepared
        .metadata
        .metadata
        .as_ref()
        .and_then(|m| m.orientation);
    if orientation.is_some_and(|o| (5..=8).contains(&o)) {
        std::mem::swap(&mut width, &mut height);
    }
    let tone = prepared.preview.adjustments(true);
    MergeSummary {
        width,
        height,
        source_ev: recipe["exposure_scales"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|scale| scale.as_f64())
            .map(|scale| -scale.log2() as f32)
            .collect(),
        tone: serde_json::json!({
            "exposure": tone.exposure,
            "highlights": tone.highlights,
            "shadows": tone.shadows,
            "whites": tone.whites,
            "blacks": tone.blacks,
        }),
    }
}

pub fn preview_bytes(id: Uuid, auto_tone: bool) -> Result<Vec<u8>, String> {
    let prepared = PREPARED
        .lock()
        .map_err(|e| e.to_string())?
        .as_ref()
        .filter(|p| p.id == id)
        .cloned()
        .ok_or("Merge preview is no longer available")?;
    prepared.preview.render_jpeg(auto_tone)
}

/// Closing the dialog: drop the cached registration and, when named, its preview.
pub fn discard(id: Option<Uuid>) -> Result<(), String> {
    if CONTROL.is_running() {
        return Err("Photo merge is still running".into());
    }
    release_panorama();
    let mut prepared = PREPARED.lock().map_err(|e| e.to_string())?;
    if id.is_some() && prepared.as_ref().map(|p| p.id) == id {
        *prepared = None;
        CONTROL.set_last(MergeStatus::default());
    }
    Ok(())
}

pub fn begin_save(id: Uuid) -> Result<(), String> {
    if CONTROL.set_running(true) {
        return Err("A photo merge is already running".into());
    }
    let valid = match PREPARED.lock() {
        Ok(prepared) => prepared.as_ref().is_some_and(|p| p.id == id),
        Err(error) => {
            CONTROL.set_running(false);
            return Err(error.to_string());
        }
    };
    if !valid {
        CONTROL.set_running(false);
        return Err("Merge preview is no longer available".into());
    }
    CONTROL.clear_pause();
    let mut last = status();
    last.phase = "saving".into();
    last.done = 0;
    last.error = None;
    CONTROL.set_last(last);
    Ok(())
}

pub async fn save(
    store: Store,
    id: Uuid,
    auto_tone: bool,
    notify: impl Fn(MergeStatus) + Send + 'static,
) -> Result<(), String> {
    let prepared = PREPARED
        .lock()
        .map_err(|e| e.to_string())?
        .as_ref()
        .filter(|p| p.id == id)
        .cloned()
        .ok_or("Merge preview is no longer available")?;
    let prepared = tokio::task::spawn_blocking(move || {
        check_cancelled()?;
        if prepared.published.load(Ordering::Acquire) {
            let fingerprint = redlnx_core::content_identity::fingerprint_file(&prepared.output)
                .map_err(|e| {
                    format!("Cannot read saved merge {}: {e}", prepared.output.display())
                })?;
            if prepared.metadata.content_fingerprint.as_ref() != Some(&fingerprint) {
                return Err(format!(
                    "Saved merge was modified: {}",
                    prepared.output.display()
                ));
            }
            return Ok(prepared);
        }
        let mut input = File::open(&prepared.path).map_err(|e| e.to_string())?;
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&prepared.output)
            .map_err(|e| {
                format!(
                    "Cannot create merge output {}: {e}",
                    prepared.output.display()
                )
            })?;
        let result = (|| {
            let size = input.metadata().map_err(|e| e.to_string())?.len().max(1);
            let mut copied = 0u64;
            let mut buffer = vec![0u8; 262_144];
            let mut reported = Instant::now();
            loop {
                check_cancelled()?;
                let count = input.read(&mut buffer).map_err(|e| e.to_string())?;
                if count == 0 {
                    break;
                }
                output
                    .write_all(&buffer[..count])
                    .map_err(|e| e.to_string())?;
                copied += count as u64;
                if reported.elapsed() >= Duration::from_millis(250) {
                    let mut last = status();
                    last.done = (copied * 95 / size) as usize;
                    CONTROL.set_last(last);
                    notify(status());
                    reported = Instant::now();
                }
            }
            output.sync_all().map_err(|e| e.to_string())
        })();
        drop(output);
        if let Err(error) = result {
            let _ = std::fs::remove_file(&prepared.output);
            return Err(error);
        }
        prepared.published.store(true, Ordering::Release);
        Ok(prepared)
    })
    .await
    .map_err(|e| format!("Merge save failed: {e}"))??;
    // A complete output is registered even if cancellation arrives during the SQL step.
    let mut last = status();
    last.phase = "registering".into();
    last.done = 95;
    CONTROL.set_last(last);
    // Keep the recipe and preview after a catalog error so Save can retry registration.
    let asset_id = store
        .register_merge(
            &prepared.output,
            prepared.metadata.clone(),
            &prepared.sources,
            &prepared.recipe,
            env!("CARGO_PKG_VERSION"),
            prepared.kind.role(),
        )
        .await
        .map_err(|e| {
            format!(
                "DNG saved at {}; catalog registration failed: {e}",
                prepared.output.display()
            )
        })?;
    *PREPARED.lock().map_err(|e| e.to_string())? = None;
    release_panorama();
    // The asset is registered: a settings failure is reported, not fatal.
    let tone_error = if auto_tone {
        store
            .persist_native_develop(
                &prepared.output,
                prepared.preview.adjustments(true).clone(),
                chrono::Utc::now(),
            )
            .await
            .map_err(|e| e.to_string())
            .and_then(|projected| {
                projected
                    .then_some(())
                    .ok_or_else(|| "the merge is not in the catalog".to_string())
            })
            .err()
            .map(|e| format!("Merge saved, but Auto Tone was not applied: {e}"))
    } else {
        None
    };
    let toned = auto_tone && tone_error.is_none();
    if let Err(error) = publish_previews(&store, &prepared, asset_id, toned).await {
        tracing::warn!(%error, "merge library preview publish failed");
    }
    // The card lets the library select the result; the DNG is already registered.
    let asset = store
        .asset_master_cards_by_ids(&[asset_id])
        .await
        .ok()
        .and_then(|cards| cards.into_iter().next());
    let mut last = status();
    last.phase = "done".into();
    last.done = 100;
    last.asset = asset;
    last.preview_id = None;
    last.error = tone_error;
    CONTROL.set_last(last);
    Ok(())
}

/// The library serves stored previews: write the dialog's render over the
/// embedded camera rendition, as leaving an edited photo in Develop does.
async fn publish_previews(
    store: &Store,
    prepared: &Arc<PreparedMerge>,
    asset_id: Uuid,
    auto_tone: bool,
) -> Result<(), String> {
    use redlnx_core::preview_store::{self, Tier};
    use redlnx_core::previews::DEFAULT_WEBP_QUALITY;

    let quota = governor().acquire(JobKind::DevelopPreview).await;
    let prepared = Arc::clone(prepared);
    tokio::task::spawn_blocking(move || {
        let _quota = quota;
        let root = crate::command_support::library::previews_root();
        let id = asset_id.to_string();
        let large_dim = crate::command_support::library_previews::configured_large_target();
        let [large, thumb] = prepared.preview.library_renditions(auto_tone, large_dim)?;
        let written =
            preview_store::write_webp(&root, &id, Tier::Large, &large, DEFAULT_WEBP_QUALITY)
                .map_err(|e| e.to_string())?;
        let bytes = std::fs::metadata(&written).map(|m| m.len()).unwrap_or(0);
        let cap = crate::command_support::library_previews::configured_cap_bytes();
        preview_store::enforce_lru_amortized(&root, cap, bytes);
        preview_store::write_webp(&root, &id, Tier::Thumb, &thumb, DEFAULT_WEBP_QUALITY)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())??;
    // A preview rebuild spares what this marks.
    store
        .mark_develop_preview_done(asset_id)
        .await
        .map_err(|e| e.to_string())
}
