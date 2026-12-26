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

//! Print workspace backend commands: developed photo dimension probing, saved
//! layouts and jobs CRUD, watermark asset loading, soft-proof LUT generation,
//! and privacy-clean GPU-first rendering to PDF, per-page JPEG, or the native
//! OS print session.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use image::RgbImage;
use rayon::prelude::*;
use redlnx_app::export_budget;
use redlnx_app::governor::{JobKind, governor};
use redlnx_app::job_runner::ExportPool;
use redlnx_app::print_sheet::{
    self, PrintColorTransform, PrintIntent, PrintOp, PrintPageSpec, PrintSession, PrintSessionPage,
    RenderedPhoto, SavedJob, SavedLayout,
};
use redlnx_catalog::{CollateralPlacement, ImportedDevelop, XmpStamp};
use redlnx_common::{OutputSharpening, SharpeningAmount, SharpeningTarget};
use redlnx_core::files::get_xmp_path;
use redlnx_core::preview_store::{self, Tier};
use redlnx_core::previews::{
    self, PreviewPixels, PreviewPurpose, PreviewSource, PreviewStoreSource,
};
use redlnx_render::color::{OutputProfile, add_luma_delta, ign, quantize_dithered};
use redlnx_render::denoise_plane::DenoisePlaneOutcome;
use redlnx_render::export_cancel::CANCELLED;
use redlnx_render::operators::detail::DetailScale;
use redlnx_render::operators::geometry::transform::final_display_dimensions;
use redlnx_render::pipeline::{LinearImage, resized_max_dim};
use redlnx_render::{ExportMetadata, OutputFormat, PhysicalResolutionDpi, RenderOptions};
use redlnx_xmp::XmpLoadState;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use super::export_perf;
use super::raster_export::SINGLE_EXPORT_CANCEL;
use super::raster_export_multi::resolve_unique_output;
use super::recipe_master::{
    SeamVersion, catalog_develops_for_paths, resolve_photo_render, uses_raster_masks,
};
use super::watermark::{WatermarkContext, WatermarkRequest};

const MM_PER_INCH: f32 = 25.4;
/// Edge masking for print output sharpening (15 / 100 -> 0.0075 linear luma
/// ramp): suppresses flat-area grain and shadow noise amplification while
/// keeping real print detail edges at full sharpening strength.
const PRINT_EDGE_MASKING: f32 = 15.0;
/// Pages composed side by side hold at most this much memory, a page alone what
/// it takes: `PAGE_BYTES_PER_PIXEL` for its canvas, the part of a photo resized
/// for it and its encoding, `PHOTO_BYTES_PER_PIXEL` for the one photo it holds
/// decoded and turned.
const COMPOSED_BYTES: u64 = 1 << 30;
const PAGE_BYTES_PER_PIXEL: u64 = 24;
const PHOTO_BYTES_PER_PIXEL: u64 = 6;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrintPhotoKey {
    pub path: String,
    pub variant_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrintPhotoInput {
    pub key: String,
    pub path: String,
    pub variant_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrintOutputOptions {
    /// Target PPI (`240`, `300`, `360`, `600`) or `None` for native photo pixels.
    pub dpi: Option<u32>,
    /// Output sharpening amount token (`off`, `low`, `standard`, `medium`, `high`, `maximum`).
    pub sharpen: String,
    /// Output sharpening paper/medium token (`matte`, `glossy`, `highGloss`, `canvas`, `newsprint`, `screen`).
    pub media: String,
    /// Empty string = printer-managed (sRGB); built-in token or ICC profile id/path.
    pub profile: String,
    #[serde(default)]
    pub intent: PrintIntent,
    #[serde(default = "default_true")]
    pub black_point: bool,
    #[serde(default = "default_true")]
    pub embed: bool,
    /// Print-only paper compensation brightness (`-50..=50`).
    #[serde(default)]
    pub brightness: i32,
    /// Print-only paper compensation contrast (`-50..=50`).
    #[serde(default)]
    pub contrast: i32,
    #[serde(default = "default_quality")]
    pub quality: u8,
    /// Optional watermark definition name from the watermark library.
    #[serde(default)]
    pub watermark: String,
}

fn default_true() -> bool {
    true
}

fn default_quality() -> u8 {
    95
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrintWriteRequest {
    /// `"pdf"`, `"jpeg"`, or `"print"`.
    pub mode: String,
    pub pages: Vec<PrintPageSpec>,
    pub photos: Vec<PrintPhotoInput>,
    pub output_options: PrintOutputOptions,
    /// Destination file (PDF) or folder/base path (JPEG); ignored for `"print"`.
    pub output: Option<String>,
    /// Base filename stem for multi-page JPEG output.
    #[serde(default)]
    pub file_stem: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrintFailure {
    pub photo: String,
    pub error: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrintReport {
    pub path: String,
    pub pages: usize,
    pub failures: Vec<PrintFailure>,
    pub session: Option<PrintSession>,
}

/// What a job is at: its photos are developed first, then its pages laid out.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
enum PrintStage {
    Photos,
    Pages,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PrintProgress {
    stage: PrintStage,
    total: usize,
    completed: usize,
    current_file: String,
}

/// What the sheets draw of a photo, with the denoise plane its develop used.
type PhotoOutcome = Result<(RenderedPhoto, Option<DenoisePlaneOutcome>), String>;

struct PhotoSource {
    key: String,
    path: String,
    develop: Result<Option<ImportedDevelop>, String>,
    /// What the catalog holds of its IPTC, for a mark that quotes it.
    iptc: Option<redlnx_catalog::StoredIptc>,
    stored: Option<String>,
    published: bool,
    /// Maximum physical long-side footprint (mm) of the full photo across all
    /// pages (accounts for fill crop zoom).
    max_long_mm: f32,
}

// ── Saved Layouts, Jobs, Watermark Assets & Soft Proof Commands ──────────────

#[tauri::command]
pub fn print_layouts_list() -> Result<Vec<SavedLayout>, String> {
    print_sheet::list_layouts()
}

#[tauri::command]
pub fn print_layout_save(layout: SavedLayout) -> Result<Vec<SavedLayout>, String> {
    print_sheet::save_layout(layout)
}

#[tauri::command]
pub fn print_layout_rename(id: String, name: String) -> Result<Vec<SavedLayout>, String> {
    print_sheet::rename_layout(&id, &name)
}

#[tauri::command]
pub fn print_layout_delete(id: String) -> Result<Vec<SavedLayout>, String> {
    print_sheet::delete_layout(&id)
}

#[tauri::command]
pub fn print_jobs_list() -> Result<Vec<SavedJob>, String> {
    print_sheet::list_jobs()
}

#[tauri::command]
pub fn print_job_save(job: SavedJob) -> Result<Vec<SavedJob>, String> {
    print_sheet::save_job(job)
}

#[tauri::command]
pub fn print_job_rename(id: String, name: String) -> Result<Vec<SavedJob>, String> {
    print_sheet::rename_job(&id, &name)
}

#[tauri::command]
pub fn print_job_delete(id: String) -> Result<Vec<SavedJob>, String> {
    print_sheet::delete_job(&id)
}

/// Raw bytes of an image asset from the watermark library, for identity plate
/// preview in the print workspace.
#[tauri::command]
pub async fn print_watermark_asset_bytes(
    reference: String,
) -> Result<tauri::ipc::Response, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = print_sheet::resolve_plate_image_path(&reference)?;
        std::fs::read(&path).map_err(|error| format!("read {}: {error}", path.display()))
    })
    .await
    .map_err(|error| format!("plate asset task panicked: {error}"))?
    .map(tauri::ipc::Response::new)
}

/// Compact 17×17×17 RGB8 soft-proof LUT for live print workspace preview.
#[tauri::command]
pub async fn print_soft_proof_lut(
    profile: String,
    intent: PrintIntent,
    black_point: bool,
    paper_white: bool,
) -> Result<tauri::ipc::Response, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let icc = load_custom_profile_bytes(&profile)?;
        let transform = PrintColorTransform::build(&profile, icc, intent, black_point)?;
        Ok::<Vec<u8>, String>(transform.soft_proof_lut(paper_white).unwrap_or_default())
    })
    .await
    .map_err(|error| format!("soft proof LUT task panicked: {error}"))?
    .map(tauri::ipc::Response::new)
}

