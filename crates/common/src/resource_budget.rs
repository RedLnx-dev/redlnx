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

//! RedLnx's fixed memory budget, after darktable's `resourcelevel`
//! (`src/common/darktable.c`, `dt_get_available_mem`): the app takes a fixed
//! share of physical RAM and of the GPU's memory and splits it into fixed
//! parts. A job declares its need from [`need`] and waits for that many MiB of
//! its part, so concurrency is a count and nothing is measured while a job
//! runs. A waiter asks the part's idle caches to let go of their share.
//!
//! Two invariants keep a wait from closing on itself:
//! - A job never waits on memory it holds. Each [`Job`] counts its holdings
//!   per pool; a stage of a job that already holds memory of a part is served
//!   from them and takes the rest from what is free, never waiting
//!   (`Pool::within_job`). The job travels with its closures across
//!   threads ([`Job::enter`]).
//! - No reclaimer runs on a thread that waits. Reclaimers run only on the
//!   release worker, which holds no permit and never waits in a pool; a
//!   waiter posts a request and waits on its pool, and a caller that needs
//!   the pass done waits only while the worker makes progress. Both are
//!   debug assertions in `Pool::wait` and `Pool::run_reclaimers`.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};
use std::time::Duration;

/// Share of RAM and of VRAM RedLnx takes by default (Settings > Processing).
pub const DEFAULT_PERCENT: u8 = 80;

const MIB: u64 = 1 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// Develop and export: decoded frames, device runs, transport buffers.
    Render,
    /// The editor's caches and interactive frames.
    Preview,
    /// ONNX models: the device peak of their Runs ([`need::model_device_on`])
    /// and the CPU arenas that grow by gigabytes (BiRefNet).
    Onnx,
    /// The buffers of semantic-mask jobs (export rasters included) and training.
    Masks,
}

const PARTS: [Part; 4] = [Part::Render, Part::Preview, Part::Onnx, Part::Masks];

