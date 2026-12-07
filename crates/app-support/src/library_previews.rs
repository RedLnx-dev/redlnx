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

//! Previews ingest pass: generates the permanent WebP grid tier (`t360`) for
//! every photo asset, tracked on the resumable `previews` stage. Decode, resize
//! and encode run on the runner's pool; DB marks on the pass-owned runtime.
//!
//! Runs on [`crate::job_runner::run_batch_job`] with workers from the
//! [`crate::governor::Governor`] quota (`JobKind::Previews`, no GPU token), so
//! concurrent passes stay within the background core budget. At most `workers`
//! decoded images are alive; the channel carries only outcome markers.
//!
//! The pass owns its pool (sqlx 0.9 pins connection workers to their runtime)
//! and closes it before its runtime drops.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use redlnx_catalog::{EmbeddingProgress, PgPool, PreviewWork, Store};
use redlnx_core::previews::{PreviewPurpose, PreviewSource, PreviewStoreSource, backfill_store};

use crate::governor::{JobKind, governor};
use crate::job_runner::{JobSink, PrepareOutcome, RunnerOptions, run_batch_job};

/// Serial mark-batch size: how many generated previews are marked done per
/// consume flush (small = prompt progress, large = fewer round trips).
const MARK_BATCH: usize = 32;

/// Tuning knobs for one previews pass. Worker count comes from the Governor
/// quota.
pub struct PreviewsOptions {
    pub db_batch: i64,
    pub root: PathBuf,
    pub quality: f32,
    /// Bounded slice for proofs (`None` = run to queue exhaustion).
    pub max_assets: Option<usize>,
    /// Folder subtree to restrict the pass to (`None` = whole catalog).
    pub scope: Option<String>,
}

/// Live progress snapshot, emitted at least once per mark batch (throttled).
#[derive(Debug, Clone, serde::Serialize)]
pub struct PreviewsProgress {
    /// `previews` while the pass runs, `done` on completion, `paused` on pause.
    pub phase: String,
    pub done: i64,
    pub total: i64,
    pub failed: i64,
    pub img_per_s: f64,
    pub eta_s: f64,
}

/// End-of-pass accounting.
#[derive(Debug, Clone, serde::Serialize)]
pub struct PreviewsSummary {
    pub processed: usize,
    pub generated: usize,
    pub failed: usize,
    pub paused: bool,
    pub elapsed_s: f64,
    pub img_per_s: f64,
}

/// Generate (or verify) one asset's `t360` WebP. Decode + resize + encode +
/// write all happen here, in the parallel prepare stage; the returned outcome
/// carries no pixels, so the runner's channel stays byte-sized.
fn generate_one(work_path: &str, root: &Path, id: &str, quality: f32) -> PrepareOutcome<()> {
    let source = PreviewSource::new(Path::new(work_path)).with_store(PreviewStoreSource {
        root,
        asset_id: id,
        quality,
        large_cap_bytes: 0,
    });
    match backfill_store(source, PreviewPurpose::Grid) {
        Ok(_) => PrepareOutcome::Ready(()),
        Err(error) => {
            let reason = match error {
                redlnx_core::previews::PreviewError::Decode(_) => "decode",
                _ => "write",
            };
            PrepareOutcome::Failed(crate::job_runner::source_failure(
                Path::new(work_path),
                reason,
            ))
        }
    }
}

/// The serial (Store) side of the previews pass.
struct PreviewsSink<'pass> {
    runtime: &'pass tokio::runtime::Runtime,
    store: &'pass Store,
    scope: Option<&'pass str>,
    baseline: EmbeddingProgress,
}