/// Real developed crop pixel dimensions `[width, height]` of each photo so the
/// print workspace calculates exact effective DPI badges (`< 200 dpi`).
#[tauri::command]
pub async fn print_photo_sizes(
    app: AppHandle,
    photos: Vec<PrintPhotoKey>,
) -> Result<Vec<Option<[u32; 2]>>, String> {
    if photos.is_empty() {
        return Ok(Vec::new());
    }
    let placement = app
        .state::<crate::state::AppState>()
        .collateral_placement()?;
    let paths: Vec<String> = photos.iter().map(|photo| photo.path.clone()).collect();
    let develops = catalog_develops_for_paths(&paths).await?;
    let store = redlnx_catalog::Store::new(super::library::library_pool().await?)
        .with_collateral_placement(placement);

    let mut entries = Vec::with_capacity(photos.len());
    for photo in photos {
        let develop = if let Some(variant) = photo.variant_id {
            super::settings_paste::variant_record(&store, &photo.path, &variant)
                .await
                .ok()
                .map(|record| ImportedDevelop {
                    adjustments: record.adjustments,
                    lrcat_touched_unix: None,
                    redlnx_saved: true,
                    xmp_stamp: XmpStamp::of(&get_xmp_path(Path::new(&photo.path))),
                    render_version: record.render_version,
                })
        } else {
            develops.get(&photo.path).cloned()
        };
        entries.push((photo.path, develop));
    }

    tauri::async_runtime::spawn_blocking(move || {
        entries
            .into_par_iter()
            .map(|(path_str, develop)| {
                let path = Path::new(&path_str);
                let (width, height) = redlnx_core::image_dimensions::probe_dimensions(path)
                    .and_then(|(w, h)| Some((u32::try_from(w).ok()?, u32::try_from(h).ok()?)))?;
                let adjustments =
                    match ImportedDevelop::load_sidecar(develop.as_ref(), &get_xmp_path(path)) {
                        XmpLoadState::Parsed(adj) => Some(*adj),
                        XmpLoadState::Absent => develop.map(|dev| dev.adjustments),
                        XmpLoadState::Invalid(_) => None,
                    };
                let transform = adjustments.unwrap_or_default().transform;
                let orientation = transform
                    .orientation
                    .or_else(|| previews::container_orientation(path));
                let (w, h) = final_display_dimensions(
                    width,
                    height,
                    &transform,
                    DetailScale::NATIVE,
                    orientation,
                );
                Some([w.max(1), h.max(1)])
            })
            .collect()
    })
    .await
    .map_err(|error| format!("photo sizes task panicked: {error}"))
}

// ── Main Print / PDF / JPEG Write Command ───────────────────────────────────

#[tauri::command]
pub async fn print_sheet_write(
    app: AppHandle,
    request: PrintWriteRequest,
) -> Result<PrintReport, String> {
    if request.pages.is_empty() {
        return Err("no page to print".to_string());
    }
    SINGLE_EXPORT_CANCEL.store(false, Ordering::SeqCst);
    let _run = redlnx_app::plugins::begin_export(true);
    redlnx_app::plugins::reset_cancel();

    let cache = app
        .path()
        .app_cache_dir()
        .map_err(|error| format!("resolve app cache: {error}"))?
        .join("print");
    let placement = app
        .state::<crate::state::AppState>()
        .collateral_placement()?;

    let sources = resolve_sources(&request, &placement).await?;
    let (report, planes) = tauri::async_runtime::spawn_blocking(move || {
        execute_write(&app, request, sources, &placement, &cache)
    })
    .await
    .map_err(|error| format!("print sheet task panicked: {error}"))??;
    super::denoise_census::record(planes).await;
    Ok(report)
}

async fn resolve_sources(
    request: &PrintWriteRequest,
    placement: &CollateralPlacement,
) -> Result<Vec<PhotoSource>, String> {
    // Collect the maximum physical footprint (mm) needed for each photo key.
    let mut footprint: HashMap<&str, f32> = HashMap::new();
    for page in &request.pages {
        for op in &page.ops {
            if let PrintOp::Photo { key, image, .. } = op {
                let long_mm = image.width.max(image.height);
                footprint
                    .entry(key.as_str())
                    .and_modify(|cur| *cur = cur.max(long_mm))
                    .or_insert(long_mm);
            }
        }
    }

    let used_photos: Vec<&PrintPhotoInput> = request
        .photos
        .iter()
        .filter(|photo| footprint.contains_key(photo.key.as_str()))
        .collect();
    if used_photos.is_empty() {
        return Ok(Vec::new());
    }

    let paths: Vec<String> = used_photos.iter().map(|photo| photo.path.clone()).collect();
    let develops = catalog_develops_for_paths(&paths).await?;
    let store = redlnx_catalog::Store::new(super::library::library_pool().await?)
        .with_collateral_placement(placement.clone());
    let assets = store
        .asset_ids_for_paths(&paths)
        .await
        .map_err(|error| error.to_string())?;

    let iptc = if request.output_options.watermark.trim().is_empty() {
        HashMap::new()
    } else {
        super::raster_export::stored_iptc_for_paths(&paths).await?
    };

    let mut out = Vec::with_capacity(used_photos.len());
    for photo in used_photos {
        let (develop, stored, published) = if let Some(variant) = photo.variant_id.as_deref() {
            match super::settings_paste::variant_record(&store, &photo.path, variant).await {
                Ok(record) => (
                    Ok(Some(ImportedDevelop {
                        adjustments: record.adjustments,
                        lrcat_touched_unix: None,
                        redlnx_saved: true,
                        xmp_stamp: XmpStamp::of(&get_xmp_path(Path::new(&photo.path))),
                        render_version: record.render_version,
                    })),
                    Some(record.variant_id.to_string()),
                    true,
                ),
                Err(error) => (Err(error), None, false),
            }
        } else {
            let asset = assets.get(&photo.path).copied();
            let published = match asset {
                Some(asset) => store
                    .develop_preview_done(asset)
                    .await
                    .map_err(|error| error.to_string())?,
                None => false,
            };
            (
                Ok(develops.get(&photo.path).cloned()),
                asset.map(|id| id.to_string()),
                published,
            )
        };
        out.push(PhotoSource {
            key: photo.key.clone(),
            path: photo.path.clone(),
            develop,
            iptc: iptc.get(&photo.path).cloned(),
            stored,
            published,
            max_long_mm: footprint[photo.key.as_str()],
        });
    }
    Ok(out)
}

