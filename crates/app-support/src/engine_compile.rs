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

//! The vendor engines' graphs (TensorRT-RTX, MIGraphX) compiled one at a time:
//! every pending graph at rest, and a mask's graphs before its first use loads
//! them, so the mask waits for its engine instead of running on CUDA until the
//! next rest; a sensor denoise batch likewise before its first photo. A
//! compilation cannot stop half way, so at rest it starts only while the user
//! is away and takes no GPU token. CoreML compiles inside a session build; its
//! notices join the same progress, which the app shows in the status bar and
//! System status, and in its dialog when a mask waits on it. The user waits on
//! nothing: a batch waits on its engine in the background.
//!
//! Entry points: [`try_spawn`] from the idle scheduler's tick,
//! [`compile_for_mask`] from the mask producers, [`compile_for_denoise`] from
//! the denoise batch. The engines land under `<runtime>/tensorrt-rtx-compiled`
//! and `<runtime>/migraphx-compiled`, keyed by model content
//! (`redlnx_ml::optimized_graph_cache`).

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError, TryLockError};

use redlnx_common::AiDenoiseModel;
use redlnx_common::resource_budget::{Part, vram};
use redlnx_render::nr_execution::{NrExecutionPlan, NrProvider};

use crate::governor::{Activity, governor};

/// The device memory a compilation holds: 2.4-2.7 GB measured on the RTX 4070
/// for BiRefNet and the matting.
const COMPILE_DEVICE_BYTES: u64 = 3 << 30;
/// The disk one compilation may fill: 4.5 GB measured for a TensorRT-RTX or
/// MIGraphX pass. With less free, the graph is left for a later rest instead
/// of failing half written.
const COMPILE_DISK_BYTES: u64 = 4_500_000_000;
/// How long a mask waits for that memory before it runs on CUDA instead: a
/// holder that waits on the mask's GPU token would never let it go.
const DEVICE_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

static RUNNING: AtomicBool = AtomicBool::new(false);
/// The derived caches are pruned once a process, at its first rest.
static PRUNED: AtomicBool = AtomicBool::new(false);
/// Graphs whose compilation failed in this process: not retried at every rest.
static FAILED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
/// One compilation at a time, at rest or for a mask: two would share the
/// device and its memory.
static COMPILING: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineCompileProgress {
    /// The engine compiling: `TensorRT-RTX`, `MIGraphX` or `CoreML`.
    pub engine: &'static str,
    pub done: usize,
    pub total: usize,
    /// The graph being compiled; empty once every pass ends.
    pub model: String,
    /// The consumer the graph serves, which the app names in the user's words.
    pub consumer: &'static str,
    /// A user's action waits on the compilation: a mask for its engine.
    pub blocking: bool,
    pub finished: bool,
    /// Since the pass shown started.
    pub elapsed_ms: u64,
    /// Orders the states: a query answered before the last event is stale.
    pub seq: u64,
}

type Sink = Box<dyn Fn(EngineCompileProgress) + Send + Sync>;
static SINK: OnceLock<Sink> = OnceLock::new();

struct Pass {
    id: u64,
    started: std::time::Instant,
    progress: EngineCompileProgress,
}

/// The passes compiling now: the one at rest, a mask's, a session's.
static SHOWN: Mutex<Vec<Pass>> = Mutex::new(Vec::new());
/// Pass ids from 1: 0 is no pass.
static NEXT_PASS: AtomicU64 = AtomicU64::new(1);
/// The state shown, advanced under [`SHOWN`]'s lock.
static SEQ: AtomicU64 = AtomicU64::new(0);

/// Where the progress goes, the app's event. Set once.
pub fn set_progress_sink(sink: impl Fn(EngineCompileProgress) + Send + Sync + 'static) {
    if SINK.set(Box::new(sink)).is_ok() {
        redlnx_ml::runtime::observe_session_compiles(on_session_compile);
    }
}

/// What the app shows: the pass a mask waits on ahead of the others, the
/// whole state blocking while one does.
fn front(shown: &[Pass]) -> EngineCompileProgress {
    let seq = SEQ.load(Ordering::SeqCst);
    let blocking = shown.iter().any(|pass| pass.progress.blocking);
    match shown
        .iter()
        .find(|pass| pass.progress.blocking)
        .or(shown.first())
    {
        Some(pass) => EngineCompileProgress {
            blocking,
            elapsed_ms: u64::try_from(pass.started.elapsed().as_millis()).unwrap_or(u64::MAX),
            seq,
            ..pass.progress.clone()
        },
        None => EngineCompileProgress {
            engine: "",
            done: 0,
            total: 0,
            model: String::new(),
            consumer: "",
            blocking: false,
            finished: true,
            elapsed_ms: 0,
            seq,
        },
    }
}

