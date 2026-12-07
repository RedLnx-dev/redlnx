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

//! Batch-pass engine shared by the background jobs:
//!
//! ```text
//! claim_batch (terminal-state NOT EXISTS, LIMIT)
//!   → parallel prepare pool (size = core budget, admission = Governor share)
//!     feeding a BOUNDED channel
//!   → serial consumer (GPU or CPU) in batches
//!   → terminal mark per item (resumable at item granularity)
//!   → throttled progress events
//! ```
//!
//! Pause/resume/progress/backpressure live here; a job type supplies a
//! prepare closure and a [`JobSink`]. The tests pin batching boundaries,
//! pause points, mark ordering and event phases.
//!
//! - Prepare side (decode): a `Fn(&Work) -> PrepareOutcome` closure, shared
//!   read-only across the rayon pool.
//! - Serial side (claim/mark/consume/progress/finalize): the [`JobSink`]
//!   trait, `&mut` on the consumer thread.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use rayon::prelude::*;

use crate::governor::{Quota, YieldOutcome};

/// Progress-event throttle: at most ~4 events per second.
const PROGRESS_THROTTLE: Duration = Duration::from_millis(250);

/// Build the dedicated rayon pool a pass runs in, sized from the Governor
/// quota. Workers are named (readable in a thread dump) and `start_handler`
/// sets FTZ/DAZ on each: only the global pool gets it from `fp_mode::install`
/// (`crates/render/src/fp_mode.rs`).
///
/// A private pool keeps the pass off rayon's global pool, where the
/// interactive renders' operators run.
pub fn build_worker_pool(name: &str, threads: usize) -> Result<rayon::ThreadPool, String> {
    let prefix = name.to_string();
    rayon::ThreadPoolBuilder::new()
        .num_threads(threads.max(1))
        .thread_name(move |index| format!("{prefix}-{index}"))
        .start_handler(|_| redlnx_render::fp_mode::flush_this_thread())
        .build()
        .map_err(|error| format!("{name} pool: {error}"))
}

/// The export's Rayon pools. Photo dispatch stays on OS threads and each photo
/// in flight develops in a pool of its own, reused by the next photo of the
/// same width: a pool thread waiting inside one photo's parallel loop can then
/// only take that photo's work, never another photo that would wait for a lock
/// or a memory part held further down the same stack.
#[derive(Default)]
pub struct ExportPool {
    idle: Mutex<Vec<(usize, rayon::ThreadPool)>>,
}

impl ExportPool {
    pub fn run<T: Send>(
        &self,
        workers: usize,
        job: impl FnOnce() -> T + Send,
    ) -> Result<T, String> {
        let reused = {
            let mut idle = self.idle.lock().unwrap_or_else(|e| e.into_inner());
            let index = idle.iter().position(|(width, _)| *width == workers);
            index.map(|index| idle.swap_remove(index).1)
        };
        let pool = match reused {
            Some(pool) => pool,
            None => build_worker_pool("export", workers)?,
        };
        let result = pool.install(job);
        self.idle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((workers, pool));
        Ok(result)
    }
}

