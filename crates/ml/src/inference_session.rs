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

use ort::{
    error::ErrorCode,
    session::{RunOptions, Session},
};
use redlnx_common::{
    PhotoStyleError, Result,
    resource_budget::{Part, Permit, device_excess, device_pressed, need, ram, vram},
};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::runtime::{
    load_cpu_session_with_threads, load_session_with_threads, memory_exhaustion_logs,
    note_provider_downgrade, physical_cpu_threads, record_provider, reload_session_with_threads,
};

pub(crate) fn pool_provider<'a>(
    sessions: impl Iterator<Item = &'a std::sync::Mutex<InferenceSession>>,
) -> String {
    let providers: std::collections::BTreeSet<_> = sessions
        .map(|session| {
            session
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .provider()
                .to_string()
        })
        .collect();
    providers.into_iter().collect::<Vec<_>>().join("+")
}

pub struct InferenceSession {
    session: Option<Session>,
    cpu_threads: usize,
    pool_size: usize,
    host_threads: usize,
    reload_provider: String,
    model_path: PathBuf,
    consumer: &'static str,
    provider: String,
    allow_cpu_downgrade: bool,
    record_registry: bool,
    gpu_arena_shrinkage: Option<&'static str>,
    downgrade_attempted: bool,
    failed_recovery_at: Option<Instant>,
    /// The provider a CPU downgrade took the session from, and when a Run
    /// tries it again.
    gpu_retry: Option<(String, Instant)>,
    /// CPU downgrades and failed returns so far: each doubles the next wait.
    gpu_failures: u32,
    /// A CPU arena that outlives each Run, held while the session lives.
    permit: Option<Permit>,
    /// The session goes at the end of each Run unless a pass still to run
    /// holds it ([`Self::release_after_each_run`]).
    release_after_run: bool,
}

/// The model files a mask pass still to run will load, with how many passes
/// hold each ([`hold_session`]).
static SESSION_HOLDS: std::sync::Mutex<std::collections::BTreeMap<PathBuf, usize>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

/// A pass still to run will load `model`: on a provider that holds idle
/// sessions ([`holds_idle_sessions`]), a session of it that goes after each
/// Run stays past its Run until the hold is released, so that pass does not
/// load it again.
pub fn hold_session(model: &Path) {
    *SESSION_HOLDS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .entry(model.to_path_buf())
        .or_default() += 1;
}

/// One hold on `model` released; whether it was the last.
pub fn release_session_hold(model: &Path) -> bool {
    let mut holds = SESSION_HOLDS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(count) = holds.get_mut(model) else {
        return false;
    };
    *count -= 1;
    if *count > 0 {
        return false;
    }
    holds.remove(model);
    true
}

/// Whether a pass still to run holds `model` ([`hold_session`]).
pub fn session_held(model: &Path) -> bool {
    SESSION_HOLDS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .contains_key(model)
}

/// The highest CUDA arena peak logged for each model file in this process, in
/// bytes: the cache loads a released model into a new session, which does not
/// log again the peak its model already reached.
static CUDA_ARENA_PEAKS: std::sync::Mutex<std::collections::BTreeMap<String, u64>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

/// Record `peak` for `model`; whether it passed the figure recorded so far.
fn record_arena_peak(model: &str, peak: u64) -> bool {
    let mut peaks = CUDA_ARENA_PEAKS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let recorded = peaks.entry(model.to_string()).or_default();
    if peak <= *recorded {
        return false;
    }
    *recorded = peak;
    true
}

/// The first wait before a session the CPU took over tries its provider
/// again: a lost device or a transient fault passes, a graph the provider
/// cannot run fails again and doubles it, up to 64 times.
const GPU_RETRY_AFTER: Duration = Duration::from_secs(60);
/// Bounds the idle models one Run releases, for room before it or after it ran
/// out of memory: a cache another thread reloads meanwhile must not keep the
/// loop going.
const MAX_IDLE_RELEASES: usize = 32;