fn execute_write(
    app: &AppHandle,
    request: PrintWriteRequest,
    sources: Vec<PhotoSource>,
    placement: &CollateralPlacement,
    cache: &Path,
) -> Result<(PrintReport, Vec<(String, DenoisePlaneOutcome)>), String> {
    let opts = &request.output_options;
    let is_native_print = request.mode == "print";
    // Native OS webview print hands sRGB pages to the OS print driver (all
    // three desktop webviews rasterize through sRGB); custom ICC conversion
    // applies to saved PDF and JPEG files.
    let effective_profile = if is_native_print {
        ""
    } else {
        opts.profile.as_str()
    };
    let custom_icc = load_custom_profile_bytes(effective_profile)?;
    let color =
        PrintColorTransform::build(effective_profile, custom_icc, opts.intent, opts.black_point)?;
    let sharpen_amount = parse_sharpen_amount(&opts.sharpen);
    let sharpen_target = parse_sharpen_target(&opts.media);
    let watermark_def = super::watermark_library::selected(
        (!opts.watermark.trim().is_empty()).then_some(opts.watermark.as_str()),
    )?;
    let watermark_req =
        WatermarkRequest::inherited(true, OutputFormat::Jpeg, watermark_def.as_ref());
    super::watermark::gate_run(&watermark_req, "print watermark")?;

    export_perf::apply_gpu_arm();

    let work = print_sheet::work_folder(cache)?;
    let folder = work.path();
    let total = sources.len().max(1);
    emit_progress(app, PrintStage::Photos, total, 0, "");

    let target_dpi = opts.dpi.map(|v| v as f32).unwrap_or(300.0);
    let native_dpi_mode = opts.dpi.is_none();
    let quality = opts.quality.clamp(60, 100);
    let nr_plan = app.state::<crate::state::AppState>().nr_plan();

    // Both live to the end of the job: dropping them returns the cores.
    let lease = governor().try_enter_foreground();
    let quota = governor().acquire_blocking_leased(JobKind::Export, lease.as_ref())?;
    let paths: Vec<&str> = sources.iter().map(|source| source.path.as_str()).collect();
    let budget = export_budget::plan(&paths, &[None], quota.decode_workers.max(1));
    let pool = ExportPool::default();
    let next_index = AtomicUsize::new(0);
    let completed = AtomicUsize::new(0);
    let results: Mutex<Vec<(&PhotoSource, PhotoOutcome)>> =
        Mutex::new(Vec::with_capacity(sources.len()));

    let prepare = |index: usize, source: &PhotoSource| -> PhotoOutcome {
        let memory = export_budget::estimate_photo_memory(Path::new(&source.path), &[None])
            .unwrap_or(export_budget::PhotoMemory {
                host: budget.photo_cost_bytes,
                device: 0,
            });
        let claim =
            export_perf::claim_slot(memory, is_cancelled).ok_or_else(|| CANCELLED.to_string())?;
        pool.run(governor().current_cpu_workers(lease.is_some()), || {
            let _nr_requests = redlnx_app::nr_worker_client::TokenScope::enter(true);
            redlnx_render::admission_lane::scope(
                redlnx_render::admission_lane::Lane::Background,
                || {
                    redlnx_render::export_cancel::scope(SINGLE_EXPORT_CANCEL.clone(), || {
                        claim.run(|| {
                            prepare_photo_for_sheet(
                                source,
                                index,
                                folder,
                                placement,
                                &nr_plan,
                                opts,
                                target_dpi,
                                native_dpi_mode,
                                sharpen_amount,
                                sharpen_target,
                                &watermark_req,
                                &color,
                                quality,
                                is_cancelled,
                            )
                        })
                    })
                },
            )
        })?
    };
    // Photos in flight are bounded by their reservations, and each develops in
    // a pool of its own (`job_runner::ExportPool`).
    std::thread::scope(|scope| {
        for _ in 0..budget.workers.clamp(1, total) {
            scope.spawn(|| {
                while !is_cancelled() {
                    let index = next_index.fetch_add(1, Ordering::SeqCst);
                    let Some(source) = sources.get(index) else {
                        break;
                    };
                    let name = Path::new(&source.path)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(&source.path);
                    let stage = PrintStage::Photos;
                    emit_progress(app, stage, total, completed.load(Ordering::Relaxed), name);
                    let outcome = prepare(index, source);
                    let done = completed.fetch_add(1, Ordering::Relaxed) + 1;
                    emit_progress(app, stage, total, done, name);
                    results
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .push((source, outcome));
                }
            });
        }
    });
    let results = results
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner);

    if is_cancelled() {
        return Err(CANCELLED.to_string());
    }

    let mut rendered: HashMap<String, RenderedPhoto> = HashMap::new();
    let mut failures: Vec<PrintFailure> = Vec::new();
    let mut planes: Vec<(String, DenoisePlaneOutcome)> = Vec::new();

    for (source, outcome) in results {
        match outcome {
            Ok((photo, plane)) => {
                rendered.insert(source.key.clone(), photo);
                if let Some(plane) = plane {
                    planes.push((source.path.clone(), plane));
                }
            }
            Err(error) => {
                failures.push(PrintFailure {
                    photo: source.path.clone(),
                    error,
                });
            }
        }
    }

    if !sources.is_empty() && rendered.is_empty() && !failures.is_empty() {
        return Err(failures[0].error.clone());
    }

    let embed_icc = opts.embed;
    let icc_for_jpeg = embed_icc.then(|| color.icc_bytes());
    let output_dpi = resolve_sheet_dpi(&request.pages, &rendered, opts.dpi);

    match request.mode.as_str() {
        "pdf" => {
            let path = PathBuf::from(
                request
                    .output
                    .ok_or_else(|| "missing PDF output path".to_string())?,
            );
            let pages = redlnx_app::export_run::write_atomic(&path, |partial| {
                print_sheet::write_pdf(partial, &request.pages, &rendered, &color, embed_icc)
            })?;
            Ok((
                PrintReport {
                    path: path.to_string_lossy().into_owned(),
                    pages,
                    failures,
                    session: None,
                },
                planes,
            ))
        }
        "jpeg" => {
            let target = PathBuf::from(
                request
                    .output
                    .ok_or_else(|| "missing JPEG output path".to_string())?,
            );
            let page_count = request.pages.len();
            let (dir, stem, single_exact) = if page_count == 1
                && target.extension().is_some_and(|e| {
                    e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg")
                }) {
                let parent = target
                    .parent()
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| PathBuf::from("."));
                let stem = target
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("print")
                    .to_string();
                (parent, stem, Some(target.clone()))
            } else {
                let stem = if request.file_stem.trim().is_empty() {
                    "print-sheet".to_string()
                } else {
                    sanitize_stem(&request.file_stem)
                };
                (target.clone(), stem, None)
            };
            std::fs::create_dir_all(&dir)
                .map_err(|error| format!("create {}: {error}", dir.display()))?;

            // Only the name picked in the save dialog was confirmed over an
            // existing file.
            let mut taken = std::collections::HashSet::new();
            let files: Vec<PathBuf> = match single_exact {
                Some(exact) => vec![exact],
                None => (1..=page_count)
                    .map(|page| {
                        let name = format!("{stem}-{page:03}");
                        resolve_unique_output(&dir, &name, "jpg", &mut taken)
                    })
                    .collect(),
            };
            compose_pages(
                app,
                &request.pages,
                quota.decode_workers,
                output_dpi,
                &rendered,
                &color,
                quality,
                icc_for_jpeg.as_deref(),
                |index, jpeg| {
                    let file = &files[index];
                    redlnx_app::export_run::write_atomic(file, |partial| {
                        std::fs::write(partial, jpeg)
                            .map_err(|error| format!("write {}: {error}", file.display()))
                    })
                },
            )?;
            Ok((
                PrintReport {
                    path: files[0].to_string_lossy().into_owned(),
                    pages: page_count,
                    failures,
                    session: None,
                },
                planes,
            ))
        }
        "print" => {
            // Render full-resolution page JPEGs into temp_dir/redlnx/print-session-*
            // (already inside Tauri's asset_protocol_scope) for WebviewWindow::print(),
            // plus a colour-managed PDF in cache for the PDF fallback.
            let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S-%3f");
            let session_dir = std::env::temp_dir()
                .join("redlnx")
                .join(format!("print-session-{stamp}"));
            std::fs::create_dir_all(&session_dir)
                .map_err(|error| format!("create print session dir: {error}"))?;

            let page_path = |index: usize| session_dir.join(format!("page-{:03}.jpg", index + 1));
            compose_pages(
                app,
                &request.pages,
                quota.decode_workers,
                output_dpi,
                &rendered,
                &color,
                96,
                icc_for_jpeg.as_deref(),
                |index, jpeg| {
                    std::fs::write(page_path(index), jpeg)
                        .map_err(|error| format!("write print page: {error}"))
                },
            )
            .inspect_err(|_| {
                let _ = std::fs::remove_dir_all(&session_dir);
            })?;
            let session_pages = request
                .pages
                .iter()
                .enumerate()
                .map(|(index, page)| PrintSessionPage {
                    path: page_path(index).to_string_lossy().into_owned(),
                    width_mm: page.width,
                    height_mm: page.height,
                })
                .collect();

            // Also write a PDF copy in cache so the print window's "Open as PDF"
            // button works immediately if the user wants a PDF viewer or RIP.
            let pdf_path = cache.join(format!("RedLnx-{stamp}.pdf"));
            let written = redlnx_app::export_run::write_atomic(&pdf_path, |partial| {
                print_sheet::write_pdf(partial, &request.pages, &rendered, &color, embed_icc)
            });
            if is_cancelled() {
                let _ = std::fs::remove_dir_all(&session_dir);
                return Err(CANCELLED.to_string());
            }
            let pdf_path = written
                .inspect_err(|error| tracing::warn!(%error, "print PDF not written"))
                .ok()
                .map(|_| pdf_path);
            *print_sheet::PRINTED
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = pdf_path.clone();
            let pdf_path = pdf_path.map(|path| path.to_string_lossy().into_owned());

            let profile = opts.profile.trim();
            let profile_unused = !profile.is_empty() && !profile.eq_ignore_ascii_case("srgb");

            let session = PrintSession {
                folder: session_dir,
                pages: session_pages,
                pdf_path: pdf_path.clone(),
                profile_unused,
            };
            print_sheet::set_print_session(session.clone());

            Ok((
                PrintReport {
                    path: pdf_path.unwrap_or_default(),
                    pages: request.pages.len(),
                    failures,
                    session: Some(session),
                },
                planes,
            ))
        }
        other => Err(format!("unsupported print mode: '{other}'")),
    }
}

