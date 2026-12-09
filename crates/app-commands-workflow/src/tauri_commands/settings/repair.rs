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

//! Repair, from Settings: every installed model file this machine reads is
//! hashed against its published pin, and a damaged copy or a partial download
//! is fetched again through the pinned downloader; models never installed are
//! left to the Settings card. A fetched file's new modification time is in the
//! key of every graph compiled from it (`optimized_graph_cache`), so exactly
//! those graphs recompile and the prune drops the ones they replace. Files
//! under the model folders that this build never reads are listed, and removed
//! only on user confirmation. An engine runtime that lost files is installed
//! again and loads at the next start.

use super::{
    FEATURE_MODEL_ASSETS, FEATURE_MODEL_INSTALL, FEATURE_MODEL_RELEASE, camera_looks_files,
    camera_looks_spec, feature_model_load_status, install_camera_looks, progress_emitter,
};
use crate::runtime_setup::{
    BIREFNET_MODEL_FILE, ClickModel, FACE_PARSER_TRT_MODEL_FILE, HR_MATTING_MODEL_FILE,
    MATTING_FINE_TRT_MODEL_FILE, SKY_MASK_MODEL_FILE, ZIM_ENCODER_MODEL_FILE,
    find_matting_model_file, resolve_birefnet_model_path, resolve_click_model,
    resolve_cull_eye_model_path, resolve_cull_face_detector_model_path, resolve_depth_model_path,
    resolve_face_parser_model_path, resolve_geocalib_model_path, resolve_hr_matting_model_path,
    resolve_light_matting_model, resolve_matting_model_path, resolve_raw_denoiser_bayer_model_path,
    resolve_raw_denoiser_model_path, resolve_scene_classifier_model_path,
    resolve_sky_mask_model_path, resolve_vitmatte_model_path, tensorrt_rtx_graphs,
};
use redlnx_app::app_paths::{default_app_data_dir, default_runtime_assets_dir};
use redlnx_app::command_support::security_block::Feature;
use redlnx_app::runtime_download::{
    ArchiveSpec, InstallPhase, InstallProgress, ProgressSink, fetch_pinned_archive, no_progress,
};
use redlnx_app::runtime_install::{RuntimeInventory, downloads_dir, install_flavour};
use redlnx_ml::clip::{
    DEFAULT_CLIP_MODEL, EMBEDDING_GEMMA_MODEL, SIGLIP2_TENSORRT_RTX_GRAPHS, clip_cache_dir,
    search_model,
};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use zip::ZipArchive;

/// Seconds the TensorRT-RTX engine of a graph took to compile, measured in the
/// app on an RTX 4070 after a key change. Other graphs and engines have no
/// measured figure.
const KNOWN_COMPILE_SECONDS: [(&str, u32); 6] = [
    (BIREFNET_MODEL_FILE, 418),
    (MATTING_FINE_TRT_MODEL_FILE, 63),
    (HR_MATTING_MODEL_FILE, 25),
    (ZIM_ENCODER_MODEL_FILE, 11),
    (SKY_MASK_MODEL_FILE, 4),
    (FACE_PARSER_TRT_MODEL_FILE, 1),
];

/// How often hashing reports progress.
const PROGRESS_STEP: u64 = 64 << 20;

/// One pinned file this machine reads.
struct Pin {
    /// The Settings model it belongs to, or `search`.
    model: &'static str,
    name: &'static str,
    sha256: &'static str,
    size: Option<u64>,
    /// The folder the downloader writes it to.
    folder: PathBuf,
    /// The copy the app reads, when there is one.
    found: Option<PathBuf>,
    /// The downloader's partial file is in `folder`: an install broke off.
    partial: bool,
}

impl Pin {
    fn new(
        model: &'static str,
        name: &'static str,
        sha256: &'static str,
        size: Option<u64>,
        folder: PathBuf,
        found: Option<PathBuf>,
    ) -> Self {
        let partial = folder.join(format!("{name}.part")).is_file();
        Self {
            model,
            name,
            sha256,
            size,
            folder,
            found,
            partial,
        }
    }
}

enum Verdict {
    Matches,
    Partial,
    Damaged,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "camelCase")]