impl InferenceSession {
    pub(crate) fn new(
        session: Session,
        model_path: &Path,
        consumer: &'static str,
        provider: &str,
        allow_cpu_downgrade: bool,
    ) -> Self {
        let gpu_arena_shrinkage = gpu_arena_shrinkage(consumer, provider);
        Self {
            session: Some(session),
            cpu_threads: physical_cpu_threads().saturating_sub(1).max(1),
            pool_size: 1,
            host_threads: physical_cpu_threads().saturating_sub(1).max(1),
            reload_provider: provider.to_string(),
            model_path: model_path.to_path_buf(),
            consumer,
            provider: provider.to_string(),
            allow_cpu_downgrade,
            record_registry: true,
            gpu_arena_shrinkage,
            downgrade_attempted: provider == "CPU" || !allow_cpu_downgrade,
            failed_recovery_at: None,
            gpu_retry: None,
            gpu_failures: 0,
            permit: cpu_permit(model_path, provider),
            release_after_run: false,
        }
    }

    /// Drop the loaded session at the end of every Run and load it again for
    /// the next one: a model that draws one raster per photo gives its memory
    /// back as soon as the raster exists, before the next stage loads its own.
    /// On a provider that holds idle sessions ([`holds_idle_sessions`]) a
    /// session whose model file a pass still to run holds ([`hold_session`])
    /// stays for that pass.
    pub fn release_after_each_run(&mut self) {
        self.release_after_run = true;
    }

    /// Drop now a session that goes after each Run and stayed for a hold no
    /// pass keeps any more; the next Run loads it again.
    pub(crate) fn release_unheld(&mut self) {
        if self.release_after_run && !session_held(&self.model_path) {
            drop(self.session.take());
            self.permit = None;
        }
    }

    pub(crate) fn cpu(session: Session, model_path: &Path, consumer: &'static str) -> Self {
        record_provider(consumer, "CPU");
        Self::new(session, model_path, consumer, "CPU", false)
    }

    pub(crate) fn session(&self) -> Result<&Session> {
        self.session.as_ref().ok_or_else(|| {
            PhotoStyleError::Inference(format!(
                "{} session unavailable after failed CPU recovery",
                self.consumer
            ))
        })
    }

    pub fn provider(&self) -> &str {
        &self.provider
    }