/// The compilation shown now. A window that was not listening when a pass
/// began, or missed an event, asks this.
pub fn current() -> EngineCompileProgress {
    front(&SHOWN.lock().unwrap_or_else(PoisonError::into_inner))
}

/// The graphs compiling now or waiting their turn, by file name.
pub fn compiling_graphs() -> Vec<String> {
    SHOWN
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .map(|pass| pass.progress.model.clone())
        .filter(|model| !model.is_empty())
        .collect()
}

/// Show `progress` for pass `id`, or end the pass with `None`.
fn show(id: u64, progress: Option<EngineCompileProgress>) {
    let mut shown = SHOWN.lock().unwrap_or_else(PoisonError::into_inner);
    match (shown.iter_mut().find(|pass| pass.id == id), progress) {
        (Some(pass), Some(progress)) => pass.progress = progress,
        (None, Some(progress)) => shown.push(Pass {
            id,
            started: std::time::Instant::now(),
            progress,
        }),
        (_, None) => shown.retain(|pass| pass.id != id),
    }
    SEQ.fetch_add(1, Ordering::SeqCst);
    // Emitted under the lock, so two passes' events arrive in their order.
    if let Some(sink) = SINK.get() {
        sink(front(&shown));
    }
}

fn step(
    engine: &'static str,
    model: &Path,
    done: usize,
    total: usize,
    blocking: bool,
) -> EngineCompileProgress {
    EngineCompileProgress {
        engine,
        done,
        total,
        model: model
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
        consumer: redlnx_ml::tensorrt_rtx::routed_consumer(model).unwrap_or(""),
        blocking,
        finished: false,
        elapsed_ms: 0,
        seq: 0,
    }
}

thread_local! {
    static SESSION_PASS: Cell<u64> = const { Cell::new(0) };
}

/// A session build that compiles (CoreML): blocking for a mask's graph, which
/// the user waits on, shown in the background for the others.
fn on_session_compile(compile: &redlnx_ml::runtime::SessionCompile<'_>) {
    if compile.finished {
        let pass = SESSION_PASS.replace(0);
        if pass != 0 {
            show(pass, None);
        }
        return;
    }
    let pass = NEXT_PASS.fetch_add(1, Ordering::Relaxed);
    SESSION_PASS.set(pass);
    let blocking = compile.consumer.starts_with("mask_");
    show(
        pass,
        Some(EngineCompileProgress {
            consumer: compile.consumer,
            ..step(compile.engine, compile.model, 0, 1, blocking)
        }),
    );
}

#[derive(Clone, Copy)]
enum Compiler {
    TensorRtRtx,
    MiGraphX,
}

impl Compiler {
    /// The loaded core serves one vendor engine: CUDA's plugin or MIGraphX.
    fn for_graph(model: &Path) -> Option<Self> {
        if redlnx_ml::tensorrt_rtx::needs_compile(model) {
            Some(Self::TensorRtRtx)
        } else if redlnx_ml::migraphx::needs_compile(model) {
            Some(Self::MiGraphX)
        } else {
            None
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::TensorRtRtx => redlnx_ml::tensorrt_rtx::LABEL,
            Self::MiGraphX => redlnx_ml::migraphx::LABEL,
        }
    }

    fn compile(self, model: &Path) -> redlnx_common::Result<bool> {
        match self {
            Self::TensorRtRtx => redlnx_ml::tensorrt_rtx::compile(model),
            Self::MiGraphX => compile_in_child(model),
        }
    }
}

/// Compile `model`. A graph left without its engine is not retried in this
/// process, and the generic engine serves it: the log says why.
fn compile_logged(compiler: Compiler, model: &Path) {
    let reason = match compiler.compile(model) {
        Ok(_) if Compiler::for_graph(model).is_none() => return,
        Ok(_) => "the compilation published no engine".to_string(),
        Err(error) => error.to_string(),
    };
    tracing::warn!(engine = compiler.label(), model = %model.display(), error = %reason,
        "engine compilation failed; the generic engine keeps serving the graph");
    failed_graphs().push(model.to_path_buf());
}