impl Part {
    /// Per-mille of the RAM quota and of the VRAM quota. A mask job's models
    /// live in the ONNX part, apart from its buffers: one job never waits on a
    /// part it already holds.
    const fn shares(self) -> (u64, u64) {
        match self {
            Part::Render => (400, 500),
            Part::Preview => (200, 150),
            Part::Onnx => (250, 350),
            Part::Masks => (150, 0),
        }
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// Declared needs, in bytes per pixel unless a row says otherwise.
pub mod need {
    /// A resident RGBA-f32 device frame.
    pub const FRAME: u64 = 16;
    /// Device: CFA upload through demosaic and colour matrix, the frame it
    /// leaves included. Allocator reserved peak, RTX 4070 / Vulkan, 10, 40 and
    /// 50 MP, host staging excluded: 74-81.
    pub const CFA_STAGE: u64 = 80;
    /// Device: one chained run, the frame, the planes its operators keep for
    /// the next ones and those still read by queued work (both bounded by the
    /// plane pool), host staging excluded. Measured on reference renders:
    /// allocator live peak, Vulkan and DX12, 12, 24, 40 and 50 MP X-Trans and
    /// Bayer, neutral and edited (NR, clarity, dehaze, defringe, colour):
    /// 84-110. Ops whose scratch grows with their parameters declare it on top.
    pub const CHAIN: u64 = 110;
    /// Host: an export photo's decode, demosaic and working frame, per source
    /// pixel. With [`EXPORT_TARGET`] one fit over two measured slopes: 20 Fuji
    /// X-H2 RAF (7728x5152) held 1.73 GB per in-flight photo at full resolution
    /// and 1.36 GB capped to 2048 px. Re-fit the pair, never one.
    pub const EXPORT_SOURCE: u64 = 34;
    /// Host: what survives the downscale into the encode, per target pixel.
    pub const EXPORT_TARGET: u64 = 10;
    /// Host: the editor's RAW decode.
    pub const DECODE: u64 = 44;
    /// Host: the editor's working planes at the rendered tier.
    pub const WORKING: u64 = 88;

    /// The engines a model's device need is known on, in the column order of
    /// [`ModelNeed::peak`].
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Engine {
        Cuda,
        DirectMl,
        WebGpu,
    }

    /// One model's device need. `admit` is the device peak of one run, weights
    /// included, that admission waits for and the CUDA arena's cap never goes
    /// under: nvidia-smi over a mask run, CUDA, RTX 4070, Windows 11; the AI NR
    /// arena at its 1024 px tile; UperNet sky as the dedicated usage of a real
    /// sky mask; the face parser as the GPU memory growth over one parse. Other
    /// providers use it as an estimate; `None` declares the weights. `peak` is
    /// what the System Check weighs a model by on each engine: process peak
    /// minus idle on the 4070; `None` where the graph does
    /// not run on that engine (another file serves it, or it fails there).
    struct ModelNeed {
        file: &'static str,
        admit: Option<u64>,
        peak: [Option<u64>; 3],
    }

    const GIB: u64 = 1 << 30;

    /// Tenths of a GiB, the precision of the measurements.
    const fn gib10(tenths: u64) -> Option<u64> {
        Some(tenths * GIB / 10)
    }

    const fn row(file: &'static str, admit: Option<u64>, peak: [Option<u64>; 3]) -> ModelNeed {
        ModelNeed { file, admit, peak }
    }

    const MODEL_DEVICE: &[ModelNeed] = &[
        row(
            "birefnet-general-fp16.onnx",
            Some(5 << 30),
            [gib10(51), gib10(70), None],
        ),
        row("birefnet-portrait-fp16.onnx", Some(5 << 30), [None; 3]),
        // WebGPU: 6400 MiB.
        row(
            "birefnet-general-fp16-webgpu.onnx",
            Some(6500 << 20),
            [None, None, gib10(63)],
        ),
        // WebGPU does not start it.
        row(
            "birefnet_lite_fp16.onnx",
            Some(7 << 29),
            [gib10(36), gib10(51), None],
        ),
        // BiRefNet lite at a fixed 512 input, Radeon 780M through WebGPU:
        // process 2.66 GiB with the GPU's
        // share. Not measured on CUDA or DirectML.
        row(
            "birefnet-lite-512-fp32.onnx",
            Some(2700 << 20),
            [None, None, gib10(27)],
        ),
        // ViTMatte-S at a fixed 512 tile, Radeon 780M through WebGPU (12
        // tiles of a 2048 px subject): the GPU's share grew
        // 1.16 GB, the process held 0.39 GB. Not measured on CUDA or DirectML.
        row(
            "vitmatte-small-512-fp32.onnx",
            Some(1200 << 20),
            [None, None, gib10(16)],
        ),
        // ViTMatte-B on 512 tiles through the app's session and CUDA core,
        // RTX 4070, 15 tiles (the most a crown pass took): the
        // device grew 984 MiB, the weights 450 of them; the admission keeps
        // a margin over it. Not measured on DirectML or WebGPU.
        row(
            "vitmatte-base-fp32.onnx",
            Some(1536 << 20),
            [gib10(10), None, None],
        ),
        // BiRefNet_dynamic at a fixed 512 input: CUDA
        // 1905 MiB, DirectML 2115 MiB. On WebGPU 100 Clip/Sum/Split nodes land
        // on the CPU EP.
        row(
            "birefnet-dynamic-512-fp16.onnx",
            Some(2 << 30),
            [gib10(19), gib10(21), None],
        ),
        // 6.5 GiB measured; the CUDA arena capped there ran out on an Einsum
        // of the Auto plan's probe, hence the margin.
        row("birefnet-matting-fp32.onnx", Some(7 << 30), [None; 3]),
        // CUDA 3039 MiB, DirectML 5469 MiB; the gather graph on WebGPU 5969
        // MiB. In the app, without a memory
        // pattern, a CUDA arena capped at 3.5 GiB ran out at the Auto plan's
        // probe: General's cap.
        row(
            "birefnet-matting-fp16.onnx",
            Some(5 << 30),
            [gib10(30), gib10(53), None],
        ),
        row(
            "birefnet-matting-fp16-gather.onnx",
            Some(6500 << 20),
            [None, None, gib10(58)],
        ),
        // The admission is its fp16 sibling's, the arena CUDA runs it on when
        // TensorRT-RTX refuses it; TensorRT-RTX's own Run is
        // `MODEL_DEVICE_TENSORRT_RTX`.
        row("birefnet-matting-fp16-ln32.onnx", Some(5 << 30), [None; 3]),
        // HR-matting on 1024 tiles through the app's runtimes, RTX 4070:
        // CUDA 3789 MiB, DirectML 5638 MiB, WebGPU 5495 MiB; the
        // admission is the matting graph's, its sibling.
        row(
            "birefnet-hr-matting-1024-fp16.onnx",
            Some(5 << 30),
            [gib10(37), gib10(55), gib10(54)],
        ),
        // RVM on a 1440x960 frame, MODNet at 768x512:
        // the 128 MiB RVM was declared with ran its CUDA arena out.
        row(
            "rvm_mobilenetv3_fp32.onnx",
            Some(512 << 20),
            [gib10(4), gib10(4), gib10(4)],
        ),
        row(
            "modnet-fp32.onnx",
            Some(512 << 20),
            [gib10(3), gib10(4), gib10(4)],
        ),
        // TreeNet as a graph before its rewrite for the GPU providers, an order of magnitude.
        row(
            "treenet-bayer.onnx",
            Some(3438 << 20),
            [gib10(21), gib10(11), gib10(11)],
        ),
        row("treenet-bayer-coreml.onnx", Some(3438 << 20), [None; 3]),
        row("treenet-bayer-cuda.onnx", Some(3438 << 20), [None; 3]),
        row("treenet-bayer-fp32.onnx", Some(3438 << 20), [None; 3]),
        row("treenet-xtrans.onnx", Some(3438 << 20), [None; 3]),
        row("treenet-xtrans-coreml.onnx", Some(3438 << 20), [None; 3]),
        row("treenet-xtrans-cuda.onnx", Some(3438 << 20), [None; 3]),
        row("treenet-xtrans-fp32.onnx", Some(3438 << 20), [None; 3]),
        row(
            "ansel-large-fp16.onnx",
            Some(3438 << 20),
            [gib10(24), gib10(26), gib10(21)],
        ),
        row(
            "raw_denoiser.onnx",
            Some(5 << 29),
            [gib10(11), gib10(6), gib10(9)],
        ),
        row("raw_denoiser_bayer.onnx", Some(5 << 29), [None; 3]),
        row(
            "upernet_convnext_large_sky_768_fp16.onnx",
            Some(2751 << 20),
            [None; 3],
        ),
        row(
            "upernet_convnext_large_landscape_768_fp16.onnx",
            Some(2761 << 20),
            [None; 3],
        ),
        row(
            "upernet_convnext_large_landscape_768_v2_fp16.onnx",
            Some(2761 << 20),
            [gib10(27), gib10(25), gib10(26)],
        ),
        row("parsing_resnet18.onnx", Some(3 << 27), [None; 3]),
        // The parser with YuNet.
        row(
            "parsing_resnet18_gpu.onnx",
            Some(3 << 27),
            [gib10(5), gib10(4), gib10(3)],
        ),
        // TensorRT-RTX's fp16 parser: the admission is its fp32 sibling's.
        row("parsing_resnet18_gpu-fp16.onnx", Some(3 << 27), [None; 3]),
        // ArcFace R50 in fp16 at a batch of 32 crops, ONNX Runtime's CUDA
        // provider, RTX 4070: the device grew 536 MiB over the CUDA context
        // (282 at 16). DirectML and WebGPU not measured: CUDA's figure.
        row(
            "w600k_r50_fp16.onnx",
            Some(600 << 20),
            [gib10(6), gib10(6), gib10(6)],
        ),
        // The people index's bundled detector and recognizer, the same
        // measurement: YOLOv8n-face at its batch of four 1024 px squares and
        // SFace at a batch of 32 crops each grew the device 544 MiB.
        row(
            "face_detection_yolov8n_1024x4.onnx",
            Some(600 << 20),
            [None; 3],
        ),
        row(
            "face_recognition_sface_2021dec_dyn.onnx",
            Some(600 << 20),
            [None; 3],
        ),
        // The peak is the click's, encoder plus decoder, the graph before the
        // lighter matting: an order of magnitude. The admission is the encoder's
        // own growth on CUDA, 2161 MiB.
        row(
            "zim-vitb-encoder-fp16-f16out.onnx",
            Some(2161 << 20),
            [gib10(32), gib10(22), gib10(26)],
        ),
        // CUDA 1127 MiB, the same measurement; the encoder's peak weighs it.
        row("zim-vitb-decoder-f16in.onnx", Some(1127 << 20), [None; 3]),
        row(
            "efficient-sam-ti-2025apr.onnx",
            None,
            [gib10(7), gib10(5), gib10(7)],
        ),
        row(
            "depth-anything-v2-small-fp16.onnx",
            None,
            [gib10(7), gib10(8), gib10(6)],
        ),
        row(
            "geocalib-perspective-field-pinhole.onnx",
            None,
            [gib10(5), gib10(7), gib10(6)],
        ),
    ];

    /// The arena a model's first CPU run grows, measured as process peak minus
    /// resident after load (Linux and Windows 11; lite at 512, Linux: 0.9 GiB).
    /// RVM
    /// and MODNet stay under 0.2 GiB.
    const MODEL_CPU: &[(&str, u64)] = &[
        ("birefnet-general-fp16.onnx", 8 << 30),
        ("birefnet-portrait-fp16.onnx", 8 << 30),
        ("birefnet_lite_fp16.onnx", 15 << 29),
        ("birefnet-lite-512-fp32.onnx", 1 << 30),
        ("birefnet-matting-fp32.onnx", 4 << 30),
    ];

    /// Unlisted models declare their weights, external data included: an
    /// export with external weights keeps them in `<name>.onnx_data`.
    pub fn model_device(model: &std::path::Path) -> u64 {
        model_device_measured(model).unwrap_or_else(|| {
            let bytes =
                |path: &std::path::Path| std::fs::metadata(path).map_or(0, |meta| meta.len());
            bytes(model) + bytes(&model.with_extension("onnx_data"))
        })
    }

    /// The device peak of one Run on TensorRT-RTX where it is far from the
    /// CUDA arena `admit` declares: the masks' sessions allocate per Run and
    /// keep only their engine between Runs. nvidia-smi every 5 ms over four
    /// Runs on the app's session options, peak minus the idle device before
    /// the load, RTX 4070, plugin 0.5.0: BiRefNet General 1156
    /// MiB, the hair matting 2702, the HR matting 1404, the ZIM-B encoder 1130;
    /// the ZIM-B decoder 310 over twelve prompts of two to seven points.
    const MODEL_DEVICE_TENSORRT_RTX: &[(&str, u64)] = &[
        ("birefnet-general-fp16.onnx", 1200 << 20),
        ("birefnet-matting-fp16-ln32.onnx", 2750 << 20),
        ("birefnet-hr-matting-1024-fp16.onnx", 1450 << 20),
        ("zim-vitb-encoder-fp16-f16out.onnx", 1150 << 20),
        ("zim-vitb-decoder-f16in.onnx", 350 << 20),
    ];

    /// [`model_device`] for a Run on `provider` (its label): the TensorRT-RTX
    /// figure where one is measured.
    pub fn model_device_on(model: &std::path::Path, provider: &str) -> u64 {
        let file = model.file_name().and_then(|file| file.to_str());
        MODEL_DEVICE_TENSORRT_RTX
            .iter()
            .find(|(name, _)| provider == "TensorRT-RTX" && file == Some(*name))
            .map_or_else(|| model_device(model), |(_, bytes)| *bytes)
    }

    /// The measured device peak, `None` for an unlisted model: the floor of a
    /// CUDA arena's cap, where an unlisted model's weights would leave its
    /// activations no room.
    pub fn model_device_measured(model: &std::path::Path) -> Option<u64> {
        let file = model.file_name()?.to_str()?;
        MODEL_DEVICE
            .iter()
            .find(|need| need.file == file)
            .and_then(|need| need.admit)
    }

    /// What `file` peaks at on `engine`; `None` when it does not run there.
    pub fn model_peak(file: &str, engine: Engine) -> Option<u64> {
        MODEL_DEVICE
            .iter()
            .find(|need| need.file == file)
            .and_then(|need| need.peak[engine as usize])
    }

    /// What `file` grows on the CPU; zero when unlisted (RVM, MODNet).
    pub fn model_cpu_named(file: &str) -> u64 {
        MODEL_CPU
            .iter()
            .find(|(name, _)| *name == file)
            .map_or(0, |(_, bytes)| *bytes)
    }

    pub fn model_cpu(model: &std::path::Path) -> u64 {
        model
            .file_name()
            .and_then(|file| file.to_str())
            .map_or(0, model_cpu_named)
    }

    pub fn bytes(per_pixel: u64, width: u32, height: u32) -> u64 {
        u64::from(width)
            .saturating_mul(u64::from(height))
            .saturating_mul(per_pixel)
    }
}

#[derive(Default)]
struct State {
    held: u64,
    next_ticket: u64,
    waiting: VecDeque<u64>,
    /// Permits returned so far: what lets a waiter ask the release worker
    /// again (`Pool::wait`).
    returned: u64,
}

/// The RAM parts, then the device parts: a pool's index into a job's holdings.
const POOLS: usize = 2 * PARTS.len();

/// One part's semaphore, counted in MiB and served in arrival order.
pub struct Pool {
    id: usize,
    capacity: AtomicU64,
    state: Mutex<State>,
    released: Condvar,
    reclaimers: Mutex<Vec<fn(u64)>>,
}

impl Pool {
    /// `ram-Render`, `vram-Preview`, … for the trace lines.
    #[cfg(feature = "diag-trace")]
    fn trace_name(&self) -> String {
        let memory = if self.id < PARTS.len() { "ram" } else { "vram" };
        format!("{memory}-{:?}", PARTS[self.id % PARTS.len()])
    }

    const fn new(id: usize) -> Self {
        Self {
            id,
            capacity: AtomicU64::new(0),
            state: Mutex::new(State {
                held: 0,
                next_ticket: 0,
                waiting: VecDeque::new(),
                returned: 0,
            }),
            released: Condvar::new(),
            reclaimers: Mutex::new(Vec::new()),
        }
    }

    pub fn capacity_bytes(&self) -> u64 {
        self.capacity.load(Ordering::Relaxed) * MIB
    }

    /// Whether `bytes` fits this part with nothing else in it.
    pub fn fits(&self, bytes: u64) -> bool {
        bytes.div_ceil(MIB) <= self.capacity.load(Ordering::Relaxed)
    }

    /// Release idle cached memory of this part for a waiter: the cache must
    /// keep anything a running job still owns. The reclaimer runs on the
    /// release worker only, with the need in bytes of the waiter that asked,
    /// and is asked again, while that waiter heads the queue, once a permit
    /// of the part has come back.
    pub fn register_reclaimer(&self, reclaim: fn(u64)) {
        self.reclaimers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(reclaim);
    }

    /// Ask the part's idle caches to let go for a need of `bytes` and wait for
    /// the release worker's pass while it makes progress.
    pub fn reclaim(&'static self, bytes: u64) {
        if on_release_worker() {
            self.run_reclaimers(bytes);
        } else {
            release_ask(&[self], bytes).wait();
        }
    }

    fn run_reclaimers(&self, bytes: u64) {
        debug_assert!(
            on_release_worker(),
            "a reclaimer runs only on the release worker"
        );
        let reclaimers = self
            .reclaimers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        for reclaim in reclaimers {
            // A reclaimer that panics leaves the others and the worker running.
            let _ = std::panic::catch_unwind(|| reclaim(bytes));
            RELEASE.progressed();
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The MiB a need takes: a need larger than the part takes all of it and
    /// runs alone.
    fn need_mib(&self, bytes: u64) -> u64 {
        bytes
            .div_ceil(MIB)
            .min(self.capacity.load(Ordering::Relaxed))
    }

    /// Never waits, so it is no stage of the job it runs in: what it grants
    /// is the holder's own, a cache that may outlive the job.
    pub fn try_acquire(&'static self, bytes: u64) -> Option<Permit> {
        let mib = self.need_mib(bytes);
        let mut state = self.lock();
        (state.waiting.is_empty() && state.held + mib <= self.capacity.load(Ordering::Relaxed))
            .then(|| {
                state.held += mib;
                Permit::new(self, mib, mib, None)
            })
    }

    /// Wait for `bytes` of this part in arrival order; the release worker is
    /// asked to free the part's idle caches while the waiter heads the queue.
    /// Inside a job that holds memory of this part nothing is waited for
    /// (`Pool::within_job`). `None` = aborted.
    pub fn acquire(&'static self, bytes: u64, should_abort: impl Fn() -> bool) -> Option<Permit> {
        if let Some(permit) = self.within_job(bytes) {
            return Some(permit);
        }
        let mib = self.need_mib(bytes);
        {
            let mut state = self.lock();
            if state.waiting.is_empty() && state.held + mib <= self.capacity.load(Ordering::Relaxed)
            {
                state.held += mib;
                return Some(Permit::new(self, mib, mib, Job::current()));
            }
        }
        self.wait(bytes, should_abort, false)
    }

    /// [`Pool::acquire`] ahead of every waiter: what the user is looking at
    /// does not queue behind background work. A granted permit is never taken
    /// back; only the memory already held is waited for.
    pub fn acquire_first(
        &'static self,
        bytes: u64,
        should_abort: impl Fn() -> bool,
    ) -> Option<Permit> {
        if let Some(permit) = self.within_job(bytes) {
            return Some(permit);
        }
        let mib = self.need_mib(bytes);
        {
            let mut state = self.lock();
            if state.held + mib <= self.capacity.load(Ordering::Relaxed) {
                state.held += mib;
                return Some(Permit::new(self, mib, mib, Job::current()));
            }
        }
        self.wait(bytes, should_abort, true)
    }

    /// A stage of a job that already holds memory of this part: the job's need
    /// was declared when it first took the part, so the stage is served from
    /// those holdings and never waits on them. What it needs past them comes
    /// from what the part has free, without waiting; the device's room decides
    /// whole or bands.
    fn within_job(&'static self, bytes: u64) -> Option<Permit> {
        let job = Job::current()?;
        let own = job.held(self.id);
        if own == 0 {
            return None;
        }
        let mib = self.need_mib(bytes);
        let mut state = self.lock();
        let free = self
            .capacity
            .load(Ordering::Relaxed)
            .saturating_sub(state.held);
        let extra = mib.saturating_sub(own).min(free);
        state.held += extra;
        Some(Permit::new(self, extra, mib.min(own + extra), Some(job)))
    }

    fn wait(
        &'static self,
        bytes: u64,
        should_abort: impl Fn() -> bool,
        first: bool,
    ) -> Option<Permit> {
        debug_assert!(
            !on_release_worker(),
            "the release worker never waits in a pool"
        );
        debug_assert!(
            Job::current().is_none_or(|job| job.held(self.id) == 0),
            "a job never waits on its own holdings"
        );
        let mib = self.need_mib(bytes);
        #[cfg(feature = "diag-trace")]
        let waited = std::time::Instant::now();
        #[cfg(feature = "diag-trace")]
        let mut asks = 0_u32;
        // The pass asked for and the permits returned when it was asked.
        let mut asked: Option<(Release, u64)> = None;
        let mut state = self.lock();
        let ticket = state.next_ticket;
        state.next_ticket += 1;
        if first {
            state.waiting.push_front(ticket);
        } else {
            state.waiting.push_back(ticket);
        }
        loop {
            let head = state.waiting.front() == Some(&ticket);
            if head && state.held + mib <= self.capacity.load(Ordering::Relaxed) {
                state.waiting.pop_front();
                state.held += mib;
                self.released.notify_all();
                #[cfg(feature = "diag-trace")]
                crate::trace_event!(
                    "pool-wait",
                    "pool={} need_mib={mib} wait_ms={:.1} asks={asks} outcome=granted",
                    self.trace_name(),
                    waited.elapsed().as_secs_f64() * 1e3
                );
                return Some(Permit::new(self, mib, mib, Job::current()));
            }
            // One request per wait: the worker's pass wakes the waiter, and
            // asking again before memory came back would only rerun the
            // reclaimers that just found nothing. A returned permit (a
            // reclaimer's cache, another job's stage) earns one more pass.
            let ask = head
                && asked
                    .as_ref()
                    .is_none_or(|(_, returned)| *returned != state.returned);
            let returned = state.returned;
            drop(state);
            if ask && asked.as_ref().is_none_or(|(pass, _)| pass.done()) {
                asked = Some((release_ask(&[self], bytes), returned));
                #[cfg(feature = "diag-trace")]
                {
                    asks += 1;
                }
            }
            let aborted = should_abort();
            state = self.lock();
            if aborted {
                state.waiting.retain(|waiting| *waiting != ticket);
                self.released.notify_all();
                #[cfg(feature = "diag-trace")]
                crate::trace_event!(
                    "pool-wait",
                    "pool={} need_mib={mib} wait_ms={:.1} asks={asks} outcome=aborted",
                    self.trace_name(),
                    waited.elapsed().as_secs_f64() * 1e3
                );
                return None;
            }
            state = self
                .released
                .wait_timeout(state, Duration::from_millis(25))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

/// MiB of one part, returned on drop.
#[must_use]
pub struct Permit {
    pool: &'static Pool,
    /// What the permit added to the pool and to its job's holdings.
    mib: u64,
    /// What the holder may use: within a job, holdings it already had count.
    granted: u64,
    job: Option<Job>,
}

impl Permit {
    fn new(pool: &'static Pool, mib: u64, granted: u64, job: Option<Job>) -> Self {
        if let Some(job) = &job {
            job.0[pool.id].fetch_add(mib, Ordering::Relaxed);
        }
        Self {
            pool,
            mib,
            granted,
            job,
        }
    }

    pub fn bytes(&self) -> u64 {
        self.granted * MIB
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        if let Some(job) = &self.job {
            job.0[self.pool.id].fetch_sub(self.mib, Ordering::Relaxed);
        }
        {
            let mut state = self.pool.lock();
            state.held -= self.mib;
            state.returned += u64::from(self.mib > 0);
        }
        self.pool.released.notify_all();
    }
}

/// The MiB one job holds in each pool: a photo's develop, an editor render.
/// A job runs on the thread that opened it and on every thread a closure of
/// it is carried to ([`Job::enter`]): rayon, a scoped or a spawned thread.
#[derive(Clone)]
pub struct Job(Arc<[AtomicU64; POOLS]>);

thread_local! {
    static JOB: RefCell<Option<Job>> = const { RefCell::new(None) };
    static RELEASE_WORKER: Cell<bool> = const { Cell::new(false) };
}

impl Job {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self(Arc::new(std::array::from_fn(|_| AtomicU64::new(0))))
    }

    /// The job this thread runs in, to carry into a closure another thread runs.
    pub fn current() -> Option<Self> {
        JOB.with(|slot| slot.borrow().clone())
    }

    /// Run `run` on this thread as part of this job.
    pub fn enter<R>(&self, run: impl FnOnce() -> R) -> R {
        struct Reset(Option<Job>);
        impl Drop for Reset {
            fn drop(&mut self) {
                let previous = self.0.take();
                JOB.with(|slot| *slot.borrow_mut() = previous);
            }
        }
        let _reset = Reset(JOB.with(|slot| slot.borrow_mut().replace(self.clone())));
        run()
    }

    fn held(&self, pool: usize) -> u64 {
        self.0[pool].load(Ordering::Relaxed)
    }

    /// Whether the job holds memory of `pool`, which its stages are then
    /// served from.
    pub fn holds(&self, pool: &Pool) -> bool {
        self.held(pool.id) > 0
    }
}

/// Run `run` as one job, or as part of the job this thread already runs in.
pub fn job<R>(run: impl FnOnce() -> R) -> R {
    match Job::current() {
        Some(_) => run(),
        None => Job::new().enter(run),
    }
}

/// Run `run` inside `job` when there is one: the closure a job hands to
/// another thread.
pub fn carried<R>(job: Option<Job>, run: impl FnOnce() -> R) -> R {
    match job {
        Some(job) => job.enter(run),
        None => run(),
    }
}

/// The release worker's queue: the need its next pass asks each pool's
/// reclaimers for, and how far its passes went.
struct ReleaseState {
    asks: [Option<u64>; POOLS],
    started: u64,
    finished: u64,
    /// Reclaimers run so far, the worker's progress signal.
    progress: u64,
}

struct ReleaseQueue {
    state: Mutex<ReleaseState>,
    signal: Condvar,
}

static RELEASE: ReleaseQueue = ReleaseQueue {
    state: Mutex::new(ReleaseState {
        asks: [None; POOLS],
        started: 0,
        finished: 0,
        progress: 0,
    }),
    signal: Condvar::new(),
};

/// How long a caller waits for a pass that shows no progress: a reclaimer
/// blocked on a lock the caller holds stalls the worker, and the caller goes
/// on with what was released by then.
const RELEASE_STALL: Duration = Duration::from_millis(500);

/// Reclaimers drop ONNX sessions, whose teardown needs an inference stack.
const RELEASE_STACK_BYTES: usize = 16 << 20;

impl ReleaseQueue {
    fn lock(&self) -> std::sync::MutexGuard<'_, ReleaseState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn progressed(&self) {
        self.lock().progress += 1;
        self.signal.notify_all();
    }
}

fn on_release_worker() -> bool {
    RELEASE_WORKER.with(Cell::get)
}

fn pool_at(id: usize) -> &'static Pool {
    if id < PARTS.len() {
        &RAM[id]
    } else {
        &VRAM[id - PARTS.len()]
    }
}

fn all_pools() -> [&'static Pool; POOLS] {
    std::array::from_fn(pool_at)
}

/// A pass of the release worker that was asked for.
struct Release(u64);

impl Release {
    fn done(&self) -> bool {
        RELEASE.lock().finished >= self.0
    }

    /// Wait for the pass while the worker makes progress, never on a lock;
    /// `false` = it stalled first.
    fn wait(self) -> bool {
        debug_assert!(
            !on_release_worker(),
            "the release worker never waits on itself"
        );
        let mut state = RELEASE.lock();
        let mut seen = state.progress;
        let mut since = std::time::Instant::now();
        loop {
            if state.finished >= self.0 {
                return true;
            }
            if state.progress != seen {
                seen = state.progress;
                since = std::time::Instant::now();
            }
            let Some(left) = RELEASE_STALL.checked_sub(since.elapsed()) else {
                return false;
            };
            state = RELEASE
                .signal
                .wait_timeout(state, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

/// Ask the release worker to run the reclaimers of `pools` for a need of
/// `bytes`. The caller does not wait unless it calls [`Release::wait`].
fn release_ask(pools: &[&'static Pool], bytes: u64) -> Release {
    static WORKER: OnceLock<()> = OnceLock::new();
    WORKER.get_or_init(|| {
        let _ = std::thread::Builder::new()
            .name("memory-release".to_owned())
            .stack_size(RELEASE_STACK_BYTES)
            .spawn(release_worker);
    });
    let mut state = RELEASE.lock();
    for pool in pools {
        let ask = &mut state.asks[pool.id];
        *ask = Some(ask.map_or(bytes, |asked| asked.max(bytes)));
    }
    RELEASE.signal.notify_all();
    Release(state.started + 1)
}

/// The one thread reclaimers run on. It holds no permit and no lock while they
/// run, so a waiter's own locks never sit under a reclaimer on its thread.
fn release_worker() {
    RELEASE_WORKER.with(|flag| flag.set(true));
    let mut state = RELEASE.lock();
    loop {
        if state.asks.iter().all(Option::is_none) {
            state = RELEASE
                .signal
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
            continue;
        }
        let asks = std::mem::replace(&mut state.asks, [None; POOLS]);
        state.started += 1;
        drop(state);
        #[cfg(feature = "diag-trace")]
        let pass_at = std::time::Instant::now();
        for (id, bytes) in asks.into_iter().enumerate() {
            if let Some(bytes) = bytes {
                pool_at(id).run_reclaimers(bytes);
            }
        }
        #[cfg(feature = "diag-trace")]
        crate::trace_event!(
            "release",
            "asks_mib=[{}] ms={:.1}",
            asks.iter()
                .enumerate()
                .filter_map(|(id, bytes)| bytes.map(|bytes| format!(
                    "{}:{}",
                    pool_at(id).trace_name(),
                    bytes >> 20
                )))
                .collect::<Vec<_>>()
                .join(","),
            pass_at.elapsed().as_secs_f64() * 1e3
        );
        state = RELEASE.lock();
        state.finished = state.started;
        RELEASE.signal.notify_all();
        drop(state);
        for pool in all_pools() {
            pool.released.notify_all();
        }
        state = RELEASE.lock();
    }
}

static RAM: [Pool; 4] = [Pool::new(0), Pool::new(1), Pool::new(2), Pool::new(3)];
static VRAM: [Pool; 4] = [Pool::new(4), Pool::new(5), Pool::new(6), Pool::new(7)];
static PERCENT: AtomicU8 = AtomicU8::new(DEFAULT_PERCENT);
/// Device bytes, or `u64::MAX` for memory the GPU shares with the host.
static DEVICE_TOTAL: AtomicU64 = AtomicU64::new(0);
const UNIFIED: u64 = u64::MAX;

fn ram_total() -> u64 {
    static TOTAL: OnceLock<u64> = OnceLock::new();
    *TOTAL.get_or_init(|| crate::system_memory::snapshot().total_bytes.unwrap_or(0))
}

fn resize() {
    let percent = u64::from(PERCENT.load(Ordering::Relaxed));
    let ram = ram_total() / 100 * percent;
    let device = DEVICE_TOTAL.load(Ordering::Relaxed);
    let vram = if device == UNIFIED {
        0
    } else {
        device / 100 * percent
    };
    for part in PARTS {
        let (ram_share, vram_share) = part.shares();
        RAM[part.index()]
            .capacity
            .store(ram / 1000 * ram_share / MIB, Ordering::Relaxed);
        VRAM[part.index()]
            .capacity
            .store(vram / 1000 * vram_share / MIB, Ordering::Relaxed);
    }
    for pool in RAM.iter().chain(&VRAM) {
        pool.released.notify_all();
    }
}

/// Apply the user's share. Permits already granted keep their MiB; waiters
/// see the new capacity at once.
pub fn configure(percent: u8) {
    PERCENT.store(percent.clamp(10, 100), Ordering::Relaxed);
    resize();
}

pub fn percent() -> u8 {
    PERCENT.load(Ordering::Relaxed)
}

/// The GPU's own memory, once the render device is known. Memory the GPU
/// shares with the host (Apple silicon, integrated graphics) has no device
/// quota: device work draws on the RAM parts.
pub fn configure_device(total_bytes: u64, unified: bool) {
    DEVICE_TOTAL.store(
        if unified { UNIFIED } else { total_bytes },
        Ordering::Relaxed,
    );
    resize();
}

/// Moves on each time the render device was lost and replaced: a GPU
/// session opened under an older value lives on a lost device.
static DEVICE_EPOCH: AtomicU64 = AtomicU64::new(0);
/// The driver reported the render device lost and no new one replaced it.
static DEVICE_LOST: AtomicBool = AtomicBool::new(false);
/// What replaces a lost device, registered by the render.
static DEVICE_RECOVERY: OnceLock<fn()> = OnceLock::new();

pub fn device_epoch() -> u64 {
    DEVICE_EPOCH.load(Ordering::Acquire)
}

pub fn device_lost() -> bool {
    DEVICE_LOST.load(Ordering::Acquire)
}

/// The driver lost the device ([`recovered_device`] once it is replaced).
pub fn lose_device() {
    DEVICE_LOST.store(true, Ordering::Release);
}

/// A new device replaced the lost one, or the CPU path took over: the epoch
/// moves on and the sessions of the old one are reopened at their next use.
pub fn recovered_device() {
    DEVICE_EPOCH.fetch_add(1, Ordering::AcqRel);
    DEVICE_LOST.store(false, Ordering::Release);
}

pub fn register_device_recovery(recover: fn()) {
    let _ = DEVICE_RECOVERY.set(recover);
}

/// Run `work`; when it failed while the device was lost, or a new one
/// replaced it meanwhile, replace the device and run `work` once more: its
/// sessions reopen on the new device.
pub fn retry_after_device_loss<R>(
    mut work: impl FnMut() -> Result<R, String>,
) -> Result<R, String> {
    let epoch = device_epoch();
    let result = work();
    if result.is_err() && (device_lost() || device_epoch() != epoch) {
        if let Some(recover) = DEVICE_RECOVERY.get() {
            recover();
        }
        return work();
    }
    result
}

/// This process's device usage and the driver's budget for it, in bytes.
type DeviceUsage = fn() -> Option<(u64, u64)>;

static DEVICE_USAGE: OnceLock<DeviceUsage> = OnceLock::new();

/// Where this process's device usage and the driver's budget for it come
/// from: the GPU context, every engine included. Registered once by the app.
pub fn register_device_usage(probe: DeviceUsage) {
    let _ = DEVICE_USAGE.set(probe);
}

/// The bytes by which `need` more on the device passes the user's share of
/// the budget the driver grants (past it the OS pages and DirectML loses the
/// device): zero when it fits, `None` while nothing reports the usage.
pub fn device_excess(need: u64) -> Option<u64> {
    let (usage, budget) = DEVICE_USAGE.get().and_then(|probe| probe())?;
    Some(
        usage
            .saturating_add(need)
            .saturating_sub(budget / 100 * u64::from(percent())),
    )
}

/// What the driver's budget for this process leaves free past its usage, in
/// bytes; `None` while nothing reports the usage.
pub fn device_free() -> Option<u64> {
    let (usage, budget) = DEVICE_USAGE.get().and_then(|probe| probe())?;
    Some(budget.saturating_sub(usage))
}

/// Whether `need` more on the device passes the user's share of the budget
/// ([`device_excess`]); `None` while nothing reports the usage.
pub fn device_pressed(need: u64) -> Option<bool> {
    device_excess(need).map(|excess| excess > 0)
}

/// Device memory a run never plans to take, whatever the driver reports free:
/// the driver, the compositor and the other processes allocate between the
/// reading and the run. darktable's default device headroom (600 MB).
pub const DEVICE_HEADROOM: u64 = 600 * MIB;

/// What a run may take on the device right now: [`device_free`] less
/// [`DEVICE_HEADROOM`]. A run larger than this develops in bands; `None`
/// while nothing reports the usage.
pub fn device_room() -> Option<u64> {
    device_free().map(|free| free.saturating_sub(DEVICE_HEADROOM))
}

/// Ask every part's idle caches to let go for a device need of `bytes` and
/// wait for that pass while the release worker makes progress: a cache
/// registered before the device was known sits on a device part even on
/// unified memory, where [`vram`] hands out the RAM ones.
pub fn reclaim_device(bytes: u64) {
    if on_release_worker() {
        all_pools()
            .into_iter()
            .for_each(|pool| pool.run_reclaimers(bytes));
    } else {
        release_ask(&all_pools(), bytes).wait();
    }
}

pub fn ram(part: Part) -> &'static Pool {
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(resize);
    &RAM[part.index()]
}

/// Whether the GPU shares the host's memory, so [`vram`] hands out RAM parts.
pub fn unified() -> bool {
    DEVICE_TOTAL.load(Ordering::Relaxed) == UNIFIED
}

/// The device part, or the RAM part on unified memory.
pub fn vram(part: Part) -> &'static Pool {
    if unified() {
        ram(part)
    } else {
        &VRAM[part.index()]
    }
}

/// One photo's reservation for its whole develop, taken inside the photo's
/// job: its `host` need in the RAM render part and, where the device render
/// part is that same RAM (unified memory), its `device` need too, so the
/// device stages are served from the job's holdings. Elsewhere each device
/// stage waits for its need in the device part. `None` = aborted.
pub fn reserve_photo(host: u64, device: u64, should_abort: impl Fn() -> bool) -> Option<Permit> {
    let device = if unified() { device } else { 0 };
    ram(Part::Render).acquire(host.saturating_add(device), should_abort)
}

/// Free RAM a grant that only raises detail leaves to the machine. The parts
/// count declared needs against a share of total RAM, which the programs
/// beside RedLnx can already hold: on a 13.4 GB laptop the kernel killed the
/// app with 0.34-0.48 GB available, its share not yet spent.
const FREE_RAM_RESERVE: u64 = 512 * MIB;

/// Whether the machine's free RAM holds `bytes` beside the reserve; unknown
/// free RAM holds it.
pub fn free_ram_holds(bytes: u64) -> bool {
    crate::system_memory::snapshot()
        .available_bytes
        .is_none_or(|available| available >= bytes.saturating_add(FREE_RAM_RESERVE))
}

/// Wait until [`free_ram_holds`] `bytes`, asking the release worker to free
/// the idle caches of every part meanwhile: the memory is the machine's,
/// whichever part counts it. `false` = aborted.
pub fn wait_for_free_ram(bytes: u64, should_abort: impl Fn() -> bool) -> bool {
    let mut asked: Option<Release> = None;
    loop {
        if free_ram_holds(bytes) {
            return true;
        }
        if asked.as_ref().is_none_or(Release::done) {
            asked = Some(release_ask(&all_pools(), bytes));
        }
        if should_abort() {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// RAM and device quota in bytes, for the settings and the logs.
pub fn quota_bytes() -> (u64, u64) {
    let percent = u64::from(percent());
    let device = DEVICE_TOTAL.load(Ordering::Relaxed);
    (
        ram_total() / 100 * percent,
        if device == UNIFIED {
            0
        } else {
            device / 100 * percent
        },
    )
}

/// Physical RAM and device memory (`None` before the device is known, or
/// shared with the host).
pub fn totals() -> (u64, Option<u64>) {
    let device = DEVICE_TOTAL.load(Ordering::Relaxed);
    (
        ram_total(),
        (device != 0 && device != UNIFIED).then_some(device),
    )
}
