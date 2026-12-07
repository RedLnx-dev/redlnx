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

//! Process-wide owner of background-job resources.
//!
//! - GPU token (= 1): GPU jobs hold it for the pass, so GPU work is
//!   serialized. A background pass hands it to a waiting interactive request
//!   between work units ([`Quota::yield_for_interactive`]); models stay loaded.
//! - Background core budget (default: logical parallelism minus two, one core
//!   each for the GPU feeder and the UI), total across jobs, not per pass.
//! - `RuntimeSettings.workers` (0 = auto) and `batch_size`, pushed once via
//!   [`Governor::configure`]; no pass reads them on its own.
//!
//! Jobs never size their own pools: they take a [`Quota`] from
//! [`Governor::acquire`]; dropping it returns cores and token.
//!
//! The UI-activity signal ([`Activity`]) both shrinks the background budget
//! (Active) and triggers the app-side idle scheduler (Idle), which starts the
//! stages enabled in the catalog's `job_policy`.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

mod blocking;

/// Poll interval of the cooperative handoff waits: the stop flag is a plain
/// atomic, so the wait re-checks it at this cadence instead of parking
/// uninterruptibly on the semaphore.
const HANDOFF_POLL: Duration = Duration::from_millis(5);

/// Whether a resolved execution provider actually uses the accelerator. A
/// GPU-nominal job kind that settled on the CPU must release the GPU permit:
/// resources follow what runs, not the job name.
pub fn is_accelerated_provider(execution_provider: &str) -> bool {
    !execution_provider.eq_ignore_ascii_case("CPU")
}

/// UI-activity state, derived from the debounced in-app input heartbeat and
/// the RenderSession-active signal. In-app signals only, no OS-level input
/// monitoring; the state is shown to the user in the footer badge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Activity {
    /// Recent input or a live render drag: background pools shrink between
    /// batches (never mid-batch) so the UI keeps its cores.
    Active,
    /// No recent input, not yet idle: full background budget.
    Quiet,
    /// No input for [`IDLE_AFTER`]: idle-scheduled jobs may start.
    Idle,
}

/// Input younger than this = Active.
const ACTIVE_WINDOW: Duration = Duration::from_secs(10);
/// No input for this long = Idle (idle-scheduled jobs may start).
const IDLE_AFTER: Duration = Duration::from_secs(120);
/// Background budget divisor while the user is Active.
const ACTIVE_SHRINK: usize = 2;