/// Whether the runtime folder's volume has room for a compilation; a volume
/// that does not say is tried. The shortage is logged once until space is
/// freed: every rest asks again.
fn disk_room(compiler: Compiler, model: &Path) -> bool {
    static SHORT: AtomicBool = AtomicBool::new(false);
    let Some(free) = redlnx_ml::runtime::compiled_cache_free_space() else {
        return true;
    };
    if free >= COMPILE_DISK_BYTES {
        SHORT.store(false, Ordering::Relaxed);
        return true;
    }
    if SHORT.swap(true, Ordering::Relaxed) {
        return false;
    }
    tracing::warn!(engine = compiler.label(), model = %model.display(), free,
        needed = COMPILE_DISK_BYTES,
        "not enough disk space for the engine compilation; the generic engine serves the graph until space is freed");
    false
}

fn failed_graphs() -> std::sync::MutexGuard<'static, Vec<PathBuf>> {
    FAILED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The argument the app answers with [`run_migraphx_compile_child`].
pub const MIGRAPHX_COMPILE_ARG: &str = "--migraphx-compile";

/// MIGraphX compiles in a process of its own: its host memory can peak past
/// what the machine holds (7.2 GB for UperNet). A child the kernel kills fails
/// one graph, and the app goes on. A start that security software or a policy
/// refuses is listed as the AI denoise helper's, whose graphs it compiles.
fn compile_in_child(model: &Path) -> redlnx_common::Result<bool> {
    use crate::command_support::security_block::{self, Feature};
    let fail = |message: String| redlnx_common::PhotoStyleError::Inference(message);
    let executable = std::env::current_exe().map_err(|error| fail(error.to_string()))?;
    let spawned = std::process::Command::new(&executable)
        .arg(MIGRAPHX_COMPILE_ARG)
        .arg(model)
        .spawn();
    let mut child = match spawned {
        Ok(child) => {
            security_block::take(Feature::Worker, None);
            child
        }
        Err(error) => {
            security_block::record(Feature::Worker, None, &executable, &error);
            return Err(fail(format!("start the MIGraphX compile process: {error}")));
        }
    };
    let status = child
        .wait()
        .map_err(|error| fail(format!("wait for the MIGraphX compile process: {error}")))?;
    if status.success() {
        Ok(redlnx_ml::migraphx::compiled(model))
    } else {
        redlnx_ml::migraphx::mark_failed(model);
        Err(fail(format!(
            "the MIGraphX compile process of {} ended with {status}",
            model.display()
        )))
    }
}

/// The child side: the app's runtime, then one graph compiled on MIGraphX.
pub fn run_migraphx_compile_child(model: Option<String>) -> std::process::ExitCode {
    let Some(model) = model.map(PathBuf::from) else {
        eprintln!("usage: {MIGRAPHX_COMPILE_ARG} <model.onnx>");
        return std::process::ExitCode::FAILURE;
    };
    // Out of memory, the kernel takes this process first, not the app or
    // whatever else the user has open.
    #[cfg(target_os = "linux")]
    if let Err(error) = std::fs::write("/proc/self/oom_score_adj", "1000") {
        eprintln!("oom_score_adj: {error}");
    }
    crate::runtime_setup::configure_onnxruntime_runtime();
    let compiled = redlnx_ml::spawn_onnx_inference_thread("migraphx-compile", move || {
        redlnx_ml::migraphx::compile(&model)
    })
    .and_then(|thread| {
        thread
            .join()
            .map_err(|_| std::io::Error::other("the MIGraphX compile thread panicked"))
    });
    match compiled {
        Ok(Ok(_)) => std::process::ExitCode::SUCCESS,
        Ok(Err(error)) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn pending() -> Vec<(PathBuf, Compiler)> {
    let failed = failed_graphs().clone();
    crate::runtime_setup::tensorrt_rtx_graphs()
        .into_iter()
        .filter(|path| !failed.contains(path))
        .filter_map(|path| Compiler::for_graph(&path).map(|compiler| (path, compiler)))
        .collect()
}

fn at_rest() -> bool {
    governor().activity() == Activity::Idle && !governor().is_foreground()
}

/// Whether process `pid` runs: its stagings in the compiled caches are its
/// work in progress. `true` where this cannot be told, so they stay.
fn process_alive(pid: u32) -> bool {
    pid == std::process::id() || process_runs(pid)
}

#[cfg(windows)]
fn process_runs(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    // SAFETY: the handle is used only once it is known valid, and closed.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            // No such process, unless it runs where this one may not look.
            return std::io::Error::last_os_error().raw_os_error()
                == Some(ERROR_ACCESS_DENIED as i32);
        }
        let mut code = 0u32;
        let read = GetExitCodeProcess(handle, &mut code);
        CloseHandle(handle);
        read == 0 || code == STILL_ACTIVE as u32
    }
}

