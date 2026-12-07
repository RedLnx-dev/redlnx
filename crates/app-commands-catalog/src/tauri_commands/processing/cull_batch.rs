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

//! Cull-batch analysis worker.
//!
//! Measures each photo on a rayon pool sized by the Governor (or reuses its
//! persisted evidence when still current), then judges every series — the
//! blocking core behind the `analyze_cull_batch` command.

use rayon::prelude::*;
use redlnx_app::cull_frame::{CullStageTimes, analyze_cull_photo};
use redlnx_app::governor::{JobKind, governor};
use redlnx_app::job_runner::build_worker_pool;
use redlnx_engine::cull::{CullEvidence, CullRole, judge_cull_frames};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::types::{CullBatchAnalysisResult, CullPhotoAnalysis, RuntimeSettings};

use super::cull_models::CullFaceModels;
use super::progress::emit_cull_progress;

/// The analysis, plus the evidence measured now (path, record) for the caller
/// to persist.
pub(crate) type CullBatchOutcome = (CullBatchAnalysisResult, Vec<(String, CullEvidence)>);

pub(crate) fn analyze_cull_batch_impl(
    photos: Vec<String>,
    runtime_settings: RuntimeSettings,
    persisted: Vec<redlnx_catalog::PersistedSemantic>,
    embeddings: HashMap<String, Vec<f32>>,
    app: tauri::AppHandle,
) -> Result<CullBatchOutcome, String> {
    let photo_paths: Vec<PathBuf> = photos
        .into_iter()
        .map(PathBuf::from)
        .filter(|path| path.exists())
        .collect();
    if photo_paths.is_empty() {
        return Err("No readable photos found for culling".to_string());
    }

    let total_photos = photo_paths.len();
    emit_cull_progress(
        &app,
        0,
        total_photos,
        Some("loading models".to_string()),
        None,
        "loading_models",
    );

    // The cull is foreground work, like the export: the user waits for the
    // verdict, so it takes the full core budget. If a training pass holds the
    // lease, the cull runs on the fair share. Both bindings live to the end of
    // the function; dropping them returns the cores.
    let lease = governor().try_enter_foreground();
    let mut quota = governor().acquire_blocking_leased(JobKind::Cull, lease.as_ref())?;
    let worker_count = cull_worker_count(&runtime_settings, quota.decode_workers, total_photos);
    let face_models = quota.run(|_| CullFaceModels::load());
    // Decode and the cull models run on the CPU; the accelerator goes back to
    // whoever is waiting for it.
    quota.release_gpu();
    let ids = face_models.ids();
    tracing::info!(
        total = total_photos,
        workers = worker_count,
        standing = if lease.is_some() { "foreground" } else { "fair-share" },
        face_models = %face_models.status,
        "cull analysis start"
    );

    // A persisted record stands in for a measurement when the face models are
    // the ones that produced it and the file has not changed since.
    let persisted: HashMap<String, CullEvidence> = persisted
        .into_iter()
        .filter(|row| {
            row.computed_at
                .is_some_and(|at| unchanged_since(&row.path, at))
        })
        .filter_map(|row| {
            let evidence: CullEvidence = serde_json::from_value(row.cull_evidence?).ok()?;
            evidence.is_current(&ids).then_some((row.path, evidence))
        })
        .collect();

    let processed = AtomicUsize::new(0);
    let times = CullStageTimes::default();
    let pool = build_worker_pool("redlnx-cull", worker_count)?;
    let cpu_threads = quota.onnx_cpu_threads();
    let mut analyzed: Vec<(PathBuf, CullEvidence, bool)> = pool.install(|| {
        photo_paths
            .par_iter()
            .filter_map(|path| {
                let key = path.to_string_lossy().to_string();
                let result = match persisted.get(&key) {
                    Some(evidence) => Some((path.clone(), evidence.clone(), false)),
                    None => redlnx_ml::with_cpu_thread_limit(cpu_threads, || {
                        analyze_cull_photo(path, face_models.models(), &ids, &times)
                    })
                    .map_err(|error| {
                        tracing::warn!(path = %path.display(), %error, "cull skipped unreadable photo")
                    })
                    .ok()
                    .map(|evidence| (path.clone(), evidence, true)),
                };
                let completed = processed.fetch_add(1, Ordering::Relaxed) + 1;
                emit_cull_progress(
                    &app,
                    completed,
                    total_photos,
                    path.file_name().map(|name| name.to_string_lossy().to_string()),
                    Some(key),
                    if result.is_some() { "analyzed" } else { "skipped" },
                );
                result
            })
            .collect()
    });
    if analyzed.is_empty() {
        return Err("No readable photos found for culling".to_string());
    }
    analyzed.sort_by(|a, b| a.0.cmp(&b.0));

    let measured = analyzed.iter().filter(|(_, _, fresh)| *fresh).count();
    let [decode_ms, exif_ms, measure_ms] = times.per_photo_ms(measured);
    redlnx_common::trace_event!(
        "cull_evidence",
        "measured={} persisted={} decode_ms={} exif_ms={} measure_ms={}",
        measured,
        analyzed.len() - measured,
        decode_ms,
        exif_ms,
        measure_ms
    );

    let inputs: Vec<(&Path, &CullEvidence, Option<&[f32]>)> = analyzed
        .iter()
        .map(|(path, evidence, _)| {
            let embedding = embeddings.get(path.to_string_lossy().as_ref());
            (path.as_path(), evidence, embedding.map(Vec::as_slice))
        })
        .collect();
    let verdicts = judge_cull_frames(&inputs);
    let items: Vec<CullPhotoAnalysis> = analyzed
        .iter()
        .zip(verdicts)
        .map(|((path, evidence, _), verdict)| CullPhotoAnalysis {
            raw_path: path.to_string_lossy().to_string(),
            file_name: path
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_default(),
            verdict,
            face_status: evidence.face_status,
            faces: evidence.faces.len() as u32,
        })
        .collect();
    let series = items
        .iter()
        .filter_map(|item| item.verdict.series)
        .max()
        .unwrap_or(0) as usize;
    let count = |role: CullRole| {
        items
            .iter()
            .filter(|item| item.verdict.role == role)
            .count()
    };
    let (rejects, uncertain) = (count(CullRole::Reject), count(CullRole::Uncertain));

    emit_cull_progress(
        &app,
        total_photos,
        total_photos,
        Some("finalizing".to_string()),
        None,
        "finalizing",
    );
    let fresh = analyzed
        .into_iter()
        .filter(|(_, _, fresh)| *fresh)
        .map(|(path, evidence, _)| (path.to_string_lossy().to_string(), evidence))
        .collect();
    Ok((
        CullBatchAnalysisResult {
            total: items.len(),
            series,
            rejects,
            uncertain,
            face_model_loaded: face_models.detector.is_some(),
            face_model_status: face_models.status,
            persisted_evidence_used: items.len() - measured,
            analyzed: measured,
            items,
        },
        fresh,
    ))
}

/// Whether the file was last modified before `computed_at`.
fn unchanged_since(path: &str, computed_at: chrono::DateTime<chrono::Utc>) -> bool {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .is_ok_and(|modified| chrono::DateTime::<chrono::Utc>::from(modified) <= computed_at)
}

/// Workers for the pass: the Governor's grant, capped by the batch size, the
/// photos to analyse and the spindle guard.
fn cull_worker_count(settings: &RuntimeSettings, granted: usize, total: usize) -> usize {
    let mut workers = granted
        .max(1)
        .min(settings.batch_size.max(1))
        .min(total.max(1))
        .max(1);
    if settings.hdd_safe {
        workers = workers.clamp(1, 2);
    }
    workers
}
