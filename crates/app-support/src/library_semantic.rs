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

//! Semantic pass: the cull evidence of the photos a gesture names (a
//! collection, an import batch), computed once and persisted in `semantic`.
//! Same structure as [`crate::library_ingest`]: resumable `ingest_status`
//! queue, [`crate::job_runner::run_batch_job`], Governor quota.
//!
//! Both this pass and the cull session measure through
//! [`crate::cull_frame::analyze_cull_photo`], so persisted and live analysis
//! agree. Everything runs on the CPU (decode, YuNet, eye state).

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use redlnx_catalog::{PgPool, SemanticWork, Store};
use redlnx_engine::cull::{CullEvidence, CullModelIds, CullModels};

use crate::cull_frame::{CullStageTimes, analyze_cull_photo};
use crate::job_runner::{JobSink, PrepareOutcome, RunnerOptions, run_batch_job};

// The catalog re-elects rows by this number without depending on the engine.
const _: () = assert!(
    redlnx_catalog::CULL_EVIDENCE_SCHEMA as u32 == redlnx_engine::cull::CULL_EVIDENCE_SCHEMA
);

/// Tuning knobs for one pass (resources come from the Governor quota).
pub struct SemanticOptions {
    pub db_batch: i64,
    /// Bounded slice for proofs (`None` = run to queue exhaustion).
    pub max_assets: Option<usize>,
    /// The photos the gesture names: the pass claims only these paths.
    pub scope_paths: Vec<String>,
}

/// Live progress snapshot (same wire shape as the sibling passes).
#[derive(Debug, Clone, serde::Serialize)]
pub struct SemanticProgress {
    pub phase: String,
    pub done: i64,
    pub total: i64,
    pub failed: i64,
    pub img_per_s: f64,
    pub eta_s: f64,
    pub ep: String,
}

/// End-of-pass accounting.
#[derive(Debug, Clone, serde::Serialize)]
pub struct SemanticPassSummary {
    pub processed: usize,
    pub scored: usize,
    pub failed: usize,
    pub paused: bool,
    pub elapsed_s: f64,
    pub img_per_s: f64,
}

/// Declared size of one prepared payload: an evidence record, not pixels.
const EVIDENCE_BYTES: usize = 16 * 1024;

struct SemanticSink<'pass> {
    runtime: &'pass tokio::runtime::Runtime,
    store: &'pass Store,
    baseline: redlnx_catalog::EmbeddingProgress,
    scope_paths: &'pass [String],
}

impl JobSink for SemanticSink<'_> {
    type Work = SemanticWork;
    type Prepared = CullEvidence;
    type Progress = SemanticProgress;

    fn kind(&self) -> &'static str {
        "semantic"
    }

    fn next_batch(&mut self, limit: i64) -> Result<Vec<SemanticWork>, String> {
        self.runtime
            .block_on(
                self.store
                    .next_semantic_batch_scoped(limit, self.scope_paths),
            )
            .map_err(|error| format!("next batch: {error}"))
    }

    fn mark_failed(&mut self, work: &SemanticWork, reason: &'static str) -> Result<(), String> {
        self.runtime
            .block_on(self.store.mark_semantic_failed(work.asset_id, reason))
            .map_err(|error| format!("mark failed: {error}"))
    }

    fn consume(&mut self, batch: Vec<(SemanticWork, CullEvidence)>) -> Result<(), String> {
        for (work, evidence) in batch {
            let evidence = serde_json::to_value(&evidence)
                .map_err(|error| format!("cull evidence: {error}"))?;
            self.runtime
                .block_on(self.store.upsert_cull_evidence(work.asset_id, &evidence))
                .map_err(|error| format!("upsert cull evidence: {error}"))?;
        }
        Ok(())
    }

    fn snapshot(
        &mut self,
        phase: &str,
        done_run: usize,
        failed_run: usize,
        elapsed: Duration,
    ) -> SemanticProgress {
        let phase = if phase == "running" {
            "semantic"
        } else {
            phase
        };
        let done = self.baseline.done + done_run as i64;
        let failed = self.baseline.failed + failed_run as i64;
        let pending = (self.baseline.total - done - failed).max(0);
        let img_per_s = (done_run + failed_run) as f64 / elapsed.as_secs_f64().max(0.001);
        SemanticProgress {
            phase: phase.to_string(),
            done,
            total: self.baseline.total,
            failed,
            img_per_s,
            eta_s: if img_per_s > 0.0 {
                pending as f64 / img_per_s
            } else {
                0.0
            },
            ep: "CPU".to_string(),
        }
    }

    fn pending_after_run(&mut self) -> Result<i64, String> {
        self.runtime
            .block_on(self.store.semantic_progress_scoped(self.scope_paths))
            .map(|progress| progress.pending)
            .map_err(|error| format!("final progress: {error}"))
    }

    fn prepare_peak_bytes(work: &SemanticWork) -> Result<u64, &'static str> {
        crate::export_budget::estimate_preview_decode(
            Path::new(&work.path),
            (work.width, work.height),
        )
        .ok_or_else(|| crate::job_runner::source_failure(Path::new(&work.path), "decode"))
    }

    fn finalize(
        &mut self,
        _emit: &mut dyn FnMut(&mut Self, &str) -> Result<(), String>,
        _pause: &AtomicBool,
    ) -> Result<bool, String> {
        Ok(true)
    }

    fn estimate_bytes(_work: &SemanticWork) -> usize {
        EVIDENCE_BYTES
    }

    fn prepared_bytes(_prepared: &CullEvidence) -> usize {
        EVIDENCE_BYTES
    }
}

