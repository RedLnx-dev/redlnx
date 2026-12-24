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
// Lazy-initialized GPU context: adapter, device and queue are created on first
// request and cached; a failed init (no adapter, missing system libraries) is
// cached too, and every later call takes the CPU path. A device the driver
// loses is replaced at the next request: a new context opens, the generation
// moves on, every device-keyed cache ([`DeviceCell`]) rebuilds and every
// parked allocation ([`ResidentSlot`]) is emptied. The CPU path takes over
// only when no new context opens.
//
// wgpu's default uncaptured-error handler panics, so the device gets its own.
// Error scopes (every spatial allocation, see spatial::plumbing) are the
// primary defence; the handler covers paths outside a scope.

use std::ops::Deref;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{
    Arc, Mutex, MutexGuard, OnceLock, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard, Weak,
};

use wgpu::{
    Adapter, BackendOptions, Backends, Device, DeviceDescriptor, Dx12BackendOptions, Dx12Compiler,
    Features, Instance, InstanceDescriptor, Limits, Queue, RequestAdapterOptions,
};

pub struct GpuContext {
    pub device: Arc<Device>,
    pub queue: Arc<Queue>,
    /// The enumeration this context came from. A wgpu surface (the manual-edit
    /// presenter) must be created from this instance and adapter: a second
    /// Instance/Adapter cannot use the resident frames and duplicates warmup
    /// and memory.
    pub instance: Arc<Instance>,
    pub adapter: Arc<Adapter>,
    pub backend: String,
    pub adapter_name: String,
    /// What the adapter reported, so nothing downstream enumerates again.
    /// Identify the GPU by `vendor` (PCI-SIG id, stable across OS and UI
    /// language), never by the adapter name.
    pub adapter_info: wgpu::AdapterInfo,
    pub limits: Limits,
    /// Which context this is: the device-keyed caches build for it.
    pub(crate) generation: u64,
}

/// The first context request ran; [`CONTEXT`] holds what it opened.
static GPU_CONTEXT: OnceLock<()> = OnceLock::new();
/// The open context. A replaced one stays allocated: a lease taken before the
/// replacement still reads it, and its work fails on the lost device.
static CONTEXT: RwLock<Option<&'static GpuContext>> = RwLock::new(None);
/// Which context the device-keyed caches were built for.
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// The driver reported the open device lost.
static LOST: AtomicBool = AtomicBool::new(false);
/// Contexts opened after a loss: a driver that keeps resetting the device
/// ends on the CPU path instead of in a loop.
static REOPENED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
const MAX_REOPENED: u32 = 3;
/// A lost device that no new context replaced: the render stays on the CPU
/// path until the process restarts ([`on_cpu_until_restart`]).
static GAVE_UP: AtomicBool = AtomicBool::new(false);
/// What runs once a new context replaced a lost one ([`on_recovered`]).
static RECOVERED: Mutex<Vec<fn()>> = Mutex::new(Vec::new());
/// The backends pinned before the context opens ([`pin_backends`]); unset,
/// the primary ones.
static PINNED_BACKENDS: OnceLock<Backends> = OnceLock::new();
/// What the first open asks before it touches a driver ([`set_open_gate`]).
static OPEN_GATE: OnceLock<fn() -> bool> = OnceLock::new();
static GPU_ACCESS: RwLock<()> = RwLock::new(());
static EXTERNAL_COMPUTE_PAUSED: AtomicBool = AtomicBool::new(false);
static RESIDENT_SLOTS: Mutex<Vec<Weak<dyn Evictable>>> = Mutex::new(Vec::new());

/// Read lease held for the complete lifetime of one wgpu render pass.
/// An external-compute pause waits for existing passes to finish and prevents
/// new ones from reserving device memory until its guard is dropped.
pub struct GpuLease {
    context: &'static GpuContext,
    _access: RwLockReadGuard<'static, ()>,
}

impl Deref for GpuLease {
    type Target = GpuContext;

    fn deref(&self) -> &Self::Target {
        self.context
    }
}

pub struct ExternalComputePause {
    _access: RwLockWriteGuard<'static, ()>,
}

impl Drop for ExternalComputePause {
    fn drop(&mut self) {
        EXTERNAL_COMPUTE_PAUSED.store(false, Ordering::Release);
    }
}

/// Type-erased slot, so one registry reaches every parked payload.
trait Evictable: Send + Sync {
    fn evict(&self);
}

