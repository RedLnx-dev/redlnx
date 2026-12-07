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

//! Fingerprint backfill pass on the job runner: the parallel counterpart of
//! the catalog's sequential `run_fingerprint_backfill`. Hashing runs on the
//! Governor quota (`JobKind::Fingerprint`, no GPU token); queue, marks and
//! progress contract are `redlnx_catalog::fingerprint`'s.
//!
//! Same semantics as the catalog pass:
//! - stat BEFORE hash (a mid-hash mutation re-detects as drift at next scan);
//! - failures (`missing`/`read`) marked immediately, terminal per asset;
//! - collection files re-emitted at end of job for members that gained
//!   identity (batched), even on pause;
//! - phases `fingerprint`/`done`/`paused` on the same wire shape.
//!
//! The pass also gives every photo its end signature
//! (`redlnx_core::content_identity::ends_signature`): read beside the hash, or
//! alone for a photo hashed before. A file whose volume is unplugged or silent
//! is never stat'ed; it waits as `missing`.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use redlnx_catalog::availability::{VolumeProbe, VolumeState};
use redlnx_catalog::{
    FingerprintPassProgress, FingerprintPassSummary, FingerprintProgress, FingerprintWork, PgPool,
    Store,
};

use crate::governor::{JobKind, governor};
use crate::job_runner::{JobSink, PrepareOutcome, RunnerOptions, run_batch_job};

/// Serial write-batch size (digest + stat updates per consume flush).
const MARK_BATCH: usize = 32;

/// Tuning knobs for one pass (mirror of `catalog::FingerprintOptions`;
/// workers are Governor quota).
pub struct FingerprintPassOptions {
    pub db_batch: i64,
    /// Bounded slice for proofs (`None` = run to queue exhaustion).
    pub max_assets: Option<usize>,
}

impl Default for FingerprintPassOptions {
    fn default() -> Self {
        Self {
            db_batch: 1000,
            max_assets: None,
        }
    }
}

/// Prepared payload: the digest (none for a photo hashed before), the
/// PRE-hash stat and the end signature.
type Hashed = (
    Option<Vec<u8>>,
    (Option<i64>, Option<chrono::DateTime<chrono::Utc>>),
    Option<Vec<u8>>,
);

struct FingerprintSink<'pass> {
    runtime: &'pass tokio::runtime::Runtime,
    store: &'pass Store,
    baseline: FingerprintProgress,
    /// Assets whose digest landed this run — feeds the end-of-job
    /// collection-file re-emit hook.
    updated_assets: Vec<uuid::Uuid>,
}

impl JobSink for FingerprintSink<'_> {
    type Work = FingerprintWork;
    type Prepared = Hashed;
    type Progress = FingerprintPassProgress;

    fn kind(&self) -> &'static str {
        "fingerprint"
    }

    fn next_batch(&mut self, limit: i64) -> Result<Vec<FingerprintWork>, String> {
        self.runtime
            .block_on(async {
                let batch = self.store.next_fingerprint_batch(limit).await?;
                if !batch.is_empty() {
                    return Ok(batch);
                }
                self.store.next_signature_batch(limit).await
            })
            .map_err(|error| format!("next fingerprint batch: {error}"))
    }

    fn mark_failed(&mut self, work: &FingerprintWork, reason: &'static str) -> Result<(), String> {
        self.runtime
            .block_on(self.store.mark_fingerprint_failed(work.asset_id, reason))
            .map_err(|error| format!("mark fingerprint failed: {error}"))
    }

    fn consume(&mut self, batch: Vec<(FingerprintWork, Hashed)>) -> Result<(), String> {
        self.runtime
            .block_on(async {
                for (work, (digest, stat, signature)) in &batch {
                    if let Some(digest) = digest {
                        self.store
                            .set_file_fingerprint(work.file_id, digest, *stat)
                            .await?;
                    } else if redlnx_catalog::stat_drifted((work.bytes, work.mtime), *stat) {
                        // Changed since it was hashed: back to the fingerprint
                        // queue, which signs it with the new hash.
                        self.store.requeue_drifted_file(work.file_id, *stat).await?;
                        continue;
                    }
                    if let Some(signature) = signature {
                        self.store
                            .set_file_ends_signature(work.file_id, signature, *stat)
                            .await?;
                    }
                }
                Ok::<_, redlnx_catalog::CatalogError>(())
            })
            .map_err(|error| format!("set fingerprint: {error}"))?;
        // Only a new hash is new identity: a signature alone re-emits nothing.
        self.updated_assets.extend(
            batch
                .iter()
                .filter(|(_, (digest, _, _))| digest.is_some())
                .map(|(work, _)| work.asset_id),
        );
        Ok(())
    }

    fn snapshot(
        &mut self,
        phase: &str,
        done_run: usize,
        failed_run: usize,
        elapsed: Duration,
    ) -> FingerprintPassProgress {
        let phase = if phase == "running" {
            "fingerprint"
        } else {
            phase
        };
        snapshot(phase, &self.baseline, done_run, failed_run, elapsed)
    }

    fn pending_after_run(&mut self) -> Result<i64, String> {
        self.runtime
            .block_on(self.store.fingerprint_progress())
            .map(|progress| progress.pending)
            .map_err(|error| format!("fingerprint progress: {error}"))
    }

    fn finalize(
        &mut self,
        _emit: &mut dyn FnMut(&mut Self, &str) -> Result<(), String>,
        _pause: &AtomicBool,
    ) -> Result<bool, String> {
        // The collection re-emit must also run on pause, so it lives after the
        // runner returns, not here.
        Ok(true)
    }
}