enum CheckState {
    Verified,
    /// Left half downloaded, fetched.
    Fetched,
    /// Damaged, fetched again.
    Replaced,
    /// Damaged outside the folder RedLnx downloads to: left as it is.
    Unmanaged,
    Failed,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ModelCheck {
    /// A Settings model id, `search`, `camera-looks` or an engine id.
    id: &'static str,
    state: CheckState,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

/// A fetched model whose engine compiles again here.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Recompile {
    id: &'static str,
    seconds: Option<u32>,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnusedFile {
    path: String,
    name: String,
    bytes: u64,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepairReport {
    models: Vec<ModelCheck>,
    recompile: Vec<Recompile>,
    reload_recommended: Vec<&'static str>,
    unused: Vec<UnusedFile>,
    /// An engine runtime was installed again: it loads at the next start.
    restart_required: bool,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cleanup {
    removed: usize,
    bytes: u64,
    failed: Vec<String>,
    unused: Vec<UnusedFile>,
}

#[tauri::command]
pub async fn repair_models(app: tauri::AppHandle) -> Result<RepairReport, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let emit = progress_emitter(app);
        repair(&emit)
    })
    .await
    .map_err(|error| format!("model repair task panicked: {error}"))
}

/// Remove the listed files that nothing in this build reads. The list is made
/// again here: a path it does not hold is not removed.
#[tauri::command]
pub async fn remove_unused_models(paths: Vec<String>) -> Result<Cleanup, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _install = FEATURE_MODEL_INSTALL
            .lock()
            .map_err(|_| "Model installer lock poisoned")?;
        let mut cleanup = Cleanup {
            removed: 0,
            bytes: 0,
            failed: Vec::new(),
            unused: Vec::new(),
        };
        for file in unused_files()
            .into_iter()
            .filter(|file| paths.contains(&file.path))
        {
            let path = Path::new(&file.path);
            let removed = if path.is_dir() {
                fs::remove_dir_all(path)
            } else {
                fs::remove_file(path)
            };
            match removed {
                Ok(()) => {
                    cleanup.removed += 1;
                    cleanup.bytes += file.bytes;
                }
                Err(error) => cleanup.failed.push(format!("{}: {error}", file.name)),
            }
        }
        if cleanup.removed > 0 {
            // The compiled graphs of a removed model name a file that is gone.
            redlnx_ml::runtime::prune_compiled_caches(|_| true);
        }
        cleanup.unused = unused_files();
        Ok(cleanup)
    })
    .await
    .map_err(|error| format!("model cleanup task panicked: {error}"))?
}

fn repair(progress: ProgressSink<'_>) -> RepairReport {
    let pins: Vec<Pin> = feature_pins().into_iter().chain(search_pins()).collect();
    let verdicts = verify(&pins, progress);
    let states = fetch_broken(&pins, verdicts, progress);
    let fetched: Vec<&Pin> = pins
        .iter()
        .zip(&states)
        .filter(|(_, state)| matches!(state, Some((CheckState::Fetched | CheckState::Replaced, _))))
        .map(|(pin, _)| pin)
        .collect();
    if !fetched.is_empty() {
        // The graphs compiled from a replaced file carry its old modification
        // time: no session can ask for them again.
        redlnx_ml::runtime::prune_compiled_caches(|_| true);
    }

    let mut models: Vec<ModelCheck> = Vec::new();
    for (pin, state) in pins.iter().zip(states) {
        let Some((state, error)) = state else {
            continue;
        };
        match models.iter_mut().find(|check| check.id == pin.model) {
            Some(check) if state > check.state => {
                check.state = state;
                check.error = error;
            }
            Some(_) => {}
            None => models.push(ModelCheck {
                id: pin.model,
                state,
                error,
            }),
        }
    }
    if let Some((state, error)) = repair_camera_looks() {
        models.push(ModelCheck {
            id: "camera-looks",
            state,
            error,
        });
    }
    let engines = repair_engines(progress);
    let restart_required = engines
        .iter()
        .any(|check| check.state == CheckState::Replaced);
    models.extend(engines);

    let mut reload_recommended: Vec<&'static str> = fetched
        .iter()
        .map(|pin| pin.model)
        .filter(|id| {
            matches!(
                feature_model_load_status(id),
                redlnx_ml::ModelLoadStatus::Loaded { .. } | redlnx_ml::ModelLoadStatus::Loading
            )
        })
        .collect();
    reload_recommended.dedup();
    RepairReport {
        models,
        recompile: recompile(&fetched),
        reload_recommended,
        unused: unused_files(),
        restart_required,
    }
}

/// Every engine runtime that lost files is staged again from its pinned
/// archives, under the engine's id.
fn repair_engines(progress: ProgressSink<'_>) -> Vec<ModelCheck> {
    let root = default_runtime_assets_dir();
    RuntimeInventory::scan_at(&root)
        .flavours
        .iter()
        .filter(|state| state.damaged)
        .map(|state| {
            let (check, error) = match install_flavour(&root, state.flavour, progress) {
                Ok(_) => (CheckState::Replaced, None),
                Err(error) => (CheckState::Failed, Some(error)),
            };
            ModelCheck {
                id: state.flavour.engine_id(),
                state: check,
                error,
            }
        })
        .collect()
}