    pub(crate) fn consumer(&self) -> &'static str {
        self.consumer
    }

    pub(crate) fn without_registry(mut self) -> Self {
        self.record_registry = false;
        self
    }

    /// Promote an unpublished probe session to production: publish the
    /// provider it runs on now, and on any later reload.
    pub(crate) fn publish_to_registry(&mut self) {
        self.record_registry = true;
        record_provider(self.consumer, &self.provider);
    }

    pub fn run<T>(
        &mut self,
        operation: &str,
        run: impl FnMut(&mut Session) -> ort::Result<T>,
    ) -> Result<T> {
        self.run_inner(operation, None, run)
    }

    /// Run a large arena-backed model and ask ORT to return unused GPU arena
    /// regions at the end of the call. The option is active only for model/EP
    /// pairs selected in [`InferenceSession::new`]; other providers receive an
    /// ordinary empty `RunOptions`.
    pub fn run_releasing_gpu_arena<T>(
        &mut self,
        operation: &str,
        mut run: impl FnMut(&mut Session, &RunOptions) -> ort::Result<T>,
    ) -> Result<T> {
        let arena_shrinkage = Cell::new(self.gpu_arena_shrinkage);
        self.run_inner(operation, Some(&arena_shrinkage), |session| {
            let mut options = RunOptions::new()?;
            if let Some(device) = arena_shrinkage.get() {
                options.set("memory.enable_memory_arena_shrinkage", device)?;
            }
            run(session, &options)
        })
    }

    fn run_inner<T>(
        &mut self,
        operation: &str,
        arena_shrinkage: Option<&Cell<Option<&'static str>>>,
        mut run: impl FnMut(&mut Session) -> ort::Result<T>,
    ) -> Result<T> {
        #[cfg(target_os = "linux")]
        let _numeric_locale =
            crate::numeric_locale::NumericLocale::enter(c"C").map_err(|error| {
                PhotoStyleError::Inference(format!("set ONNX thread numeric locale: {error}"))
            })?;
        self.retry_gpu();
        let consumer = self.consumer;
        let model_path = self.model_path.clone();
        let model_file = model_path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        // A device Run waits for its peak in the ONNX part; Runs never nest, so
        // no thread waits on a part it already holds. The part counts Runs,
        // not the sessions that stay loaded. Past the device's budget CUDA
        // pages and slows down, DirectML loses the device (BiRefNet, matting
        // and HR-matting at 11.9 of 12 GB lost it): there idle sessions go
        // first, so a heavy chain runs one model at a time. Elsewhere the
        // render's resident frames fill the device and dropping idle models
        // only makes the next photo reload them, so the render's caches go
        // first ([`make_device_room`]). A session dropped after its last Run
        // reloads below on this room: its engine is part of the measured peak.
        let device_provider = self.reload_provider.clone();
        let device_need = need::model_device_on(&model_path, &device_provider);
        let _run_permit = (device_provider != "CPU")
            .then(|| {
                let need = device_need;
                if device_provider == "DirectML" {
                    let pressed = || device_pressed(need) == Some(true);
                    while pressed() && crate::release_least_recent_idle_model() {}
                    // Idle denoise sessions sit outside the model caches.
                    if pressed() {
                        vram(Part::Onnx).reclaim(need);
                    }
                } else {
                    // A loaded CUDA arena is already in the usage
                    // `make_device_room` reads, so the Run asks for its need
                    // less that. The arena peak is no measure of the room:
                    // cuDNN allocates beside it (General: 2.8 GB arena peak,
                    // 5 GiB need, 11.9 of 12 GB used on an RTX 4070).
                    let held = (self.provider == "CUDA")
                        .then(|| self.session.as_ref().and_then(crate::runtime::cuda_arena))
                        .flatten()
                        .map_or(0, |arena| arena.held);
                    make_device_room(consumer, need.saturating_sub(held));
                }
                vram(Part::Onnx).acquire(need, || false)
            })
            .flatten();
        self.constrain_session_threads()?;
        if let Some(arena_shrinkage) = arena_shrinkage {
            arena_shrinkage.set(self.gpu_arena_shrinkage);
        }
        let provider = self.provider.clone();
        let allow_cpu_downgrade = self.allow_cpu_downgrade;
        let cpu_threads = crate::cpu_budget::current_cpu_thread_limit()
            .map_or(self.cpu_threads, |limit| {
                (limit / self.pool_size).max(1).min(self.cpu_threads)
            });
        // Running out of device memory says nothing of the provider: the idle
        // models go and the Run tries once more on the same session, never
        // on the CPU.
        let on_device = Cell::new(provider != "CPU");
        let out_of_memory = Cell::new(false);
        let run_retrying_memory = |session: &mut Session| {
            let logs = memory_exhaustion_logs();
            let error = match run(session) {
                Err(error) if on_device.get() && ran_out_of_memory(&error, logs) => error,
                outcome => return outcome,
            };
            out_of_memory.set(true);
            let released = (0..MAX_IDLE_RELEASES)
                .take_while(|_| crate::release_least_recent_idle_model())
                .count();
            // Idle denoise sessions sit outside the model caches.
            vram(Part::Onnx).reclaim(device_need);
            tracing::warn!(
                consumer,
                provider = provider.as_str(),
                released,
                reason = %error,
                "onnx inference ran out of device memory; retrying after releasing idle models"
            );
            run(session)
        };
        let mut downgrade_reason = None;
        let permit = &mut self.permit;
        let outcome = run_with_one_cpu_downgrade(
            &mut self.session,
            &mut self.downgrade_attempted,
            |error| {
                allow_cpu_downgrade
                    && provider != "CPU"
                    && !out_of_memory.get()
                    && is_provider_run_failure(error)
            },
            run_retrying_memory,
            |error| {
                on_device.set(false);
                // The failed provider's arena is gone with its session.
                *permit = cpu_permit(&model_path, "CPU");
                downgrade_reason = Some(format!(
                    "{operation} failed on {provider}: {error}; CPU recovery attempted"
                ));
                if let Some(arena_shrinkage) = arena_shrinkage {
                    arena_shrinkage.set(None);
                }
                tracing::warn!(
                    consumer,
                    provider = provider.as_str(),
                    model = %model_path.display(),
                    reason = %error,
                    "onnx inference failed on execution provider; downgrading session to CPU"
                );
                load_cpu_session_with_threads(&model_path, consumer, cpu_threads)
            },
        );

        if self.record_registry && downgrade_reason.is_some() {
            super::runtime::note_provider_downgrade(consumer, downgrade_reason);
        }

        if self.provider != "CPU" {
            self.cpu_threads = cpu_threads;
        }
        if on_device.get()
            && provider == "CUDA"
            && outcome.is_ok()
            && let Some(arena) = self.session.as_ref().and_then(crate::runtime::cuda_arena)
            && record_arena_peak(&model_file, arena.peak)
        {
            redlnx_common::trace_event!(
                "cuda_arena_peak",
                "consumer={} model={} peak_mib={} limit_mib={}",
                consumer,
                model_file.as_str(),
                arena.peak >> 20,
                arena.limit >> 20
            );
        }
        // The next Run loads the session again, on the same provider
        // (`constrain_session_threads`). A Run that ran out of device memory
        // takes its session with it on any provider: on CUDA the next load
        // caps the arena at what the device has free then.
        let ran_out = out_of_memory.get() && outcome.is_err();
        let session_provider = if on_device.get() {
            provider.as_str()
        } else {
            "CPU"
        };
        let held = holds_idle_sessions(session_provider) && session_held(&model_path);
        if ran_out || (self.release_after_run && !held) {
            drop(self.session.take());
            self.permit = None;
        }
        match outcome {
            Err(RunWithFallbackError::Unavailable) => Err(PhotoStyleError::Inference(format!(
                "{operation}: session unavailable after failed CPU recovery"
            ))),
            Ok(RunOutcome { value, downgraded }) => {
                if downgraded {
                    self.record_cpu_downgrade();
                }
                Ok(value)
            }
            // The marker keeps a capability probe from recording the provider
            // as unsupported (`provider_capability::is_memory_exhaustion`).
            Err(RunWithFallbackError::Initial(error)) => Err(PhotoStyleError::Inference(format!(
                "{operation} failed on {}: {error}{}",
                self.provider,
                if out_of_memory.get() {
                    "; device out of memory"
                } else {
                    ""
                }
            ))),
            Err(RunWithFallbackError::Load { initial, load }) => {
                self.record_unavailable("CPU");
                Err(PhotoStyleError::Inference(format!(
                    "{operation} failed on {provider}: {initial}; CPU fallback session failed to load: {load}"
                )))
            }

            Err(RunWithFallbackError::Retry { initial, retry }) => {
                self.record_cpu_downgrade();
                Err(PhotoStyleError::Inference(format!(
                    "{operation} failed on {provider}: {initial}; CPU retry failed: {retry}"
                )))
            }
        }
    }

    fn constrain_session_threads(&mut self) -> Result<()> {
        let limit = crate::cpu_budget::current_cpu_thread_limit()
            .map_or(self.cpu_threads, |limit| {
                (limit / self.pool_size).max(1).min(self.cpu_threads)
            });
        if self.session.is_none() {
            if self
                .failed_recovery_at
                .is_some_and(|failed| failed.elapsed() < crate::model_cache::RETRY_BACKOFF_BASE)
            {
                return Err(PhotoStyleError::Inference(format!(
                    "{} session recovery is backing off",
                    self.consumer
                )));
            }
        } else if self.host_threads <= limit {
            return Ok(());
        }
        // Tighten an existing session once; larger later grants reuse the smaller pool.
        drop(self.session.take());
        self.permit = None;
        self.cpu_threads = limit;
        let provider = self.reload_provider.clone();
        self.permit = cpu_permit(&self.model_path, &provider);
        self.session = Some(
            reload_session_with_threads(&self.model_path, self.consumer, &provider, limit)
                .inspect_err(|_| self.record_unavailable(&provider))?,
        );
        self.host_threads = limit;
        self.failed_recovery_at = None;
        self.gpu_arena_shrinkage = gpu_arena_shrinkage(self.consumer, &provider);
        self.provider = provider;
        if self.record_registry {
            record_provider(self.consumer, &self.provider);
        }
        Ok(())
    }

    fn record_unavailable(&mut self, provider: &str) {
        self.reload_provider = provider.to_string();
        self.provider = "Unavailable".to_string();
        self.gpu_arena_shrinkage = None;
        self.failed_recovery_at = Some(std::time::Instant::now());
        self.permit = None;
        if self.record_registry {
            record_provider(self.consumer, "Unavailable");
        }
    }

    fn record_cpu_downgrade(&mut self) {
        let lost = std::mem::replace(&mut self.provider, "CPU".to_string());
        self.gpu_retry = Some((lost, self.next_gpu_retry()));
        self.reload_provider = "CPU".to_string();
        self.host_threads = self.cpu_threads;
        self.gpu_arena_shrinkage = None;
        record_provider(self.consumer, "CPU");
    }

    fn next_gpu_retry(&mut self) -> Instant {
        let wait = GPU_RETRY_AFTER * (1 << self.gpu_failures.min(6));
        self.gpu_failures += 1;
        Instant::now() + wait
    }

    /// Put a session the CPU took over back on its provider once the wait is
    /// over. The provider's session is built before the CPU one goes, so a
    /// failed build leaves the CPU serving.
    fn retry_gpu(&mut self) {
        let Some((provider, due)) = self.gpu_retry.take() else {
            return;
        };
        if Instant::now() < due {
            self.gpu_retry = Some((provider, due));
            return;
        }
        match load_session_with_threads(
            &self.model_path,
            self.consumer,
            &provider,
            self.host_threads,
        ) {
            Ok(session) => {
                self.session = Some(session);
                self.permit = None;
                self.failed_recovery_at = None;
                self.downgrade_attempted = false;
                self.gpu_arena_shrinkage = gpu_arena_shrinkage(self.consumer, &provider);
                self.reload_provider = provider.clone();
                self.provider = provider;
                if self.record_registry {
                    record_provider(self.consumer, &self.provider);
                    note_provider_downgrade(self.consumer, None);
                }
                tracing::info!(
                    consumer = self.consumer,
                    provider = self.provider.as_str(),
                    "onnx session back on its execution provider after a CPU downgrade"
                );
            }
            Err(error) => {
                tracing::warn!(
                    consumer = self.consumer,
                    provider = provider.as_str(),
                    %error,
                    "execution provider still unavailable; the session stays on CPU"
                );
                self.gpu_retry = Some((provider, self.next_gpu_retry()));
            }
        }
    }
}