#[cfg(target_os = "linux")]
fn process_runs(pid: u32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

#[cfg(not(any(windows, target_os = "linux")))]
fn process_runs(pid: u32) -> bool {
    std::process::Command::new("ps")
        .args(["-p", &pid.to_string()])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map_or(true, |status| status.success())
}

/// At rest: prune the derived caches once a process, then compile the engines
/// still missing, unless a pass is running. The pass stops before the next
/// graph once the user is back, or a mask compiles its own; the next rest
/// resumes.
pub fn try_spawn() {
    if !at_rest() || RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let prune = !PRUNED.swap(true, Ordering::SeqCst);
    let models = pending();
    if models.is_empty() && !prune {
        RUNNING.store(false, Ordering::SeqCst);
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("engine-compile".to_string())
        .stack_size(redlnx_ml::ONNX_INFERENCE_STACK_BYTES)
        .spawn(move || {
            if prune {
                redlnx_ml::runtime::prune_compiled_caches(process_alive);
            }
            let pass = NEXT_PASS.fetch_add(1, Ordering::Relaxed);
            let total = models.len();
            for (done, (model, compiler)) in models.iter().enumerate() {
                if !at_rest() {
                    break;
                }
                let _compiling = match COMPILING.try_lock() {
                    Ok(compiling) => compiling,
                    Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
                    Err(TryLockError::WouldBlock) => break,
                };
                // A mask may have compiled it meanwhile.
                if Compiler::for_graph(model).is_none() {
                    continue;
                }
                if !disk_room(*compiler, model) {
                    break;
                }
                let Some(_permit) = vram(Part::Onnx).try_acquire(COMPILE_DEVICE_BYTES) else {
                    break;
                };
                show(
                    pass,
                    Some(step(compiler.label(), model, done, total, false)),
                );
                compile_logged(*compiler, model);
            }
            show(pass, None);
            RUNNING.store(false, Ordering::SeqCst);
        });
    if let Err(error) = spawned {
        tracing::error!(%error, "engine compile thread failed to start");
        RUNNING.store(false, Ordering::SeqCst);
    }
}

/// The feature a vendor-engine graph serves, as the setup's GPU preparation
/// names it.
fn family(model: &Path) -> Option<&'static str> {
    Some(match redlnx_ml::tensorrt_rtx::routed_consumer(model)? {
        "sensor-denoise" => "denoise",
        "mask_birefnet" | "mask_matting" => "subject",
        "mask_sky" => "sky",
        "mask_zim_encoder" | "mask_zim_decoder" => "click",
        "mask_face_detect" | "mask_face_parts" => "faces",
        "mask_depth_anything" => "depth",
        "clip_visual" | "clip_textual" => "search",
        "geocalib" => "upright",
        "scene_classifier" => "scene",
        _ => return None,
    })
}

/// Each feature with vendor-engine graphs on this machine, and whether one of
/// them still has to compile.
pub fn compile_plan() -> Vec<(&'static str, bool)> {
    let pending: Vec<PathBuf> = pending().into_iter().map(|(model, _)| model).collect();
    let mut plan: Vec<(&'static str, bool)> = Vec::new();
    for graph in crate::runtime_setup::tensorrt_rtx_graphs() {
        let Some(feature) = family(&graph) else {
            continue;
        };
        let missing = pending.contains(&graph);
        match plan.iter_mut().find(|(known, _)| *known == feature) {
            Some(entry) => entry.1 |= missing,
            None => plan.push((feature, missing)),
        }
    }
    plan
}

/// Compile now, in the background, the missing graphs of the chosen
/// features: the setup's GPU preparation. Nobody waits on it; a mask or a
/// batch that needs one of them waits for it as usual.
pub fn compile_features(features: &[String]) {
    let models: Vec<(PathBuf, Compiler)> = pending()
        .into_iter()
        .filter(|(model, compiler)| {
            family(model).is_some_and(|feature| features.iter().any(|chosen| chosen == feature))
                && (!matches!(compiler, Compiler::TensorRtRtx) || redlnx_ml::tensorrt_rtx::usable())
        })
        .collect();
    if models.is_empty() {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("engine-compile-setup".to_string())
        .stack_size(redlnx_ml::ONNX_INFERENCE_STACK_BYTES)
        .spawn(move || compile_waited(&models, false, &|| false));
    if let Err(error) = spawned {
        tracing::error!(%error, "engine compile thread failed to start");
    }
}

/// The masks whose graphs TensorRT-RTX runs in CUDA's place.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MaskEngines {
    /// BiRefNet General, the hair matting and the subject's HR edge.
    Subject,
    /// UperNet's sky and landscape planes.
    Sky,
    /// ZIM-B's encoder and decoder.
    Click,
    /// The face detector and the face parser.
    Faces,
}

impl MaskEngines {
    fn reads(self, model: &Path) -> bool {
        use crate::runtime_setup::{
            HR_MATTING_MODEL_FILE, MaskEngineTier, resolve_mask_engine_tier,
        };
        let consumer = redlnx_ml::tensorrt_rtx::routed_consumer(model);
        match self {
            // The light tier draws its subject with BiRefNet General alone.
            Self::Subject if resolve_mask_engine_tier() == MaskEngineTier::Light => {
                consumer == Some("mask_birefnet") && !model.ends_with(HR_MATTING_MODEL_FILE)
            }
            Self::Subject => matches!(consumer, Some("mask_birefnet" | "mask_matting")),
            Self::Sky => consumer == Some("mask_sky"),
            Self::Click => matches!(consumer, Some("mask_zim_encoder" | "mask_zim_decoder")),
            Self::Faces => matches!(consumer, Some("mask_face_detect" | "mask_face_parts")),
        }
    }

    fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// The masks whose engines are all compiled, or failed, in this process.
static SETTLED: AtomicU8 = AtomicU8::new(0);

/// Compile the engines `mask` reads that are still missing, before it loads
/// them: the mask waits for its engine at first use, and the app shows the
/// wait. A compilation that fails leaves CUDA serving the graph and the log
/// says why.
pub fn compile_for_mask(mask: MaskEngines, cancelled: impl Fn() -> bool) {
    if SETTLED.load(Ordering::Relaxed) & mask.bit() != 0 {
        return;
    }
    let missing = || -> Vec<PathBuf> {
        if !redlnx_ml::tensorrt_rtx::usable() {
            return Vec::new();
        }
        let failed = failed_graphs().clone();
        crate::runtime_setup::tensorrt_rtx_graphs()
            .into_iter()
            .filter(|model| {
                mask.reads(model)
                    && !failed.contains(model)
                    && redlnx_ml::tensorrt_rtx::needs_compile(model)
            })
            .collect()
    };
    let models = missing();
    if models.is_empty() {
        SETTLED.fetch_or(mask.bit(), Ordering::Relaxed);
        return;
    }
    let models: Vec<_> = models
        .into_iter()
        .map(|model| (model, Compiler::TensorRtRtx))
        .collect();
    compile_waited(&models, true, &cancelled);
    // A mask cancelled half way asks again; one that found no memory leaves
    // the rest to the idle pass instead of waiting at every mask.
    if !cancelled() || missing().is_empty() {
        SETTLED.fetch_or(mask.bit(), Ordering::Relaxed);
    }
}

/// Compile `models` while a mask or a batch waits on them; `blocking`: a mask
/// waits, which the app shows the user. `cancelled` stops the wait before the
/// next graph or while waiting for device memory; the graph compiling then
/// finishes, as it cannot stop half way.
fn compile_waited(models: &[(PathBuf, Compiler)], blocking: bool, cancelled: &dyn Fn() -> bool) {
    let Some((first, compiler)) = models.first() else {
        return;
    };
    let pass = NEXT_PASS.fetch_add(1, Ordering::Relaxed);
    let total = models.len();
    show(
        pass,
        Some(step(compiler.label(), first, 0, total, blocking)),
    );
    {
        // Behind a compilation at rest that the user came back to: it cannot
        // stop half way.
        let _compiling = COMPILING.lock().unwrap_or_else(PoisonError::into_inner);
        for (done, (model, compiler)) in models.iter().enumerate() {
            if cancelled() {
                break;
            }
            // A rest pass may have compiled it meanwhile.
            if Compiler::for_graph(model).is_none() {
                continue;
            }
            if !disk_room(*compiler, model) {
                break;
            }
            show(
                pass,
                Some(step(compiler.label(), model, done, total, blocking)),
            );
            let deadline = std::time::Instant::now() + DEVICE_WAIT;
            let Some(_permit) = vram(Part::Onnx).acquire_first(COMPILE_DEVICE_BYTES, || {
                cancelled() || std::time::Instant::now() > deadline
            }) else {
                if !cancelled() {
                    tracing::warn!(engine = compiler.label(), model = %model.display(),
                        "no device memory for the engine compilation; the generic engine serves the graph until a rest compiles it");
                }
                break;
            };
            tracing::info!(engine = compiler.label(), model = %model.display(),
                "compiling the engine a user's action waits for");
            let (compiler, graph) = (*compiler, model.clone());
            let compiled = redlnx_ml::spawn_onnx_inference_thread("engine-compile", move || {
                compile_logged(compiler, &graph)
            });
            match compiled.map(std::thread::JoinHandle::join) {
                Ok(Ok(())) => {}
                Ok(Err(_)) => {
                    tracing::error!(model = %model.display(),
                        "the engine compile thread panicked; the generic engine keeps serving the graph");
                    failed_graphs().push(model.clone());
                }
                Err(error) => {
                    tracing::error!(%error, "engine compile thread failed to start");
                    break;
                }
            }
        }
    }
    show(pass, None);
}

/// The graph a vendor engine runs for `model` on this sensor in place of the
/// plan's first provider, the plain graph `cfa_denoise::model_path` picks once
/// its engine is compiled, with its compiler, while that engine is missing:
/// TensorRT-RTX in CUDA's place, MIGraphX where it leads the chain. A first
/// ONNX provider that is neither (WebGPU, DirectML, CoreML) runs no compiled
/// engine.
fn denoise_graph(
    plan: &NrExecutionPlan,
    model: AiDenoiseModel,
    bayer: bool,
) -> Option<(PathBuf, Compiler)> {
    let name = match model {
        AiDenoiseModel::TreeNet if bayer => "treenet-bayer.onnx",
        AiDenoiseModel::TreeNet => "treenet-xtrans.onnx",
        AiDenoiseModel::Ansel => "ansel-large-fp16.onnx",
        AiDenoiseModel::RawNind => return None,
    };
    let graph = plan
        .models
        .linear
        .as_deref()
        .or(plan.models.bayer.as_deref())
        .and_then(Path::parent)?
        .join(name);
    // ncnn runs no ONNX graph, so the chain's ONNX lead is the provider after it.
    let first = plan
        .providers
        .iter()
        .find(|provider| **provider != NrProvider::NcnnVulkan)?;
    let compiler = match first {
        // A chain holding WebGPU runs the FP32 X-Trans TreeNet graph, which no
        // vendor engine serves.
        NrProvider::Cuda
            if model == AiDenoiseModel::TreeNet
                && !bayer
                && plan.providers.contains(&NrProvider::WebGpu) =>
        {
            return None;
        }
        NrProvider::Cuda
            if redlnx_ml::tensorrt_rtx::usable()
                && redlnx_ml::tensorrt_rtx::needs_compile(&graph) =>
        {
            Compiler::TensorRtRtx
        }
        NrProvider::MiGraphX if redlnx_ml::migraphx::needs_compile(&graph) => Compiler::MiGraphX,
        _ => return None,
    };
    (!failed_graphs().contains(&graph)).then_some((graph, compiler))
}

/// Compile the engine a sensor denoise batch runs `model` on for this sensor
/// before the batch's first photo of them, so the batch runs on it instead of
/// the generic engine until the next rest. The batch waits on it in the
/// background, the user does not; `cancelled` is the batch's cancel. A failed
/// compilation leaves the generic engine serving and the log says why.
pub fn compile_for_denoise(
    plan: &NrExecutionPlan,
    model: AiDenoiseModel,
    bayer: bool,
    cancelled: impl Fn() -> bool,
) {
    if let Some(graph) = denoise_graph(plan, model, bayer) {
        compile_waited(&[graph], false, &cancelled);
    }
}