/// Composes and encodes every page, as many at once as `COMPOSED_BYTES` holds,
/// each handed to `save` under its index.
#[allow(clippy::too_many_arguments)]
fn compose_pages(
    app: &AppHandle,
    pages: &[PrintPageSpec],
    workers: usize,
    dpi: f32,
    rendered: &HashMap<String, RenderedPhoto>,
    color: &PrintColorTransform,
    quality: u8,
    icc: Option<&[u8]>,
    save: impl Fn(usize, &[u8]) -> Result<(), String> + Sync,
) -> Result<(), String> {
    let largest = pages
        .iter()
        .map(|page| {
            let side = |mm| u64::from(print_sheet::mm_to_px(mm, dpi));
            side(page.width) * side(page.height) * PAGE_BYTES_PER_PIXEL
        })
        .max()
        .unwrap_or(1);
    let photo = rendered
        .values()
        .map(|photo| u64::from(photo.width) * u64::from(photo.height) * PHOTO_BYTES_PER_PIXEL)
        .max()
        .unwrap_or(0);
    let at_once = (COMPOSED_BYTES / (largest + photo)).clamp(1, workers.max(1) as u64) as usize;
    let total = pages.len();
    let completed = AtomicUsize::new(0);
    emit_progress(app, PrintStage::Pages, total, 0, "");
    redlnx_app::job_runner::build_worker_pool("print", at_once)?.install(|| {
        pages.par_iter().enumerate().try_for_each(|(index, page)| {
            if is_cancelled() {
                return Err(CANCELLED.to_string());
            }
            // Under the export's flag the resize waits for a device lent elsewhere.
            let rgb = redlnx_render::export_cancel::scope(SINGLE_EXPORT_CANCEL.clone(), || {
                print_sheet::compose_page_rgb(page, dpi, rendered, color)
            })?;
            let jpeg = print_sheet::encode_print_jpeg(
                &rgb,
                dpi.round().clamp(72.0, 2400.0) as u16,
                quality,
                icc,
            )?;
            if is_cancelled() {
                return Err(CANCELLED.to_string());
            }
            save(index, &jpeg)?;
            let done = completed.fetch_add(1, Ordering::Relaxed) + 1;
            emit_progress(app, PrintStage::Pages, total, done, "");
            Ok(())
        })
    })
}

/// A photo as a sheet renders it, uncorrected for paper, inside `long_side` px.
#[cfg(feature = "gpu")]
pub(super) fn developed_picture(
    app: &AppHandle,
    path: String,
    develop: Option<ImportedDevelop>,
    placement: &CollateralPlacement,
    nr_plan: &std::sync::Arc<redlnx_render::nr_execution::NrExecutionPlan>,
    long_side: u32,
) -> Result<image::DynamicImage, String> {
    let cache = app
        .path()
        .app_cache_dir()
        .map_err(|error| format!("resolve app cache: {error}"))?
        .join("print");
    let work = print_sheet::work_folder(&cache)?;
    let source = PhotoSource {
        key: String::new(),
        path,
        develop: Ok(develop),
        iptc: None,
        stored: None,
        published: false,
        // At 25.4 dpi a millimetre is a pixel.
        max_long_mm: long_side as f32,
    };
    let options = PrintOutputOptions {
        dpi: None,
        sharpen: String::new(),
        media: String::new(),
        profile: String::new(),
        intent: PrintIntent::default(),
        black_point: true,
        embed: false,
        brightness: 0,
        contrast: 0,
        quality: default_quality(),
        watermark: String::new(),
    };
    let (rendered, _) = prepare_photo_for_sheet(
        &source,
        0,
        work.path(),
        placement,
        nr_plan,
        &options,
        MM_PER_INCH,
        false,
        SharpeningAmount::Off,
        SharpeningTarget::Glossy,
        &WatermarkRequest::Off,
        &PrintColorTransform::Standard(OutputProfile::Srgb),
        options.quality,
        || false,
    )?;
    image::open(&rendered.jpeg_path).map_err(|error| error.to_string())
}