impl JobSink for PreviewsSink<'_> {
    type Work = PreviewWork;
    type Prepared = ();
    type Progress = PreviewsProgress;

    fn kind(&self) -> &'static str {
        "previews"
    }

    fn next_batch(&mut self, limit: i64) -> Result<Vec<PreviewWork>, String> {
        self.runtime
            .block_on(self.store.next_previews_batch(limit, self.scope))
            .map_err(|error| format!("next previews batch: {error}"))
    }

    fn mark_failed(&mut self, work: &PreviewWork, reason: &'static str) -> Result<(), String> {
        self.runtime
            .block_on(self.store.mark_previews_failed(work.asset_id, reason))
            .map_err(|error| format!("mark previews failed: {error}"))
    }

    fn consume(&mut self, batch: Vec<(PreviewWork, ())>) -> Result<(), String> {
        self.runtime
            .block_on(async {
                for (work, ()) in &batch {
                    self.store.mark_previews_done(work.asset_id).await?;
                }
                Ok::<_, redlnx_catalog::CatalogError>(())
            })
            .map_err(|error| format!("mark previews done: {error}"))
    }

    fn snapshot(
        &mut self,
        phase: &str,
        done_run: usize,
        failed_run: usize,
        elapsed: Duration,
    ) -> PreviewsProgress {
        let phase = if phase == "running" {
            "previews"
        } else {
            phase
        };
        snapshot(phase, &self.baseline, done_run, failed_run, elapsed)
    }

    fn pending_after_run(&mut self) -> Result<i64, String> {
        self.runtime
            .block_on(self.store.previews_progress(self.scope))
            .map(|progress| progress.pending)
            .map_err(|error| format!("previews progress: {error}"))
    }

    fn prepare_peak_bytes(work: &PreviewWork) -> Result<u64, &'static str> {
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
        _emit: &mut dyn FnMut(&mut Self, &str) -> Result<(), String>,
        _pause: &AtomicBool,
    ) -> Result<bool, String> {
        // No end-of-queue hook for previews (nothing to index/re-emit).
        Ok(true)
    }
}

/// Run one resumable previews pass. Blocking: call from a dedicated thread.
/// `pause` stops the pass cooperatively; `progress` fires throttled plus the
/// final `done`/`paused` snapshot.
pub fn run_previews_pass(
    database_url: &str,
    options: &PreviewsOptions,
    pause: &AtomicBool,
    mut progress: impl FnMut(PreviewsProgress),
) -> Result<PreviewsSummary, String> {
    // Workers come from the Governor quota.
    let mut quota = governor().acquire_blocking(JobKind::Previews)?;

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("previews runtime: {error}"))?;
    let pool = runtime
        .block_on(PgPool::connect(database_url))
        .map_err(|error| format!("previews pool: {error}"))?;
    let store = Store::new(pool.clone());
    runtime
        .block_on(store.requeue_stage_failures(
            redlnx_catalog::PREVIEWS_STAGE,
            crate::job_runner::CLOUD_ONLY,
        ))
        .map_err(|error| format!("previews requeue: {error}"))?;

    let baseline = runtime
        .block_on(store.previews_progress(options.scope.as_deref()))
        .map_err(|error| format!("previews progress: {error}"))?;
    let started = Instant::now();

    let mut sink = PreviewsSink {
        runtime: &runtime,
        store: &store,
        scope: options.scope.as_deref(),
        baseline,
    };

    let root = options.root.clone();
    let quality = options.quality;
    let summary = run_batch_job(
        &mut sink,
        |work: &PreviewWork| generate_one(&work.path, &root, &work.asset_id.to_string(), quality),
        &mut quota,
        &RunnerOptions {
            db_batch: options.db_batch,
            consume_batch: MARK_BATCH,
            max_items: options.max_assets,
            // Encoded preview payloads are small: no byte accounting.
            prepared_bytes_budget: 0,
        },
        pause,
        &mut progress,
    )?;

    runtime.block_on(pool.close());

    let elapsed = started.elapsed();
    let processed = summary.done + summary.failed;
    Ok(PreviewsSummary {
        processed,
        generated: summary.done,
        failed: summary.failed,
        paused: summary.paused,
        elapsed_s: elapsed.as_secs_f64(),
        img_per_s: processed as f64 / elapsed.as_secs_f64().max(0.001),
    })
}

fn snapshot(
    phase: &str,
    baseline: &EmbeddingProgress,
    generated_run: usize,
    failed_run: usize,
    elapsed: Duration,
) -> PreviewsProgress {
    let done = baseline.done + generated_run as i64;
    let failed = baseline.failed + failed_run as i64;
    let pending = (baseline.total - done - failed).max(0);
    let img_per_s = (generated_run + failed_run) as f64 / elapsed.as_secs_f64().max(0.001);
    PreviewsProgress {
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
    }
}
