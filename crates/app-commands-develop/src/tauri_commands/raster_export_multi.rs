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
// Multi-target export: one selection, N export presets, one pass. Per photo the
// develop runs once per compatibility group (`recipe_master`) and every target
// encodes off that master, so three presets are not three renders.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use redlnx_app::export_run::{ExportLedger, write_atomic};
use redlnx_app::governor::{JobKind, governor};
use redlnx_catalog::ExportRunState;
use redlnx_core::{RawProcessor, files::get_xmp_path};
use redlnx_render::color::OutputProfile;
use redlnx_render::denoise_plane::{DenoisePlaneOutcome, DenoisePlaneStore};
use redlnx_render::watermark::WatermarkSpec;
use redlnx_render::{ExportMetadata, OutputFormat, PhysicalResolutionDpi, RenderOptions};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use super::job_control::JobControl;
use super::recipe_master::{
    DevelopMasterCache, ResolvedPhotoRender, SeamVersion, catalog_develops_for_paths,
    encode_master_branch_with_plugins, prepare_develop_master, resolved_photo,
    target_encode_options,
};
use super::watermark::{WatermarkContext, WatermarkRequest, capture_date};
use super::watermark_library::WatermarkDefinition;
use crate::tauri_commands::export_perf;
use crate::types::ProgressUpdate;

const PROGRESS_EVENT: &str = "processing-progress";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MultiExportTarget {
    pub id: String,
    pub name: String,
    pub format: String,
    #[serde(default)]
    pub quality: Option<u8>,
    #[serde(default)]
    pub max_file_size_kb: Option<u32>,
    #[serde(default)]
    pub max_dimension: Option<u32>,
    #[serde(default)]
    pub resolution_dpi: PhysicalResolutionDpi,
    #[serde(default)]
    pub output_profile: Option<String>,
    #[serde(default)]
    pub embed_metadata: Option<bool>,
    /// Relative to the chosen folder; `resolve_subfolder` refuses `..`.
    #[serde(default)]
    pub subfolder: Option<String>,
    /// One name per photo, positional, extension included.
    #[serde(default)]
    pub output_names: Option<Vec<String>>,
    /// Opt-out of the job's watermark, not a mark of its own: absent = the
    /// target takes what the job selected, so one run can mix marked and clean
    /// targets.
    #[serde(default)]
    pub apply_watermark: Option<bool>,
    #[serde(default)]
    pub plugins: Vec<redlnx_common::plugins::PluginSelection>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MultiExportTargetReport {
    pub id: String,
    pub name: String,
    pub successful: usize,
    #[serde(default)]
    pub skipped: usize,
    pub failed: usize,
    pub directory: String,
}

#[derive(Debug, Serialize)]
pub struct MultiExportReport {
    pub successful: usize,
    #[serde(default)]
    pub skipped: usize,
    pub failed: usize,
    pub output_directory: String,
    pub duration_ms: u128,
    pub cancelled: bool,
    /// Develops actually run, against `successful + failed` files.
    pub master_renders: usize,
    /// Photos exported from a develop saved under another render version,
    /// which may look different now.
    pub older_render: Vec<String>,
    pub targets: Vec<MultiExportTargetReport>,
    pub failures: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MultiExportProgress {
    pub total: usize,
    pub completed: usize,
    pub failed: usize,
    pub paused: bool,
}

/// What an export does when the chosen output file already exists on disk.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExistingFilesPolicy {
    /// Keep the existing file and append `-1`, `-2`, …
    #[default]
    Unique,
    /// Keep the existing file and append a user-chosen suffix (then `-2`, `-3`, …).
    Suffix,
    /// Replace the existing file atomically (never clobbering another output of the same run).
    Overwrite,
    /// Leave existing files untouched and do not render or write them.
    Skip,
}

/// An export as it was asked, kept with its run so a resume runs the same one.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct MultiExportRequest {
    pub(super) photos: Vec<String>,
    pub(super) output_directory: String,
    pub(super) targets: Vec<MultiExportTarget>,
    pub(super) lr_seam_v1: Option<bool>,
    pub(super) watermark_name: Option<String>,
    pub(super) variant_ids: Option<Vec<Option<String>>>,
    pub(super) denoise: Option<bool>,
    #[serde(default)]
    pub(super) existing_files: ExistingFilesPolicy,
    #[serde(default)]
    pub(super) collision_suffix: Option<String>,
}

pub(super) fn control() -> &'static JobControl<MultiExportProgress> {
    static CONTROL: JobControl<MultiExportProgress> = JobControl::new();
    &CONTROL
}

/// The ledger run of the export this process is running.
pub(super) static CURRENT_RUN: Mutex<Option<uuid::Uuid>> = Mutex::new(None);

#[tauri::command]
pub async fn multi_export_pause(paused: bool) {
    super::export_run::pause_running(paused).await;
}

#[tauri::command]
pub fn multi_export_cancel() -> bool {
    if !control().is_running() {
        return false;
    }
    control().request_cancel();
    redlnx_app::plugins::cancel();
    control().clear_pause();
    true
}