#[allow(clippy::too_many_arguments)]
fn prepare_photo_for_sheet(
    source: &PhotoSource,
    index: usize,
    folder: &Path,
    placement: &CollateralPlacement,
    nr_plan: &std::sync::Arc<redlnx_render::nr_execution::NrExecutionPlan>,
    opts: &PrintOutputOptions,
    target_dpi: f32,
    native_dpi_mode: bool,
    sharpen_amount: SharpeningAmount,
    sharpen_target: SharpeningTarget,
    watermark_req: &WatermarkRequest<'_>,
    color: &PrintColorTransform,
    quality: u8,
    cancelled: fn() -> bool,
) -> Result<(RenderedPhoto, Option<DenoisePlaneOutcome>), String> {
    let raw = Path::new(&source.path);
    let develop = source.develop.as_ref().map_err(Clone::clone)?.as_ref();
    let xmp = get_xmp_path(raw);
    let adjustments_preview = match ImportedDevelop::load_sidecar(develop, &xmp) {
        XmpLoadState::Parsed(adj) => Some(*adj),
        XmpLoadState::Absent => develop.map(|dev| dev.adjustments.clone()),
        XmpLoadState::Invalid(error) => return Err(error.to_string()),
    };

    let needs_custom_processing = watermark_req.wants_mark()
        || opts.brightness != 0
        || opts.contrast != 0
        || sharpen_amount != SharpeningAmount::Off
        || !matches!(color, PrintColorTransform::Standard(OutputProfile::Srgb))
        || native_dpi_mode;

    let target_long_px = print_sheet::mm_to_px(source.max_long_mm, target_dpi);

    // Fast path: reuse a fresh stored preview when it matches the develop and
    // already has enough pixels for the printed cell size.
    if !needs_custom_processing
        && target_long_px <= previews::MAX_VIEWER_MAX_DIM
        && let Some(preview) = stored_preview(source, adjustments_preview.is_some(), placement)?
    {
        let (pw, ph) = (preview.width(), preview.height());
        if pw.max(ph) >= target_long_px {
            let fitted = preview
                .resize(
                    target_long_px,
                    target_long_px,
                    image::imageops::FilterType::Lanczos3,
                )
                .into_rgb8();
            let jpeg = redlnx_core::preview_jpeg::encode_rgb8(
                fitted.as_raw(),
                fitted.width(),
                fitted.height(),
                quality,
            )
            .map_err(|error| error.to_string())?;
            let out_path = folder.join(format!("{index}.jpg"));
            std::fs::write(&out_path, jpeg).map_err(|error| error.to_string())?;
            return Ok((
                RenderedPhoto {
                    jpeg_path: out_path,
                    width: fitted.width(),
                    height: fitted.height(),
                },
                None,
            ));
        }
    }

    if !raw.is_file() {
        return Err(super::library_file_ops::source_missing_error(raw));
    }
    let raw_processor = redlnx_core::RawProcessor::new();
    let exif = raw_processor.extract_exif_metadata(raw);

    // Resolve develop settings and build RenderOptions (privacy-clean: empty
    // ExportMetadata so no EXIF/GPS/XMP is leaked).
    let develop_profile = color.develop_profile();
    let seed = RenderOptions {
        format: OutputFormat::Jpeg,
        quality,
        max_file_size_bytes: None,
        max_dimension: None,
        resolution_dpi: PhysicalResolutionDpi::default(),
        denoise: false,
        lens_profile: None,
        dcp_path: None,
        metadata: Some(ExportMetadata::default()),
        output_profile: develop_profile,
        post_luts: Vec::new(),
        mask_rasters: None,
        watermark: None,
        denoise_plane: None,
        nr_plan: Some(std::sync::Arc::clone(nr_plan)),
    };

    let mut resolved =
        resolve_photo_render(raw, Some(xmp.as_path()), develop, &seed, SeamVersion::None)?;
    // Never double-sharpen: disable the develop's own output sharpening when
    // the print job applies print-specific output sharpening.
    if sharpen_amount != SharpeningAmount::Off {
        resolved.adjustments.output_sharpening.enabled = false;
        resolved.adjustments.output_sharpening.amount = SharpeningAmount::Off;
    }

    // Compute pre-crop render cap so we don't decode/develop unnecessarily huge
    // buffers for small contact-sheet cells, while never upsampling.
    if !native_dpi_mode
        && let Some((src_w, src_h)) = redlnx_core::image_dimensions::probe_dimensions(raw)
            .and_then(|(w, h)| Some((u32::try_from(w).ok()?, u32::try_from(h).ok()?)))
    {
        let transform = &resolved.adjustments.transform;
        let orientation = transform
            .orientation
            .or_else(|| previews::container_orientation(raw));
        let (shown_w, shown_h) =
            final_display_dimensions(src_w, src_h, transform, DetailScale::NATIVE, orientation);
        let native_long = u64::from(src_w.max(src_h));
        let shown_long = u64::from(shown_w.max(shown_h).max(1));
        let needed_pre_crop = (u64::from(target_long_px) * native_long)
            .div_ceil(shown_long)
            .next_multiple_of(128);
        if needed_pre_crop < native_long {
            resolved.options.max_dimension = u32::try_from(needed_pre_crop).ok();
        }
    }

    let override_key = resolved
        .adjustments
        .lens_corrections
        .profile_override
        .as_deref();
    resolved.options.lens_profile =
        redlnx_engine::lens_profile::resolve_for_source(raw, &exif, 3.0 / 2.0, override_key)
            .map(|(_, correction)| correction);

    if resolved.adjustments.ai_denoise.enabled {
        resolved.options.denoise_plane =
            redlnx_app::collateral::denoise_plane_store(placement, raw);
    }
    if resolved.options.mask_rasters.is_none() {
        resolved.options.mask_rasters =
            super::mask_producer::fills_rasters(Some(placement), raw, &resolved.adjustments);
    }

    let date = super::watermark::capture_date(exif.date_taken.as_deref());
    let credited = watermark_req
        .wants_mark()
        .then(|| super::raster_export::photo_metadata(raw, exif.clone(), source.iptc.as_ref()));
    let wm_ctx = WatermarkContext {
        exif: credited
            .as_ref()
            .and_then(|metadata| metadata.exif.as_ref())
            .unwrap_or(&exif),
        source_stem: raw.file_stem().and_then(|s| s.to_str()).unwrap_or(""),
        date: &date,
    };
    let watermark_spec = super::watermark::resolve_request(watermark_req, &wm_ctx)?;

    let prepared = if uses_raster_masks(&resolved.adjustments) {
        let fingerprint = super::mask_producer::MaskSourceIdentity::for_decoded(raw)?;
        let mask_store = std::sync::Arc::new(redlnx_engine::raster_store::RasterStore::new());
        let mut mask_quota = None;
        redlnx_render::prepare_render_with_mask_resolver(
            raw,
            &resolved.adjustments,
            &resolved.options,
            None,
            &mut |frame, ctx, adjustments, strength| {
                super::mask_producer::resolve_export_masks(
                    super::mask_producer::ExportMaskSource {
                        photo: raw,
                        placement,
                        store: &mask_store,
                        restore_collateral: true,
                        owner: None,
                        fingerprint_cache: Some(&fingerprint),
                    },
                    frame,
                    ctx,
                    adjustments,
                    strength,
                    &mut mask_quota,
                    cancelled,
                )
                .map_err(redlnx_render::RenderError::Pipeline)
            },
        )
        .map_err(|error| error.to_string())?
    } else {
        redlnx_render::prepare_render(raw, &resolved.adjustments, &resolved.options)
            .map_err(|error| error.to_string())?
    };

    let plane_outcome = resolved
        .options
        .denoise_plane
        .as_ref()
        .and_then(redlnx_render::denoise_plane::DenoisePlaneStore::outcome);

    let mut image = prepared.image;

    // Composite watermark before final print resize/sharpening so mark edges stay
    // crisp at paper resolution.
    if let Some(spec) = watermark_spec.as_ref() {
        redlnx_render::watermark::apply(&mut image, spec, develop_profile);
    }

    // Apply print-only brightness and contrast paper compensation.
    if opts.brightness != 0 || opts.contrast != 0 {
        apply_print_tone_compensation(&mut image, develop_profile, opts.brightness, opts.contrast);
    }

    // Resize to final pixel size on paper (never upsampling above developed size).
    let final_long_px = if native_dpi_mode {
        image.width.max(image.height)
    } else {
        target_long_px.min(image.width.max(image.height))
    };
    if image.width.max(image.height) > final_long_px {
        resize_gpu_or_cpu(&mut image, final_long_px);
    }

    // Apply print output sharpening on the GPU at the photo's final pixel size
    // on paper: sigma = target_radius(target) * effective_ppi / 300.0.
    if sharpen_amount != SharpeningAmount::Off {
        let effective_ppi = if source.max_long_mm > 0.1 {
            (image.width.max(image.height) as f32 / (source.max_long_mm / MM_PER_INCH))
                .clamp(72.0, 1200.0)
        } else {
            target_dpi
        };
        apply_print_output_sharpening(&mut image, sharpen_target, sharpen_amount, effective_ppi)?;
    }

    // Quantize with dither through the target color profile into 8-bit RGB.
    let rgb = quantize_to_print_rgb(&image, develop_profile, color);
    let raw_jpeg =
        redlnx_core::preview_jpeg::encode_rgb8(rgb.as_raw(), rgb.width(), rgb.height(), quality)
            .map_err(|error| format!("encode photo JPEG: {error}"))?;
    // Privacy-clean: raw turbojpeg stream has zero EXIF, GPS or XMP segments.
    let out_path = folder.join(format!("{index}.jpg"));
    std::fs::write(&out_path, raw_jpeg).map_err(|error| error.to_string())?;

    Ok((
        RenderedPhoto {
            jpeg_path: out_path,
            width: rgb.width(),
            height: rgb.height(),
        },
        plane_outcome,
    ))
}

