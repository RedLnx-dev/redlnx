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

//! Embedding ingest pass. UI-agnostic: the command layer owns the thread, the
//! pause flag and the events; this module owns the throughput.
//!
//! Shape:
//! - the queue lives in Postgres (`ingest_status`, batched enumeration);
//! - decode runs in parallel on a dedicated pool feeding a bounded channel
//!   (backpressure against the GPU);
//! - the consumer batches images for the visual tower (batch size honored only
//!   on a dynamic batch axis) and upserts embedding + terminal mark per item,
//!   so the pass resumes at asset granularity;
//! - pause is a cooperative flag: in-flight decodes drain, the current GPU
//!   batch finishes.
//!
//! The loop is [`crate::job_runner::run_batch_job`]; this module is the
//! embedding [`JobSink`] plus the decode closure. Decode workers, GPU batch
//! and the exclusive GPU token come from the [`crate::governor::Governor`]
//! as a [`Quota`].

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use image::DynamicImage;
use redlnx_catalog::{EmbeddingProgress, EmbeddingWork, PgPool, Store};
use redlnx_core::previews::{self, PreviewPixels, PreviewPurpose, PreviewSource};
use redlnx_ml::clip::ClipVisual;

use crate::job_runner::{JobSink, PrepareOutcome, RunnerOptions, run_batch_job};

/// Tuning knobs for one pass. `db_batch` is the queue enumeration size. Worker
/// count and GPU batch come from the Governor quota, never from
/// `RuntimeSettings` directly.
pub struct IngestOptions {
    pub model_id: String,
    pub db_batch: i64,
    /// Bounded slice for proofs (`None` = run to queue exhaustion).
    pub max_assets: Option<usize>,
}

/// Live progress snapshot, emitted at least once per GPU batch.
#[derive(Debug, Clone, serde::Serialize)]
pub struct IngestProgress {
    /// `embedding` while the pass runs, `hnsw` while the index builds,
    /// `done` on completion, `paused` when the pause flag stopped the pass.
    pub phase: String,
    pub done: i64,
    pub total: i64,
    pub failed: i64,
    pub img_per_s: f64,
    pub eta_s: f64,
    pub ep: String,
}

/// End-of-pass accounting (the proof numbers).
#[derive(Debug, Clone, serde::Serialize)]
pub struct PassSummary {
    pub processed: usize,
    pub embedded: usize,
    pub failed: usize,
    pub paused: bool,
    pub elapsed_s: f64,
    /// Total decode CPU-time across workers (per-worker throughput =
    /// processed / (decode_cpu_s / workers)).
    pub decode_cpu_s: f64,
    pub gpu_s: f64,
    pub img_per_s: f64,
    pub hnsw_build_s: Option<f64>,
    pub ep: String,
}

/// Decode the primary file into the CLIP input image the way previews are
/// decoded: oriented, and for RAW/DNG the embedded JPEG already DCT-scaled
/// near `max_dim`. Measured on 120 RAFs: ~260 ms a photo for a full-size decode
/// plus downscale, 70-80 ms scaled, with embeddings at cosine 0.99 to the
/// full-size path at the size [`ClipVisual::input_max_dim`] asks for.
fn decode_for_embedding(path: &Path, max_dim: u32) -> Option<DynamicImage> {
    let purpose = if max_dim <= previews::MAX_ONNX_MAX_DIM {
        PreviewPurpose::OnnxInput { max_dim }
    } else {
        PreviewPurpose::Viewer { max_dim }
    };
    match previews::resolve(PreviewSource::new(path), purpose) {
        Ok(PreviewPixels::DynamicImage(image)) => Some(image),
        _ => None,
    }
}

/// The serial (Store + GPU) side of the embedding pass.
struct EmbeddingSink<'pass> {
    runtime: &'pass tokio::runtime::Runtime,
    store: &'pass Store,
    visual: &'pass ClipVisual,
    model_id: &'pass str,
    baseline: EmbeddingProgress,
    gpu_time: Duration,
    hnsw_build_s: Option<f64>,
}