/// `denoise` runs the AI raw denoise on every photo, as the single-target
/// export does; a photo whose plane collateral is on disk reuses it.
#[tauri::command]
#[allow(clippy::too_many_arguments)] // the export's wire parameters
pub async fn export_multi_target(
    app: AppHandle,
    photos: Vec<String>,
    output_directory: String,
    targets: Vec<MultiExportTarget>,
    lr_seam_v1: Option<bool>,
    watermark_name: Option<String>,
    variant_ids: Option<Vec<Option<String>>>,
    denoise: Option<bool>,
    existing_files: Option<ExistingFilesPolicy>,
    collision_suffix: Option<String>,
) -> Result<MultiExportReport, String> {
    run_request(
        app,
        MultiExportRequest {
            photos,
            output_directory,
            targets,
            lr_seam_v1,
            watermark_name,
            variant_ids,
            denoise,
            existing_files: existing_files.unwrap_or_default(),
            collision_suffix,
        },
        None,
    )
    .await
}

/// Runs `request` as a new ledger run, or as `resume`, which writes only the
/// files that run has not written yet.
pub(super) async fn run_request(
    app: AppHandle,
    request: MultiExportRequest,
    resume: Option<uuid::Uuid>,
) -> Result<MultiExportReport, String> {
    let ledger_request =
        serde_json::to_value(&request).map_err(|error| format!("record export: {error}"))?;
    let MultiExportRequest {
        photos,
        output_directory,
        targets,
        lr_seam_v1,
        watermark_name,
        variant_ids,
        denoise,
        existing_files,
        collision_suffix,
    } = request;
    if targets.is_empty() {
        return Err("no export target selected".to_string());
    }
    for target in &targets {
        let format =
            OutputFormat::from_extension(&target.format).ok_or("unsupported output format")?;
        redlnx_app::plugins::export::gate(&target.plugins, format)?;
    }
    let denoise = denoise.unwrap_or(false);
    let cache_dir = app
        .path()
        .app_cache_dir()
        .map_err(|error| format!("resolve app cache: {error}"))?
        .join("nr-worker");
    let nr_plan = app.state::<crate::state::AppState>().nr_plan();
    if control().set_running(true) {
        return Err("an export is already running".to_string());
    }
    control().clear_pause();
    control().clear_cancel();
    redlnx_app::plugins::reset_cancel();
    let _plugin_run =
        redlnx_app::plugins::begin_export(targets.iter().any(|target| !target.plugins.is_empty()));
    let seam = if lr_seam_v1.unwrap_or(false) {
        SeamVersion::V1Calibrated
    } else {
        SeamVersion::None
    };
    let catalog_develops = catalog_develops_for_paths(&photos).await?;
    let any_embed_metadata = targets
        .iter()
        .any(|target| target.embed_metadata.unwrap_or(true));
    let catalog_iptc = if any_embed_metadata {
        match super::raster_export::catalog_iptc_for_paths(&photos).await {
            Ok(iptc) => iptc,
            Err(error) => {
                control().set_running(false);
                return Err(error);
            }
        }
    } else {
        HashMap::new()
    };
    let variant_develops = variant_develops_for(&app, &photos, variant_ids.as_deref()).await;
    let variant_develops = match variant_develops {
        Ok(develops) => develops,
        Err(error) => {
            control().set_running(false);
            return Err(error);
        }
    };
    let pool = match super::library::library_pool().await {
        Ok(pool) => pool,
        Err(error) => {
            control().set_running(false);
            return Err(error);
        }
    };
    let store = redlnx_catalog::Store::new(pool.clone());
    // A watched folder above the export folder leaves it out.
    if let Err(error) = store.record_export_destination(&output_directory).await {
        control().set_running(false);
        return Err(error.to_string());
    }
    let ledger = match resume {
        Some(run) => ExportLedger::resume(store, run).await,
        None => ExportLedger::begin(store, &ledger_request, photos.len(), targets.len()).await,
    };
    let ledger = match ledger {
        Ok(ledger) => ledger,
        Err(error) => {
            control().set_running(false);
            return Err(error);
        }
    };
    let run = ledger.id();
    if let Ok(mut current) = CURRENT_RUN.lock() {
        *current = Some(run);
    }
    let total = photos.len();
    let result = redlnx_app::nr_worker_client::run_with_denoise_worker(
        denoise,
        total,
        cache_dir,
        nr_plan,
        "multi export",
        move || {
            run_multi(
                app,
                photos,
                output_directory,
                targets,
                seam,
                watermark_name,
                Develops {
                    catalog: catalog_develops,
                    variants: variant_develops,
                },
                catalog_iptc,
                denoise,
                existing_files,
                collision_suffix,
                &ledger,
            )
        },
    )
    .await;
    let cancelled = control().cancel_requested();
    close_run(
        &redlnx_catalog::Store::new(pool),
        run,
        result.as_ref().err(),
        cancelled,
        resume.is_some(),
    )
    .await;
    if let Ok(mut current) = CURRENT_RUN.lock() {
        *current = None;
    }
    control().set_running(false);
    control().clear_pause();
    control().clear_cancel();
    let (report, planes) = result?;
    super::denoise_census::record(planes).await;
    Ok(report)
}

/// A stopped run is never resumed; a run that ran to its end is done. A new run
/// refused before its first file leaves no row, a resumed one waits with the
/// reason.
async fn close_run(
    store: &redlnx_catalog::Store,
    run: uuid::Uuid,
    error: Option<&String>,
    cancelled: bool,
    resumed: bool,
) {
    let closed = match error {
        _ if cancelled => {
            store
                .export_run_set_state(run, ExportRunState::Stopped, None)
                .await
        }
        None => {
            store
                .export_run_set_state(run, ExportRunState::Done, None)
                .await
        }
        Some(error) if resumed => {
            store
                .export_run_set_state(run, ExportRunState::Paused, Some(error))
                .await
        }
        Some(_) => store.export_run_delete(run).await,
    };
    if let Err(error) = closed {
        tracing::warn!(%run, %error, "export run state not recorded");
    }
}