impl<T: Send> Evictable for Mutex<Option<T>> {
    fn evict(&self) {
        *self.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// A device allocation parked between two leases.
///
/// A [`GpuLease`] covers work in flight; an allocation that outlives one is
/// invisible to [`pause_for_external_compute`] unless it waits here. The pause
/// empties every live slot and refuses further parking until its guard falls,
/// so a paused device holds no allocation of this process. Anything that keeps
/// device memory across two leases outside a slot breaks that.
pub struct ResidentSlot<T: Send + 'static> {
    slot: Arc<Mutex<Option<T>>>,
}

impl<T: Send + 'static> Default for ResidentSlot<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Send + 'static> ResidentSlot<T> {
    pub fn new() -> Self {
        let slot: Arc<Mutex<Option<T>>> = Arc::new(Mutex::new(None));
        let mut registry = RESIDENT_SLOTS
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        registry.retain(|entry| entry.strong_count() > 0);
        registry.push(Arc::downgrade(&slot) as Weak<dyn Evictable>);
        Self { slot }
    }

    /// Park `value` until someone takes it, or drop it when the device is
    /// paused. The flag is read under the slot lock, which is what makes the
    /// two orderings against [`pause_for_external_compute`] both safe.
    pub fn park(&self, value: T) {
        let _ = self.replace_or_keep(value, |_, _| false);
    }

    /// Atomically park `value` or keep the current entry. The returned value is
    /// the entry rejected by the slot, including a value refused during pause.
    pub fn replace_or_keep(
        &self,
        value: T,
        keep_current: impl FnOnce(&T, &T) -> bool,
    ) -> Option<T> {
        let mut slot = self.lock();
        if external_compute_paused() {
            return Some(value);
        }
        match slot.take() {
            Some(current) if keep_current(&current, &value) => {
                *slot = Some(current);
                Some(value)
            }
            current => {
                *slot = Some(value);
                current
            }
        }
    }

    pub fn take(&self) -> Option<T> {
        self.lock().take()
    }

    pub fn clear(&self) {
        *self.lock() = None;
    }

    pub fn map<R>(&self, f: impl FnOnce(&T) -> R) -> Option<R> {
        self.lock().as_ref().map(f)
    }

    fn lock(&self) -> MutexGuard<'_, Option<T>> {
        self.slot.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The GPU context, initialized on first call. Without a usable adapter the
/// `None` is cached and never retried.
pub fn try_init() -> Option<&'static GpuContext> {
    GPU_CONTEXT.get_or_init(|| {
        redlnx_common::resource_budget::register_device_recovery(recover);
        let allowed = OPEN_GATE.get().is_none_or(|gate| gate());
        open(allowed.then(init_once).flatten());
    });
    recover();
    context()
}

/// Ask `gate` once, on the thread of the first [`try_init`], before this
/// process loads any graphics driver; every other caller waits there for the
/// answer, and [`current`] is `None` meanwhile. The gate may call
/// [`pin_backends`]; false leaves the process without a context. Set before
/// anything can call [`try_init`]; unset, the context opens directly.
pub fn set_open_gate(gate: fn() -> bool) {
    let _ = OPEN_GATE.set(gate);
}

fn context() -> Option<&'static GpuContext> {
    *CONTEXT.read().unwrap_or_else(PoisonError::into_inner)
}

fn open(context: Option<GpuContext>) {
    *CONTEXT.write().unwrap_or_else(PoisonError::into_inner) =
        context.map(|context| &*Box::leak(Box::new(context)));
}

/// The generation of the open context: what a device-held value tagged with
/// another one belongs to was lost.
pub(crate) fn generation() -> u64 {
    GENERATION.load(Ordering::Acquire)
}

/// Whether the driver reported the open device lost and no new context
/// replaced it yet.
pub(crate) fn lost() -> bool {
    LOST.load(Ordering::Acquire)
}

