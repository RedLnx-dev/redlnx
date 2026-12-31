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
// RAW->raster export command (JPG/WEBP/AVIF/PNG/TIFF, optional in-pipeline AI
// raw denoise).
//
// Progress goes out as the `processing-progress` event (`ProgressUpdate`):
// once at 0/total, then after each photo.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use redlnx_app::export_run::write_atomic;
use redlnx_app::governor::{JobKind, governor};
use redlnx_core::{RawProcessor, files::get_xmp_path};
use redlnx_render::color::OutputProfile;
use redlnx_render::denoise_plane::DenoisePlaneOutcome;
use redlnx_render::{ExportMetadata, OutputFormat, PhysicalResolutionDpi, RenderOptions};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::tauri_commands::export_perf;
use crate::tauri_commands::raster_export_multi::{ExistingFilesPolicy, resolve_output_with_policy};
use crate::tauri_commands::recipe_master::{
    ResolvedPhotoRender, SeamVersion, catalog_develops_for_paths, resolve_photo_render,
};
use crate::tauri_commands::watermark::{WatermarkContext, WatermarkRequest};
use crate::types::ProgressUpdate;

#[derive(Debug, Serialize)]
pub struct ExportResult {
    pub successful: usize,
    #[serde(default)]
    pub skipped: usize,
    pub failed: usize,
    pub output_directory: String,
    pub duration_ms: u128,
    pub failures: Vec<String>,
    /// Photos exported from a develop saved under another render version,
    /// which may look different now.
    pub older_render: Vec<String>,
}

#[tauri::command]
#[allow(clippy::too_many_arguments)] // cohesive params; struct-ifying is a separate refactor
pub async fn export_processed_photos(
    app: AppHandle,
    photos: Vec<String>,
    output_directory: String,
    format: String,
    quality: Option<u8>,
    max_file_size_kb: Option<u32>,
    denoise: Option<bool>,
    max_dimension: Option<u32>,
    resolution_dpi: Option<PhysicalResolutionDpi>,
    output_profile: Option<String>,
    embed_metadata: Option<bool>,
    lr_seam_v1: Option<bool>,
    output_names: Option<Vec<String>>,
    watermark_name: Option<String>,
    plugins: Option<Vec<redlnx_common::plugins::PluginSelection>>,
    existing_files: Option<ExistingFilesPolicy>,
    collision_suffix: Option<String>,
) -> Result<ExportResult, String> {
    let plugins = plugins.unwrap_or_default();
    SINGLE_EXPORT_CANCEL.store(false, Ordering::SeqCst);
    redlnx_app::plugins::reset_cancel();
    let plugin_format = OutputFormat::from_extension(&format).ok_or("unsupported output format")?;
    redlnx_app::plugins::export::gate(&plugins, plugin_format)?;
    let _plugin_run = redlnx_app::plugins::begin_export(!plugins.is_empty());
    let denoise = denoise.unwrap_or(false);
    let catalog_develops = catalog_develops_for_paths(&photos).await?;
    let stored_iptc = if embed_metadata.unwrap_or(true) || watermark_name.is_some() {
        stored_iptc_for_paths(&photos).await?
    } else {
        HashMap::new()
    };
    // A watched folder above the export folder leaves it out.
    redlnx_catalog::Store::new(super::library::library_pool().await?)
        .record_export_destination(&output_directory)
        .await
        .map_err(|error| error.to_string())?;
    let cache_dir = app
        .path()
        .app_cache_dir()
        .map_err(|error| format!("resolve app cache: {error}"))?
        .join("nr-worker");
    let total = photos.len();
    let nr_plan = app.state::<crate::state::AppState>().nr_plan();
    let (result, planes) = redlnx_app::nr_worker_client::run_with_denoise_worker(
        denoise,
        total,
        cache_dir,
        nr_plan,
        "export",
        move || {
            run_export(
                app,
                photos,
                output_directory,
                format,
                quality,
                max_file_size_kb,
                Some(denoise),
                max_dimension,
                resolution_dpi,
                output_profile,
                embed_metadata,
                lr_seam_v1.unwrap_or(false),
                output_names,
                watermark_name,
                plugins,
                existing_files.unwrap_or_default(),
                collision_suffix,
                catalog_develops,
                stored_iptc,
            )
        },
    )
    .await?;
    super::denoise_census::record(planes).await;
    Ok(result)
}