/// A virtual copy has no sidecar: its develop is the variant record, read
/// here so the export renders the copy and not the photo it was made from.
async fn variant_develops_for(
    app: &AppHandle,
    photos: &[String],
    variant_ids: Option<&[Option<String>]>,
) -> Result<HashMap<usize, redlnx_catalog::ImportedDevelop>, String> {
    let mut develops = HashMap::new();
    let Some(variant_ids) = variant_ids else {
        return Ok(develops);
    };
    let copies: Vec<(usize, &str)> = variant_ids
        .iter()
        .enumerate()
        .filter_map(|(index, id)| {
            id.as_deref()
                .filter(|id| !id.is_empty())
                .map(|id| (index, id))
        })
        .collect();
    if copies.is_empty() {
        return Ok(develops);
    }
    let placement = app
        .state::<crate::state::AppState>()
        .collateral_placement()?;
    let store = redlnx_catalog::Store::new(super::library::library_pool().await?)
        .with_collateral_placement(placement);
    for (index, id) in copies {
        let path = photos
            .get(index)
            .ok_or_else(|| format!("variant {id} names a photo outside the export"))?;
        let record = super::settings_paste::variant_record(&store, path, id).await?;
        develops.insert(
            index,
            // A virtual copy's develop is its own record, never the sidecar.
            redlnx_catalog::ImportedDevelop {
                adjustments: record.adjustments,
                lrcat_touched_unix: None,
                redlnx_saved: true,
                xmp_stamp: None,
                render_version: record.render_version,
            },
        );
    }
    Ok(develops)
}

struct TargetPlan {
    target: MultiExportTarget,
    format: OutputFormat,
    quality: u8,
    metadata: Option<ExportMetadata>,
    output_profile: OutputProfile,
    /// Whether this target takes the job's selection.
    apply_watermark: bool,
    dir: PathBuf,
}

impl TargetPlan {
    fn watermark_request<'a>(
        &self,
        selected: Option<&'a WatermarkDefinition>,
    ) -> WatermarkRequest<'a> {
        WatermarkRequest::inherited(self.apply_watermark, self.format, selected)
    }

    fn render_options(
        &self,
        photo: &ResolvedPhotoRender,
        watermark: Option<WatermarkSpec>,
    ) -> RenderOptions {
        let mut options = photo.options.clone();
        options.format = self.format;
        options.quality = self.quality;
        options.max_file_size_bytes =
            redlnx_render::max_file_size_bytes(self.target.max_file_size_kb);
        options.max_dimension = self.target.max_dimension.filter(|value| *value > 0);
        options.resolution_dpi = self.target.resolution_dpi;
        options.metadata = self.metadata.clone();
        options.output_profile = self.output_profile;
        options.watermark = watermark;
        options
    }
}

fn plan(target: MultiExportTarget, base: &Path) -> Result<TargetPlan, String> {
    let format = OutputFormat::from_extension(&target.format)
        .ok_or_else(|| format!("unsupported output format: '{}'", target.format))?;
    let dir = resolve_subfolder(base, target.subfolder.as_deref())?;
    std::fs::create_dir_all(&dir).map_err(|error| format!("create {}: {error}", dir.display()))?;
    let embed = target.embed_metadata.unwrap_or(true);
    Ok(TargetPlan {
        format,
        quality: target.quality.unwrap_or(92),
        metadata: (!embed).then(ExportMetadata::default),
        output_profile: target
            .output_profile
            .as_deref()
            .and_then(OutputProfile::from_token)
            .unwrap_or_default(),
        apply_watermark: target.apply_watermark.unwrap_or(true),
        dir,
        target,
    })
}

/// The catalog develop of each photo path, and the own develop of each photo
/// index that is a virtual copy.
struct Develops {
    catalog: HashMap<String, redlnx_catalog::ImportedDevelop>,
    variants: HashMap<usize, redlnx_catalog::ImportedDevelop>,
}