/// Every file of the installed Settings models this machine reads: a model
/// with a copy or a partial download of one of its files on disk.
fn feature_pins() -> Vec<Pin> {
    let folder = default_runtime_assets_dir().join("models");
    let mut pins = Vec::new();
    for asset in &FEATURE_MODEL_ASSETS {
        let files: Vec<Pin> = asset
            .files
            .iter()
            .filter(|file| file.serves(None))
            .map(|file| {
                Pin::new(
                    asset.id,
                    file.name,
                    file.sha256,
                    Some(file.size),
                    folder.clone(),
                    find_matting_model_file(file.name),
                )
            })
            .collect();
        if files.iter().any(|pin| pin.found.is_some() || pin.partial) {
            pins.extend(files);
        }
    }
    pins
}

/// The SigLIP 2 towers TensorRT-RTX runs, in the search model's cache where
/// the plugin is installed and the tower's export is. The export's own pins
/// stay with the cache (`clip::hub`).
fn search_pins() -> Vec<Pin> {
    let model = search_model();
    if model != DEFAULT_CLIP_MODEL || redlnx_ml::tensorrt_rtx::plugin_path().is_none() {
        return Vec::new();
    }
    let cache = clip_cache_dir(model);
    SIGLIP2_TENSORRT_RTX_GRAPHS
        .iter()
        .filter(|(tower, ..)| cache.join(tower).is_dir())
        .map(|&(tower, name, sha256)| {
            let folder = cache.join(tower);
            let found = Some(folder.join(name)).filter(|path| path.is_file());
            Pin::new("search", name, sha256, None, folder, found)
        })
        .collect()
}

/// Hash every copy on disk against its pin, as one progress over all bytes.
fn verify(pins: &[Pin], progress: ProgressSink<'_>) -> Vec<Option<Verdict>> {
    let length = |path: &PathBuf| {
        fs::metadata(path)
            .map(|metadata| metadata.len())
            .unwrap_or(0)
    };
    let total: u64 = pins
        .iter()
        .filter_map(|pin| pin.found.as_ref())
        .map(length)
        .sum();
    let count = pins.iter().filter(|pin| pin.found.is_some()).count();
    let mut hashed = 0;
    let mut index = 0;
    let mut verdicts = Vec::with_capacity(pins.len());
    for pin in pins {
        let Some(path) = &pin.found else {
            verdicts.push(pin.partial.then_some(Verdict::Partial));
            continue;
        };
        index += 1;
        let step = |bytes: u64| {
            progress(InstallProgress {
                artifact: pin.name.to_string(),
                flavour: None,
                phase: InstallPhase::Verify,
                bytes: hashed + bytes,
                total,
                bytes_per_second: 0,
                package_index: index,
                package_count: count,
            })
        };
        let matches = redlnx_ml::runtime::file_sha256(path, Some((PROGRESS_STEP, &step)))
            .is_ok_and(|digest| digest == pin.sha256);
        hashed += length(path);
        verdicts.push(Some(if matches {
            Verdict::Matches
        } else {
            Verdict::Damaged
        }));
    }
    verdicts
}