fn apply_print_tone_compensation(
    image: &mut LinearImage,
    profile: OutputProfile,
    brightness: i32,
    contrast: i32,
) {
    let b = (brightness.clamp(-50, 50) as f32) / 100.0 * 0.35;
    let c = 1.0 + (contrast.clamp(-50, 50) as f32) / 100.0 * 0.7;
    image.pixels.par_iter_mut().for_each(|px| {
        for channel in px.iter_mut() {
            let encoded = profile.oetf(*channel);
            let shifted = ((encoded - 0.5) * c + 0.5 + b).clamp(0.0, 1.0);
            *channel = profile.eotf(shifted);
        }
    });
}

fn resize_gpu_or_cpu(image: &mut LinearImage, max_dim: u32) {
    #[cfg(feature = "gpu")]
    if let Some(ctx) = redlnx_render::gpu::context::current()
        && redlnx_render::gpu::spatial::resample_gpu::apply_linear(&ctx, image, max_dim).is_ok()
    {
        return;
    }
    *image = resized_max_dim(image, max_dim);
}

fn target_radius(target: SharpeningTarget) -> f32 {
    match target {
        SharpeningTarget::Screen => 1.0,
        SharpeningTarget::Matte => 1.6,
        SharpeningTarget::Glossy => 1.4,
        SharpeningTarget::HighGloss => 1.3,
        SharpeningTarget::Canvas => 2.0,
        SharpeningTarget::Newsprint => 1.8,
    }
}

fn preset_strength(amount: SharpeningAmount) -> f32 {
    match amount {
        SharpeningAmount::Off => 0.0,
        SharpeningAmount::Low => 0.15,
        SharpeningAmount::Standard => 0.30,
        SharpeningAmount::Medium => 0.45,
        SharpeningAmount::High => 0.65,
        SharpeningAmount::Maximum => 0.90,
        SharpeningAmount::Custom(v) => (v as f32 / 100.0).clamp(0.0, 1.5),
    }
}

/// Apply print output sharpening on the GPU at final paper pixels, with
/// `sigma = target_radius(target) * effective_ppi / 300.0` and
/// `PRINT_EDGE_MASKING`. Falls back to CPU only when no GPU context is open.
fn apply_print_output_sharpening(
    image: &mut LinearImage,
    target: SharpeningTarget,
    amount: SharpeningAmount,
    effective_ppi: f32,
) -> Result<(), String> {
    let strength = preset_strength(amount);
    if strength <= 0.0 || image.pixels.is_empty() {
        return Ok(());
    }
    let sigma = (target_radius(target) * (effective_ppi / 300.0)).max(0.5);
    let mask_thresh = (PRINT_EDGE_MASKING / 100.0) * 0.05;

    #[cfg(feature = "gpu")]
    if let Some(ctx) = redlnx_render::gpu::context::current() {
        if sigma <= 2.0 {
            // `SharpeningTarget::Canvas` has radius 2.0; passing
            // `DetailScale::from_factor(sigma / 2.0)` yields exact `sigma`
            // through the warm `output_sharpen_gpu` shader with zero copies.
            let params = OutputSharpening {
                enabled: true,
                target: SharpeningTarget::Canvas,
                amount,
                output_ppi: effective_ppi,
                viewing_distance: 12.0,
                detail_boost: 0.0,
                edge_masking: PRINT_EDGE_MASKING,
            };
            if redlnx_render::gpu::spatial::output_sharpen_gpu::apply_linear(
                &ctx,
                image,
                &params,
                DetailScale::from_factor(sigma / 2.0),
            )
            .is_ok()
            {
                return Ok(());
            }
        } else if sharpen_gpu_large_sigma(&ctx, image, sigma, strength, mask_thresh).is_ok() {
            return Ok(());
        }
    }

    // Automatic CPU fallback when no GPU adapter is available.
    let luma = redlnx_render::filters::extract_luma(image);
    let blurred = redlnx_render::filters::gaussian_blur(
        &luma,
        image.width as usize,
        image.height as usize,
        sigma,
    );
    image.pixels.par_iter_mut().enumerate().for_each(|(i, px)| {
        let detail = luma[i] - blurred[i];
        let mask = ((detail.abs() - mask_thresh) / mask_thresh.max(1e-3)).clamp(0.0, 1.0);
        *px = add_luma_delta(*px, detail * strength * mask);
    });
    Ok(())
}

/// GPU output sharpening pass for high print densities (`sigma > 2.0`, such as
/// 600 dpi or Canvas/Newsprint at 360 dpi), executing the same luma Gaussian
/// USM and thresholded chromaticity-preserving kick as `output_sharpen.wgsl`.
#[cfg(feature = "gpu")]
fn sharpen_gpu_large_sigma(
    ctx: &redlnx_render::gpu::context::GpuContext,
    image: &mut LinearImage,
    sigma: f32,
    strength: f32,
    mask_thresh: f32,
) -> Result<(), String> {
    use std::sync::{Mutex, OnceLock};

    const WGSL: &str = r#"
struct Params {
    w: u32,
    h: u32,
    radius: u32,
    pad: u32,
    strength: f32,
    mask_thresh: f32,
    pad0: f32,
    pad1: f32,
};

@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read_write> rgba: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> luma: array<f32>;
@group(0) @binding(3) var<storage, read_write> temp: array<f32>;
@group(0) @binding(4) var<storage, read_write> blurred: array<f32>;
@group(0) @binding(5) var<storage, read> weights: array<f32>;

@compute @workgroup_size(16, 16)
fn extract_luma(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) { return; }
    let i = gid.y * P.w + gid.x;
    let c = rgba[i].xyz;
    luma[i] = dot(c, vec3<f32>(0.2627, 0.6780, 0.0593));
}