#[allow(clippy::too_many_arguments)]
fn run_multi(
    app: AppHandle,
    photos: Vec<String>,
    output_directory: String,
    targets: Vec<MultiExportTarget>,
    seam: SeamVersion,
    watermark_name: Option<String>,
    develops: Develops,
    catalog_iptc: HashMap<String, redlnx_xmp::IptcFields>,
    denoise: bool,
    existing_files: ExistingFilesPolicy,
    collision_suffix: Option<String>,
    ledger: &ExportLedger,
) -> Result<(MultiExportReport, Vec<(String, DenoisePlaneOutcome)>), String> {
    let Develops {
        catalog: catalog_develops,
        variants: variant_develops,
    } = develops;
    if let Some(missing) = photos.iter().map(Path::new).find(|path| !path.is_file()) {
        return Err(super::library_file_ops::source_missing_error(missing));
    }
    let base = PathBuf::from(&output_directory);
    std::fs::create_dir_all(&base).map_err(|e| format!("create output dir: {e}"))?;
    // Resolved once for the run, so every target and every photo of one export
    // brands with the same definition.
    let selected = super::watermark_library::selected(watermark_name.as_deref())?;
    let plans = targets
        .into_iter()
        .map(|target| plan(target, &base))
        .collect::<Result<Vec<_>, _>>()?;
    for plan in &plans {
        super::watermark::gate_run(
            &plan.watermark_request(selected.as_ref()),
            &plan.target.name,
        )?;
    }

    let photo_count = photos.len();
    let total = photo_count.saturating_mul(plans.len());
    let started = Instant::now();
    let successful = AtomicUsize::new(0);
    let skipped = AtomicUsize::new(0);
    let failed = AtomicUsize::new(0);
    let master_renders = AtomicUsize::new(0);
    let older_render: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let failures: Mutex<Vec<String>> = Mutex::new(Vec::new());
    // Denoise-plane collaterals this run wrote or reused, for the caller to
    // census in the catalog once the renders are done and it is async again.
    let planes: Mutex<Vec<(String, DenoisePlaneOutcome)>> = Mutex::new(Vec::new());
    let per_target: Vec<(AtomicUsize, AtomicUsize, AtomicUsize)> = plans
        .iter()
        .map(|_| {
            (
                AtomicUsize::new(0),
                AtomicUsize::new(0),
                AtomicUsize::new(0),
            )
        })
        .collect();
    // Two threads must not resolve the same free name before either writes, nor
    // take a name an earlier pass of the run claimed and did not finish.
    let taken: Mutex<HashSet<PathBuf>> =
        Mutex::new(ledger.claimed_paths().map(taken_key).collect());

    let lease = governor().try_enter_foreground();
    let quota = governor().acquire_blocking_leased(JobKind::Export, lease.as_ref())?;
    // Every distinct target geometry develops its own master, and they are all
    // live at once, so this batch costs more per photo than a single-target one.
    let caps: Vec<Option<u32>> = plans
        .iter()
        .map(|plan| plan.target.max_dimension.filter(|value| *value > 0))
        .collect();
    let budget = redlnx_app::export_budget::plan(&photos, &caps, quota.decode_workers.max(1));
    let plugin_memory = if let Some((width, height)) = budget.source_dimensions {
        plans
            .iter()
            .map(|plan| {
                redlnx_app::plugins::export::additional_memory(
                    width,
                    height,
                    plan.target.max_dimension,
                    &plan.target.plugins,
                )
            })
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .max()
            .unwrap_or(0)
    } else {
        0
    };
    let worker_count = redlnx_app::export_budget::admitted_workers(
        budget.workers,
        redlnx_common::resource_budget::ram(redlnx_common::resource_budget::Part::Render)
            .capacity_bytes(),
        budget.photo_cost_bytes.saturating_add(plugin_memory),
    );
    export_perf::apply_gpu_arm();
    #[cfg(feature = "gpu")]
    let arm = redlnx_render::gpu::export_admission::report(budget.source_dimensions);
    #[cfg(not(feature = "gpu"))]
    let arm = "arm=cpu reason=unavailable".to_string();
    redlnx_common::trace_event!(
        "export_multi",
        "photos={} targets={} files={} workers={} core_quota={} photo_cost_bytes={} arm={} foreground={}",
        photo_count,
        plans.len(),
        total,
        worker_count,
        budget.core_quota,
        budget.photo_cost_bytes,
        arm,
        lease.is_some()
    );

    emit(&app, total, 0, 0, None, started);
    let raw_processor = RawProcessor::new();
    let mask_placement = app
        .state::<crate::state::AppState>()
        .collateral_placement()
        .ok();
    let default_nr_model = app
        .state::<crate::state::AppState>()
        .runtime_settings
        .lock()
        .map_err(|e| e.to_string())?
        .ai_denoise_model;

    enum PreClaim {
        Unresolved,
        Skip,
        Claimed(PathBuf),
    }

    let process_one = |index: usize,
                       raw_str: &String,
                       exif: redlnx_common::ExifMetadata,
                       photo_seed: RenderOptions,
                       mut resolved: Option<Result<ResolvedPhotoRender, String>>,
                       fingerprint: &str,
                       written: &[bool],
                       mut pre_claimed: Vec<PreClaim>| {
        wait_while_paused();
        if control().cancel_requested() {
            return;
        }
        let raw = Path::new(raw_str);
        let stem = raw.file_stem().and_then(|s| s.to_str()).unwrap_or("output");
        let xmp = get_xmp_path(raw);
        // A copy renders its own record; the sidecar belongs to the photo.
        let variant = variant_develops.get(&index);
        let xmp_arg: Option<&Path> = variant.is_none().then_some(xmp.as_path());
        let catalog_develop = variant.or_else(|| catalog_develops.get(raw_str));
        let date = capture_date(exif.date_taken.as_deref());
        let any_embed = plans.iter().any(|plan| plan.metadata.is_none());
        let built_metadata = any_embed.then(|| {
            redlnx_render::encoders::metadata::build_export_metadata(
                raw,
                exif.clone(),
                catalog_iptc.get(raw_str),
            )
        });
        let embed_exif = built_metadata
            .as_ref()
            .and_then(|metadata| metadata.exif.as_ref())
            .unwrap_or(&exif);
        let mut masters = DevelopMasterCache::default();
        let mut photo_ok = false;
        for (slot, plan) in plans.iter().enumerate() {
            if control().cancel_requested() {
                break;
            }
            if written[slot] {
                successful.fetch_add(1, Ordering::Relaxed);
                per_target[slot].0.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            let pre_output = match std::mem::replace(&mut pre_claimed[slot], PreClaim::Unresolved) {
                PreClaim::Skip => {
                    skipped.fetch_add(1, Ordering::Relaxed);
                    per_target[slot].2.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
                PreClaim::Claimed(path) => Some(path),
                PreClaim::Unresolved => None,
            };
            wait_while_paused();
            let photo_ctx = WatermarkContext {
                photo: Some(raw),
                exif: if plan.metadata.is_none() {
                    embed_exif
                } else {
                    &exif
                },
                source_stem: stem,
                date: &date,
            };
            let target_metadata = plan
                .metadata
                .is_none()
                .then_some(built_metadata.as_ref())
                .flatten();
            match render_target(
                raw,
                xmp_arg,
                catalog_develop,
                index,
                slot,
                stem,
                plan,
                &photo_ctx,
                target_metadata,
                &photo_seed,
                mask_placement.as_ref(),
                seam,
                &taken,
                existing_files,
                collision_suffix.as_deref(),
                pre_output,
                ledger,
                &mut resolved,
                &mut masters,
                selected.as_ref(),
                &|progress| {
                    let _ = app.emit("plugin-job-progress", progress);
                },
            ) {
                Ok(true) => {
                    ledger.finish(index, slot, Ok(fingerprint));
                    photo_ok = true;
                    successful.fetch_add(1, Ordering::Relaxed);
                    per_target[slot].0.fetch_add(1, Ordering::Relaxed);
                }
                Ok(false) => {
                    skipped.fetch_add(1, Ordering::Relaxed);
                    per_target[slot].2.fetch_add(1, Ordering::Relaxed);
                }
                Err(error) => {
                    ledger.finish(index, slot, Err(&error));
                    failed.fetch_add(1, Ordering::Relaxed);
                    per_target[slot].1.fetch_add(1, Ordering::Relaxed);
                    tracing::warn!(
                        photo = %raw.display(),
                        target = %plan.target.name,
                        %error,
                        "multi-export file failed"
                    );
                    if let Ok(mut guard) = failures.lock() {
                        guard.push(format!(
                            "{}: {}: {error}",
                            raw.file_name()
                                .and_then(|name| name.to_str())
                                .unwrap_or_default(),
                            plan.target.name
                        ));
                    }
                }
            }
        }
        master_renders.fetch_add(masters.prepare_count, Ordering::Relaxed);
        if photo_ok
            && let Some(Ok(render)) = &resolved
            && render
                .saved_render_version
                .is_some_and(|version| version != redlnx_common::RENDER_VERSION)
            && let Ok(mut guard) = older_render.lock()
        {
            guard.push(raw_str.clone());
        }
        if let Some(outcome) = photo_seed
            .denoise_plane
            .as_ref()
            .and_then(DenoisePlaneStore::outcome)
            && let Ok(mut guard) = planes.lock()
        {
            guard.push((raw_str.clone(), outcome));
        }
        emit(
            &app,
            total,
            successful.load(Ordering::Relaxed) + skipped.load(Ordering::Relaxed),
            failed.load(Ordering::Relaxed),
            raw.file_name().and_then(|s| s.to_str()).map(str::to_string),
            started,
        );
    };

    let next_index = AtomicUsize::new(0);
    let pool = redlnx_app::job_runner::ExportPool::default();
    // AI denoise needs the runtime plan and, to reuse the prepared planes, the
    // photo's own collateral store, as the single-target export sets them.
    let nr_plan = app.state::<crate::state::AppState>().nr_plan();
    let dispatch_one = |index: usize, photo: &String| {
        let result = (|| -> Result<(), String> {
            let raw = Path::new(photo);
            let stem = raw.file_stem().and_then(|s| s.to_str()).unwrap_or("output");
            let mut pre_claimed = Vec::with_capacity(plans.len());
            if existing_files == ExistingFilesPolicy::Skip {
                for (slot, plan) in plans.iter().enumerate() {
                    if ledger.claimed(index, slot).is_some() {
                        pre_claimed.push(PreClaim::Unresolved);
                    } else {
                        match claim_output(
                            plan,
                            index,
                            stem,
                            &taken,
                            existing_files,
                            collision_suffix.as_deref(),
                        )? {
                            Some(path) => pre_claimed.push(PreClaim::Claimed(path)),
                            None => pre_claimed.push(PreClaim::Skip),
                        }
                    }
                }
                if pre_claimed
                    .iter()
                    .all(|slot| matches!(slot, PreClaim::Skip))
                {
                    skipped.fetch_add(plans.len(), Ordering::Relaxed);
                    for counters in &per_target {
                        counters.2.fetch_add(1, Ordering::Relaxed);
                    }
                    emit(
                        &app,
                        total,
                        successful.load(Ordering::Relaxed) + skipped.load(Ordering::Relaxed),
                        failed.load(Ordering::Relaxed),
                        raw.file_name().and_then(|s| s.to_str()).map(str::to_string),
                        started,
                    );
                    return Ok(());
                }
            } else {
                for _ in 0..plans.len() {
                    pre_claimed.push(PreClaim::Unresolved);
                }
            }
            let exif = raw_processor.extract_exif_metadata(raw);
            let photo_seed = RenderOptions {
                lens_profile: redlnx_engine::lens_profile::resolve_for_source(
                    raw,
                    &exif,
                    3.0 / 2.0,
                    None,
                )
                .map(|(_, correction)| correction),
                denoise_plane: mask_placement.as_ref().and_then(|placement| {
                    redlnx_app::collateral::denoise_plane_store(placement, raw)
                }),
                nr_plan: Some(nr_plan.clone()),
                denoise,
                ..RenderOptions::default()
            };
            let xmp = get_xmp_path(raw);
            let variant = variant_develops.get(&index);
            let mut resolved = None;
            resolved_photo(
                &mut resolved,
                raw,
                variant.is_none().then_some(xmp.as_path()),
                variant.or_else(|| catalog_develops.get(photo)),
                &photo_seed,
                seam,
                mask_placement.clone(),
            )?;
            // A forced denoise runs the user's model where the develop names
            // none, as the single-target export does.
            if denoise
                && let Some(Ok(render)) = resolved.as_mut()
                && !render.adjustments.ai_denoise.enabled
            {
                render.adjustments.ai_denoise.model = default_nr_model;
            }
            if let Some(Ok(render)) = resolved.as_mut()
                && render.options.mask_rasters.is_none()
            {
                render.options.mask_rasters = super::mask_producer::fills_rasters(
                    mask_placement.as_ref(),
                    raw,
                    &render.adjustments,
                );
            }
            let Some(Ok(render)) = resolved.as_ref() else {
                return Err(format!("unresolved develop: {photo}"));
            };
            // A mask drawn again exports the photo again, its develop unchanged.
            let fingerprint = redlnx_app::mask_selection::fingerprint_with_masks(
                redlnx_app::export_run::fingerprint(raw, &render.adjustments),
                raw,
                mask_placement.as_ref(),
            );
            let written: Vec<bool> = (0..plans.len())
                .map(|slot| ledger.written(index, slot, &fingerprint))
                .collect();
            if written.iter().all(|done| *done) {
                successful.fetch_add(plans.len(), Ordering::Relaxed);
                for counters in &per_target {
                    counters.0.fetch_add(1, Ordering::Relaxed);
                }
                emit(
                    &app,
                    total,
                    successful.load(Ordering::Relaxed) + skipped.load(Ordering::Relaxed),
                    failed.load(Ordering::Relaxed),
                    raw.file_name().and_then(|s| s.to_str()).map(str::to_string),
                    started,
                );
                return Ok(());
            }
            let mut memory = redlnx_app::export_budget::estimate_photo_memory(raw, &caps)
                .unwrap_or(redlnx_app::export_budget::PhotoMemory {
                    host: budget.photo_cost_bytes,
                    device: 0,
                });
            memory.host = memory.host.saturating_add(plugin_memory);
            if memory.host == 0 {
                return Err(format!("cannot estimate export geometry: {photo}"));
            }
            let Some(claim) = export_perf::claim_slot(memory, || control().cancel_requested())
            else {
                return Ok(());
            };
            pool.run(governor().current_cpu_workers(lease.is_some()), || {
                let _nr_requests = redlnx_app::nr_worker_client::TokenScope::enter(true);
                // Per thread: the photo's mask bases wait in the render part,
                // never in the editor's, whose idle caches a waiter reclaims.
                redlnx_render::admission_lane::scope(
                    redlnx_render::admission_lane::Lane::Background,
                    || {
                        claim.run(|| {
                            process_one(
                                index,
                                photo,
                                exif,
                                photo_seed,
                                resolved,
                                &fingerprint,
                                &written,
                                pre_claimed,
                            )
                        })
                    },
                )
            })
        })();
        if let Err(error) = result {
            failed.fetch_add(plans.len(), Ordering::Relaxed);
            for (slot, plan) in plans.iter().enumerate() {
                ledger.finish(index, slot, Err(&error));
                per_target[slot].1.fetch_add(1, Ordering::Relaxed);
                if let Ok(mut guard) = failures.lock() {
                    guard.push(format!("{photo}: {}: {error}", plan.target.name));
                }
            }
            emit(
                &app,
                total,
                successful.load(Ordering::Relaxed) + skipped.load(Ordering::Relaxed),
                failed.load(Ordering::Relaxed),
                Some(photo.clone()),
                started,
            );
            tracing::error!(%photo, %error, "multi-export photo admission failed");
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..worker_count {
            let next_index = &next_index;
            let dispatch_one = &dispatch_one;
            let photos = &photos;
            scope.spawn(move || {
                loop {
                    if control().cancel_requested() {
                        break;
                    }
                    let index = next_index.fetch_add(1, Ordering::SeqCst);
                    if index >= photo_count {
                        break;
                    }
                    dispatch_one(index, &photos[index]);
                }
            });
        }
    });

    let cancelled = control().cancel_requested();
    // A worker that sees the cancel before its photo starts returns silently,
    // so a stopped run would end on a running event without this one.
    if cancelled {
        emit(
            &app,
            total,
            successful.load(Ordering::Relaxed) + skipped.load(Ordering::Relaxed),
            failed.load(Ordering::Relaxed),
            None,
            started,
        );
    }
    let report = MultiExportReport {
        successful: successful.load(Ordering::Relaxed),
        skipped: skipped.load(Ordering::Relaxed),
        failed: failed.load(Ordering::Relaxed),
        output_directory,
        duration_ms: started.elapsed().as_millis(),
        cancelled,
        master_renders: master_renders.load(Ordering::Relaxed),
        older_render: older_render.into_inner().unwrap_or_default(),
        targets: plans
            .iter()
            .zip(&per_target)
            .map(|(plan, counters)| MultiExportTargetReport {
                id: plan.target.id.clone(),
                name: plan.target.name.clone(),
                successful: counters.0.load(Ordering::Relaxed),
                skipped: counters.2.load(Ordering::Relaxed),
                failed: counters.1.load(Ordering::Relaxed),
                directory: plan.dir.display().to_string(),
            })
            .collect(),
        failures: failures.into_inner().unwrap_or_default(),
    };
    redlnx_common::trace_event!(
        "export_multi_done",
        "successful={} skipped={} failed={} master_renders={} duration_ms={} cancelled={}",
        report.successful,
        report.skipped,
        report.failed,
        report.master_renders,
        report.duration_ms,
        cancelled
    );
    Ok((report, planes.into_inner().unwrap_or_default()))
}

#[allow(clippy::too_many_arguments)]
fn render_target(
    raw: &Path,
    xmp_arg: Option<&Path>,
    catalog_develop: Option<&redlnx_catalog::ImportedDevelop>,
    index: usize,
    slot: usize,
    stem: &str,
    plan: &TargetPlan,
    photo_ctx: &WatermarkContext,
    built_metadata: Option<&ExportMetadata>,
    photo_seed: &RenderOptions,
    mask_placement: Option<&redlnx_catalog::CollateralPlacement>,
    seam: SeamVersion,
    taken: &Mutex<HashSet<PathBuf>>,
    existing_files: ExistingFilesPolicy,
    collision_suffix: Option<&str>,
    pre_claimed: Option<PathBuf>,
    ledger: &ExportLedger,
    resolved: &mut Option<Result<ResolvedPhotoRender, String>>,
    masters: &mut DevelopMasterCache,
    selected: Option<&WatermarkDefinition>,
    plugin_progress: &(dyn Fn(redlnx_engine::plugins::PluginProgress) + Send + Sync),
) -> Result<bool, String> {
    let watermark =
        super::watermark::resolve_request(&plan.watermark_request(selected), photo_ctx)?;
    let photo = resolved_photo(
        resolved,
        raw,
        xmp_arg,
        catalog_develop,
        photo_seed,
        seam,
        mask_placement.cloned(),
    )?;
    let mut options = plan.render_options(photo, watermark);
    if options.metadata.is_none() {
        options.metadata = built_metadata.cloned();
    }
    if let Some(key) = photo
        .adjustments
        .lens_corrections
        .profile_override
        .as_deref()
    {
        options.lens_profile = redlnx_engine::lens_profile::resolve_for_source(
            raw,
            photo_ctx.exif,
            3.0 / 2.0,
            Some(key),
        )
        .map(|(_, correction)| correction);
    }
    let key = photo.compatibility_key(&options);
    // A file an earlier pass of the run claimed is written again under its name.
    let output = match ledger.claimed(index, slot) {
        Some(output) => output.to_path_buf(),
        None => match pre_claimed {
            Some(output) => {
                ledger.claim(index, slot, &output);
                output
            }
            None => match claim_output(plan, index, stem, taken, existing_files, collision_suffix)?
            {
                Some(output) => {
                    ledger.claim(index, slot, &output);
                    output
                }
                None => return Ok(false),
            },
        },
    };
    let prepared = prepare_develop_master(masters, key, raw, photo, &options)?;
    let encode_options = target_encode_options(prepared, &options);
    write_atomic(&output, |partial| {
        encode_master_branch_with_plugins(
            &prepared.image,
            partial,
            &encode_options,
            &plan.target.plugins,
            plugin_progress,
        )
    })?;
    Ok(true)
}

/// Reduced to a file name so it cannot steer the write out of the folder.
fn claim_output(
    plan: &TargetPlan,
    index: usize,
    stem: &str,
    taken: &Mutex<HashSet<PathBuf>>,
    existing_files: ExistingFilesPolicy,
    collision_suffix: Option<&str>,
) -> Result<Option<PathBuf>, String> {
    let extension = plan.format.extension();
    let requested = plan
        .target
        .output_names
        .as_ref()
        .and_then(|names| names.get(index))
        .map(String::as_str)
        .and_then(|name| Path::new(name.trim()).file_name())
        .and_then(|name| name.to_str())
        .map(|name| {
            Path::new(name)
                .file_stem()
                .and_then(|value| value.to_str())
                .unwrap_or(name)
                .to_string()
        });
    let file_stem = requested.unwrap_or_else(|| stem.to_string());
    let mut guard = taken
        .lock()
        .map_err(|_| "output-name lock poisoned".to_string())?;
    Ok(resolve_output_with_policy(
        &plan.dir,
        &file_stem,
        extension,
        existing_files,
        collision_suffix,
        &mut guard,
    ))
}

/// Joins a relative subfolder onto `base`; an absolute path or `..` is refused
/// so a target cannot write outside the chosen folder. `None` or blank = `base`.
pub(super) fn resolve_subfolder(base: &Path, subfolder: Option<&str>) -> Result<PathBuf, String> {
    let Some(sub) = subfolder.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(base.to_path_buf());
    };
    let candidate = Path::new(sub);
    if candidate.is_absolute()
        || sub.contains("..")
        || candidate.components().any(|c| {
            matches!(
                c,
                std::path::Component::ParentDir | std::path::Component::RootDir
            )
        })
    {
        return Err(format!(
            "export subfolder must be relative without '..': '{sub}'"
        ));
    }
    Ok(base.join(candidate))
}

/// Case-insensitive key on Windows and macOS so two paths differing only in
/// case never collide on a case-insensitive filesystem within the same run.
pub(super) fn taken_key(path: &Path) -> PathBuf {
    if cfg!(any(target_os = "windows", target_os = "macos")) {
        PathBuf::from(path.to_string_lossy().to_lowercase())
    } else {
        path.to_path_buf()
    }
}

fn is_taken(taken: &HashSet<PathBuf>, candidate: &Path) -> bool {
    taken.contains(&taken_key(candidate)) || taken.contains(candidate)
}

/// Sanitize a user-provided collision suffix across Windows, macOS and Linux.
/// Leading separators (`-`, `_`, space) stay verbatim; path separators and
/// filesystem-illegal characters are dropped. Empty results fall back to `-1`.
pub(super) fn sanitize_collision_suffix(raw: Option<&str>) -> Option<String> {
    let cleaned: String = raw?
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '/' | '\\' | '<' | '>' | ':' | '"' | '|' | '?' | '*')
        })
        .take(64)
        .collect();
    let trimmed = cleaned.trim_end_matches([' ', '.']);
    if trimmed.trim_matches('.').trim().is_empty() {
        return None;
    }
    Some(trimmed.to_string())
}