/// Render the saved develop of `photo` to a 16-bit TIFF beside it, for an
/// outside editor, and give its path. The folder is not recorded as an export
/// destination: a watched folder would leave its photos out.
#[tauri::command]
pub async fn render_for_editor(app: AppHandle, photo: String) -> Result<String, String> {
    let source = Path::new(&photo);
    if !source.is_absolute() || !redlnx_catalog::is_ingress_photo(source) {
        return Err(format!("unsupported photo: {photo}"));
    }
    let folder = source
        .parent()
        .ok_or_else(|| format!("no folder holds {photo}"))?
        .to_path_buf();
    let stem = source
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    // The encoder replaces only our private sibling. The final name is claimed
    // without replacement after rendering, even across concurrent exports.
    let mut staged = tempfile::Builder::new()
        .prefix(".redlnx-editor-")
        .suffix(".tmp")
        .tempfile_in(&folder)
        .map_err(|error| format!("{}: {error}", folder.display()))?
        .into_temp_path();
    let name = staged.file_name().unwrap().to_string_lossy().into_owned();
    let directory = folder.to_string_lossy().into_owned();
    SINGLE_EXPORT_CANCEL.store(false, Ordering::SeqCst);
    redlnx_app::plugins::reset_cancel();
    let catalog_develops = catalog_develops_for_paths(std::slice::from_ref(&photo)).await?;
    // The copy takes its place in the library by the date it carries.
    let stored_iptc = stored_iptc_for_paths(std::slice::from_ref(&photo)).await?;
    let cache_dir = app
        .path()
        .app_cache_dir()
        .map_err(|error| format!("resolve app cache: {error}"))?
        .join("nr-worker");
    let nr_plan = app.state::<crate::state::AppState>().nr_plan();
    let (result, planes) = redlnx_app::nr_worker_client::run_with_denoise_worker(
        false,
        1,
        cache_dir,
        nr_plan,
        "editor copy",
        move || {
            run_export(
                app,
                vec![photo],
                directory,
                "tiff".to_string(),
                None,
                None,
                Some(false),
                None,
                None,
                Some("prophoto".to_string()),
                Some(true),
                false,
                Some(vec![name]),
                None,
                Vec::new(),
                ExistingFilesPolicy::Overwrite,
                None,
                catalog_develops,
                stored_iptc,
            )
        },
    )
    .await?;
    super::denoise_census::record(planes).await;
    if result.successful == 0 {
        return Err(result
            .failures
            .into_iter()
            .next()
            .unwrap_or_else(|| "the photo could not be rendered".into()));
    }
    std::fs::OpenOptions::new()
        .write(true)
        .open(&staged)
        .and_then(|file| file.sync_all())
        .map_err(|error| format!("{}: {error}", staged.display()))?;
    for n in 1..=u32::MAX {
        let target = folder.join(match n {
            1 => format!("{stem}-Edit.tiff"),
            n => format!("{stem}-Edit-{n}.tiff"),
        });
        if redlnx_xmp::existing_sidecar_path(&target).is_some() {
            continue;
        }
        match staged.persist_noclobber(&target) {
            Ok(()) => return Ok(target.to_string_lossy().into_owned()),
            Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                staged = error.path;
            }
            // ENOTSUP: exFAT and SMB volumes on macOS cannot refuse to replace,
            // so the name is looked at first.
            Err(error) if cfg!(target_os = "macos") && error.error.raw_os_error() == Some(45) => {
                staged = error.path;
                if !target.exists() {
                    return staged
                        .persist(&target)
                        .map(|()| target.to_string_lossy().into_owned())
                        .map_err(|error| format!("{}: {error}", target.display()));
                }
            }
            Err(error) => return Err(format!("{}: {error}", target.display())),
        }
    }
    Err(format!("no free editor copy name for {stem}"))
}