/// Whether a session on `provider` may stay loaded between Runs, for a pass
/// that holds it ([`hold_session`]) or a model kept warm, left to
/// `make_device_room` and the reclaimers. Not on DirectML, whose arena keeps
/// what a Run allocated: BiRefNet, matting and HR-matting held 11.9 of 12 GB
/// and the device was lost. Not on memory the GPU shares with the host:
/// General and the hair matting filled a Radeon 780M's carve-out and GTT. Not
/// on the CPU, the fallback, whose arena is host RAM.
pub fn holds_idle_sessions(provider: &str) -> bool {
    !matches!(provider, "DirectML" | "CPU") && !redlnx_common::resource_budget::unified()
}

/// Room for a Run whose `need` passes the user's share of the driver's device
/// budget: the ONNX part's reclaimers let go (the render's caches the screen
/// does not show, then an idle model and the idle denoise sessions), then
/// idle models go while each one lowers the usage. A provider that keeps a
/// released session's memory in its own pool for its next Run (TensorRT-RTX)
/// lowers nothing, which ends the loop. The Run goes ahead either way; running
/// out of memory still retries it once.
fn make_device_room(consumer: &str, need: u64) {
    let excess = || device_excess(need).unwrap_or(0);
    let before = excess();
    if before == 0 {
        return;
    }
    vram(Part::Onnx).reclaim(need);
    let mut left = excess();
    let mut released = 0;
    while left > 0 && released < MAX_IDLE_RELEASES && crate::release_least_recent_idle_model() {
        released += 1;
        let after = excess();
        let lowered = after < left;
        left = after;
        if !lowered {
            break;
        }
    }
    if released > 0 || left < before {
        redlnx_common::trace_event!(
            "device_over_share",
            "consumer={} need_mib={} excess_mib={} left_mib={} released={}",
            consumer,
            need >> 20,
            before >> 20,
            left >> 20,
            released
        );
    }
}