/// Replace a lost device: open a new context, move the generation on so
/// every [`DeviceCell`] rebuilds, and empty every [`ResidentSlot`], whose
/// allocations belong to the lost device. No new context: the CPU path.
fn recover() {
    if !LOST.load(Ordering::Acquire) || !LOST.swap(false, Ordering::AcqRel) {
        return;
    }
    let next = GENERATION.load(Ordering::Acquire) + 1;
    let reopened = (REOPENED.fetch_add(1, Ordering::AcqRel) < MAX_REOPENED)
        .then(init_once)
        .flatten()
        .map(|context| GpuContext {
            generation: next,
            ..context
        });
    let opened = reopened.is_some();
    GAVE_UP.fetch_or(!opened, Ordering::AcqRel);
    open(reopened);
    GENERATION.store(next, Ordering::Release);
    evict_resident_slots();
    redlnx_common::resource_budget::recovered_device();
    tracing::warn!(opened, "render gpu: lost device replaced");
    // The hooks take their own locks: never on the thread that found the
    // loss, which may hold any of them.
    let hooks = RECOVERED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let _ = std::thread::Builder::new()
        .name("gpu-recovered".into())
        .spawn(move || hooks.into_iter().for_each(|hook| hook()));
}

/// Run `hook` each time a new context replaced a lost one (or the CPU path
/// took over, [`on_cpu_until_restart`]): the app releases what it built on the
/// lost device and renders again what it shows.
pub fn on_recovered(hook: fn()) {
    RECOVERED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(hook);
}

/// Whether the driver lost the device and no new context replaced it: after
/// `MAX_REOPENED` resets, or a reopen that found no adapter. The render runs
/// on the CPU path until the app restarts, which opens the GPU again.
pub fn on_cpu_until_restart() -> bool {
    GAVE_UP.load(Ordering::Acquire)
}

/// Whether a new context replaced `ctx` after its device was lost.
pub(crate) fn replaced(ctx: &GpuContext) -> bool {
    ctx.generation != GENERATION.load(Ordering::Acquire)
}

/// Run `work` on `ctx`; when it failed because the device was lost and a new
/// context opens, once more on that one.
pub(crate) fn retry_on_loss<T>(
    ctx: GpuLease,
    work: impl Fn(&GpuContext) -> Result<T, String>,
) -> Result<T, String> {
    let result = work(&ctx);
    if result.is_err() && (lost() || replaced(&ctx)) {
        drop(ctx);
        if let Some(fresh) = current() {
            return work(&fresh);
        }
    }
    result
}

/// A value built for one device: the pipelines and layouts every operator
/// keeps, keyed on the context they are asked for. A context that replaced a
/// lost one builds its own; the values of a lost device stay allocated, as
/// its context does, and a thread still finishing on it reads them.
pub struct DeviceCell<T: 'static> {
    /// The value of the first context that asked: the only one until a device
    /// is lost, read without a lock.
    first: OnceLock<(u64, &'static T)>,
    /// The values of the contexts that replaced it.
    later: Mutex<Vec<(u64, &'static T)>>,
}

impl<T: 'static> DeviceCell<T> {
    pub const fn new() -> Self {
        Self {
            first: OnceLock::new(),
            later: Mutex::new(Vec::new()),
        }
    }

    pub fn get_or_init(&self, ctx: &GpuContext, init: impl FnOnce() -> T) -> &'static T {
        let mut init = Some(init);
        let &(of, value) = self.first.get_or_init(|| {
            let init = init.take().expect("the first value is built once");
            (ctx.generation, Box::leak(Box::new(init())))
        });
        if of == ctx.generation {
            return value;
        }
        let mut later = self.later.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(&(_, value)) = later.iter().find(|(of, _)| *of == ctx.generation) {
            return value;
        }
        let init = init.expect("another context built the first value");
        let value: &'static T = Box::leak(Box::new(init()));
        later.push((ctx.generation, value));
        value
    }

    pub fn get(&self, ctx: &GpuContext) -> Option<&'static T> {
        match self.first.get() {
            Some(&(of, value)) if of == ctx.generation => Some(value),
            Some(_) => self
                .later
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .iter()
                .find(|(of, _)| *of == ctx.generation)
                .map(|&(_, value)| value),
            None => None,
        }
    }
}

impl<T: 'static> Default for DeviceCell<T> {
    fn default() -> Self {
        Self::new()
    }
}

/// Whether the context was already initialized in this process. Startup-path
/// code uses this to check it did not force a cold adapter enumeration.
pub fn is_initialized() -> bool {
    GPU_CONTEXT.get().is_some()
}

/// This process's device-local usage and budget, every engine included; never
/// initializes the context. `None` before it exists or without a figure.
pub fn device_memory_usage() -> Option<(u64, u64)> {
    GPU_CONTEXT.get()?;
    let context = context()?;
    super::device_budget::process_usage(context)
}