/// Job types known to the Governor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobKind {
    /// CLIP embedding backfill — decode pool + serialized GPU batches.
    Embedding,
    /// t360 WebP grid-tier generation — CPU decode/resize/encode.
    Previews,
    /// BLAKE3 content-identity backfill — CPU/IO hashing.
    Fingerprint,
    /// Exact-duplicate keeper merge (dedup layer 1) — IO + PG, no GPU.
    Dedup,
    /// Portable catalog snapshot — bounded filesystem + PG I/O, no GPU.
    CatalogBackup,
    Import,
    /// Semantic-mask producer (BiRefNet subject segmentation) — on-demand
    /// per-photo ONNX inference on the GPU.
    MaskProducer,
    AutoCrop,
    /// Interactive ONNX work, including search and scene classification.
    InteractiveInference,
    /// Interactive model work whose selected implementation is CPU-only.
    InteractiveCpuInference,
    /// On-demand pre-develop illuminant statistics, CPU or GPU.
    AutoWhiteBalance,
    GeoCalib,
    Denoise,
    /// Semantic backfill (scene axes, persisted cull_score) — decode
    /// pool + serialized GPU inference, like Embedding.
    Semantic,
    /// The people index's detection and recognition passes — decode pool +
    /// serialized GPU batches, like Embedding.
    Faces,
    /// User-initiated style training (XMP / LRCAT deep pass). A foreground
    /// job: it parks background stages cooperatively and owns the GPU token.
    /// Its CPU share includes already-running jobs until they drain.
    Training,
    /// User-initiated raster export. Foreground: the user waits for the
    /// files, so pointer activity must not halve its budget.
    ///
    /// Takes no GPU token: AI denoise ([`JobKind::Denoise`]) and mask
    /// generation acquire GPU kinds from inside this pass, and holding the
    /// single token here would deadlock them on their own caller.
    Export,
    /// User-initiated cull analysis. Foreground: the user waits for it.
    ///
    /// Takes the GPU token: it runs its own ONNX inference (scene classifier,
    /// face detector) and acquires no GPU kind from inside, so it cannot
    /// deadlock, and the token keeps a background pass off the device.
    Cull,
    /// User-initiated style processing, one style or several in a row.
    /// Foreground like the export: the user waits for it, and its lease parks
    /// the background stages. It takes no GPU token: its models infer through
    /// the whole batch, and holding the token for minutes would queue every
    /// interactive search behind it.
    Processing,
    /// Catalog-wide "is the file still there" probe — one stat per registered
    /// path, no GPU. Background although user-requested: hundreds of thousands
    /// of stats over network volumes must not own the machine; cancellable at
    /// any batch boundary.
    MissingScan,
    /// Speculative RAW decode of the develop neighbours. Background: it must
    /// never take a core from the open photo.
    DevelopPrefetch,
    /// XMP sidecars brought level with a geotag the catalog already holds (a
    /// map placement, a GPX match, their undo) — sidecar and PG I/O, no GPU.
    /// Background: thousands of sidecars are written while the user works.
    Geotag,
    /// Purge of our own trashed files past the recovery window: one
    /// enumeration of the system trash plus a purge, no GPU. Background:
    /// nobody waits for it.
    TrashPurge,
    /// Deferred JXL encode+write of a fresh AI-NR plane, admitted only after
    /// the frame was delivered. Background: the frame never waits for it, and
    /// a failed write just costs the next render one inference.
    CollateralEncode,
    /// An edited photo's library previews, written from its settled develop
    /// frame when the photo is left: one display tail on the device, one
    /// readback, two WebP encodes. Background, CPU budget only: the device
    /// work is the interactive render's display tail, which takes no token,
    /// and waiting on one would park the publish (and its checkpoints) behind
    /// a whole ML pass.
    DevelopPreview,
    /// The open photo's native preview base, built while the user rests on it
    /// so the first 1:1 zoom skips the base. Background and taken only when
    /// the token is free: it never starts while masks or AI NR hold the device,
    /// and an interactive waiter cancels it.
    NativeBase,
    /// Trained styles fitted again from their stored samples: a CPU fit, no
    /// photo read. Background: nobody waits for it.
    StyleRefit,
}

impl JobKind {
    /// Whether the job consumes the (single) GPU token for its whole pass.
    fn needs_gpu(self) -> bool {
        match self {
            JobKind::Embedding
            | JobKind::MaskProducer
            | JobKind::AutoCrop
            | JobKind::InteractiveInference
            | JobKind::AutoWhiteBalance
            | JobKind::GeoCalib
            | JobKind::Denoise
            | JobKind::Semantic
            | JobKind::Faces
            | JobKind::Training
            | JobKind::Cull
            | JobKind::NativeBase => true,
            JobKind::Previews
            | JobKind::Fingerprint
            | JobKind::Dedup
            | JobKind::CatalogBackup
            | JobKind::Import
            | JobKind::Export
            | JobKind::Processing
            | JobKind::MissingScan
            | JobKind::DevelopPrefetch
            | JobKind::Geotag
            | JobKind::TrashPurge
            | JobKind::CollateralEncode
            | JobKind::DevelopPreview
            | JobKind::StyleRefit
            | JobKind::InteractiveCpuInference => false,
        }
    }

    /// Work the user asked for and waits on: a background pass hands the
    /// device over to it at its next unit boundary, and the native base
    /// prebuild stops for it.
    fn is_interactive(self) -> bool {
        matches!(
            self,
            Self::InteractiveInference
                | Self::InteractiveCpuInference
                | Self::MaskProducer
                | Self::AutoWhiteBalance
                | Self::GeoCalib
        )
    }