/// Whether a Run failed for lack of memory: its error says so, or ORT logged
/// a failed allocation while it ran (`logs` is the count before the Run).
fn ran_out_of_memory(error: &ort::Error, logs: u64) -> bool {
    crate::provider_capability::is_memory_exhaustion(error.message())
        || memory_exhaustion_logs() != logs
}

/// The RAM ONNX part's permit for a CPU arena that grows by gigabytes on the
/// first Run and stays (BiRefNet), or none.
fn cpu_permit(model_path: &Path, provider: &str) -> Option<Permit> {
    let bytes = need::model_cpu(model_path);
    (provider == "CPU" && bytes > 0)
        .then(|| ram(Part::Onnx).acquire(bytes, || false))
        .flatten()
}
fn gpu_arena_shrinkage(consumer: &str, provider: &str) -> Option<&'static str> {
    matches!(
        consumer,
        "mask_birefnet" | "mask_matting" | "mask_zim_encoder"
    )
    .then_some(provider)
    .and_then(|provider| match provider {
        // These EPs use ORT's arena-based GPU allocator. Shrinking at
        // each Run seam prevents two large BiRefNet sessions from
        // retaining both peak activation arenas simultaneously.
        "CUDA" | "ROCm" | "MIGraphX" => Some("gpu:0"),
        _ => None,
    })
}