/// Fetch the damaged copies and the broken-off downloads in the folder RedLnx
/// downloads to. The downloader checks a copy against its pin again and
/// replaces it, and resumes a partial one.
fn fetch_broken(
    pins: &[Pin],
    verdicts: Vec<Option<Verdict>>,
    progress: ProgressSink<'_>,
) -> Vec<Option<(CheckState, Option<String>)>> {
    let managed = |pin: &Pin| {
        let target = pin.folder.join(pin.name);
        pin.found.as_ref().is_none_or(|found| {
            *found == target
                || fs::canonicalize(found).is_ok_and(|found| {
                    fs::canonicalize(&target).is_ok_and(|target| found == target)
                })
        })
    };
    let count = pins
        .iter()
        .zip(&verdicts)
        .filter(|(pin, verdict)| {
            matches!(verdict, Some(Verdict::Partial | Verdict::Damaged)) && managed(pin)
        })
        .count();
    let install = FEATURE_MODEL_INSTALL.lock().ok();
    let mut index = 0;
    let states = pins
        .iter()
        .zip(verdicts)
        .map(|(pin, verdict)| {
            let fetched = match verdict? {
                Verdict::Matches => return Some((CheckState::Verified, None)),
                Verdict::Damaged if !managed(pin) => return Some((CheckState::Unmanaged, None)),
                Verdict::Partial => CheckState::Fetched,
                Verdict::Damaged => CheckState::Replaced,
            };
            if install.is_none() {
                return Some((
                    CheckState::Failed,
                    Some("Model installer lock poisoned".to_string()),
                ));
            }
            index += 1;
            let url = format!("{FEATURE_MODEL_RELEASE}/{}", pin.name);
            let spec = ArchiveSpec {
                url: &url,
                archive_name: pin.name,
                label: pin.model,
                expected_sha256: Some(pin.sha256),
                expected_size: pin.size,
                host_locked: true,
                flavour: None,
                package_index: index,
                package_count: count,
            };
            let fetch = || {
                fs::create_dir_all(&pin.folder)
                    .map_err(|error| format!("Failed to create model directory: {error}"))
                    .and_then(|()| {
                        fetch_pinned_archive(&spec, &pin.folder, progress, Feature::Models)
                    })
            };
            // A partial that resumed into a wrong file is dropped by the
            // downloader: once more from zero, or the file would be left gone.
            let partial = pin.folder.join(format!("{}.part", pin.name));
            let outcome = fetch().or_else(|error| {
                if partial.exists() {
                    Err(error)
                } else {
                    fetch()
                }
            });
            Some(match outcome {
                Ok(_) => (fetched, None),
                Err(error) => (CheckState::Failed, Some(error)),
            })
        })
        .collect();
    drop(install);
    states
}

/// The fetched graphs an engine compiles here before it serves them, by model,
/// with the time it took where it was measured.
fn recompile(fetched: &[&Pin]) -> Vec<Recompile> {
    let mut recompile: Vec<Recompile> = Vec::new();
    for pin in fetched {
        let path = pin.folder.join(pin.name);
        let seconds = if redlnx_ml::tensorrt_rtx::needs_compile(&path) {
            KNOWN_COMPILE_SECONDS
                .iter()
                .find(|(name, _)| *name == pin.name)
                .map(|(_, seconds)| *seconds)
        } else if redlnx_ml::migraphx::needs_compile(&path) {
            None
        } else {
            continue;
        };
        match recompile.iter_mut().find(|entry| entry.id == pin.model) {
            Some(entry) => {
                entry.seconds = match (entry.seconds, seconds) {
                    (Some(left), Some(right)) => Some(left + right),
                    (left, right) => left.or(right),
                }
            }
            None => recompile.push(Recompile {
                id: pin.model,
                seconds,
            }),
        }
    }
    recompile
}

/// The installed Camera Looks against the pack they came from: the cached
/// pack is held to its pin and fetched again when it fails it, and each
/// installed file to its entry in the pack. A difference extracts the pack
/// again. Nothing when no look is installed.
fn repair_camera_looks() -> Option<(CheckState, Option<String>)> {
    if redlnx_app::camera_looks::installed_looks().is_empty() {
        return None;
    }
    let outcome = fetch_pinned_archive(
        &camera_looks_spec(),
        &downloads_dir(&default_runtime_assets_dir()),
        &no_progress,
        Feature::Models,
    )
    .and_then(|archive| camera_looks_match(&archive.path))
    .and_then(|matches| {
        if matches {
            return Ok(CheckState::Verified);
        }
        install_camera_looks().map(|()| CheckState::Replaced)
    });
    Some(match outcome {
        Ok(state) => (state, None),
        Err(error) => (CheckState::Failed, Some(error)),
    })
}

fn camera_looks_match(archive: &Path) -> Result<bool, String> {
    let archive = fs::File::open(archive)
        .map_err(|error| format!("failed to open camera-look archive: {error}"))?;
    let mut archive = ZipArchive::new(archive)
        .map_err(|error| format!("failed to read camera-look archive: {error}"))?;
    let destination = redlnx_app::camera_looks::camera_looks_dir();
    let expected = camera_looks_files();
    let mut matched = 0;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| format!("failed to read camera-look entry: {error}"))?;
        if entry.is_dir() {
            continue;
        }
        let entry_name = entry
            .name()
            .map_err(|error| format!("failed to read camera-look entry name: {error}"))?
            .to_string();
        let Some(file_name) = Path::new(&entry_name)
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| expected.contains(name))
        else {
            continue;
        };
        let mut packed = Vec::new();
        entry
            .read_to_end(&mut packed)
            .map_err(|error| format!("failed to read camera-look entry: {error}"))?;
        if fs::read(destination.join(file_name)).ok().as_deref() != Some(packed.as_slice()) {
            return Ok(false);
        }
        matched += 1;
    }
    Ok(matched >= expected.len())
}