    /// Foreground work keeps its share through ordinary pointer activity,
    /// yielding CPU capacity to a render actually in flight. The
    /// [`ForegroundLease`] serializes foreground ownership.
    fn is_foreground(self) -> bool {
        matches!(
            self,
            JobKind::Training | JobKind::Export | JobKind::Cull | JobKind::Processing
        )
    }
}

/// User tuning pushed from `RuntimeSettings.workers` / `batch_size` at app
/// setup and on every settings save.
#[derive(Debug, Clone, Copy)]
pub struct GovernorSettings {
    /// Explicit background worker count; `0` = auto (`cores - 2`).
    pub workers: usize,
    /// GPU batch size (clamped to `1..=32` at grant time).
    pub gpu_batch: usize,
}

impl GovernorSettings {
    /// The single `RuntimeSettings -> Governor` mapping: values pass through
    /// verbatim; the clamp happens at grant time.
    pub fn from_runtime(settings: &crate::types::RuntimeSettings) -> Self {
        GovernorSettings {
            workers: settings.workers,
            gpu_batch: settings.batch_size,
        }
    }
}

impl Default for GovernorSettings {
    fn default() -> Self {
        // Mirrors `RuntimeSettings::default()`. `configure` pushes the real
        // values before any pass starts; this covers tests and headless use.
        GovernorSettings {
            workers: 0,
            gpu_batch: 8,
        }
    }
}

/// A granted resource quota. Holds the GPU permit (if the job kind needs it)
/// and counts as one active job; both return to the Governor on drop.
///
/// The core grant is a fair share of the budget over the jobs active at grant
/// time. The job runner calls [`Quota::refresh`] at every batch boundary, so
/// the steady-state sum of grants never exceeds the budget; a one-batch
/// overlap is allowed because in-flight batches are never interrupted.
///
/// The GPU permit is the execution permission, not the ML session: a pass may
/// hand it over between work units ([`Quota::yield_for_interactive`]) and take
/// it back with its models still loaded. A yielded permit counts as one
/// completed interactive turn, so the pass cannot starve behind a continuous
/// stream of requests.
pub struct Quota {
    /// Decode/CPU workers granted to this job (>= 1, fair share of budget).
    pub decode_workers: usize,
    /// GPU batch size the job should use (>= 1).
    pub gpu_batch: usize,
    governor: &'static Governor,
    /// Whether this grant owns the machine. Usually `kind.is_foreground()`,
    /// but a foreground-capable job without the [`ForegroundLease`] runs on a
    /// background fair share.
    foreground: bool,
    /// Held for the lifetime of the quota when the job kind needs the GPU;
    /// dropping it releases the token.
    gpu_permit: Option<OwnedSemaphorePermit>,
    /// This grant is an interactive turn ([`JobKind::is_interactive`]):
    /// releasing its permit completes one turn for the fairness accounting.
    interactive: bool,
}

/// Result of a background pass offering the device to a pending interactive
/// request at a bounded-work-unit boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum YieldOutcome {
    /// Nothing to hand over: no permit held, or no interactive request
    /// waiting.
    NotNeeded,
    /// The permit was released to the pending interactive turn(s) and
    /// reacquired once one turn completed.
    Yielded,
    /// The stop flag was observed while waiting: the caller must end the pass
    /// without consuming anything else. The permit is not held.
    Stopped,
}

impl Quota {
    /// Recompute the fair share against the current active-job count and
    /// settings. Called only at batch boundaries.
    pub fn refresh(&mut self) {
        self.decode_workers = if self.foreground {
            self.governor.foreground_share()
        } else {
            self.governor.fair_share()
        };
    }

    /// The most workers a refresh of this grant can return: the whole core
    /// budget, whatever the activity and the other jobs.
    pub fn worker_ceiling(&self) -> usize {
        self.governor.core_budget()
    }