#[doc(hidden)]
pub trait PreferredSession: Sized {
    fn with_cpu_budget(self, _threads: usize, _pool_size: usize, _host_threads: usize) -> Self {
        self
    }

    fn from_preferred_session(
        session: Session,
        model_path: &Path,
        consumer: &'static str,
        provider: &str,
        allow_cpu_downgrade: bool,
    ) -> Self;
}

impl PreferredSession for InferenceSession {
    fn with_cpu_budget(mut self, threads: usize, pool_size: usize, host_threads: usize) -> Self {
        self.cpu_threads = threads.max(1);
        self.pool_size = pool_size.max(1);
        self.host_threads = host_threads.max(1);
        self
    }

    fn from_preferred_session(
        session: Session,
        model_path: &Path,
        consumer: &'static str,
        provider: &str,
        allow_cpu_downgrade: bool,
    ) -> Self {
        Self::new(session, model_path, consumer, provider, allow_cpu_downgrade)
    }
}

impl PreferredSession for Session {
    fn from_preferred_session(
        session: Session,
        _model_path: &Path,
        _consumer: &'static str,
        _provider: &str,
        _allow_cpu_downgrade: bool,
    ) -> Self {
        session
    }
}

struct RunOutcome<T> {
    value: T,
    downgraded: bool,
}

#[derive(Debug)]
enum RunWithFallbackError<RunError, LoadError> {
    Unavailable,
    Initial(RunError),
    Load { initial: RunError, load: LoadError },
    Retry { initial: RunError, retry: RunError },
}

fn run_with_one_cpu_downgrade<S, T, RunError, LoadError>(
    session: &mut Option<S>,
    downgrade_attempted: &mut bool,
    should_downgrade: impl Fn(&RunError) -> bool,
    mut run: impl FnMut(&mut S) -> std::result::Result<T, RunError>,
    load_cpu: impl FnOnce(&RunError) -> std::result::Result<S, LoadError>,
) -> std::result::Result<RunOutcome<T>, RunWithFallbackError<RunError, LoadError>> {
    let active = session.as_mut().ok_or(RunWithFallbackError::Unavailable)?;
    let initial = match run(active) {
        Ok(value) => {
            return Ok(RunOutcome {
                value,
                downgraded: false,
            });
        }
        Err(error) => error,
    };
    if *downgrade_attempted || !should_downgrade(&initial) {
        return Err(RunWithFallbackError::Initial(initial));
    }

    *downgrade_attempted = true;
    drop(session.take());
    let mut cpu_session = match load_cpu(&initial) {
        Ok(session) => session,
        Err(load) => return Err(RunWithFallbackError::Load { initial, load }),
    };
    let retry = run(&mut cpu_session);
    *session = Some(cpu_session);
    match retry {
        Ok(value) => Ok(RunOutcome {
            value,
            downgraded: true,
        }),
        Err(retry) => Err(RunWithFallbackError::Retry { initial, retry }),
    }
}

/// A Run's output, refused as the provider's failure when a value is not finite:
/// some GPU drivers end the Run without an error and return NaN.
pub(crate) fn finite_output(values: &[f32]) -> ort::Result<&[f32]> {
    if values.iter().all(|value| value.is_finite()) {
        return Ok(values);
    }
    Err(ort::Error::new_with_code(
        ErrorCode::ExecutionProviderFailure,
        "the execution provider returned values that are not finite",
    ))
}

pub fn is_provider_run_failure(error: &ort::Error) -> bool {
    is_provider_run_failure_parts(error.code(), error.message())
}

fn is_provider_run_failure_parts(code: ErrorCode, message: &str) -> bool {
    if matches!(
        code,
        ErrorCode::ExecutionProviderFailure | ErrorCode::EngineError | ErrorCode::RuntimeException
    ) {
        return true;
    }
    let message = message.to_ascii_lowercase();
    [
        "execution provider",
        "webgpu",
        "dawn",
        "storage buffers in shader",
        "cuda",
        "cudnn",
        "cublas",
        "rocm",
        "migraphx",
        "directml",
        "dml",
        "coreml",
    ]
    .iter()
    .any(|marker| message.contains(marker))
}

#[cfg(test)]
#[path = "inference_session_tests.rs"]
mod tests;
