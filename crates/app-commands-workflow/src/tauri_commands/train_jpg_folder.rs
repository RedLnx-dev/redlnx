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

//! A folder of finished JPEGs in, an installed look-only pack out. This layer
//! does validation, the count, the Governor lease, progress and the install;
//! the extraction lives in `redlnx_engine::style_extract::folder`. RedLnx
//! classifies the scenes, the user declares the context, and the pack records
//! both.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use redlnx_common::{DeclaredContext, STYLE_PACK_KIND_LOOK_ONLY_JPG};
use redlnx_engine::style_extract::{
    ExtractOptions, SceneClassifierLabeler, folder, phase::PhaseModel,
};
use serde_json::json;
use tauri::{Emitter, Manager, State};

use crate::state::AppState;
use crate::types::ProfilingProgressUpdate;

use super::profiling::{acquire_training_foreground, current_runtime_settings};

/// What the folder holds, read before any model runs.
#[derive(Debug, serde::Serialize)]
pub struct JpgFolderPreflight {
    pub folder: String,
    pub total_files: u32,
    pub look_files: u32,
    pub grade: String,
    pub software_edited: u32,
    pub software_sooc: u32,
    pub software_unknown: u32,
}

#[derive(Debug, serde::Serialize)]
pub struct JpgFolderScene {
    pub key: String,
    pub photos: u32,
    /// True when the LUT was fitted from pixel pairs; false = distributional
    /// bake, the only outcome a folder of finished photos can reach.
    pub fitted: bool,
    /// Blend weight the look carries into a render.
    pub weight: f32,
    pub consistency: f32,
}

#[derive(Debug, serde::Serialize)]
pub struct JpgFolderSkip {
    pub reason: String,
    pub count: u32,
}

/// One phase the declared genre's vocabulary named in this folder.
#[derive(Debug, serde::Serialize)]
pub struct JpgFolderPhase {
    pub label: String,
    pub photos: u32,
    /// False = under the support floor: those photos went back to their scene
    /// cluster and no look was invented for them.
    pub kept: bool,
    pub cohesion: f32,
}

/// The run as it happened — the recap the wizard shows and the log line the
/// backend writes.
#[derive(Debug, serde::Serialize)]
pub struct JpgFolderTrainResult {
    pub style_name: String,
    pub slug: String,
    pub declared_context: DeclaredContext,
    pub source: String,
    pub grade: String,
    pub files_seen: u32,
    pub look_images: u32,
    pub scenes: Vec<JpgFolderScene>,
    pub skipped: Vec<JpgFolderSkip>,
    pub dropped_clusters: Vec<String>,
    pub software_edited: u32,
    pub software_sooc: u32,
    pub software_unknown: u32,
    /// The other half of the declaration: the photographer said a genre, this
    /// is how the folder reads through that genre's vocabulary.
    pub phase_genre: Option<String>,
    pub phase_vocabulary_status: Option<String>,
    pub phases: Vec<JpgFolderPhase>,
}

#[tauri::command]
pub async fn inspect_jpg_folder(folder: String) -> Result<JpgFolderPreflight, String> {
    let root = validated_folder(&folder)?;
    tauri::async_runtime::spawn_blocking(move || {
        let scan = folder::scan_folder(&root);
        if scan.files.is_empty() {
            return Err(format!("no JPG or JPEG files under {}", root.display()));
        }
        Ok(JpgFolderPreflight {
            folder: root.to_string_lossy().into_owned(),
            total_files: scan.total_files() as u32,
            look_files: scan.look_files() as u32,
            grade: scan.grade.as_str().to_string(),
            software_edited: scan.software.edited,
            software_sooc: scan.software.sooc,
            software_unknown: scan.software.unknown,
        })
    })
    .await
    .map_err(|error| format!("JPG folder scan task failed: {error}"))?
}

#[tauri::command]
pub async fn train_from_jpg_folder(
    folder: String,
    style_name: String,
    declared_genre: Option<String>,
    declared_note: Option<String>,
    state: State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<JpgFolderTrainResult, String> {
    let root = validated_folder(&folder)?;
    let name = style_name.trim().to_string();
    if name.is_empty() {
        return Err("the pack needs a name".to_string());
    }
    let declared = DeclaredContext {
        genre: declared_genre.unwrap_or_default(),
        note: declared_note.unwrap_or_default(),
    }
    .normalized();

    let _profiling_guard =
        redlnx_engine::profiling::deep_pass::begin_profiling_run(&state.profiling_in_progress)?;
    state.profiling_cancelled.store(false, Ordering::Relaxed);
    state.profiling_paused.store(false, Ordering::Relaxed);
    let runtime_settings = current_runtime_settings(&state)?;
    // The look pass decodes and classifies every photo: it takes the foreground
    // lease and GPU quota like the other training entries.
    let foreground =
        acquire_training_foreground(&runtime_settings, &state.profiling_cancelled).await?;
    let sessions = foreground.decode_workers();

    let staging = redlnx_app::app_paths::default_app_data_dir()
        .join("jpg-look-runs")
        .join(uuid::Uuid::now_v7().to_string());
    let extraction_dir = staging.join("extraction");
    let run_app = app.clone();
    let run_root = root.clone();
    let run_declared = declared.clone();
    let run_extraction = extraction_dir.clone();
    // The Training quota's pool, not rayon's global one, where the open
    // photo's render operators run.
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        redlnx_app::job_runner::build_worker_pool("training", sessions).and_then(|pool| {
            pool.install(|| {
                extract_folder_look(run_app, &run_root, &run_declared, &run_extraction, sessions)
            })
        })
    })
    .await
    .map_err(|error| format!("JPG look run task failed: {error}"))?;

    let run = match outcome {
        Ok(run) => run,
        Err(error) => {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(error);
        }
    };
    let report = &run.report;

    let slug = redlnx_engine::profiling::slugify_filename(&name);
    let provenance = json!({
        "kind": STYLE_PACK_KIND_LOOK_ONLY_JPG,
        "source": report.source,
        "source_grade": report.grade.as_str(),
        "declared_genre": declared.genre,
        "declared_note": declared.note,
        "photos": report.files_seen,
        "folder": root.to_string_lossy(),
    });
    let archive = super::style_pack::export_look_only_jpg_pack(
        &extraction_dir.join(redlnx_common::ALTER_EGO_FILE_NAME),
        name.clone(),
        slug,
        provenance,
        &staging,
    );
    let installed = match archive {
        Ok(archive) => {
            super::style_pack::import_style_pack(
                archive.to_string_lossy().into_owned(),
                app.state::<AppState>(),
            )
            .await
        }
        Err(error) => Err(error),
    };
    let _ = std::fs::remove_dir_all(&staging);
    let installed = installed?;

    crate::logging::log_info(format!(
        "jpg look pack installed slug={} source={} grade={} files={} looks={} skipped={} declared='{}' phases={}/{} vocabulary={}",
        installed.slug,
        report.source,
        report.grade,
        report.files_seen,
        report.scene_distribution.len(),
        report.skipped.len(),
        declared.label(),
        report.phases.iter().filter(|phase| phase.kept).count(),
        report.phases.len(),
        report.phase_vocabulary_status.as_deref().unwrap_or("none"),
    ));

    Ok(result_from_run(
        installed.name,
        installed.slug,
        declared,
        &run,
    ))
}