    pub fn onnx_cpu_threads(&self) -> usize {
        self.decode_workers
            .min(redlnx_ml::physical_cpu_threads())
            .max(1)
    }

    pub fn holds_gpu(&self) -> bool {
        self.gpu_permit.is_some()
    }

    /// Release the GPU permit while retaining CPU quota and active-job accounting.
    pub fn release_gpu(&mut self) -> bool {
        self.release_permit()
    }

    /// Take the permit out and, for an interactive grant, count the completed
    /// turn. Idempotent: the second call does nothing.
    fn release_permit(&mut self) -> bool {
        if self.gpu_permit.take().is_some() {
            if self.interactive {
                self.governor
                    .interactive_turns
                    .fetch_add(1, Ordering::SeqCst);
            }
            true
        } else {
            false
        }
    }

    /// Cooperative handoff between work units: if an interactive request is
    /// waiting, release the permit to it, then take the device back.
    ///
    /// The reacquisition enters the semaphore FIFO before the permit is
    /// released, so requests already queued go first and later ones queue
    /// behind this pass. `stop` (the pass's pause/cancel flag) aborts the
    /// wait.
    pub fn yield_for_interactive(&mut self, stop: &AtomicBool) -> Result<YieldOutcome, String> {
        if self.gpu_permit.is_none()
            || self.governor.interactive_waiting.load(Ordering::SeqCst) == 0
        {
            return Ok(YieldOutcome::NotNeeded);
        }
        self.hand_over(stop)
    }

    /// The same handoff to any waiter, for a pass holding the device with
    /// nothing to run on it. Its prepares can wait for RAM held by a job that
    /// waits for this token (an export photo's AI denoise): keeping the token
    /// would close that cycle.
    pub fn yield_while_idle(&mut self, stop: &AtomicBool) -> Result<YieldOutcome, String> {
        if self.gpu_permit.is_none() || self.governor.gpu_waiters.load(Ordering::SeqCst) == 0 {
            return Ok(YieldOutcome::NotNeeded);
        }
        self.hand_over(stop)
    }

    fn hand_over(&mut self, stop: &AtomicBool) -> Result<YieldOutcome, String> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .map_err(|error| format!("governor runtime: {error}"))?;
        runtime.block_on(async {
            let acquire = self.governor.gpu.clone().acquire_owned();
            tokio::pin!(acquire);
            // One poll registers the reacquisition in the FIFO queue while
            // this quota still holds the permit.
            tokio::select! {
                biased;
                permit = &mut acquire => {
                    self.gpu_permit = Some(permit.expect("governor GPU semaphore never closed"));
                    return Ok(YieldOutcome::NotNeeded);
                }
                _ = tokio::task::yield_now() => {}
            }
            let _waiter = GpuWaiter::new(self.governor, false);
            self.release_permit();
            loop {
                if stop.load(Ordering::SeqCst) {
                    return Ok(YieldOutcome::Stopped);
                }
                tokio::select! {
                    biased;
                    permit = &mut acquire => {
                        self.gpu_permit =
                            Some(permit.expect("governor GPU semaphore never closed"));
                        // A stop that raced the acquisition still ends the pass.
                        return Ok(if stop.load(Ordering::SeqCst) {
                            YieldOutcome::Stopped
                        } else {
                            YieldOutcome::Yielded
                        });
                    }
                    _ = tokio::time::sleep(HANDOFF_POLL) => continue,
                }
            }
        })
    }
}

impl Drop for Quota {
    fn drop(&mut self) {
        self.release_permit();
        let mut active = self
            .governor
            .active_jobs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *active = active.saturating_sub(1);
    }
}