/// Outcome of the parallel prepare stage for one work item.
pub enum PrepareOutcome<P> {
    /// Prepared payload, ready for the serial consumer.
    Ready(P),
    /// Per-item failure, marked immediately by the consumer loop. The reason
    /// token decides whether the queue may re-elect the item
    /// ([`redlnx_catalog::retry::classify_failure`]); see [`source_failure`].
    Failed(&'static str),
    /// Pause observed before this item was prepared: leave it unmarked in
    /// the DB (it stays claimable by the next run).
    Skipped,
}

/// The failure reason to report for a source that would not open, downgraded to
/// the transient `missing` when the path is simply no longer there.
///
/// A file operation can rename a photo under a running pass, and the decoder
/// reports a vanished path like a corrupt file. `failed:decode` is terminal,
/// so the stage would never revisit the photo; `missing` is retried.
pub fn source_failure(path: &std::path::Path, reason: &'static str) -> &'static str {
    if path.exists() { reason } else { "missing" }
}

/// The failure reason of a source that is an online-only cloud placeholder:
/// reading it, a header included, makes the provider download the whole file.
/// The pass leaves it out, and the next pass looks again
/// (`Store::requeue_stage_failures`).
pub const CLOUD_ONLY: &str = "cloud";

/// Whether `path` is an online-only placeholder: on Windows a cloud file not
/// on this disk (OneDrive Files On-Demand and other sync clients), on macOS a
/// dataless file (iCloud Drive and File Provider clients). Read from the
/// file's attributes, which never download it.
#[cfg(any(windows, target_os = "macos"))]
pub fn cloud_only(path: &std::path::Path) -> bool {
    std::fs::metadata(path).is_ok_and(|metadata| cloud_only_metadata(&metadata))
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn cloud_only(_path: &std::path::Path) -> bool {
    false
}

/// [`cloud_only`] from metadata a caller already read.
#[cfg(windows)]
pub fn cloud_only_metadata(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    // winnt.h
    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_OPEN: u32 = 0x40000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
    metadata.file_attributes() & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
}

#[cfg(target_os = "macos")]
pub fn cloud_only_metadata(metadata: &std::fs::Metadata) -> bool {
    use std::os::macos::fs::MetadataExt;
    // sys/stat.h
    const SF_DATALESS: u32 = 0x4000_0000;
    metadata.st_flags() & SF_DATALESS != 0
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn cloud_only_metadata(_metadata: &std::fs::Metadata) -> bool {
    false
}

/// The serial side of a batch job. All methods run on the consumer thread.
pub trait JobSink {
    /// Claimable work item (id + whatever the prepare stage needs).
    type Work: Send;
    /// Output of the parallel prepare stage.
    type Prepared: Send;
    /// Progress event payload (job-specific superset — phase/done/total/…).
    type Progress;

    /// Job name for thread naming / logs.
    fn kind(&self) -> &'static str;

    /// Claim the next batch (terminal-state NOT EXISTS, LIMIT `limit`).
    /// Empty = queue exhausted.
    fn next_batch(&mut self, limit: i64) -> Result<Vec<Self::Work>, String>;

    /// Mark one item failed (terminal, immediate — called from the consumer
    /// loop as failures arrive, before the batch flush).
    fn mark_failed(&mut self, work: &Self::Work, reason: &'static str) -> Result<(), String>;

    /// Consume one flushed batch: run the GPU/CPU stage and mark each item
    /// done. Called with `>= 1` items; the batch size honors the flush rule
    /// (full `consume_batch`, or the channel-drained remainder).
    fn consume(&mut self, batch: Vec<(Self::Work, Self::Prepared)>) -> Result<(), String>;

    /// Build the progress payload for the current run state.
    fn snapshot(
        &mut self,
        phase: &str,
        done_run: usize,
        failed_run: usize,
        elapsed: Duration,
    ) -> Self::Progress;

    /// Items still pending AFTER the run loop (drives the finalize gate).
    fn pending_after_run(&mut self) -> Result<i64, String>;

    /// End-of-queue hook (e.g. HNSW index build). Only called when the run
    /// finished unpaused, unsliced, with zero pending. `emit` lets the hook
    /// publish its own phase event (e.g. `"hnsw"`) before the work. A hook
    /// that can stop on `pause` returns `false` when it did, leaving nothing
    /// half-done; one that cannot completes and returns `true`.
    fn finalize(
        &mut self,
        emit: &mut dyn FnMut(&mut Self, &str) -> Result<(), String>,
        pause: &AtomicBool,
    ) -> Result<bool, String>;

    /// Declared byte estimate of one decoded payload, reserved before the
    /// prepare stage runs. `0` opts the sink out of byte accounting (encoded
    /// or tiny payloads). Corrected by [`JobSink::prepared_bytes`] after
    /// decode.
    fn estimate_bytes(_work: &Self::Work) -> usize {
        0
    }

    /// Additional peak during preparation, including decoded pixels and scratch.
    /// Sinks with only bounded metadata may keep the zero default.
    fn prepare_peak_bytes(_work: &Self::Work) -> Result<u64, &'static str> {
        Ok(0)
    }

    /// Actual bytes held by a prepared payload, measured after decode. `0`
    /// leaves the estimate in place.
    fn prepared_bytes(_prepared: &Self::Prepared) -> usize {
        0
    }
}

/// Loop tuning that is job-shaped rather than resource-shaped (resources —
/// workers and GPU batch — come from the Governor [`Quota`]).
pub struct RunnerOptions {
    /// Queue enumeration size (1000 in production).
    pub db_batch: i64,
    /// Serial consume-batch size (the job derives it from the quota, e.g.
    /// clamped to 1 when the model's batch axis is static).
    pub consume_batch: usize,
    /// Bounded slice for proofs (`None` = run to queue exhaustion).
    pub max_items: Option<usize>,
    /// Byte ceiling for prepared payloads in flight — channel, consumer
    /// pending and worker-held decodes. `0` = no byte accounting (the sinks
    /// that opt out via [`JobSink::estimate_bytes`]).
    pub prepared_bytes_budget: usize,
}

/// End-of-run accounting, job-agnostic.
pub struct RunSummary {
    pub done: usize,
    pub failed: usize,
    /// The pass stopped at a cooperative pause/cancel boundary. Items already
    /// consumed are complete; claimed-but-skipped items stay re-claimable.
    pub paused: bool,
    pub elapsed: Duration,
    /// Prepared payloads admitted alone because one item alone exceeded the
    /// byte budget (explicit outcome, never an infinite wait).
    pub oversize_prepared: usize,
    /// A pause/cancel arrived during a non-cancellable finalize, which
    /// completed anyway: the state is `done`, not `paused`.
    pub pause_during_finalize: bool,
}

/// Poll cadence of the consumer while a prepared payload is pending and the
/// byte budget is in play: a budget-blocked worker may need the short batch
/// flushed before it can proceed.
const BUDGET_POLL: Duration = Duration::from_millis(50);

/// Poll cadence of a worker waiting for a producer admission slot: it
/// re-checks the pass stop flag at this interval.
const PRODUCER_POLL: Duration = Duration::from_millis(5);

/// Shared byte ceiling for prepared payloads in flight. A worker reserves the
/// declared estimate before decoding, corrects it to the measured payload
/// after, and the consumer releases it on drop, so channel, pending vec and
/// worker-held decodes all count. An item larger than the whole budget is
/// admitted alone and counted (`oversize`) instead of waiting forever.
struct PayloadBudget {
    limit: usize,
    used: Mutex<usize>,
    drained: Condvar,
    blocked: AtomicUsize,
    oversize: AtomicUsize,
}

/// Keeps `bytes` reserved until dropped; travels with the prepared item.
struct BudgetReservation {
    budget: Arc<PayloadBudget>,
    bytes: usize,
}

impl PayloadBudget {
    fn new(limit: usize) -> Arc<Self> {
        Arc::new(PayloadBudget {
            limit,
            used: Mutex::new(0),
            drained: Condvar::new(),
            blocked: AtomicUsize::new(0),
            oversize: AtomicUsize::new(0),
        })
    }

    fn enabled(&self) -> bool {
        self.limit > 0
    }

    fn oversize(&self) -> usize {
        self.oversize.load(Ordering::SeqCst)
    }

    fn reserve(self: &Arc<Self>, want: usize) -> BudgetReservation {
        if want == 0 || !self.enabled() {
            return BudgetReservation {
                budget: Arc::clone(self),
                bytes: 0,
            };
        }
        let mut used = self
            .used
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        loop {
            if used.saturating_add(want) <= self.limit {
                *used += want;
                return BudgetReservation {
                    budget: Arc::clone(self),
                    bytes: want,
                };
            }
            if *used == 0 {
                // The single item exceeds the whole budget: admit it alone
                // and report the explicit oversize outcome.
                *used = want;
                self.oversize.fetch_add(1, Ordering::SeqCst);
                tracing::warn!(
                    target: "redlnx_app::job_runner",
                    bytes = want,
                    budget = self.limit,
                    "single prepared payload exceeds the byte budget — admitted alone"
                );
                return BudgetReservation {
                    budget: Arc::clone(self),
                    bytes: want,
                };
            }
            self.blocked.fetch_add(1, Ordering::SeqCst);
            used = self
                .drained
                .wait(used)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            self.blocked.fetch_sub(1, Ordering::SeqCst);
        }
    }

    fn correct(&self, reservation: &mut BudgetReservation, actual: usize) {
        if actual == 0 || actual == reservation.bytes {
            return;
        }
        let mut used = self
            .used
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *used = used
            .saturating_sub(reservation.bytes)
            .saturating_add(actual);
        reservation.bytes = actual;
        drop(used);
        self.drained.notify_all();
    }
}

impl Drop for BudgetReservation {
    fn drop(&mut self) {
        if self.bytes == 0 {
            return;
        }
        let mut used = self
            .budget
            .used
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *used = used.saturating_sub(self.bytes);
        drop(used);
        self.budget.drained.notify_all();
    }
}

/// Admits new prepare work at the current quota share, re-read per item, so a
/// share change applies to later prepares without rebuilding the pool.
/// Aborts on the pass stop flag.
struct ProducerGate {
    limit: AtomicUsize,
    active: Mutex<usize>,
    drained: Condvar,
}

struct ProducerSlot<'a>(&'a ProducerGate);

impl ProducerGate {
    fn new(limit: usize) -> Self {
        ProducerGate {
            limit: AtomicUsize::new(limit.max(1)),
            active: Mutex::new(0),
            drained: Condvar::new(),
        }
    }

    fn set_limit(&self, limit: usize) {
        self.limit.store(limit.max(1), Ordering::SeqCst);
        self.drained.notify_all();
    }

    fn enter(&self, stop: &AtomicBool) -> Option<ProducerSlot<'_>> {
        let mut active = self
            .active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        loop {
            if stop.load(Ordering::SeqCst) {
                return None;
            }
            if *active < self.limit.load(Ordering::SeqCst) {
                *active += 1;
                return Some(ProducerSlot(self));
            }
            let (guard, _) = self
                .drained
                .wait_timeout(active, PRODUCER_POLL)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            active = guard;
        }
    }
}

impl Drop for ProducerSlot<'_> {
    fn drop(&mut self) {
        let mut active = self
            .0
            .active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *active = active.saturating_sub(1);
        drop(active);
        self.0.drained.notify_all();
    }
}

/// Run one resumable batch pass. Blocking: call from a dedicated thread.
/// `pause` stops the pass cooperatively at three points (loop top, per-item
/// prepare, post-batch); `progress` fires at least once
/// per consumed batch (throttled) plus the final `done`/`paused` snapshot.
pub fn run_batch_job<S: JobSink>(
    sink: &mut S,
    prepare: impl Fn(&S::Work) -> PrepareOutcome<S::Prepared> + Sync,
    quota: &mut Quota,
    options: &RunnerOptions,
    pause: &AtomicBool,
    mut progress: impl FnMut(S::Progress),
) -> Result<RunSummary, String> {
    // The pool has a thread for every worker the share can grow to; the
    // producer gate admits prepares at the share of the moment. A pool sized
    // to the share at its start keeps a pass begun while the UI was Active
    // at half the workers for a whole page.
    let pool_name = format!("{}-prepare", sink.kind());
    let mut pool_threads = quota.worker_ceiling();
    let mut prepare_pool = build_worker_pool(&pool_name, pool_threads)?;

    let consume_batch = options.consume_batch.max(1);
    let started = Instant::now();
    let mut done_run = 0usize;
    let mut failed_run = 0usize;
    let mut paused = false;
    // Backdated so the first consumed batch always emits.
    let mut last_emit = Instant::now() - Duration::from_secs(1);
    // Shared byte ceiling for prepared payloads in flight; inert when the
    // sink opts out (`estimate_bytes`/`prepared_bytes` return 0).
    let budget = PayloadBudget::new(options.prepared_bytes_budget);
    // Admits new prepares at the current share, re-read at every consumed
    // unit, so a share change does not wait for the end of a 1000-item page.
    let producer_gate = ProducerGate::new(quota.decode_workers);

    'pass: loop {
        if pause.load(Ordering::SeqCst) {
            paused = true;
            break;
        }
        // A pending interactive request takes the device before the next
        // claim; the sink's ML session stays loaded. A stop while waiting ends
        // the pass.
        match quota.yield_for_interactive(pause)? {
            YieldOutcome::Stopped => {
                paused = true;
                break;
            }
            YieldOutcome::NotNeeded | YieldOutcome::Yielded => {}
        }
        // Re-quota at every batch boundary; the pool is rebuilt only when
        // the core budget itself changed (the workers setting).
        quota.refresh();
        producer_gate.set_limit(quota.decode_workers);
        if quota.worker_ceiling() != pool_threads {
            pool_threads = quota.worker_ceiling();
            prepare_pool = build_worker_pool(&pool_name, pool_threads)?;
        }
        let mut limit = options.db_batch;
        if let Some(max_items) = options.max_items {
            let remaining = max_items.saturating_sub(done_run + failed_run);
            if remaining == 0 {
                break;
            }
            limit = limit.min(remaining as i64);
        }
        let batch = sink.next_batch(limit)?;
        if batch.is_empty() {
            break;
        }

        // Bounded channel: prepare keeps at most two consume-batches ahead
        // (the backpressure that keeps RAM flat on the batch).
        let (sender, receiver) =
            mpsc::sync_channel::<(S::Work, PrepareOutcome<S::Prepared>, BudgetReservation)>(
                consume_batch * 2,
            );
        let prepare_ref = &prepare;
        let stop_preparing = AtomicBool::new(false);
        let mut consumer_result: Result<(), String> = Ok(());
        std::thread::scope(|scope| {
            scope.spawn(|| {
                prepare_pool.install(|| {
                    batch.into_par_iter().for_each(|work| {
                        // Admitted at the current share; a stop while waiting
                        // skips the item instead of parking the worker.
                        if !crate::governor::governor().yield_to_render(|| {
                            pause.load(Ordering::SeqCst) || stop_preparing.load(Ordering::SeqCst)
                        }) {
                            let _ = sender.send((work, PrepareOutcome::Skipped, budget.reserve(0)));
                            return;
                        }
                        let Some(_slot) = producer_gate.enter(pause) else {
                            let _ = sender.send((work, PrepareOutcome::Skipped, budget.reserve(0)));
                            return;
                        };
                        // The reservation travels with the payload, so channel,
                        // pending vec and worker scratch share one ceiling.
                        let mut reservation = budget.reserve(S::estimate_bytes(&work));
                        let peak = match S::prepare_peak_bytes(&work) {
                            Ok(peak) => peak,
                            Err(reason) => {
                                drop(_slot);
                                let _ = sender.send((
                                    work,
                                    PrepareOutcome::Failed(reason),
                                    reservation,
                                ));
                                return;
                            }
                        };
                        let stopped = || {
                            pause.load(Ordering::SeqCst) || stop_preparing.load(Ordering::SeqCst)
                        };
                        let _memory = (peak > 0).then(|| {
                            redlnx_common::resource_budget::ram(
                                redlnx_common::resource_budget::Part::Render,
                            )
                            .acquire(peak, stopped)
                        });
                        let outcome = if stopped() {
                            PrepareOutcome::Skipped
                        } else {
                            prepare_ref(&work)
                        };
                        if let PrepareOutcome::Ready(prepared) = &outcome {
                            budget.correct(&mut reservation, S::prepared_bytes(prepared));
                        }
                        // The admission slot covers the prepare only: a worker
                        // blocked on channel backpressure must not hold a slot.
                        drop(_slot);
                        // A send error means the consumer bailed; stop quietly.
                        let _ = sender.send((work, outcome, reservation));
                    });
                });
                drop(sender);
            });

            let mut pending: Vec<(S::Work, S::Prepared, BudgetReservation)> =
                Vec::with_capacity(consume_batch);
            let mut channel_open = true;
            consumer_result = (|| -> Result<(), String> {
                while channel_open {
                    // Poll instead of parking when (a) a budget-blocked worker
                    // may need this short batch flushed, or (b) nothing is
                    // pending and prepares may wait for RAM a device waiter
                    // holds, so the idle device must be handed over. Both
                    // avoid deadlock.
                    let received = if pending.is_empty() || budget.enabled() {
                        receiver.recv_timeout(BUDGET_POLL)
                    } else {
                        receiver
                            .recv()
                            .map_err(|_| mpsc::RecvTimeoutError::Disconnected)
                    };
                    let mut timed_out = false;
                    match received {
                        Ok((work, PrepareOutcome::Ready(prepared), reservation)) => {
                            pending.push((work, prepared, reservation));
                        }
                        Ok((work, PrepareOutcome::Failed(reason), _reservation)) => {
                            sink.mark_failed(&work, reason)?;
                            failed_run += 1;
                        }
                        Ok((_, PrepareOutcome::Skipped, _reservation)) => {}
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            timed_out = true;
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => channel_open = false,
                    }
                    if timed_out && pending.is_empty() {
                        match quota.yield_while_idle(pause)? {
                            YieldOutcome::Stopped => {
                                paused = true;
                                return Ok(());
                            }
                            YieldOutcome::NotNeeded | YieldOutcome::Yielded => {}
                        }
                    }

                    let flush_full = pending.len() >= consume_batch;
                    let flush_remainder = !channel_open && !pending.is_empty();
                    // A worker is budget-blocked on this pending batch's
                    // reservations: consume now, even short, or nobody moves.
                    let flush_budget = timed_out && !pending.is_empty();
                    if flush_full || flush_remainder || flush_budget {
                        let taken = std::mem::take(&mut pending);
                        let (items, reservations): (Vec<_>, Vec<_>) = taken
                            .into_iter()
                            .map(|(work, prepared, reservation)| ((work, prepared), reservation))
                            .unzip();
                        let count = items.len();
                        // Re-read at every consumed unit, so a share change
                        // applies to the next unit, not the next SQL page.
                        quota.refresh();
                        producer_gate.set_limit(quota.decode_workers);
                        redlnx_ml::with_cpu_thread_limit(quota.onnx_cpu_threads(), || {
                            sink.consume(items)
                        })?;
                        done_run += count;
                        // Byte reservations are held through the consume and
                        // released as soon as the unit is done.
                        drop(reservations);
                        pending = Vec::with_capacity(consume_batch);

                        if last_emit.elapsed() >= PROGRESS_THROTTLE {
                            last_emit = Instant::now();
                            let snapshot =
                                sink.snapshot("running", done_run, failed_run, started.elapsed());
                            progress(snapshot);
                        }

                        // Hand off between consumed units, not SQL pages. A
                        // stop observed here ends the pass.
                        match quota.yield_for_interactive(pause)? {
                            YieldOutcome::Stopped => {
                                paused = true;
                                return Ok(());
                            }
                            YieldOutcome::NotNeeded | YieldOutcome::Yielded => {}
                        }
                    }
                }
                Ok(())
            })();
            if consumer_result.is_err() {
                drop(receiver);
            }
        });
        consumer_result?;

        if pause.load(Ordering::SeqCst) {
            paused = true;
            break 'pass;
        }
    }