/// Resolve `stem.ext` under `dir` according to `policy`. `taken` holds paths
/// already claimed in this run so two concurrent or sibling outputs never
/// clobber each other even under [`ExistingFilesPolicy::Overwrite`]. Returns
/// `None` only when [`ExistingFilesPolicy::Skip`] finds the resolved file
/// already on disk.
pub(super) fn resolve_output_with_policy(
    dir: &Path,
    stem: &str,
    ext: &str,
    policy: ExistingFilesPolicy,
    collision_suffix: Option<&str>,
    taken: &mut HashSet<PathBuf>,
) -> Option<PathBuf> {
    let format_name = |name: &str| {
        if ext.is_empty() {
            dir.join(name)
        } else {
            dir.join(format!("{name}.{ext}"))
        }
    };
    let base = format_name(stem);
    let busy = |candidate: &Path, check_disk: bool| {
        is_taken(taken, candidate) || (check_disk && candidate.exists())
    };
    let chosen = match policy {
        ExistingFilesPolicy::Skip => {
            let candidate = if !busy(&base, false) {
                base
            } else {
                let mut n = 1u32;
                loop {
                    let candidate = format_name(&format!("{stem}-{n}"));
                    if !busy(&candidate, false) {
                        break candidate;
                    }
                    n += 1;
                }
            };
            taken.insert(taken_key(&candidate));
            return (!candidate.exists()).then_some(candidate);
        }
        ExistingFilesPolicy::Overwrite => {
            if !busy(&base, false) {
                base
            } else {
                let mut n = 1u32;
                loop {
                    let candidate = format_name(&format!("{stem}-{n}"));
                    if !busy(&candidate, false) {
                        break candidate;
                    }
                    n += 1;
                }
            }
        }
        ExistingFilesPolicy::Suffix => {
            if !busy(&base, true) {
                base
            } else if let Some(suffix) = sanitize_collision_suffix(collision_suffix) {
                let suffixed_stem = format!("{stem}{suffix}");
                let first = format_name(&suffixed_stem);
                if !busy(&first, true) {
                    first
                } else {
                    let mut n = 2u32;
                    loop {
                        let candidate = format_name(&format!("{suffixed_stem}-{n}"));
                        if !busy(&candidate, true) {
                            break candidate;
                        }
                        n += 1;
                    }
                }
            } else {
                let mut n = 1u32;
                loop {
                    let candidate = format_name(&format!("{stem}-{n}"));
                    if !busy(&candidate, true) {
                        break candidate;
                    }
                    n += 1;
                }
            }
        }
        ExistingFilesPolicy::Unique => {
            if !busy(&base, true) {
                base
            } else {
                let mut n = 1u32;
                loop {
                    let candidate = format_name(&format!("{stem}-{n}"));
                    if !busy(&candidate, true) {
                        break candidate;
                    }
                    n += 1;
                }
            }
        }
    };
    taken.insert(taken_key(&chosen));
    Some(chosen)
}