pub struct Governor {
    gpu: Arc<Semaphore>,
    settings: Mutex<GovernorSettings>,
    /// Live quotas (background jobs currently holding a grant).
    active_jobs: Mutex<usize>,
    /// Last UI input heartbeat (pointer/keyboard/scroll, debounced UI-side).
    last_input: Mutex<Instant>,
    /// A RenderSession render in progress (counts as Active).
    render_active: AtomicBool,
    /// The same state as a channel, so a job that must not compete with a
    /// render can wait for the end of one instead of polling the flag.
    render_watch: tokio::sync::watch::Sender<bool>,
    /// A foreground-exclusive pass owns the machine. Set before the caller
    /// parks the background jobs, so the idle scheduler opens no new work;
    /// cleared by the [`ForegroundLease`] on drop. Forces [`Activity::Active`].
    foreground: AtomicBool,
    /// Interactive GPU acquisitions waiting for the device; a background pass
    /// yields at its next batch boundary when this is non-zero.
    interactive_waiting: AtomicUsize,
    /// GPU acquisitions (any kind, including a yielding pass taking the
    /// device back) currently waiting for the permit.
    gpu_waiters: AtomicUsize,
    /// Completed interactive turns (their permit was released).
    interactive_turns: AtomicU64,
}

/// Counts one GPU acquisition as waiting, from before the semaphore await
/// until it is served. Drop (including a cancelled acquire future) clears the
/// demand, so no pass yields to an aborted request.
struct GpuWaiter {
    governor: &'static Governor,
    interactive: bool,
}

impl GpuWaiter {
    fn new(governor: &'static Governor, interactive: bool) -> Self {
        governor.gpu_waiters.fetch_add(1, Ordering::SeqCst);
        if interactive {
            governor.interactive_waiting.fetch_add(1, Ordering::SeqCst);
        }
        GpuWaiter {
            governor,
            interactive,
        }
    }
}

impl Drop for GpuWaiter {
    fn drop(&mut self) {
        self.governor.gpu_waiters.fetch_sub(1, Ordering::SeqCst);
        if self.interactive {
            self.governor
                .interactive_waiting
                .fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// The process-wide Governor instance.
pub fn governor() -> &'static Governor {
    static GOVERNOR: OnceLock<Governor> = OnceLock::new();
    GOVERNOR.get_or_init(|| Governor {
        gpu: Arc::new(Semaphore::new(1)),
        settings: Mutex::new(GovernorSettings::default()),
        active_jobs: Mutex::new(0),
        // Boot counts as the last input, so idle-scheduled jobs do not start
        // at launch.
        last_input: Mutex::new(Instant::now()),
        render_active: AtomicBool::new(false),
        render_watch: tokio::sync::watch::Sender::new(false),
        foreground: AtomicBool::new(false),
        interactive_waiting: AtomicUsize::new(0),
        gpu_waiters: AtomicUsize::new(0),
        interactive_turns: AtomicU64::new(0),
    })
}

/// RAII marker for the single foreground pass. Built by
/// [`Governor::try_enter_foreground`], which sets the flag; drop clears it on
/// every exit path, panic included.
pub struct ForegroundLease {
    governor: &'static Governor,
}

impl Drop for ForegroundLease {
    fn drop(&mut self) {
        self.governor.foreground.store(false, Ordering::SeqCst);
    }
}

/// UI-facing snapshot for the badge / jobs panel.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GovernorStatus {
    pub activity: Activity,
    /// Seconds since the last in-app input.
    pub idle_seconds: u64,
    pub active_jobs: usize,
    /// Full background budget at current settings.
    pub budget: usize,
    /// The share a job acquiring now would receive.
    pub share: usize,
    /// A foreground pass owns the machine right now.
    pub foreground: bool,
    /// Interactive acquisitions waiting for the device right now.
    pub interactive_waiting: usize,
    /// All GPU quota requests waiting, including a yielding pass reacquiring.
    pub gpu_waiters: usize,
    /// Completed interactive turns since process start.
    pub interactive_turns: u64,
}

impl Governor {
    /// Push the user tuning; called at app setup and on every
    /// `update_runtime_settings`.
    pub fn configure(&self, settings: GovernorSettings) {
        let mut current = self
            .settings
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *current = settings;
    }