@compute @workgroup_size(16, 16)
fn blur_h(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) { return; }
    let row = gid.y * P.w;
    let r = i32(P.radius);
    let max_x = i32(P.w) - 1;
    var sum = 0.0;
    for (var k = -r; k <= r; k = k + 1) {
        let sx = clamp(i32(gid.x) + k, 0, max_x);
        sum = sum + luma[row + u32(sx)] * weights[u32(k + r)];
    }
    temp[row + gid.x] = sum;
}

@compute @workgroup_size(16, 16)
fn blur_v(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) { return; }
    let r = i32(P.radius);
    let max_y = i32(P.h) - 1;
    var sum = 0.0;
    for (var k = -r; k <= r; k = k + 1) {
        let sy = clamp(i32(gid.y) + k, 0, max_y);
        sum = sum + temp[u32(sy) * P.w + gid.x] * weights[u32(k + r)];
    }
    blurred[gid.y * P.w + gid.x] = sum;
}

@compute @workgroup_size(16, 16)
fn kick(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) { return; }
    let i = gid.y * P.w + gid.x;
    let detail = luma[i] - blurred[i];
    var weight = 1.0;
    if (P.mask_thresh > 0.0) {
        weight = clamp((abs(detail) - P.mask_thresh) / max(P.mask_thresh, 1.0e-3), 0.0, 1.0);
    }
    let delta = detail * P.strength * weight;
    let color = rgba[i];
    let c = color.xyz;
    let y = dot(c, vec3<f32>(0.2627, 0.6780, 0.0593));
    var out = c + vec3<f32>(delta);
    if (y > 0.0) {
        var goal = y + delta;
        if (delta < 0.0) {
            goal = y * exp(delta / y);
        }
        out = c * (goal / y);
    }
    rgba[i] = vec4<f32>(out, color.w);
}
"#;

    struct CachedPipelines {
        device_ptr: usize,
        layout: wgpu::BindGroupLayout,
        extract: wgpu::ComputePipeline,
        blur_h: wgpu::ComputePipeline,
        blur_v: wgpu::ComputePipeline,
        kick: wgpu::ComputePipeline,
    }

    static CACHE: OnceLock<Mutex<Option<CachedPipelines>>> = OnceLock::new();
    let device_ptr = std::sync::Arc::as_ptr(&ctx.device) as usize;
    let mut guard = CACHE
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if guard.as_ref().is_none_or(|c| c.device_ptr != device_ptr) {
        let module = ctx
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("redlnx-print-output-sharpen"),
                source: wgpu::ShaderSource::Wgsl(WGSL.into()),
            });
        let storage_entry = |binding: u32, read_only: bool| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout = ctx
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("redlnx-print-output-sharpen-bgl"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    storage_entry(1, false),
                    storage_entry(2, false),
                    storage_entry(3, false),
                    storage_entry(4, false),
                    storage_entry(5, true),
                ],
            });
        let pipe_layout = ctx
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("redlnx-print-output-sharpen-pl"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
        let make = |entry: &str| {
            ctx.device
                .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some(entry),
                    layout: Some(&pipe_layout),
                    module: &module,
                    entry_point: Some(entry),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    cache: None,
                })
        };
        *guard = Some(CachedPipelines {
            device_ptr,
            extract: make("extract_luma"),
            blur_h: make("blur_h"),
            blur_v: make("blur_v"),
            kick: make("kick"),
            layout,
        });
    }
    let pipes = guard.as_ref().expect("print sharpen pipelines built");

    let n = image.pixels.len();
    let radius = (sigma * 3.0).ceil().clamp(1.0, 32.0) as u32;
    let mut weights = Vec::with_capacity((radius * 2 + 1) as usize);
    let mut weight_sum = 0.0_f32;
    let inv2s2 = 1.0 / (2.0 * sigma * sigma);
    for k in -(radius as i32)..=(radius as i32) {
        let w = (-(k * k) as f32 * inv2s2).exp();
        weights.push(w);
        weight_sum += w;
    }
    for w in &mut weights {
        *w /= weight_sum;
    }

    let mut params_bytes = Vec::with_capacity(32);
    params_bytes.extend_from_slice(&image.width.to_ne_bytes());
    params_bytes.extend_from_slice(&image.height.to_ne_bytes());
    params_bytes.extend_from_slice(&radius.to_ne_bytes());
    params_bytes.extend_from_slice(&0u32.to_ne_bytes());
    params_bytes.extend_from_slice(&strength.to_ne_bytes());
    params_bytes.extend_from_slice(&mask_thresh.to_ne_bytes());
    params_bytes.extend_from_slice(&0f32.to_ne_bytes());
    params_bytes.extend_from_slice(&0f32.to_ne_bytes());

    let rgba_size = (n * 16) as u64;
    let plane_size = (n * 4) as u64;
    let weights_size = (weights.len() * 4) as u64;

    let uniform_buf = redlnx_render::gpu::spatial::create_buffer_checked(
        &ctx.device,
        &wgpu::BufferDescriptor {
            label: Some("print-sharpen-params"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        },
    )?;
    ctx.queue.write_buffer(&uniform_buf, 0, &params_bytes);

    let rgba_buf = redlnx_render::gpu::spatial::create_buffer_checked(
        &ctx.device,
        &wgpu::BufferDescriptor {
            label: Some("print-sharpen-rgba"),
            size: rgba_size,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        },
    )?;
    let mut upload = Vec::with_capacity(n * 16);
    for px in &image.pixels {
        upload.extend_from_slice(&px[0].to_ne_bytes());
        upload.extend_from_slice(&px[1].to_ne_bytes());
        upload.extend_from_slice(&px[2].to_ne_bytes());
        upload.extend_from_slice(&1.0f32.to_ne_bytes());
    }
    ctx.queue.write_buffer(&rgba_buf, 0, &upload);

    let plane_desc = |label| wgpu::BufferDescriptor {
        label: Some(label),
        size: plane_size,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    };
    let luma_buf =
        redlnx_render::gpu::spatial::create_buffer_checked(&ctx.device, &plane_desc("print-luma"))?;
    let temp_buf =
        redlnx_render::gpu::spatial::create_buffer_checked(&ctx.device, &plane_desc("print-temp"))?;
    let blur_buf =
        redlnx_render::gpu::spatial::create_buffer_checked(&ctx.device, &plane_desc("print-blur"))?;

    let weights_buf = redlnx_render::gpu::spatial::create_buffer_checked(
        &ctx.device,
        &wgpu::BufferDescriptor {
            label: Some("print-sharpen-weights"),
            size: weights_size,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        },
    )?;
    let mut w_bytes = Vec::with_capacity(weights.len() * 4);
    for w in &weights {
        w_bytes.extend_from_slice(&w.to_ne_bytes());
    }
    ctx.queue.write_buffer(&weights_buf, 0, &w_bytes);

    let readback_buf = redlnx_render::gpu::spatial::create_buffer_checked(
        &ctx.device,
        &wgpu::BufferDescriptor {
            label: Some("print-sharpen-readback"),
            size: rgba_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        },
    )?;

    let bind = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("print-sharpen-bg"),
        layout: &pipes.layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: rgba_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: luma_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: temp_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: blur_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: weights_buf.as_entire_binding(),
            },
        ],
    });

    let gx = image.width.div_ceil(16);
    let gy = image.height.div_ceil(16);
    let mut encoder = ctx
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("print-sharpen-encoder"),
        });
    for pipeline in [&pipes.extract, &pipes.blur_h, &pipes.blur_v, &pipes.kick] {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("print-sharpen-pass"),
            timestamp_writes: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &bind, &[]);
        pass.dispatch_workgroups(gx, gy, 1);
    }
    encoder.copy_buffer_to_buffer(&rgba_buf, 0, &readback_buf, 0, rgba_size);
    let submission = ctx.queue.submit(std::iter::once(encoder.finish()));

    let slice = readback_buf.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |res| {
        let _ = tx.send(res);
    });
    ctx.device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: None,
        })
        .map_err(|error| format!("print sharpen GPU poll failed: {error}"))?;
    rx.recv()
        .map_err(|error| format!("print sharpen readback channel: {error}"))?
        .map_err(|error| format!("print sharpen readback map: {error}"))?;

    let mapped = slice
        .get_mapped_range()
        .map_err(|error| format!("print sharpen readback range: {error}"))?;
    for (idx, chunk) in mapped.as_chunks::<16>().0.iter().enumerate() {
        image.pixels[idx] = [
            f32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]),
            f32::from_ne_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]),
            f32::from_ne_bytes([chunk[8], chunk[9], chunk[10], chunk[11]]),
        ];
    }
    drop(mapped);
    readback_buf.unmap();
    Ok(())
}