/// The context only if [`try_init`] already ran; never initializes. The app
/// opts in with one `try_init` at startup (~800 ms); library/test code that
/// never initializes stays on the CPU path. `None` during an external-compute
/// pause, which an export waits out instead (`wait_out_pause`).
pub fn current() -> Option<GpuLease> {
    GPU_CONTEXT.get()?;
    recover();
    let context = context()?;
    let access = match GPU_ACCESS.try_read() {
        Ok(access) => access,
        Err(_) => wait_out_pause()?,
    };
    Some(GpuLease {
        context,
        _access: access,
    })
}

/// An export keeps the device: during a granted external-compute pause it
/// waits for the device to come back, until the export is cancelled. The
/// flag rises once the pause holds the access, so this thread holds no lease
/// it would wait on; a pause still waiting for leases, and every thread
/// outside an export, get `None` at once.
fn wait_out_pause() -> Option<RwLockReadGuard<'static, ()>> {
    let cancel = crate::export_cancel::current();
    if cancel.is_none() || !external_compute_paused() {
        return None;
    }
    redlnx_common::trace_event!(
        "export_wait_external_compute",
        "msg=\"export waiting for the GPU lent to an external compute\""
    );
    loop {
        if let Ok(access) = GPU_ACCESS.try_read() {
            return Some(access);
        }
        if crate::export_cancel::raised(&cancel) {
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
}

/// Reserve accelerated-device memory for a large external compute workload
/// such as ONNX inference, on any wgpu backend.
///
/// Waits out the leases in flight, then empties every [`ResidentSlot`]: on
/// return the device carries no allocation of this process.
pub fn pause_for_external_compute() -> ExternalComputePause {
    let access = GPU_ACCESS.write().unwrap_or_else(PoisonError::into_inner);
    EXTERNAL_COMPUTE_PAUSED.store(true, Ordering::Release);
    evict_resident_slots();
    ExternalComputePause { _access: access }
}

/// The pause flag is raised before this walk: a slot that takes its lock after the
/// walk passed it refuses the park instead of surviving the pause.
fn evict_resident_slots() {
    let mut registry = RESIDENT_SLOTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    registry.retain(|entry| {
        let Some(slot) = entry.upgrade() else {
            return false;
        };
        slot.evict();
        true
    });
}

pub fn external_compute_paused() -> bool {
    EXTERNAL_COMPUTE_PAUSED.load(Ordering::Acquire)
}

pub(crate) fn wait_for_device(device: &Device) -> Result<(), String> {
    let started = std::time::Instant::now();
    let result = device
        .poll(wgpu::PollType::wait_indefinitely())
        .map(|_| ())
        .map_err(|error| format!("GPU device wait failed: {error}"));
    super::spatial::plumbing::record_wait(started.elapsed());
    result
}

pub(crate) fn wait_for_submission(
    device: &Device,
    submission: wgpu::SubmissionIndex,
) -> Result<(), String> {
    let started = std::time::Instant::now();
    let result = device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: None,
        })
        .map(|_| ())
        .map_err(|error| format!("GPU submission wait failed: {error}"));
    super::spatial::plumbing::record_wait(started.elapsed());
    result
}

pub(crate) fn poll_device(device: &Device) -> Result<(), String> {
    device
        .poll(wgpu::PollType::Poll)
        .map(|_| ())
        .map_err(|error| format!("GPU device poll failed: {error}"))
}

/// Only for harnesses, benchmarks, and smoke tests that require a verified GPU:
/// panics without an adapter instead of running on the CPU. Product paths use
/// [`try_init`] or [`current`].
pub fn require_gpu() -> &'static GpuContext {
    try_init().expect(
        "GPU harness: no wgpu adapter; refusing to crawl on CPU. \
         Build with --features gpu on a GPU host and verify the adapter.",
    )
}

/// Open the context on `names` only (`vulkan`, `dx12`, `metal`, `gl`, comma
/// separated): no other backend's driver is loaded. Refused once the context
/// is open.
pub fn pin_backends(names: &str) -> Result<(), String> {
    let backends = Backends::from_comma_list(names);
    if backends.is_empty() {
        return Err(format!("unknown GPU backend {names}"));
    }
    if is_initialized() || PINNED_BACKENDS.set(backends).is_err() {
        return Err("the GPU backend is already chosen".into());
    }
    Ok(())
}

fn instance_descriptor() -> InstanceDescriptor {
    InstanceDescriptor {
        backends: PINNED_BACKENDS.get().copied().unwrap_or(Backends::PRIMARY),
        backend_options: BackendOptions {
            dx12: Dx12BackendOptions {
                shader_compiler: Dx12Compiler::Fxc,
                ..Default::default()
            },
            ..Default::default()
        },
        ..InstanceDescriptor::new_without_display_handle()
    }
}

