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

//! Process-wide load cache for the ONNX-backed models: one session per model
//! identity, concurrent callers share a single load.
//!
//! A failed load is retried, never kept for the lifetime of the process. An
//! ONNX session init fails on contended VRAM or a flickering driver, and a
//! permanent failure record turns one transient fault into a dead model.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::{Duration, Instant};

use tracing::warn;

// Retry spacing after a failed load, doubling per attempt. Errors arrive as
// opaque strings: classifying them by substring would turn a transient fault
// into a permanent one when a provider rewords its message.
pub(crate) const RETRY_BACKOFF_BASE: Duration = Duration::from_secs(1);
const RETRY_BACKOFF_MAX: Duration = Duration::from_secs(60);

pub struct CachedModel<T> {
    pub model: Arc<T>,
    pub cached: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelLoadStatus {
    NotStarted,
    Loading,
    Loaded { in_use: bool },
    Failed(String),
}

pub struct ModelLoadCache<T> {
    slot: Arc<LoadSlot<T>>,
}

pub struct LoadSlot<T> {
    state: Mutex<ModelLoadState<T>>,
    /// The device epoch the loaded session was opened under
    /// (`resource_budget::device_epoch`): an older one lives on a lost
    /// device and is opened again before its next use.
    loaded_epoch: std::sync::atomic::AtomicU64,
    ready: Condvar,
    on_release: Option<fn()>,
    /// When a caller last took the session: the reclaimer drops the least
    /// recently used idle session first.
    last_used: Mutex<Instant>,
    /// Its owner keeps the session through the idle and memory-pressure
    /// releases ([`ModelLoadCache::keep_resident`]).
    kept: AtomicBool,
}

impl<T> std::ops::Deref for ModelLoadCache<T> {
    type Target = LoadSlot<T>;

    fn deref(&self) -> &LoadSlot<T> {
        &self.slot
    }
}

/// Family of caches that need no protection from each other's reclaim.
pub const OTHER_MODEL_FAMILY: &str = "other";
/// The library's search text tower: it stays warm while the user is in the
/// library and goes only when the app is left alone.
pub const SEARCH_MODEL_FAMILY: &str = "search";

trait IdleRelease: Send + Sync {
    fn release_if_idle(&self) -> bool;
    /// When the loaded session was last taken, `None` unless it is loaded
    /// and no caller holds it.
    fn idle_since(&self) -> Option<Instant>;
}

type StateGuard<'a, T> = std::sync::MutexGuard<'a, ModelLoadState<T>>;

impl<T> LoadSlot<T> {
    /// The state for a release, unless its owner keeps the session or another
    /// thread holds it. A memory waiter reclaims from inside a Run that holds
    /// its own model's locks, and a slot holder may wait on such a lock, so
    /// waiting here deadlocks (a provider status read against a ZIM decode hung
    /// every later mask job). A held slot is in use: the reclaimer skips it.
    fn try_state(&self) -> Option<StateGuard<'_, T>> {
        if self.kept.load(Ordering::Acquire) {
            return None;
        }
        match self.state.try_lock() {
            Ok(state) => Some(state),
            Err(std::sync::TryLockError::Poisoned(error)) => Some(error.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) => None,
        }
    }

    fn release_held(&self, mut state: StateGuard<'_, T>) -> bool {
        if !matches!(&*state, ModelLoadState::Loaded(model) if Arc::strong_count(model) == 1) {
            return false;
        }
        *state = ModelLoadState::NotStarted;
        drop(state);
        if let Some(on_release) = self.on_release {
            on_release();
        }
        true
    }
}

impl<T: Send + Sync> IdleRelease for LoadSlot<T> {
    fn idle_since(&self) -> Option<Instant> {
        let state = self.try_state()?;
        matches!(&*state, ModelLoadState::Loaded(model) if Arc::strong_count(model) == 1).then(
            || {
                *self
                    .last_used
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
            },
        )
    }