    /// Total background core budget: the explicit `workers` override wins;
    /// `0` (auto) means logical parallelism minus two.
    fn core_budget(&self) -> usize {
        let settings = self
            .settings
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if settings.workers == 0 {
            std::thread::available_parallelism()
                .map(|value| value.get())
                .unwrap_or(4)
                .saturating_sub(2)
                .max(1)
        } else {
            settings.workers.max(1)
        }
    }

    /// Record one debounced UI input heartbeat (pointer/keyboard/scroll).
    pub fn touch_input(&self) {
        let mut last = self
            .last_input
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *last = Instant::now();
    }

    /// A live RenderSession render counts as Active for its duration.
    pub fn set_render_active(&self, active: bool) {
        self.render_active.store(active, Ordering::SeqCst);
        self.render_watch.send_replace(active);
    }

    /// The RenderSession signal as a channel: `true` while a render runs.
    /// Every start and end is a change, so a waiter also sees a render that
    /// began and finished while it slept.
    pub fn render_signal(&self) -> tokio::sync::watch::Receiver<bool> {
        self.render_watch.subscribe()
    }

    /// Seconds since the last in-app input heartbeat.
    fn idle_seconds(&self) -> u64 {
        self.last_input
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .elapsed()
            .as_secs()
    }

    /// A foreground pass, a render drag or fresh input = Active; stale past
    /// [`IDLE_AFTER`] = Idle; in between = Quiet. Foreground is checked first
    /// so the idle scheduler never starts work while a foreground pass runs.
    pub fn activity(&self) -> Activity {
        if self.foreground.load(Ordering::SeqCst) {
            return Activity::Active;
        }
        if self.render_active.load(Ordering::SeqCst) {
            return Activity::Active;
        }
        let since = self
            .last_input
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .elapsed();
        if since <= ACTIVE_WINDOW {
            Activity::Active
        } else if since >= IDLE_AFTER {
            Activity::Idle
        } else {
            Activity::Quiet
        }
    }

    /// Snapshot for the badge / jobs panel.
    pub fn status(&self) -> GovernorStatus {
        let active_jobs = *self
            .active_jobs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        GovernorStatus {
            activity: self.activity(),
            idle_seconds: self.idle_seconds(),
            active_jobs,
            budget: self.core_budget(),
            share: (self.effective_budget() / (active_jobs + 1).max(1)).max(1),
            foreground: self.foreground.load(Ordering::SeqCst),
            interactive_waiting: self.interactive_waiting.load(Ordering::SeqCst),
            gpu_waiters: self.gpu_waiters.load(Ordering::SeqCst),
            interactive_turns: self.interactive_turns.load(Ordering::SeqCst),
        }
    }

    /// Background budget after activity modulation: `budget / ACTIVE_SHRINK`
    /// while Active, picked up by running passes at their next
    /// [`Quota::refresh`].
    fn effective_budget(&self) -> usize {
        let budget = self.core_budget();
        match self.activity() {
            Activity::Active => (budget / ACTIVE_SHRINK).max(1),
            Activity::Quiet | Activity::Idle => budget,
        }
    }

    /// Current fair share: effective budget split over the active jobs,
    /// floored at 1 so every job makes progress.
    fn fair_share(&self) -> usize {
        let active = *self
            .active_jobs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        (self.effective_budget() / active.max(1)).max(1)
    }

    fn foreground_share(&self) -> usize {
        let active = *self.active_jobs.lock().unwrap_or_else(|e| e.into_inner());
        let budget = if self.render_active.load(Ordering::SeqCst) {
            (self.core_budget() / ACTIVE_SHRINK).max(1)
        } else {
            self.core_budget()
        };
        (budget / active.max(1)).max(1)
    }

    /// A safe unit boundary, never preemption of a codec or kernel. Aging
    /// preserves batch progress even throughout a continuous drag.
    pub fn yield_to_render(&self, should_abort: impl Fn() -> bool) -> bool {
        let started = Instant::now();
        while self.render_active.load(Ordering::SeqCst)
            && started.elapsed() < Duration::from_millis(250)
        {
            if should_abort() {
                return false;
            }
            std::thread::sleep(HANDOFF_POLL);
        }
        !should_abort()
    }