/// Run one resumable fingerprint pass over the queue. Blocking: call from a
/// dedicated thread. Store must carry the collections dir when write-through
/// re-emit is configured (same contract as the catalog pass).
pub fn run_fingerprint_pass(
    database_url: &str,
    collections_dir: Option<std::path::PathBuf>,
    collateral: redlnx_catalog::CollateralPlacement,
    options: &FingerprintPassOptions,
    pause: &AtomicBool,
    mut progress: impl FnMut(FingerprintPassProgress),
) -> Result<FingerprintPassSummary, String> {
    let mut quota = governor().acquire_blocking(JobKind::Fingerprint)?;

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("fingerprint runtime: {error}"))?;
    let pool = runtime
        .block_on(PgPool::connect(database_url))
        .map_err(|error| format!("fingerprint pool: {error}"))?;
    let store = Store::new(pool.clone())
        .with_collections_dir(collections_dir.clone())
        .with_folder_work(collateral);
    runtime
        .block_on(store.requeue_stage_failures(
            redlnx_catalog::FINGERPRINT_STAGE,
            crate::job_runner::CLOUD_ONLY,
        ))
        .map_err(|error| format!("fingerprint requeue: {error}"))?;
    // Photos given up on as missing come back with their volume: a NAS that
    // answers again is read, one still off is not asked file by file.
    let mut probe = VolumeProbe::default();
    let back: Vec<String> = runtime
        .block_on(store.missing_failure_volumes(redlnx_catalog::FINGERPRINT_STAGE))
        .map_err(|error| format!("fingerprint requeue: {error}"))?
        .into_iter()
        .filter(|volume| probe.state_of(Path::new(volume)) == VolumeState::Online)
        .collect();
    runtime
        .block_on(store.requeue_missing_on_volumes(redlnx_catalog::FINGERPRINT_STAGE, &back))
        .map_err(|error| format!("fingerprint requeue: {error}"))?;

    let baseline = runtime
        .block_on(store.fingerprint_progress())
        .map_err(|error| format!("fingerprint progress: {error}"))?;
    let started = Instant::now();

    let mut sink = FingerprintSink {
        runtime: &runtime,
        store: &store,
        baseline,
        updated_assets: Vec::new(),
    };

    let volumes = Mutex::new(VolumeProbe::default());
    let summary = run_batch_job(
        &mut sink,
        |work: &FingerprintWork| {
            let path = Path::new(&work.path);
            let online = volumes
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .state_of(path)
                == VolumeState::Online;
            if !online || !path.exists() {
                return PrepareOutcome::Failed("missing");
            }
            if crate::job_runner::cloud_only(path) {
                return PrepareOutcome::Failed(crate::job_runner::CLOUD_ONLY);
            }
            // Stat BEFORE the hash (torn-digest guard, see catalog pass).
            let stat = redlnx_catalog::file_stat(path);
            let signature = redlnx_core::content_identity::ends_signature(path);
            if work.fingerprinted {
                return match signature {
                    Ok(signature) => PrepareOutcome::Ready((None, stat, Some(signature))),
                    Err(_) => PrepareOutcome::Failed("read"),
                };
            }
            match redlnx_core::content_identity::fingerprint_photo(path) {
                Ok(digest) => PrepareOutcome::Ready((Some(digest), stat, signature.ok())),
                Err(_) => PrepareOutcome::Failed("read"),
            }
        },
        &mut quota,
        &RunnerOptions {
            db_batch: options.db_batch,
            consume_batch: MARK_BATCH,
            max_items: options.max_assets,
            // Hashes are tiny: no byte accounting.
            prepared_bytes_budget: 0,
        },
        pause,
        &mut progress,
    )?;

    // Canonical collection files pick up the new member identities (pause
    // included).
    let updated = std::mem::take(&mut sink.updated_assets);
    let mut collections_reemitted = 0usize;
    if let Some(dir) = collections_dir {
        collections_reemitted = runtime
            .block_on(store.reemit_collections_for_assets(&dir, &updated))
            .map_err(|error| format!("collection re-emit: {error}"))?;
    }
    let (variant_carrier_events, variant_carrier_deferred) = runtime
        .block_on(store.reemit_photo_variants_for_assets(&updated))
        .map_err(|error| format!("photo variant re-emit: {error}"))?;

    runtime.block_on(pool.close());

    let elapsed = started.elapsed();
    let processed = summary.done + summary.failed;
    Ok(FingerprintPassSummary {
        processed,
        hashed: summary.done,
        failed: summary.failed,
        paused: summary.paused,
        elapsed_s: elapsed.as_secs_f64(),
        img_per_s: processed as f64 / elapsed.as_secs_f64().max(0.001),
        collections_reemitted,
        variant_carrier_events,
        variant_carrier_deferred,
    })
}

fn snapshot(
    phase: &str,
    baseline: &FingerprintProgress,
    hashed: usize,
    failed: usize,
    elapsed: Duration,
) -> FingerprintPassProgress {
    let done = baseline.done + hashed as i64;
    let failed_total = baseline.failed + failed as i64;
    let pending = (baseline.total - done - failed_total).max(0);
    let img_per_s = (hashed + failed) as f64 / elapsed.as_secs_f64().max(0.001);
    FingerprintPassProgress {
        phase: phase.to_string(),
        done,
        total: baseline.total,
        failed: failed_total,
        img_per_s,
        eta_s: if img_per_s > 0.0 {
            pending as f64 / img_per_s
        } else {
            0.0
        },
    }
}