    fn release_if_idle(&self) -> bool {
        self.try_state()
            .is_some_and(|state| self.release_held(state))
    }
}

/// Every live cache registers here, so memory admission can reclaim idle
/// sessions without a hand-kept list of model families.
static RESIDENT_CACHES: Mutex<Vec<(Weak<dyn IdleRelease>, &'static str)>> = Mutex::new(Vec::new());

/// Release the idle cached session taken least recently. A session an
/// inference caller still holds is never released. A memory waiter asks again
/// while it waits, so sessions go one at a time and only as long as the wait
/// lasts: the photo after the next keeps the models it shares with this one.
pub fn release_least_recent_idle_model() -> bool {
    let Some((since, cache, family)) = resident_caches(&[])
        .into_iter()
        .filter_map(|(cache, family)| cache.idle_since().map(|since| (since, cache, family)))
        .min_by_key(|(since, ..)| *since)
    else {
        return false;
    };
    let released = cache.release_if_idle();
    if released {
        redlnx_common::trace_event!(
            "idle_model_released",
            "family={} idle_ms={}",
            family,
            since.elapsed().as_millis() as u64
        );
    }
    released
}

/// Release every idle cached session outside the `keep` families; returns how
/// many went. A session an inference caller still holds stays.
pub fn release_idle_models(keep: &[&str]) -> usize {
    resident_caches(keep)
        .iter()
        .filter(|(cache, _)| cache.release_if_idle())
        .count()
}

fn resident_caches(keep: &[&str]) -> Vec<(Arc<dyn IdleRelease>, &'static str)> {
    let mut registered = RESIDENT_CACHES
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    registered.retain(|(cache, _)| cache.strong_count() > 0);
    registered
        .iter()
        .filter(|(_, family)| !keep.contains(family))
        .filter_map(|(cache, family)| cache.upgrade().map(|cache| (cache, *family)))
        .collect()
}

enum ModelLoadState<T> {
    NotStarted,
    InFlight,
    Loaded(Arc<T>),
    Failed(FailedLoad),
}

struct FailedLoad {
    error: String,
    attempts: u32,
    last_attempt: Instant,
    reported: bool,
}

impl<T: Send + Sync + 'static> ModelLoadCache<T> {
    pub fn new() -> Self {
        Self::in_family(OTHER_MODEL_FAMILY, None)
    }

    /// A cache reclaimed with its `family`; `on_release` runs after an idle
    /// session is dropped (for example to withdraw a published provider).
    pub fn in_family(family: &'static str, on_release: Option<fn()>) -> Self {
        let slot = Arc::new(LoadSlot {
            state: Mutex::new(ModelLoadState::NotStarted),
            loaded_epoch: std::sync::atomic::AtomicU64::new(0),
            ready: Condvar::new(),
            on_release,
            last_used: Mutex::new(Instant::now()),
            kept: AtomicBool::new(false),
        });
        let registered: Arc<dyn IdleRelease> = slot.clone();
        let mut caches = RESIDENT_CACHES
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        caches.retain(|(cache, _)| cache.strong_count() > 0);
        caches.push((Arc::downgrade(&registered), family));
        drop(caches);
        Self { slot }
    }
}

impl<T> ModelLoadCache<T> {
    pub fn is_loaded(&self) -> bool {
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        matches!(&*state, ModelLoadState::Loaded(_))
    }

    pub fn status(&self) -> ModelLoadStatus {
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        match &*state {
            ModelLoadState::NotStarted => ModelLoadStatus::NotStarted,
            ModelLoadState::InFlight => ModelLoadStatus::Loading,
            ModelLoadState::Loaded(model) => ModelLoadStatus::Loaded {
                in_use: Arc::strong_count(model) > 1,
            },
            ModelLoadState::Failed(failed) => ModelLoadStatus::Failed(failed.error.clone()),
        }
    }