/// Whether `path` exists on disk outside the install's bundled `models/` dir.
pub(super) fn is_managed_path(path: &Path) -> bool {
    let Ok(canonical) = fs::canonicalize(path) else {
        return false;
    };
    bundled_models_dir()
        .is_none_or(|bundled| !bundled.starts_with(&canonical) && !canonical.starts_with(&bundled))
}

/// The only folders the cleanup lists and removes in: the models RedLnx
/// downloads, the search models' cache, and bench exports beside the app's
/// data. A folder that holds or sits in the install's
/// bundled models is dropped.
fn cleanup_roots() -> Vec<PathBuf> {
    let mut roots = vec![
        default_runtime_assets_dir().join("models"),
        default_app_data_dir().join("bench-models"),
    ];
    if let Some(root) = clip_cache_dir(DEFAULT_CLIP_MODEL).parent() {
        roots.push(root.to_path_buf());
    }
    roots
        .into_iter()
        .filter(|root| is_managed_path(root))
        .collect()
}

/// The install's bundled models: the `models` resource beside the executable.
fn bundled_models_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    fs::canonicalize(exe.parent()?.join("models")).ok()
}

/// Every path a resolver of this build returns now, the search models'
/// caches, and the graphs TensorRT-RTX would run here.
fn used_paths() -> Vec<PathBuf> {
    let click = match resolve_click_model() {
        Some(ClickModel::Zim { encoder, decoder }) => vec![encoder, decoder],
        Some(ClickModel::EfficientSam(path)) => vec![path],
        None => Vec::new(),
    };
    [
        resolve_birefnet_model_path(),
        resolve_matting_model_path().map(|matting| matting.path),
        resolve_hr_matting_model_path(),
        resolve_vitmatte_model_path(),
        resolve_light_matting_model().map(|matting| matting.path),
        resolve_depth_model_path(),
        resolve_face_parser_model_path(),
        resolve_sky_mask_model_path(),
        resolve_geocalib_model_path(),
        resolve_scene_classifier_model_path(),
        resolve_raw_denoiser_model_path(),
        resolve_raw_denoiser_bayer_model_path(),
        resolve_cull_eye_model_path(),
        resolve_cull_face_detector_model_path(),
    ]
    .into_iter()
    .flatten()
    .chain(click)
    .chain(tensorrt_rtx_graphs())
    .chain([
        clip_cache_dir(DEFAULT_CLIP_MODEL),
        clip_cache_dir(EMBEDDING_GEMMA_MODEL),
    ])
    .filter_map(|path| fs::canonicalize(path).ok())
    .collect()
}

/// The entries of [`cleanup_roots`] nothing in this build reads: no resolver
/// returns them or a file inside them, no pin names them (a partial download
/// included), and the install bundles no file by their name. Largest first.
fn unused_files() -> Vec<UnusedFile> {
    let used = used_paths();
    let pinned: Vec<&str> = FEATURE_MODEL_ASSETS
        .iter()
        .flat_map(|asset| asset.files)
        .map(|file| file.name)
        .chain(SIGLIP2_TENSORRT_RTX_GRAPHS.iter().map(|(_, name, _)| *name))
        .collect();
    let bundled: Vec<String> = bundled_models_dir()
        .and_then(|dir| fs::read_dir(dir).ok())
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    let mut unused = Vec::new();
    for root in cleanup_roots() {
        let Ok(listing) = fs::read_dir(&root) else {
            continue;
        };
        for entry in listing.flatten() {
            if entry.file_type().is_ok_and(|kind| kind.is_symlink()) {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if pinned.contains(&name.strip_suffix(".part").unwrap_or(&name))
                || bundled.contains(&name)
            {
                continue;
            }
            let path = entry.path();
            let canonical = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            if used.iter().any(|used| used.starts_with(&canonical)) {
                continue;
            }
            unused.push(UnusedFile {
                bytes: disk_size(&path),
                path: path.to_string_lossy().into_owned(),
                name,
            });
        }
    }
    unused.sort_by_key(|file| std::cmp::Reverse(file.bytes));
    unused
}

/// Bytes under `path`, links not followed.
pub(super) fn disk_size(path: &Path) -> u64 {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return 0;
    };
    if !metadata.is_dir() {
        return metadata.len();
    }
    fs::read_dir(path)
        .map(|listing| {
            listing
                .flatten()
                .map(|entry| disk_size(&entry.path()))
                .sum()
        })
        .unwrap_or(0)
}
