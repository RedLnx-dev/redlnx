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

// SPDX-License-Identifier: AGPL-3.0-only
//
// Shared ONNX session policy for both RawNIND variants. Provider selection,
// negative capability, CPU pinning, and explicit-device refusal belong here;
// tensor geometry and image math remain in each model engine.

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use crate::nr_execution::{NrExecutionPlan, NrProvider};

const CAPABILITY_PROBE_TIMEOUT: Duration = Duration::from_secs(30);

struct CachedSession<S> {
    key: String,
    session: S,
}

type IdleSlot<S> = Mutex<Option<CachedSession<S>>>;

pub(crate) struct PolicyCache<S> {
    cached: Option<CachedSession<S>>,
    cpu_threads: Option<usize>,
    /// The session between two runs, outside the caller's lock, so that
    /// [`release_idle_sessions`] can drop it while no run uses it.
    idle: Arc<IdleSlot<S>>,
}

impl<S> Default for PolicyCache<S> {
    fn default() -> Self {
        Self {
            cached: None,
            cpu_threads: None,
            idle: Arc::default(),
        }
    }
}

/// An accelerated session holds its arena's share of the device ONNX part
/// from its load until it is parked, and again for each Run after; a CPU
/// session holds none.
pub(crate) struct NrSession {
    session: ort::session::Session,
    _permit: Option<redlnx_common::resource_budget::Permit>,
}

static IDLE_SESSIONS: Mutex<Vec<Weak<IdleSlot<NrSession>>>> = Mutex::new(Vec::new());

fn resume_idle(cache: &mut ProviderSessionCache) {
    if cache.cached.is_none() {
        cache.cached = cache
            .idle
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
    }
}

fn park_idle(cache: &mut ProviderSessionCache) {
    static RECLAIMER: std::sync::Once = std::sync::Once::new();
    RECLAIMER.call_once(|| {
        redlnx_common::resource_budget::vram(redlnx_common::resource_budget::Part::Onnx)
            .register_reclaimer(release_idle_sessions);
    });
    {
        let mut registry = IDLE_SESSIONS.lock().unwrap_or_else(PoisonError::into_inner);
        registry.retain(|slot| slot.strong_count() > 0);
        if !registry
            .iter()
            .any(|slot| std::ptr::eq(slot.as_ptr(), Arc::as_ptr(&cache.idle)))
        {
            registry.push(Arc::downgrade(&cache.idle));
        }
    }
    // The part counts Runs, not the sessions that stay loaded: a parked
    // session returns its Run's share, so another model's admission does not
    // wait on it nor drop it, and the next photo reuses it. Idle on
    // TensorRT-RTX, TreeNet keeps 34 MiB of device memory more than a dropped
    // session, whose provider pool (371 MiB) stays in the process either way
    // (nvidia-smi over load, three Runs and drop, twice, RTX 4070).
    if let Some(cached) = cache.cached.as_mut() {
        cached.session._permit = None;
    }
    *cache.idle.lock().unwrap_or_else(PoisonError::into_inner) = cache.cached.take();
}

/// Drop every accelerated session no run is using, for another model waiting
/// on the device ONNX part. Its execution provider keeps a device arena
/// (CUDA's grows to the declared limit and never shrinks on its own); the next
/// run reloads it.
fn release_idle_sessions(_need: u64) {
    let slots: Vec<_> = IDLE_SESSIONS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .filter_map(Weak::upgrade)
        .collect();
    let cpu_suffix = cache_key("", "CPU");
    for slot in slots {
        let mut idle = slot.lock().unwrap_or_else(PoisonError::into_inner);
        if idle
            .as_ref()
            .is_some_and(|cached| !cached.key.ends_with(&cpu_suffix))
        {
            drop(idle.take());
            redlnx_common::trace_event!(
                "denoise_session_idle",
                "msg=\"idle accelerated denoise session released for device memory\""
            );
        }
    }
}

impl<S> PolicyCache<S> {
    fn constrain_cpu_threads(&mut self, granted: usize) -> usize {
        let threads = self.cpu_threads.unwrap_or(granted).min(granted).max(1);
        if self.cpu_threads.is_some_and(|previous| threads < previous) {
            drop(self.cached.take());
        }
        self.cpu_threads = Some(threads);
        threads
    }
}

pub(crate) type ProviderSessionCache = PolicyCache<NrSession>;

#[derive(Debug)]
pub(crate) enum RunError {
    Provider(String),
    Other(String),
}

impl std::fmt::Display for RunError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Provider(message) | Self::Other(message) => formatter.write_str(message),
        }
    }
}

#[derive(Debug)]
pub(crate) struct ProviderRun<T> {
    pub output: T,
    pub provider: String,
    pub reused: bool,
    pub load_ms: f64,
}