    pub fn current_cpu_workers(&self, foreground: bool) -> usize {
        if foreground {
            self.foreground_share()
        } else {
            self.fair_share()
        }
    }

    /// Try to enter foreground-exclusive mode: sets the flag so no new
    /// background job starts; the caller then takes its quota. Returns `None`
    /// if a foreground pass is already active and leaves the policy to the
    /// caller: training fails, the export runs on a fair share
    /// ([`Governor::acquire_blocking_leased`]).
    pub fn try_enter_foreground(&'static self) -> Option<ForegroundLease> {
        self.foreground
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()
            .map(|_| ForegroundLease { governor: self })
    }

    /// Whether a foreground pass currently owns the machine. The idle
    /// scheduler re-checks it right before every auto-start, closing the race
    /// with a foreground pass that began after the tick.
    pub fn is_foreground(&self) -> bool {
        self.foreground.load(Ordering::SeqCst)
    }

    /// Acquire a quota for `kind`: waits for the GPU token when the kind needs
    /// it and grants the fair share of the core budget. Foreground work shares
    /// with jobs still draining; only an actual render, not pointer motion,
    /// shrinks its CPU allowance.
    pub async fn acquire(&'static self, kind: JobKind) -> Quota {
        self.acquire_as(kind, kind.is_foreground()).await
    }

    /// Admit a job only if its device token is immediately available. Export
    /// callbacks use this while holding a per-photo memory grant, so they never
    /// wait for another GPU owner that may itself need that memory.
    pub fn try_acquire(&'static self, kind: JobKind) -> Option<Quota> {
        let gpu_permit = if kind.needs_gpu() {
            Some(self.gpu.clone().try_acquire_owned().ok()?)
        } else {
            None
        };
        Some(self.grant(kind, kind.is_foreground(), gpu_permit))
    }
    async fn acquire_as(&'static self, kind: JobKind, foreground: bool) -> Quota {
        let started = Instant::now();
        let interactive = kind.is_interactive();
        let gpu_permit = if kind.needs_gpu() {
            // The waiter guard covers the whole wait: a cancelled interactive
            // request must not leave a background pass yielding to a ghost.
            let _waiter = GpuWaiter::new(self, interactive);
            // Only closes if the semaphore is closed, which we never do.
            Some(
                self.gpu
                    .clone()
                    .acquire_owned()
                    .await
                    .expect("governor GPU semaphore never closed"),
            )
        } else {
            None
        };
        let quota = self.grant(kind, foreground, gpu_permit);
        redlnx_common::trace_event!(
            "job_quota",
            "kind={:?} foreground={} wait_ms={} workers={} gpu_batch={}",
            kind,
            foreground,
            started.elapsed().as_millis() as u64,
            quota.decode_workers,
            quota.gpu_batch
        );
        quota
    }

    /// Blocking variant for the dedicated pass threads (plain `std::thread`s);
    /// awaits the GPU token on a throwaway current-thread runtime.
    pub fn acquire_blocking(&'static self, kind: JobKind) -> Result<Quota, String> {
        self.acquire_blocking_as(kind, kind.is_foreground())
    }

    /// Blocking acquire whose foreground standing comes from the lease the
    /// caller holds rather than its kind (the export: without the lease it
    /// gets an ordinary share).
    pub fn acquire_blocking_leased(
        &'static self,
        kind: JobKind,
        lease: Option<&ForegroundLease>,
    ) -> Result<Quota, String> {
        self.acquire_blocking_as(kind, lease.is_some())
    }

    fn acquire_blocking_as(
        &'static self,
        kind: JobKind,
        foreground: bool,
    ) -> Result<Quota, String> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .map_err(|error| format!("governor runtime: {error}"))?;
        Ok(runtime.block_on(self.acquire_as(kind, foreground)))
    }