/// The instance and the high-performance adapter wgpu picks from it. wgpu's
/// full enumeration would also return a discrete Vulkan GPU first, so Vulkan
/// is asked alone first and every backend only when it offers no discrete GPU:
/// DX12 opens a device on every adapter to probe it (measured 0.4 s per
/// process, 2.4 s with parallel GPU test processes, RTX 4070).
fn request_adapter() -> Option<(Instance, Adapter)> {
    let options = RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        force_fallback_adapter: false,
        compatible_surface: None,
        apply_limit_buckets: false,
    };
    let built = instance_descriptor().backends & Instance::enabled_backend_features();
    if built.contains(Backends::VULKAN) && built != Backends::VULKAN {
        let vulkan = Instance::new(InstanceDescriptor {
            backends: Backends::VULKAN,
            ..instance_descriptor()
        });
        if let Ok(adapter) = pollster::block_on(vulkan.request_adapter(&options))
            && adapter.get_info().device_type == wgpu::DeviceType::DiscreteGpu
        {
            return Some((vulkan, adapter));
        }
    }
    let instance = Instance::new(instance_descriptor());
    match pollster::block_on(instance.request_adapter(&options)) {
        Ok(adapter) => Some((instance, adapter)),
        Err(error) => {
            tracing::warn!("render gpu: no wgpu adapter available ({error}), falling back to CPU");
            None
        }
    }
}

fn init_once() -> Option<GpuContext> {
    let (instance, adapter) = request_adapter()?;

    let info = adapter.get_info();
    if info.device_type == wgpu::DeviceType::Cpu {
        tracing::warn!(adapter = %info.name, "render gpu: software adapter refused; using CPU render");
        return None;
    }
    let backend = format!("{:?}", info.backend);
    let adapter_name = info.name.clone();
    let limits = adapter.limits();
    let optional_features = adapter.features()
        & (Features::TIMESTAMP_QUERY | Features::TIMESTAMP_QUERY_INSIDE_ENCODERS);

    // The adapter's own limits, not `Limits::default()`: a 24 MP RGBA32F
    // buffer is ~384 MB, over the 256 MB default.
    let device_future = adapter.request_device(&DeviceDescriptor {
        label: Some("redlnx-render-device"),
        required_features: optional_features,
        required_limits: limits.clone(),
        memory_hints: wgpu::MemoryHints::Performance,
        ..Default::default()
    });
    let (device, queue) = match pollster::block_on(device_future) {
        Ok(pair) => pair,
        Err(err) => {
            tracing::warn!("render gpu: device request failed ({err}), falling back to CPU");
            return None;
        }
    };

    device.on_uncaptured_error(Arc::new(|err| {
        tracing::error!("render gpu: uncaptured wgpu error ({err})");
    }));
    device.set_device_lost_callback(|reason, message| {
        if reason == wgpu::DeviceLostReason::Destroyed {
            redlnx_common::trace_event!(
                "render_gpu_device_destroyed",
                "message={}",
                redlnx_common::trace::quoted(&message.to_string())
            );
        } else {
            tracing::error!(?reason, %message, "render gpu: device lost; reopening it");
            LOST.store(true, Ordering::Release);
            redlnx_common::resource_budget::lose_device();
        }
    });

    let context = GpuContext {
        instance: Arc::new(instance),
        adapter: Arc::new(adapter),
        device: Arc::new(device),
        queue: Arc::new(queue),
        backend,
        adapter_name,
        adapter_info: info,
        limits,
        generation: GENERATION.load(Ordering::Acquire),
    };
    // A card that states no memory size shares the host's quota.
    let total = super::device_budget::total_bytes(&context);
    redlnx_common::resource_budget::configure_device(
        total.unwrap_or(0),
        total.is_none() || super::device_budget::unified(&context),
    );
    tracing::info!(
        "render gpu: initialized backend={} adapter={} features={optional_features:?} device_bytes={total:?} vram_quota_bytes={} max_storage_buffer_binding_size={} max_buffer_size={}",
        context.backend,
        context.adapter_name,
        redlnx_common::resource_budget::quota_bytes().1,
        context.limits.max_storage_buffer_binding_size,
        context.limits.max_buffer_size
    );
    Some(context)
}