/// `stem.ext` under `dir`, or the first free `stem-N.ext`: an existing file is
/// never overwritten. `taken` holds the paths already claimed in this run, which
/// `exists()` cannot see before they are written; the chosen path joins it.
pub(super) fn resolve_unique_output(
    dir: &Path,
    stem: &str,
    ext: &str,
    taken: &mut HashSet<PathBuf>,
) -> PathBuf {
    resolve_output_with_policy(dir, stem, ext, ExistingFilesPolicy::Unique, None, taken)
        .expect("unique policy always resolves a path")
}

fn wait_while_paused() {
    while control().pause_requested() && !control().cancel_requested() {
        std::thread::sleep(std::time::Duration::from_millis(120));
    }
}

fn emit(
    app: &AppHandle,
    total: usize,
    completed: usize,
    failed: usize,
    current_file: Option<String>,
    started: Instant,
) {
    let done = completed + failed;
    let percentage = if total > 0 {
        (done as f32 / total as f32) * 100.0
    } else {
        0.0
    };
    let eta_seconds = if done > 0 && done < total {
        let rate = done as f64 / started.elapsed().as_secs_f64().max(0.001);
        (((total - done) as f64) / rate.max(1e-6))
            .round()
            .clamp(0.0, u64::MAX as f64) as u64
    } else {
        0
    };
    control().set_last(MultiExportProgress {
        total,
        completed,
        failed,
        paused: control().pause_requested(),
    });
    let progress = ProgressUpdate {
        total,
        completed,
        failed,
        current_file,
        status: Some(
            if control().cancel_requested() {
                "cancelled"
            } else if control().pause_requested() {
                "paused"
            } else {
                "encoding"
            }
            .to_string(),
        ),
        style_name: None,
        percentage,
        eta_seconds,
    };
    let _ = app.emit("multi-export-progress", &progress);
    let _ = app.emit(PROGRESS_EVENT, &progress);
}