    /// Blocking acquire that returns `None` when the caller's pause/cancel
    /// flag is set during the wait, so a paused job never loads its models.
    /// The wait keeps one FIFO position; the flag is polled at
    /// [`HANDOFF_POLL`].
    pub fn acquire_blocking_until(
        &'static self,
        kind: JobKind,
        stop: &AtomicBool,
    ) -> Result<Option<Quota>, String> {
        self.acquire_blocking_cancellable(kind, || stop.load(Ordering::SeqCst))
    }

    /// Admit generation-based render cancellation through the same FIFO wait
    /// as atomic stop flags, without acquiring the device after a close.
    pub fn acquire_blocking_cancellable(
        &'static self,
        kind: JobKind,
        should_abort: impl Fn() -> bool,
    ) -> Result<Option<Quota>, String> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .map_err(|error| format!("governor runtime: {error}"))?;
        Ok(runtime.block_on(self.acquire_as_until(kind, kind.is_foreground(), should_abort)))
    }

    async fn acquire_as_until(
        &'static self,
        kind: JobKind,
        foreground: bool,
        should_abort: impl Fn() -> bool,
    ) -> Option<Quota> {
        if !kind.needs_gpu() {
            return if should_abort() {
                None
            } else {
                Some(self.grant(kind, foreground, None))
            };
        }
        let acquire = self.gpu.clone().acquire_owned();
        tokio::pin!(acquire);
        let _waiter = GpuWaiter::new(self, kind.is_interactive());
        loop {
            if should_abort() {
                return None;
            }
            tokio::select! {
                biased;
                permit = &mut acquire => {
                    return Some(self.grant(
                        kind,
                        foreground,
                        Some(permit.expect("governor GPU semaphore never closed")),
                    ));
                }
                _ = tokio::time::sleep(HANDOFF_POLL) => continue,
            }
        }
    }

    /// Test-only: clear the foreground flag a prior test may have leaked.
    /// Pairs with [`Governor::force_quiet`].
    #[cfg(test)]
    pub(crate) fn force_foreground_clear(&self) {
        self.foreground.store(false, Ordering::SeqCst);
    }

    /// Test-only: park the activity in Quiet (full budget) so quota tests
    /// are independent of the wall clock since process start.
    #[cfg(test)]
    pub(crate) fn force_quiet(&self) {
        self.render_active.store(false, Ordering::SeqCst);
        let mut last = self
            .last_input
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *last = Instant::now() - (ACTIVE_WINDOW + Duration::from_secs(5));
    }

    /// Book one active job and size its core grant. `foreground` is the
    /// standing the caller earned (kind, or the lease it holds), not a
    /// property re-derived here.
    fn grant(
        &'static self,
        kind: JobKind,
        foreground: bool,
        gpu_permit: Option<OwnedSemaphorePermit>,
    ) -> Quota {
        let gpu_batch = {
            let settings = self
                .settings
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            settings.gpu_batch.clamp(1, 32)
        };
        {
            let mut active = self
                .active_jobs
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            *active += 1;
        }
        // Shares include draining work; foreground capacity follows actual
        // rendering while background capacity also follows UI activity.
        let decode_workers = if foreground {
            self.foreground_share()
        } else {
            self.fair_share()
        };
        Quota {
            decode_workers,
            gpu_batch,
            governor: self,
            foreground,
            gpu_permit,
            interactive: kind.is_interactive(),
        }
    }

    /// Test-only: GPU acquisitions (any kind) currently waiting for the permit.
    #[cfg(test)]
    pub(crate) fn gpu_waiters(&self) -> usize {
        self.gpu_waiters.load(Ordering::SeqCst)
    }

    /// Test-only: GPU permits currently available in the pool.
    #[cfg(test)]
    pub(crate) fn gpu_permits_available(&self) -> usize {
        self.gpu.available_permits()
    }
}

/// Serializes every test that touches the process-wide Governor: concurrent
/// quotas would see each other's core accounting.
#[cfg(test)]
pub(crate) fn test_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
#[path = "governor_tests.rs"]
mod tests;