impl JobSink for EmbeddingSink<'_> {
    type Work = EmbeddingWork;
    type Prepared = Box<DynamicImage>;
    type Progress = IngestProgress;

    fn kind(&self) -> &'static str {
        "embedding"
    }

    fn next_batch(&mut self, limit: i64) -> Result<Vec<EmbeddingWork>, String> {
        self.runtime
            .block_on(self.store.next_embedding_batch(self.model_id, limit))
            .map_err(|error| format!("next batch: {error}"))
    }

    fn mark_failed(&mut self, work: &EmbeddingWork, reason: &'static str) -> Result<(), String> {
        self.runtime
            .block_on(
                self.store
                    .mark_embedding_failed(work.asset_id, self.model_id, reason),
            )
            .map_err(|error| format!("mark failed: {error}"))
    }

    fn consume(&mut self, batch: Vec<(EmbeddingWork, Box<DynamicImage>)>) -> Result<(), String> {
        let mut ids = Vec::with_capacity(batch.len());
        let mut images = Vec::with_capacity(batch.len());
        for (work, image) in batch {
            ids.push(work.asset_id);
            images.push(*image);
        }
        let gpu_started = Instant::now();
        let embeddings = self
            .visual
            .embed_images(&images)
            .map_err(|error| format!("embed batch: {error}"))?;
        self.gpu_time += gpu_started.elapsed();

        // Validate the output count before zipping ids: a mismatch fails the
        // batch (re-enumerable) instead of attributing embeddings to the wrong
        // assets.
        if embeddings.len() != ids.len() {
            return Err(format!(
                "embed batch returned {} embeddings for {} assets",
                embeddings.len(),
                ids.len()
            ));
        }
        let items: Vec<_> = ids
            .iter()
            .copied()
            .zip(embeddings.iter().map(Vec::as_slice))
            .collect();
        // One transaction after the GPU work: the whole batch lands
        // (embedding + `done`) or none of it.
        self.runtime
            .block_on(self.store.apply_embedding_batch(self.model_id, &items))
            .map_err(|error| format!("upsert batch: {error}"))
    }

    fn snapshot(
        &mut self,
        phase: &str,
        done_run: usize,
        failed_run: usize,
        elapsed: Duration,
    ) -> IngestProgress {
        // The runner's neutral "running" phase is this stage's `embedding`
        // wire phase.
        let phase = if phase == "running" {
            "embedding"
        } else {
            phase
        };
        snapshot(
            phase,
            &self.baseline,
            done_run,
            failed_run,
            elapsed,
            &self.visual.ep(),
        )
    }

    fn pending_after_run(&mut self) -> Result<i64, String> {
        self.runtime
            .block_on(self.store.embedding_progress(self.model_id))
            .map(|progress| progress.pending)
            .map_err(|error| format!("final progress: {error}"))
    }

    fn prepare_peak_bytes(work: &EmbeddingWork) -> Result<u64, &'static str> {
        // Before any read: probing a placeholder's size downloads it.
        if crate::job_runner::cloud_only(Path::new(&work.path)) {
            return Err(crate::job_runner::CLOUD_ONLY);
        }
        crate::export_budget::estimate_preview_decode(
            Path::new(&work.path),
            (work.width, work.height),
        )
        .ok_or_else(|| crate::job_runner::source_failure(Path::new(&work.path), "decode"))
    }

    fn finalize(
        &mut self,
        emit: &mut dyn FnMut(&mut Self, &str) -> Result<(), String>,
        pause: &AtomicBool,
    ) -> Result<bool, String> {
        // The index usually exists from the explicit start path, even when
        // this pass pauses early. At exhaustion, refresh planner statistics
        // after the incremental inserts so hybrid queries use it; a missing
        // index is built here, and a pause abandons that build.
        emit(self, "hnsw")?;
        let build_s = self
            .runtime
            .block_on(self.store.ensure_hnsw_index_until(
                self.model_id,
                self.visual.embed_dim(),
                &|| pause.load(Ordering::SeqCst),
            ))
            .map_err(|error| format!("ensure hnsw: {error}"))?;
        self.hnsw_build_s = build_s;
        Ok(build_s.is_some())
    }

    fn estimate_bytes(work: &EmbeddingWork) -> usize {
        // Declared estimate before decode: the compressed file size, corrected
        // to the decoded RGB size by `prepared_bytes`.
        std::fs::metadata(&work.path)
            .map(|meta| meta.len() as usize)
            .unwrap_or(0)
    }

    fn prepared_bytes(image: &Box<DynamicImage>) -> usize {
        let (width, height) = (image.width() as usize, image.height() as usize);
        width.saturating_mul(height).saturating_mul(3)
    }
}