#[derive(Clone, Copy)]
pub(crate) struct CapabilityShape {
    pub height: usize,
    pub width: usize,
}

pub(crate) fn classify_run_error(context: &str, error: ort::Error) -> RunError {
    let message = format!("{context}: {error}");
    if redlnx_ml::is_provider_run_failure(&error) {
        RunError::Provider(message)
    } else {
        RunError::Other(message)
    }
}

/// Idempotent runtime bridge used by in-process linear and Bayer sessions.
pub(crate) fn ensure_runtime_initialized(plan: &NrExecutionPlan) -> Result<(), String> {
    let dylib = plan.runtime.dylib_path.as_deref();
    // Inference startup is serialized by the per-model session cache.
    if let Some(parent) = dylib.and_then(Path::parent) {
        redlnx_ml::prepend_path_dir(parent);
    }
    redlnx_ml::initialize_onnxruntime(dylib).map_err(|error| error.to_string())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn run_with_policy<T: Send>(
    cache: &mut ProviderSessionCache,
    cache_base: &str,
    plan: &NrExecutionPlan,
    model_path: &Path,
    _model_sha256: &str,
    consumer: &'static str,
    shape: CapabilityShape,
    run: impl FnMut(&mut ort::session::Session, Option<Duration>) -> Result<T, RunError> + Send,
) -> Result<ProviderRun<T>, String> {
    resume_idle(cache);
    let threads = cache.constrain_cpu_threads(
        redlnx_ml::current_cpu_thread_limit().unwrap_or_else(redlnx_ml::physical_cpu_threads),
    );
    let running = &mut *cache;
    // The sensor denoiser's device stages run on this thread for the caller's
    // memory job.
    let job = redlnx_common::resource_budget::Job::current();
    let outcome: Result<ProviderRun<T>, String> = std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name(format!("{consumer}-inference"))
            .stack_size(redlnx_ml::ONNX_INFERENCE_STACK_BYTES)
            .spawn_scoped(scope, move || {
                redlnx_common::resource_budget::carried(job, || {
                    redlnx_ml::with_onnx_numeric_locale(|| {
                        redlnx_ml::with_cpu_thread_limit(threads, || {
                            run_with_policy_on_inference_stack(
                                running, cache_base, plan, model_path, consumer, shape, run,
                            )
                        })
                    })
                    .map_err(|error| format!("set ONNX thread numeric locale: {error}"))?
                })
            })
            .map_err(|error| format!("spawn {consumer} inference thread: {error}"))?
            .join()
            .map_err(|_| format!("{consumer} inference thread panicked"))?
    });
    park_idle(cache);
    outcome
}

#[allow(clippy::too_many_arguments)]
fn run_with_policy_on_inference_stack<T>(
    cache: &mut ProviderSessionCache,
    cache_base: &str,
    plan: &NrExecutionPlan,
    model_path: &Path,
    consumer: &'static str,
    shape: CapabilityShape,
    mut run: impl FnMut(&mut ort::session::Session, Option<Duration>) -> Result<T, RunError>,
) -> Result<ProviderRun<T>, String> {
    let requested = if plan.device_policy
        == crate::nr_execution::DevicePolicy::Explicit(NrProvider::NcnnVulkan)
    {
        "auto"
    } else {
        plan.device_policy.wire_name()
    };
    run_with_injected_policy(
        cache,
        &format!("{cache_base}\0{}", plan.identity()),
        requested,
        plan.provider_labels(),
        |_| None,
        |provider, reason| {
            tracing::warn!(
                target: "redlnx_render::ai_denoise_provider",
                provider,
                requested_device = requested,
                tile_height = shape.height,
                tile_width = shape.width,
                error = %reason,
                "denoise provider attempt failed; failure is session-local"
            )
        },
        |provider| {
            if provider == "CPU" {
                return redlnx_ml::load_cpu_session_pinned(model_path, consumer, 1)
                    .map(|(session, _)| NrSession {
                        session,
                        _permit: None,
                    })
                    .map_err(|error| error.to_string());
            }
            use redlnx_common::resource_budget::{Part, need, vram};
            let permit = vram(Part::Onnx).acquire(need::model_device(model_path), || false);
            redlnx_ml::load_accelerated_session(model_path, consumer, provider)
                .map(|session| NrSession {
                    session,
                    _permit: permit,
                })
                .map_err(|error| error.to_string())
        },
        |provider, session, timeout| {
            // A session parked between photos holds no part: its Run waits for
            // the peak as its load did (`park_idle`).
            let _run = (provider != "CPU" && session._permit.is_none())
                .then(|| {
                    use redlnx_common::resource_budget::{Part, need, vram};
                    vram(Part::Onnx).acquire(need::model_device(model_path), || false)
                })
                .flatten();
            run(&mut session.session, timeout)
        },
    )
}