    // Release the device before finalize (HNSW build / SQL) and the pending
    // probe: neither is device work.
    quota.release_gpu();

    // Finalize at queue exhaustion only: never on pause or a bounded slice.
    let mut pause_during_finalize = false;
    if !paused && options.max_items.is_none() && sink.pending_after_run()? == 0 {
        let elapsed = started.elapsed();
        let mut emit = |sink: &mut S, phase: &str| -> Result<(), String> {
            let snapshot = sink.snapshot(phase, done_run, failed_run, elapsed);
            progress(snapshot);
            Ok(())
        };
        if !sink.finalize(&mut emit, pause)? {
            paused = true;
        } else if pause.load(Ordering::SeqCst) {
            // A finalize that cannot stop completed through the pause: report
            // the limit instead of a pause that never happened.
            pause_during_finalize = true;
            tracing::warn!(
                target: "redlnx_app::job_runner",
                "pause requested during a non-cancellable finalize — it completed"
            );
        }
    }

    let elapsed = started.elapsed();
    let snapshot = sink.snapshot(
        if paused { "paused" } else { "done" },
        done_run,
        failed_run,
        elapsed,
    );
    progress(snapshot);

    Ok(RunSummary {
        done: done_run,
        failed: failed_run,
        paused,
        elapsed,
        oversize_prepared: budget.oversize(),
        pause_during_finalize,
    })
}

// Tests run on a synthetic in-memory sink, never the real PostgreSQL store.
#[cfg(test)]
#[path = "job_runner_tests.rs"]
mod tests;