fn quantize_to_print_rgb(
    image: &LinearImage,
    develop_profile: OutputProfile,
    color: &PrintColorTransform,
) -> RgbImage {
    if !color.is_custom() {
        return redlnx_render::pipeline::to_output_u8_dithered(image, develop_profile);
    }
    let w = image.width as usize;
    let mut raw = vec![0u8; image.pixels.len() * 3];
    raw.par_chunks_mut(w * 3).enumerate().for_each(|(y, row)| {
        let src = &image.pixels[y * w..(y + 1) * w];
        for (x, (dst, px)) in row.as_chunks_mut::<3>().0.iter_mut().zip(src).enumerate() {
            let encoded = color.convert_linear_srgb(*px);
            let noise = ign(x as u32, y as u32);
            dst[0] = quantize_dithered(encoded[0], noise);
            dst[1] = quantize_dithered(encoded[1], noise);
            dst[2] = quantize_dithered(encoded[2], noise);
        }
    });
    RgbImage::from_raw(image.width, image.height, raw).expect("print RGB buffer size matches")
}

/// Resolve the output DPI for JPEG/Print page rasterization. In `"native"` mode
/// pick the median effective PPI of placed photos, bounded to `150..=600` so a
/// tiny contact-sheet cell never explodes page memory.
fn resolve_sheet_dpi(
    pages: &[PrintPageSpec],
    rendered: &HashMap<String, RenderedPhoto>,
    dpi: Option<u32>,
) -> f32 {
    if let Some(explicit) = dpi {
        return explicit.clamp(72, 1200) as f32;
    }
    let mut ppis = Vec::new();
    for page in pages {
        for op in &page.ops {
            if let PrintOp::Photo { key, image, .. } = op
                && let Some(photo) = rendered.get(key)
            {
                let long_mm = image.width.max(image.height);
                if long_mm > 1.0 {
                    ppis.push(photo.width.max(photo.height) as f32 / (long_mm / MM_PER_INCH));
                }
            }
        }
    }
    if ppis.is_empty() {
        return 300.0;
    }
    ppis.sort_by(|a, b| a.total_cmp(b));
    ppis[ppis.len() / 2].clamp(150.0, 600.0)
}

fn load_custom_profile_bytes(profile: &str) -> Result<Option<Vec<u8>>, String> {
    let trimmed = profile.trim();
    if trimmed.is_empty() || OutputProfile::from_token(trimmed).is_some() {
        return Ok(None);
    }
    let path = if Path::new(trimmed).is_absolute() {
        PathBuf::from(trimmed)
    } else {
        if Path::new(trimmed).file_name() != Some(OsStr::new(trimmed)) {
            return Err(format!("'{trimmed}' does not name an ICC profile"));
        }
        crate::state::default_app_data_dir()
            .join("proof-profiles")
            .join(trimmed)
    };
    std::fs::read(&path)
        .map(Some)
        .map_err(|error| format!("read ICC profile {}: {error}", path.display()))
}

fn parse_sharpen_amount(token: &str) -> SharpeningAmount {
    match token.trim().to_ascii_lowercase().as_str() {
        "low" => SharpeningAmount::Low,
        "standard" => SharpeningAmount::Standard,
        "medium" => SharpeningAmount::Medium,
        "high" => SharpeningAmount::High,
        "maximum" => SharpeningAmount::Maximum,
        _ => SharpeningAmount::Off,
    }
}

fn parse_sharpen_target(token: &str) -> SharpeningTarget {
    match token.trim().to_ascii_lowercase().as_str() {
        "matte" => SharpeningTarget::Matte,
        "highgloss" | "high-gloss" => SharpeningTarget::HighGloss,
        "canvas" => SharpeningTarget::Canvas,
        "newsprint" => SharpeningTarget::Newsprint,
        "screen" => SharpeningTarget::Screen,
        _ => SharpeningTarget::Glossy,
    }
}

fn stored_preview(
    source: &PhotoSource,
    developed: bool,
    placement: &CollateralPlacement,
) -> Result<Option<image::DynamicImage>, String> {
    let Some(id) = source.stored.as_deref() else {
        return Ok(None);
    };
    let path = Path::new(&source.path);
    let root = super::library::previews_root();
    let bytes = if developed || source.published {
        let sidecar = redlnx_catalog::photo_sidecar_path(path, placement)
            .map_err(|error| error.to_string())?;
        let modified = |p: &Path| std::fs::metadata(p).and_then(|meta| meta.modified()).ok();
        let current = source.published
            && preview_store::stored_path(&root, id, Tier::Thumb)
                .and_then(|thumb| modified(&thumb))
                .is_some_and(|written| modified(&sidecar).is_none_or(|edited| written >= edited));
        current
            .then(|| preview_store::read_bytes(&root, id, Tier::Large, true))
            .flatten()
    } else if super::manual_edit::is_raw(path) {
        // Stored is the camera's picture, which its develop does not match.
        None
    } else {
        let preview = PreviewSource::new(path).with_store(PreviewStoreSource {
            root: &root,
            asset_id: id,
            quality: previews::DEFAULT_WEBP_QUALITY,
            large_cap_bytes: super::library_previews::configured_cap_bytes(),
        });
        let max_dim = super::library_previews::configured_large_target();
        match previews::resolve(preview, PreviewPurpose::Viewer { max_dim }) {
            Ok(PreviewPixels::Encoded { bytes, .. }) => Some(bytes),
            _ => None,
        }
    };
    Ok(bytes.and_then(|bytes| image::load_from_memory(&bytes).ok()))
}

fn sanitize_stem(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|ch| {
            if matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || ch.is_control()
            {
                '-'
            } else {
                ch
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches(|c| c == '.' || c == ' ');
    if trimmed.is_empty() {
        "print-sheet".to_string()
    } else {
        trimmed.to_string()
    }
}

fn is_cancelled() -> bool {
    SINGLE_EXPORT_CANCEL.load(Ordering::SeqCst) || redlnx_app::plugins::cancelled()
}

fn emit_progress(
    app: &AppHandle,
    stage: PrintStage,
    total: usize,
    completed: usize,
    current_file: &str,
) {
    let _ = app.emit(
        "print-sheet-progress",
        PrintProgress {
            stage,
            total,
            completed,
            current_file: current_file.to_string(),
        },
    );
}