    /// Inspect residency without loading or cloning the session. The callback
    /// holds the cache lock and must not re-enter it or run inference.
    pub fn with_loaded<R>(&self, read: impl FnOnce(&T, bool) -> R) -> Option<R> {
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        match &*state {
            ModelLoadState::Loaded(model) => Some(read(model, Arc::strong_count(model) > 1)),
            _ => None,
        }
    }

    /// The loaded session, without loading it or waiting for a load in flight.
    /// Taking it counts as a use for the reclaimer.
    pub fn loaded(&self) -> Option<Arc<T>> {
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        let ModelLoadState::Loaded(model) = &*state else {
            return None;
        };
        *self
            .last_used
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Instant::now();
        Some(model.clone())
    }

    /// Keep the session through the idle and memory-pressure releases, or
    /// return it to them. A kept session still goes with [`Self::clear_if_idle`].
    pub fn keep_resident(&self, kept: bool) {
        self.kept.store(kept, Ordering::Release);
    }

    /// Release the cache's session only when no inference caller still owns it.
    pub fn clear_if_idle(&self) -> bool
    where
        T: Send + Sync,
    {
        self.slot
            .release_held(self.state.lock().unwrap_or_else(|error| error.into_inner()))
    }

    pub fn get_or_load<F>(&self, loader: F) -> Result<CachedModel<T>, String>
    where
        F: FnOnce() -> Result<T, String>,
    {
        self.get_or_load_with_backoff(RETRY_BACKOFF_BASE, loader)
    }

    fn get_or_load_with_backoff<F>(
        &self,
        backoff_base: Duration,
        loader: F,
    ) -> Result<CachedModel<T>, String>
    where
        F: FnOnce() -> Result<T, String>,
    {
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        let attempts = loop {
            match &mut *state {
                ModelLoadState::NotStarted => {
                    *state = ModelLoadState::InFlight;
                    break 0;
                }
                ModelLoadState::InFlight => {
                    state = self
                        .ready
                        .wait(state)
                        .unwrap_or_else(|error| error.into_inner());
                }
                ModelLoadState::Loaded(_)
                    if self.loaded_epoch.load(std::sync::atomic::Ordering::Acquire)
                        != redlnx_common::resource_budget::device_epoch() =>
                {
                    // A caller still running the old session keeps it alive
                    // until its run ends.
                    *state = ModelLoadState::InFlight;
                    break 0;
                }
                ModelLoadState::Loaded(model) => {
                    *self
                        .last_used
                        .lock()
                        .unwrap_or_else(|error| error.into_inner()) = Instant::now();
                    return Ok(CachedModel {
                        model: model.clone(),
                        cached: true,
                    });
                }
                ModelLoadState::Failed(failed) => {
                    if failed.last_attempt.elapsed() >= retry_delay(backoff_base, failed.attempts) {
                        let attempts = failed.attempts;
                        *state = ModelLoadState::InFlight;
                        break attempts;
                    }
                    let error = failed.error.clone();
                    let attempts = failed.attempts;
                    // Under backoff the loader is not re-entered: this log is the cached error's only line.
                    let first_report = !failed.reported;
                    failed.reported = true;
                    drop(state);
                    let model = std::any::type_name::<T>();
                    if first_report {
                        warn!(model, attempts, %error, "serving cached model load failure");
                    } else {
                        redlnx_common::trace_event!(
                            "model_load_cached",
                            "model={} attempts={} error={}",
                            model,
                            attempts,
                            redlnx_common::trace::quoted(&error.to_string())
                        );
                    }
                    return Err(error);
                }
            }
        };
        drop(state);
        let epoch = redlnx_common::resource_budget::device_epoch();

        // Restore admission before propagating a panic; waiters cannot repair InFlight.
        let result = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(loader)) {
            Ok(result) => result.map(Arc::new),
            Err(panic) => {
                *self.state.lock().unwrap_or_else(|error| error.into_inner()) =
                    ModelLoadState::NotStarted;
                self.ready.notify_all();
                std::panic::resume_unwind(panic);
            }
        };
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        match result {
            Ok(model) => {
                *self
                    .last_used
                    .lock()
                    .unwrap_or_else(|error| error.into_inner()) = Instant::now();
                *state = ModelLoadState::Loaded(model.clone());
                self.loaded_epoch
                    .store(epoch, std::sync::atomic::Ordering::Release);
                self.ready.notify_all();
                Ok(CachedModel {
                    model,
                    cached: false,
                })
            }
            Err(error) => {
                *state = ModelLoadState::Failed(FailedLoad {
                    error: error.clone(),
                    attempts: attempts.saturating_add(1),
                    last_attempt: Instant::now(),
                    reported: false,
                });
                self.ready.notify_all();
                Err(error)
            }
        }
    }
}