#[allow(clippy::too_many_arguments)]
fn run_with_injected_policy<S, T>(
    cache: &mut PolicyCache<S>,
    cache_base: &str,
    requested: &str,
    candidates: Vec<String>,
    mut _unsupported_reason: impl FnMut(&str) -> Option<String>,
    mut remember_failure: impl FnMut(&str, String),
    mut load: impl FnMut(&str) -> Result<S, String>,
    mut run: impl FnMut(&str, &mut S, Option<Duration>) -> Result<T, RunError>,
) -> Result<ProviderRun<T>, String> {
    let auto = requested == "auto";
    if candidates.is_empty() {
        return Err(format!(
            "provider unavailable for explicit NR device policy '{requested}'"
        ));
    }

    let mut failures = Vec::new();
    let mut attempted = HashSet::new();
    let cached_provider = cache.cached.as_ref().and_then(|cached| {
        candidates
            .iter()
            .find(|provider| cached.key == cache_key(cache_base, provider))
            .cloned()
    });

    if let Some(provider) = cached_provider {
        if cache.cached.is_some() {
            attempted.insert(provider.clone());
            let run_started = std::time::Instant::now();
            let result = run(
                &provider,
                &mut cache
                    .cached
                    .as_mut()
                    .expect("cached provider checked above")
                    .session,
                None,
            );
            match result {
                Ok(output) => {
                    return Ok(ProviderRun {
                        output,
                        provider,
                        reused: true,
                        load_ms: 0.0,
                    });
                }
                Err(RunError::Provider(reason)) if provider != "CPU" => {
                    remember_failure(
                        &provider,
                        format!(
                            "class=run duration_ms={} error={reason}",
                            run_started.elapsed().as_millis()
                        ),
                    );
                    failures.push(format!("{provider} cached run: {reason}"));
                    cache.cached.take();
                    if !auto {
                        return Err(failures.join(" | "));
                    }
                }
                Err(RunError::Provider(reason)) => {
                    remember_failure(
                        &provider,
                        format!(
                            "class=run duration_ms={} error={reason}",
                            run_started.elapsed().as_millis()
                        ),
                    );
                    return Err(format!("CPU run: {reason}"));
                }
                Err(RunError::Other(reason)) => return Err(reason),
            }
        }
    } else {
        cache.cached.take();
    }

    for provider in candidates {
        if attempted.contains(&provider) {
            continue;
        }
        let load_started = std::time::Instant::now();
        let mut session = match load(&provider) {
            Ok(session) => session,
            Err(error) => {
                remember_failure(
                    &provider,
                    format!(
                        "class=load duration_ms={} error={error}",
                        load_started.elapsed().as_millis()
                    ),
                );
                failures.push(format!("{provider} load: {error}"));
                if !auto {
                    return Err(failures.join(" | "));
                }
                continue;
            }
        };
        let load_ms = load_started.elapsed().as_secs_f64() * 1e3;
        let timeout = (provider != "CPU" && provider_needs_probe_timeout(&provider))
            .then_some(CAPABILITY_PROBE_TIMEOUT);
        let run_started = std::time::Instant::now();
        match run(&provider, &mut session, timeout) {
            Ok(output) => {
                // A CPU reached only after an accelerated failure is not
                // cached: it would suppress the preferred EP for the rest of
                // the process. A direct CPU policy still caches.
                if provider == "CPU" && !failures.is_empty() {
                    cache.cached = None;
                } else {
                    cache.cached = Some(CachedSession {
                        key: cache_key(cache_base, &provider),
                        session,
                    });
                }
                return Ok(ProviderRun {
                    output,
                    provider,
                    reused: false,
                    load_ms,
                });
            }
            Err(RunError::Provider(reason)) if provider != "CPU" => {
                remember_failure(
                    &provider,
                    format!(
                        "class=run duration_ms={} error={reason}",
                        run_started.elapsed().as_millis()
                    ),
                );
                failures.push(format!("{provider} run: {reason}"));
                if !auto {
                    return Err(failures.join(" | "));
                }
            }
            Err(RunError::Provider(reason)) => {
                remember_failure(
                    &provider,
                    format!(
                        "class=run duration_ms={} error={reason}",
                        run_started.elapsed().as_millis()
                    ),
                );
                failures.push(format!("CPU run: {reason}"));
            }
            Err(RunError::Other(reason)) => return Err(reason),
        }
    }

    Err(format!(
        "AI denoise exhausted provider policy for device='{requested}': {}",
        failures.join(" | ")
    ))
}

fn cache_key(base: &str, provider: &str) -> String {
    format!("{base}\0provider={provider}")
}

fn provider_needs_probe_timeout(provider: &str) -> bool {
    !matches!(provider, "CUDA" | "DirectML" | "CoreML")
}

#[cfg(test)]
#[path = "ai_denoise_provider_tests.rs"]
mod tests;