/// The blocking half: scan, classify, bake, write. Emits the same
/// `profiling-progress` event the other training doors do, and stops at the
/// next photo when the shared cancel flag is raised.
fn extract_folder_look(
    app: tauri::AppHandle,
    root: &Path,
    declared: &DeclaredContext,
    extraction_dir: &Path,
    sessions: usize,
) -> Result<folder::FolderRun, String> {
    let scan = folder::scan_folder(root);
    if scan.files.is_empty() {
        return Err(format!("no JPG or JPEG files under {}", root.display()));
    }
    let classifier =
        redlnx_app::profiling_core::load_scene_classifier(sessions).ok_or_else(|| {
            "the scene model is not installed: the look cannot be scene-keyed".to_string()
        })?;
    let labeler = SceneClassifierLabeler::new(classifier.as_ref());
    // No declared genre, or no CLIP model installed: the run keys on the scene
    // axis alone. Only an installed model that fails is an error.
    let phases = PhaseModel::load(&declared.genre)?;

    let state = app.state::<AppState>();
    let mut succeeded = 0usize;
    let mut failed = 0usize;
    let run = folder::run_scan(
        &scan,
        &labeler,
        phases.as_ref(),
        &ExtractOptions::default(),
        &mut |photo: folder::PhotoSeen<'_>| {
            match photo.key {
                Some(_) => succeeded += 1,
                None => failed += 1,
            }
            app.emit(
                "profiling-progress",
                ProfilingProgressUpdate {
                    total: photo.total,
                    processed: photo.index,
                    successful: succeeded,
                    failed,
                    phase: "look".to_string(),
                    current_file: photo
                        .path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned()),
                    percentage: photo.index as f32 / photo.total.max(1) as f32 * 100.0,
                    ..Default::default()
                },
            )
            .ok();
            !state.profiling_cancelled.load(Ordering::Relaxed)
        },
    )?;

    folder::write_run(&run, declared, extraction_dir)?;
    Ok(run)
}

fn result_from_run(
    style_name: String,
    slug: String,
    declared: DeclaredContext,
    run: &folder::FolderRun,
) -> JpgFolderTrainResult {
    let report = &run.report;
    let scenes = run
        .prior
        .clusters
        .iter()
        .map(|cluster| JpgFolderScene {
            key: cluster.key.clone(),
            photos: cluster.cluster.support as u32,
            fitted: report
                .fits
                .iter()
                .any(|fit| fit.key == cluster.key && fit.fitted),
            weight: cluster.layer.weight,
            consistency: cluster.cluster.consistency,
        })
        .collect();
    let mut by_reason: std::collections::BTreeMap<String, u32> = std::collections::BTreeMap::new();
    for skip in &report.skipped {
        *by_reason.entry(skip.reason.to_string()).or_default() += 1;
    }
    JpgFolderTrainResult {
        style_name,
        slug,
        declared_context: declared,
        source: report.source.to_string(),
        grade: report.grade.as_str().to_string(),
        files_seen: report.files_seen as u32,
        look_images: report.look_images() as u32,
        scenes,
        skipped: by_reason
            .into_iter()
            .map(|(reason, count)| JpgFolderSkip { reason, count })
            .collect(),
        dropped_clusters: report.dropped_clusters.clone(),
        software_edited: report.software.edited,
        software_sooc: report.software.sooc,
        software_unknown: report.software.unknown,
        phase_genre: report.phase_genre.clone(),
        phase_vocabulary_status: report.phase_vocabulary_status.clone(),
        phases: report
            .phases
            .iter()
            .map(|phase| JpgFolderPhase {
                label: phase.label.clone(),
                photos: phase.photos as u32,
                kept: phase.kept,
                cohesion: phase.cohesion_mean,
            })
            .collect(),
    }
}

fn validated_folder(folder: &str) -> Result<PathBuf, String> {
    let root = PathBuf::from(folder.trim());
    if root.as_os_str().is_empty() {
        return Err("no folder selected".to_string());
    }
    if !root.is_dir() {
        return Err(format!("{} is not a folder", root.display()));
    }
    Ok(root)
}