fn retry_delay(base: Duration, attempts: u32) -> Duration {
    let factor = 1u32
        .checked_shl(attempts.saturating_sub(1))
        .unwrap_or(u32::MAX);
    base.saturating_mul(factor).min(RETRY_BACKOFF_MAX)
}

impl<T: Send + Sync + 'static> Default for ModelLoadCache<T> {
    fn default() -> Self {
        Self::new()
    }
}

/// A [`ModelLoadCache`] per resolved model identity.
///
/// Model selectors may change while the process lives; a single
/// `ModelLoadCache<T>` would keep serving the first session. Only the current
/// identity is retained, so switching models does not accumulate sessions.
pub struct KeyedModelLoadCache<K, T> {
    current: Mutex<Option<(K, Arc<ModelLoadCache<T>>)>>,
    family: &'static str,
    on_release: Option<fn()>,
}

impl<K, T> KeyedModelLoadCache<K, T>
where
    K: Eq,
{
    pub fn new() -> Self {
        Self::in_family(OTHER_MODEL_FAMILY, None)
    }

    pub fn in_family(family: &'static str, on_release: Option<fn()>) -> Self {
        Self {
            current: Mutex::new(None),
            family,
            on_release,
        }
    }

    pub fn is_loaded_for(&self, key: &K) -> bool {
        let current = self
            .current
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        current
            .as_ref()
            .is_some_and(|(current_key, cache)| current_key == key && cache.is_loaded())
    }

    pub fn status_for(&self, key: &K) -> ModelLoadStatus {
        let current = self
            .current
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        current
            .as_ref()
            .filter(|(current_key, _)| current_key == key)
            .map_or(ModelLoadStatus::NotStarted, |(_, cache)| cache.status())
    }

    pub fn with_loaded<R>(&self, read: impl FnOnce(&T, bool) -> R) -> Option<R> {
        let current = self
            .current
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        current
            .as_ref()
            .and_then(|(_, cache)| cache.with_loaded(read))
    }

    pub fn clear_if_idle(&self) -> bool
    where
        T: Send + Sync,
    {
        let current = self
            .current
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        current
            .as_ref()
            .is_some_and(|(_, cache)| cache.clear_if_idle())
    }

    pub fn get_or_load<F>(&self, key: K, loader: F) -> Result<CachedModel<T>, String>
    where
        F: FnOnce() -> Result<T, String>,
        T: Send + Sync + 'static,
    {
        let cache = {
            let mut current = self
                .current
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            if let Some((current_key, cache)) = current.as_ref()
                && current_key == &key
            {
                cache.clone()
            } else {
                let cache = Arc::new(ModelLoadCache::in_family(self.family, self.on_release));
                *current = Some((key, cache.clone()));
                cache
            }
        };
        cache.get_or_load(loader)
    }
}

impl<K, T> Default for KeyedModelLoadCache<K, T>
where
    K: Eq,
{
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "model_cache_tests.rs"]
mod tests;