/// Raised by [`cancel_raster_export`]; the single-photo export renders under
/// it (`redlnx_render::export_cancel::scope`) and clears it when it starts.
pub(crate) static SINGLE_EXPORT_CANCEL: std::sync::LazyLock<
    std::sync::Arc<std::sync::atomic::AtomicBool>,
> = std::sync::LazyLock::new(Default::default);

#[tauri::command]
pub fn cancel_raster_export() -> bool {
    SINGLE_EXPORT_CANCEL.store(true, Ordering::SeqCst);
    redlnx_app::plugins::cancel();
    redlnx_app::nr_worker_client::cancel_active();
    true
}

/// What the catalog holds of the IPTC of every photo of an export run, in one
/// batch query.
pub(super) async fn stored_iptc_for_paths(
    photos: &[String],
) -> Result<HashMap<String, redlnx_catalog::StoredIptc>, String> {
    if photos.is_empty() {
        return Ok(HashMap::new());
    }
    let pool = super::library::library_pool().await?;
    redlnx_catalog::Store::new(pool)
        .stored_iptc_for_paths(photos)
        .await
        .map_err(|error| format!("failed to resolve catalog IPTC for export: {error}"))
}

/// The metadata an export of `photo` carries, which are also what its mark
/// quotes: the photo's files and what the catalog holds beside them, with the
/// precedence the IPTC panel shows them in.
pub(super) fn photo_metadata(
    photo: &Path,
    exif: redlnx_common::ExifMetadata,
    stored: Option<&redlnx_catalog::StoredIptc>,
) -> ExportMetadata {
    redlnx_render::encoders::metadata::build_export_metadata(
        photo,
        exif,
        redlnx_app::iptc_authoring::standing(photo, stored),
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn run_export(
    app: AppHandle,
    photos: Vec<String>,
    output_directory: String,
    format: String,
    quality: Option<u8>,
    max_file_size_kb: Option<u32>,
    denoise: Option<bool>,
    max_dimension: Option<u32>,
    resolution_dpi: Option<PhysicalResolutionDpi>,
    output_profile: Option<String>,
    embed_metadata: Option<bool>,
    lr_seam_v1: bool,
    output_names: Option<Vec<String>>,
    watermark_name: Option<String>,
    plugins: Vec<redlnx_common::plugins::PluginSelection>,
    existing_files: ExistingFilesPolicy,
    collision_suffix: Option<String>,
    catalog_develops: HashMap<String, redlnx_catalog::ImportedDevelop>,
    stored_iptc: HashMap<String, redlnx_catalog::StoredIptc>,
) -> Result<(ExportResult, Vec<(String, DenoisePlaneOutcome)>), String> {
    if let Some(missing) = photos.iter().map(Path::new).find(|path| !path.is_file()) {
        return Err(super::library_file_ops::source_missing_error(missing));
    }
    // Resolved once for the batch, and refused up front when the mark cannot be
    // built: the user hears it before waiting on N renders.
    let fmt = OutputFormat::from_extension(&format)
        .ok_or_else(|| format!("unsupported output format: '{format}'"))?;
    let selected = super::watermark_library::selected(watermark_name.as_deref())?;
    let watermark_request = WatermarkRequest::inherited(true, fmt, selected.as_ref());
    super::watermark::gate_run(&watermark_request, "watermark")?;
    // UI color-profile selector token (default sRGB = legacy byte-identical
    // path). Unknown/absent tokens fall back to sRGB rather than erroring.
    let profile = output_profile
        .as_deref()
        .and_then(OutputProfile::from_token)
        .unwrap_or_default();
    // Embed toggle, default on: `None` lets render_to_file build EXIF/XMP from
    // the RAW and sidecar; an explicit empty payload embeds nothing.
    let metadata = if embed_metadata.unwrap_or(true) {
        None
    } else {
        Some(ExportMetadata::default())
    };
    let options = RenderOptions {
        format: fmt,
        quality: quality.unwrap_or(92),
        max_file_size_bytes: redlnx_render::max_file_size_bytes(max_file_size_kb),
        // Optional long-side cap; `None` = full resolution. The pipeline
        // downscales right after demosaic, so later passes run smaller.
        max_dimension,
        resolution_dpi: resolution_dpi.unwrap_or_default(),
        denoise: denoise.unwrap_or(false),
        // `process_one` sets the per-photo lens profile before each render.
        lens_profile: None,
        dcp_path: None,
        metadata,
        output_profile: profile,
        post_luts: Vec::new(),
        mask_rasters: None,
        watermark: None,
        // Per photo, in `process_one`: the plane is named after its own file.
        denoise_plane: None,
        nr_plan: Some(app.state::<crate::state::AppState>().nr_plan()),
    };
    let dir = PathBuf::from(&output_directory);
    std::fs::create_dir_all(&dir).map_err(|e| format!("create output dir: {e}"))?;

    // The export is foreground work and takes the full core budget through the
    // lease. When a training pass holds the lease, the export runs on the
    // Governor's fair share instead, and the log says which. Both bindings live
    // to the end of the function: dropping them returns the cores.
    let lease = governor().try_enter_foreground();
    let quota = governor().acquire_blocking_leased(JobKind::Export, lease.as_ref())?;
    // The core grant counts photos in flight, so it is also a memory figure: on a
    // box whose RAM holds fewer than it granted, this is what the batch runs with.
    let budget = redlnx_app::export_budget::plan(
        &photos,
        &[options.max_dimension],
        quota.decode_workers.max(1),
    );
    let plugin_memory = budget
        .source_dimensions
        .map(|(width, height)| {
            redlnx_app::plugins::export::additional_memory(
                width,
                height,
                options.max_dimension,
                &plugins,
            )
        })
        .transpose()?
        .unwrap_or(0);
    let worker_count = redlnx_app::export_budget::admitted_workers(
        budget.workers,
        redlnx_common::resource_budget::ram(redlnx_common::resource_budget::Part::Render)
            .capacity_bytes(),
        budget.photo_cost_bytes.saturating_add(plugin_memory),
    );
    // The user's arm reaches the render through the admission gate, which is
    // also what stops N workers from putting N full-res frames on one device.
    export_perf::apply_gpu_arm();
    #[cfg(feature = "gpu")]
    let gpu = redlnx_render::gpu::export_admission::report(budget.source_dimensions);
    #[cfg(not(feature = "gpu"))]
    let gpu = "arm=cpu reason=unavailable".to_string();
    redlnx_common::trace_event!(
        "export_batch",
        "export batch: workers={worker_count}/{} ({}) photo_cost_bytes={} {gpu}",
        budget.core_quota,
        if lease.is_some() {
            "foreground"
        } else {
            "fair-share"
        },
        budget.photo_cost_bytes
    );

    let total = photos.len();
    let started = Instant::now();
    let successful = AtomicUsize::new(0);
    let skipped = AtomicUsize::new(0);
    let failed = AtomicUsize::new(0);
    let older_render: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let failures: Mutex<Vec<String>> = Mutex::new(Vec::new());
    // Denoise-plane collaterals this batch wrote or reused, for the caller to
    // census in the catalog once the renders are done and it is async again.
    let planes: Mutex<Vec<(String, DenoisePlaneOutcome)>> = Mutex::new(Vec::new());
    let placement = tauri::Manager::state::<crate::state::AppState>(&app)
        .collateral_placement()
        .inspect_err(|error| {
            tracing::warn!(
                target: "redlnx_app::raster_export",
                %error,
                "collateral placement unavailable; the export will not store denoise planes"
            );
        })
        .ok();

    // 0/total, so the modal shows determinate progress before the first photo.
    emit_progress(&app, total, 0, 0, None, started);

    let raw_processor = RawProcessor::new();
    let default_nr_model = app
        .state::<crate::state::AppState>()
        .runtime_settings
        .lock()
        .map_err(|e| e.to_string())?
        .ai_denoise_model;

    let names = output_names.as_deref();
    let taken: Mutex<HashSet<PathBuf>> = Mutex::new(HashSet::new());
    let process_one = |raw_str: &String, mut photo: ResolvedPhotoRender, out: PathBuf| {
        if redlnx_app::plugins::cancelled() {
            return;
        }
        let raw = Path::new(raw_str);
        if !photo.adjustments.ai_denoise.enabled && options.denoise {
            photo.adjustments.ai_denoise.model = default_nr_model;
        }
        let mask_fingerprint = super::recipe_master::uses_raster_masks(&photo.adjustments)
            .then(|| super::mask_producer::MaskSourceIdentity::for_decoded(raw))
            .transpose();
        let mut photo_options = photo.options;
        if options.denoise || photo.adjustments.ai_denoise.enabled {
            photo_options.denoise_plane = placement
                .as_ref()
                .and_then(|placement| redlnx_app::collateral::denoise_plane_store(placement, raw));
        }
        if photo_options.mask_rasters.is_none() {
            photo_options.mask_rasters =
                super::mask_producer::fills_rasters(placement.as_ref(), raw, &photo.adjustments);
        }
        let exif = raw_processor.extract_exif_metadata(raw);
        photo_options.lens_profile =
            redlnx_engine::lens_profile::resolve_for_source(raw, &exif, 3.0 / 2.0, None)
                .map(|(_, correction)| correction);
        let own_metadata = (photo_options.metadata.is_none() || watermark_request.wants_mark())
            .then(|| photo_metadata(raw, exif.clone(), stored_iptc.get(raw_str)));
        let watermark_exif = own_metadata
            .as_ref()
            .and_then(|metadata| metadata.exif.as_ref())
            .unwrap_or(&exif);
        let date = super::watermark::capture_date(exif.date_taken.as_deref());
        let photo_ctx = WatermarkContext {
            exif: watermark_exif,
            source_stem: raw.file_stem().and_then(|name| name.to_str()).unwrap_or(""),
            date: &date,
        };

        let render_result = super::watermark::resolve_request(&watermark_request, &photo_ctx)
            .map_err(redlnx_render::RenderError::Encode)
            .and_then(|spec| {
                if let Some(key) = photo
                    .adjustments
                    .lens_corrections
                    .profile_override
                    .as_deref()
                {
                    photo_options.lens_profile = redlnx_engine::lens_profile::resolve_for_source(
                        raw,
                        &exif,
                        3.0 / 2.0,
                        Some(key),
                    )
                    .map(|(_, correction)| correction);
                }
                photo_options.watermark = spec;
                if photo_options.metadata.is_none() {
                    photo_options.metadata.clone_from(&own_metadata);
                }
                // Write via a partial file so overwrite is atomic across OSes
                // and a mid-export cancel never deletes a pre-existing file.
                write_atomic(&out, |partial| {
                    let result = if !super::recipe_master::uses_raster_masks(&photo.adjustments) {
                        if plugins.is_empty() {
                            redlnx_render::render_adjustments_to_file(
                                raw,
                                &photo.adjustments,
                                partial,
                                &photo_options,
                            )
                        } else {
                            redlnx_app::plugins::export::render(
                                raw,
                                &photo.adjustments,
                                partial,
                                &photo_options,
                                None,
                                &plugins,
                                &|progress| {
                                    let _ = app.emit("plugin-job-progress", progress);
                                },
                            )
                            .map_err(redlnx_render::RenderError::Encode)
                        }
                    } else {
                        let placement = placement.as_ref().ok_or_else(|| {
                            redlnx_render::RenderError::Pipeline(
                                "mask collateral placement unavailable for export".into(),
                            )
                        });
                        let mask_store =
                            std::sync::Arc::new(redlnx_engine::raster_store::RasterStore::new());
                        let mut mask_quota = None;
                        placement
                            .and_then(|placement| {
                                let fingerprint = mask_fingerprint.as_ref().map_err(|error| {
                                    redlnx_render::RenderError::Pipeline(error.clone())
                                })?;
                                let mut resolve_masks =
                                    |frame: &redlnx_core::RawLinearFrame,
                                     ctx: &redlnx_render::RenderContext,
                                     adjustments: &mut redlnx_common::DevelopSettings,
                                     strength: f32| {
                                        super::mask_producer::resolve_export_masks(
                                            super::mask_producer::ExportMaskSource {
                                                photo: raw,
                                                placement,
                                                store: &mask_store,
                                                restore_collateral: true,
                                                owner: None,
                                                fingerprint_cache: fingerprint.as_ref(),
                                            },
                                            frame,
                                            ctx,
                                            adjustments,
                                            strength,
                                            &mut mask_quota,
                                            || {
                                                redlnx_app::plugins::cancelled()
                                                    || (photo_options.denoise
                                                        && redlnx_app::nr_worker_client::active_cancelled())
                                            },
                                        )
                                        .map_err(redlnx_render::RenderError::Pipeline)
                                    };
                                if plugins.is_empty() {
                                    redlnx_render::render_adjustments_to_file_with_mask_resolver(
                                        raw,
                                        &photo.adjustments,
                                        partial,
                                        &photo_options,
                                        None,
                                        &mut resolve_masks,
                                    )
                                } else {
                                    let prepared = redlnx_render::prepare_render_with_mask_resolver(
                                        raw,
                                        &photo.adjustments,
                                        &photo_options,
                                        None,
                                        &mut resolve_masks,
                                    )?;
                                    redlnx_app::plugins::export::encode(
                                        &prepared.image,
                                        partial,
                                        &prepared.options,
                                        &plugins,
                                        &|progress| {
                                            let _ = app.emit("plugin-job-progress", progress);
                                        },
                                    )
                                    .map_err(redlnx_render::RenderError::Encode)
                                }
                            })
                    };
                    if redlnx_app::plugins::cancelled()
                        || (photo_options.denoise
                            && redlnx_app::nr_worker_client::active_cancelled())
                    {
                        return Err(redlnx_render::export_cancel::CANCELLED.to_string());
                    }
                    result.map_err(|error| error.to_string())
                })
                .map_err(redlnx_render::RenderError::Encode)
            });
        if redlnx_app::plugins::cancelled()
            || (options.denoise && redlnx_app::nr_worker_client::active_cancelled())
        {
            return;
        }
        if let Some(outcome) = photo_options
            .denoise_plane
            .as_ref()
            .and_then(redlnx_render::denoise_plane::DenoisePlaneStore::outcome)
            && let Ok(mut guard) = planes.lock()
        {
            guard.push((raw_str.clone(), outcome));
        }
        match render_result {
            Ok(_bytes) => {
                successful.fetch_add(1, Ordering::Relaxed);
                if photo
                    .saved_render_version
                    .is_some_and(|version| version != redlnx_common::RENDER_VERSION)
                    && let Ok(mut guard) = older_render.lock()
                {
                    guard.push(raw_str.clone());
                }
            }
            Err(err) => {
                failed.fetch_add(1, Ordering::Relaxed);
                if let Ok(mut guard) = failures.lock() {
                    guard.push(format!("{}: {err}", raw.display()));
                }
            }
        }

        // Relaxed loads: in parallel the displayed count may skip a value; the
        // UI shows a snapshot, not a serial sequence.
        let completed_now = successful.load(Ordering::Relaxed) + skipped.load(Ordering::Relaxed);
        let failed_now = failed.load(Ordering::Relaxed);
        let current_file = raw.file_name().and_then(|s| s.to_str()).map(str::to_string);
        emit_progress(
            &app,
            total,
            completed_now,
            failed_now,
            current_file,
            started,
        );
    };

    let pool = redlnx_app::job_runner::ExportPool::default();
    let dispatch_one = |index: usize, photo: &String| {
        let outcome = (|| -> Result<(), String> {
            let raw = Path::new(photo);
            let Some(out) = resolve_output_path(
                &dir,
                names,
                index,
                raw,
                fmt.extension(),
                existing_files,
                collision_suffix.as_deref(),
                &taken,
            ) else {
                skipped.fetch_add(1, Ordering::Relaxed);
                emit_progress(
                    &app,
                    total,
                    successful.load(Ordering::Relaxed) + skipped.load(Ordering::Relaxed),
                    failed.load(Ordering::Relaxed),
                    raw.file_name().and_then(|s| s.to_str()).map(str::to_string),
                    started,
                );
                return Ok(());
            };
            let xmp = get_xmp_path(raw);
            // A missing sidecar still reads the develop a DNG, TIFF or JPEG
            // carries inside the file.
            let xmp_arg = Some(xmp.as_path());
            let resolved = resolve_export_photo(
                raw,
                xmp_arg,
                catalog_develops.get(photo),
                &options,
                lr_seam_v1,
            )
            .map_err(|error| error.to_string())?;
            let mut memory = redlnx_app::export_budget::estimate_export_memory(
                raw,
                &resolved.adjustments.transform,
                &[options.max_dimension],
            )
            .unwrap_or(redlnx_app::export_budget::PhotoMemory {
                host: budget.photo_cost_bytes,
                device: 0,
            });
            memory.host = memory.host.saturating_add(plugin_memory);
            if memory.host == 0 {
                return Err(format!("cannot estimate export geometry: {photo}"));
            }
            let Some(claim) = export_perf::claim_slot(memory, || {
                redlnx_app::plugins::cancelled()
                    || (options.denoise && redlnx_app::nr_worker_client::active_cancelled())
            }) else {
                return Ok(());
            };
            pool.run(governor().current_cpu_workers(lease.is_some()), || {
                let _nr_requests = redlnx_app::nr_worker_client::TokenScope::enter(true);
                // Per thread: the photo's mask bases wait in the render part,
                // never in the editor's, whose idle caches a waiter reclaims.
                redlnx_render::admission_lane::scope(
                    redlnx_render::admission_lane::Lane::Background,
                    || {
                        redlnx_render::export_cancel::scope(SINGLE_EXPORT_CANCEL.clone(), || {
                            claim.run(|| process_one(photo, resolved, out))
                        })
                    },
                )
            })
        })();
        if let Err(error) = outcome {
            failed.fetch_add(1, Ordering::Relaxed);
            if let Ok(mut messages) = failures.lock() {
                messages.push(format!("{photo}: {error}"));
            }
            emit_progress(
                &app,
                total,
                successful.load(Ordering::Relaxed) + skipped.load(Ordering::Relaxed),
                failed.load(Ordering::Relaxed),
                Path::new(photo)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .map(str::to_string),
                started,
            );
        }
    };
    // Photos in flight are bounded by their reservations (`claim_slot`): while
    // the device develops one, the others decode and encode on the CPU. A
    // photo that runs the NR worker queues there, which takes one request at
    // a time.
    let cancelled = || {
        redlnx_app::plugins::cancelled()
            || (options.denoise && redlnx_app::nr_worker_client::active_cancelled())
    };
    let next_index = AtomicUsize::new(0);
    let finished = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..worker_count)
            .map(|_| {
                let next_index = &next_index;
                let dispatch_one = &dispatch_one;
                let photos = &photos;
                let cancelled = &cancelled;
                scope.spawn(move || {
                    loop {
                        if cancelled() {
                            break;
                        }
                        let index = next_index.fetch_add(1, Ordering::SeqCst);
                        if index >= total {
                            break;
                        }
                        dispatch_one(index, &photos[index]);
                    }
                })
            })
            .collect();
        // The status follows the photos in flight: denoising while one runs
        // the sensor denoiser (the export's option or a photo's own AI
        // denoise), exporting otherwise.
        scope.spawn(|| {
            let mut running = false;
            while !finished.load(Ordering::Acquire) {
                let now = redlnx_render::wait_inference_change(
                    running,
                    std::time::Duration::from_millis(500),
                );
                if now != running && !finished.load(Ordering::Acquire) {
                    running = now;
                    emit_progress(
                        &app,
                        total,
                        successful.load(Ordering::Relaxed) + skipped.load(Ordering::Relaxed),
                        failed.load(Ordering::Relaxed),
                        None,
                        started,
                    );
                }
            }
        });
        for worker in workers {
            let _ = worker.join();
        }
        finished.store(true, Ordering::Release);
    });

    if cancelled() {
        emit_cancelled(
            &app,
            total,
            successful.load(Ordering::Relaxed) + skipped.load(Ordering::Relaxed),
            failed.load(Ordering::Relaxed),
        );
    }
    let duration_ms = started.elapsed().as_millis();
    let failures_vec = failures.into_inner().unwrap_or_default();

    Ok((
        ExportResult {
            successful: successful.load(Ordering::Relaxed),
            skipped: skipped.load(Ordering::Relaxed),
            failed: failed.load(Ordering::Relaxed),
            output_directory,
            duration_ms,
            failures: failures_vec,
            older_render: older_render.into_inner().unwrap_or_default(),
        },
        planes.into_inner().unwrap_or_default(),
    ))
}