/// Run one resumable embedding pass over the queue. Blocking: call from a
/// dedicated thread. `pause` stops the pass after the in-flight GPU batch;
/// `progress` fires at least once per GPU batch (throttled to ~4/s).
///
/// Takes the database URL, not a shared `PgPool`: sqlx 0.9 spawns each
/// connection worker on the runtime that created it, so a pool from another
/// (possibly parked) runtime hangs on acquire (`PoolTimedOut`). The pass owns
/// both pool and runtime.
pub fn run_embedding_pass(
    mut quota: crate::governor::Quota,
    database_url: &str,
    visual: &ClipVisual,
    options: &IngestOptions,
    pause: &AtomicBool,
    mut progress: impl FnMut(IngestProgress),
) -> Result<PassSummary, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("ingest runtime: {error}"))?;
    let pool = runtime
        .block_on(PgPool::connect(database_url))
        .map_err(|error| format!("ingest pool: {error}"))?;
    let store = Store::new(pool.clone());
    runtime
        .block_on(store.requeue_stage_failures(
            &redlnx_catalog::embedding_stage(&options.model_id),
            crate::job_runner::CLOUD_ONLY,
        ))
        .map_err(|error| format!("embedding requeue: {error}"))?;

    let baseline = runtime
        .block_on(store.embedding_progress(&options.model_id))
        .map_err(|error| format!("embedding progress: {error}"))?;
    let started = Instant::now();
    let decode_cpu_ns = AtomicU64::new(0);
    // The GPU batch is honored only on a dynamic batch axis (read from the
    // model).
    let gpu_batch = if visual.dynamic_batch() {
        quota.gpu_batch.max(1)
    } else {
        1
    };
    let input_max_dim = visual.input_max_dim();

    let mut sink = EmbeddingSink {
        runtime: &runtime,
        store: &store,
        visual,
        model_id: &options.model_id,
        baseline,
        gpu_time: Duration::ZERO,
        hnsw_build_s: None,
    };

    let summary = run_batch_job(
        &mut sink,
        |work: &EmbeddingWork| {
            if !Path::new(&work.path).exists() {
                return PrepareOutcome::Failed("missing");
            }
            let decode_started = Instant::now();
            let decoded = decode_for_embedding(Path::new(&work.path), input_max_dim);
            decode_cpu_ns.fetch_add(
                decode_started.elapsed().as_nanos() as u64,
                Ordering::Relaxed,
            );
            match decoded {
                Some(image) => PrepareOutcome::Ready(Box::new(image)),
                None => PrepareOutcome::Failed("decode"),
            }
        },
        &mut quota,
        &RunnerOptions {
            db_batch: options.db_batch,
            consume_batch: gpu_batch,
            max_items: options.max_assets,
            prepared_bytes_budget: usize::try_from(
                redlnx_common::resource_budget::ram(redlnx_common::resource_budget::Part::Render)
                    .capacity_bytes()
                    / 8,
            )
            .unwrap_or(usize::MAX)
            .max(1),
        },
        pause,
        &mut progress,
    )?;

    let gpu_time = sink.gpu_time;
    let hnsw_build_s = sink.hnsw_build_s;

    // Close the pass-owned pool while its runtime still runs, so connection
    // workers shut down cleanly instead of being torn with the runtime.
    runtime.block_on(pool.close());

    let elapsed = started.elapsed();
    let processed = summary.done + summary.failed;
    Ok(PassSummary {
        processed,
        embedded: summary.done,
        failed: summary.failed,
        paused: summary.paused,
        elapsed_s: elapsed.as_secs_f64(),
        decode_cpu_s: decode_cpu_ns.load(Ordering::Relaxed) as f64 / 1e9,
        gpu_s: gpu_time.as_secs_f64(),
        img_per_s: processed as f64 / elapsed.as_secs_f64().max(0.001),
        hnsw_build_s,
        ep: visual.ep().to_string(),
    })
}

fn snapshot(
    phase: &str,
    baseline: &EmbeddingProgress,
    embedded_run: usize,
    failed_run: usize,
    elapsed: Duration,
    ep: &str,
) -> IngestProgress {
    let done = baseline.done + embedded_run as i64;
    let failed = baseline.failed + failed_run as i64;
    let pending = (baseline.total - done - failed).max(0);
    let img_per_s = (embedded_run + failed_run) as f64 / elapsed.as_secs_f64().max(0.001);
    IngestProgress {
        phase: phase.to_string(),
        done,
        total: baseline.total,
        failed,
        img_per_s,
        eta_s: if img_per_s > 0.0 {
            pending as f64 / img_per_s
        } else {
            0.0
        },
        ep: ep.to_string(),
    }
}