/// Run one resumable semantic pass. Blocking: call from a dedicated thread
/// (16 MiB stack — ONNX inference happens on the worker threads).
pub fn run_semantic_pass(
    mut quota: crate::governor::Quota,
    database_url: &str,
    models: CullModels<'_>,
    ids: &CullModelIds,
    options: &SemanticOptions,
    pause: &AtomicBool,
    mut progress: impl FnMut(SemanticProgress),
) -> Result<SemanticPassSummary, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("semantic runtime: {error}"))?;
    let pool = runtime
        .block_on(PgPool::connect(database_url))
        .map_err(|error| format!("semantic pool: {error}"))?;
    let store = Store::new(pool.clone());
    quota.release_gpu();

    // The progress a gesture reports is the size of that gesture.
    let baseline = runtime
        .block_on(store.semantic_progress_scoped(&options.scope_paths))
        .map_err(|error| format!("semantic progress: {error}"))?;
    let started = Instant::now();
    let times = CullStageTimes::default();
    let cpu_threads = quota.onnx_cpu_threads();

    let mut sink = SemanticSink {
        runtime: &runtime,
        store: &store,
        baseline,
        scope_paths: &options.scope_paths,
    };
    let summary = run_batch_job(
        &mut sink,
        |work: &SemanticWork| {
            let path = Path::new(&work.path);
            if !path.exists() {
                return PrepareOutcome::Failed("missing");
            }
            match redlnx_ml::with_cpu_thread_limit(cpu_threads, || {
                analyze_cull_photo(path, models, ids, &times)
            }) {
                Ok(evidence) => PrepareOutcome::Ready(evidence),
                Err(error) => {
                    tracing::debug!(target: "redlnx_app::semantic", path = %work.path, %error, "cull evidence failed");
                    PrepareOutcome::Failed("decode")
                }
            }
        },
        &mut quota,
        &RunnerOptions {
            db_batch: options.db_batch,
            consume_batch: 16,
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
    runtime.block_on(pool.close());

    let elapsed = started.elapsed();
    let processed = summary.done + summary.failed;
    let [decode_ms, exif_ms, measure_ms] = times.per_photo_ms(summary.done);
    redlnx_common::trace_event!(
        "cull_evidence",
        "decode_ms={} exif_ms={} measure_ms={}",
        decode_ms,
        exif_ms,
        measure_ms
    );
    Ok(SemanticPassSummary {
        processed,
        scored: summary.done,
        failed: summary.failed,
        paused: summary.paused,
        elapsed_s: elapsed.as_secs_f64(),
        img_per_s: processed as f64 / elapsed.as_secs_f64().max(0.001),
    })
}