fn resolve_export_photo(
    raw: &Path,
    xmp_arg: Option<&Path>,
    catalog_develop: Option<&redlnx_catalog::ImportedDevelop>,
    photo_seed: &RenderOptions,
    lr_seam_v1: bool,
) -> Result<ResolvedPhotoRender, redlnx_render::RenderError> {
    let seam = if lr_seam_v1 {
        SeamVersion::V1Calibrated
    } else {
        SeamVersion::None
    };
    resolve_photo_render(raw, xmp_arg, catalog_develop, photo_seed, seam)
        .map_err(redlnx_render::RenderError::XmpParse)
}

/// Where photo `index` is written: the UI's name template, else the source stem.
///
/// The name is reduced to its file name component, so separators or `..`
/// cannot leave the chosen folder, then resolved against existing files and
/// sibling claims in this batch through [`resolve_output_with_policy`].
#[allow(clippy::too_many_arguments)]
fn resolve_output_path(
    dir: &Path,
    names: Option<&[String]>,
    index: usize,
    raw: &Path,
    extension: &str,
    existing_files: ExistingFilesPolicy,
    collision_suffix: Option<&str>,
    taken: &Mutex<HashSet<PathBuf>>,
) -> Option<PathBuf> {
    let requested = names
        .and_then(|list| list.get(index))
        .map(String::as_str)
        .and_then(|name| Path::new(name.trim()).file_name())
        .and_then(|name| name.to_str())
        .map(str::to_string);
    let (stem, ext) = match requested {
        Some(base) => {
            let base_path = Path::new(&base);
            let stem = base_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("output")
                .to_string();
            let ext = base_path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or(extension)
                .to_string();
            (stem, ext)
        }
        None => (
            raw.file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("output")
                .to_string(),
            extension.to_string(),
        ),
    };
    let mut guard = taken
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    resolve_output_with_policy(
        dir,
        &stem,
        &ext,
        existing_files,
        collision_suffix,
        &mut guard,
    )
}

fn emit_cancelled(app: &AppHandle, total: usize, completed: usize, failed: usize) {
    emit_export_progress(
        app,
        ProgressUpdate {
            total,
            completed,
            failed,
            current_file: None,
            status: Some("cancelled".to_string()),
            style_name: None,
            percentage: if total > 0 {
                ((completed + failed) as f32 / total as f32) * 100.0
            } else {
                0.0
            },
            eta_seconds: 0,
        },
    );
}

fn emit_export_progress(app: &AppHandle, progress: ProgressUpdate) {
    let _ = app.emit("raster-export-progress", &progress);
    let _ = app.emit("processing-progress", &progress);
}

/// Emit one `processing-progress` event with the `ProgressUpdate` payload,
/// ETA extrapolated from `started` and the done count. Best-effort: a missing
/// window or listener must not abort the export.
fn emit_progress(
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
    // ETA from the rate so far; none before the first photo completes.
    let eta_seconds = if done > 0 && done < total {
        let elapsed_s = started.elapsed().as_secs_f64();
        let remaining = (total - done) as f64;
        let rate = done as f64 / elapsed_s.max(0.001);
        (remaining / rate.max(1e-6))
            .round()
            .clamp(0.0, u64::MAX as f64) as u64
    } else {
        0
    };
    emit_export_progress(
        app,
        ProgressUpdate {
            total,
            completed,
            failed,
            current_file,
            // Denoising only while a photo actually runs the sensor denoiser: a
            // photo whose plane is already stored is an ordinary one.
            status: Some(
                if redlnx_render::inference_running() {
                    "denoising"
                } else {
                    "encoding"
                }
                .to_string(),
            ),
            style_name: None,
            percentage,
            eta_seconds,
        },
    );
}
