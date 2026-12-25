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
// Asynchronous scope consumer for the typed display terminal.
// Presentation and the next edit never wait for bucket readback.
// One worker owns reusable counters/staging; pending work is latest-only.
// Completion is admitted by generation, coherence, and progressive quality.

use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use wgpu::util::DeviceExt;

use crate::gpu::context::{self, GpuContext, ResidentSlot};
use crate::gpu::spatial::GpuImage;
use crate::presenter::{PreviewFrameKey, PreviewTier, ScopeTapFrame};
use crate::scope_readout::{
    ChannelBins, HISTOGRAM_BINS, ScopeDemand, ScopeQuality, ScopeReadout, ScopeSourceTier,
    VECTORSCOPE_SIZE, WAVEFORM_COLUMNS, Waveform, srgb_code_thresholds,
};

const WORKGROUP: u32 = 64;
const TARGET_INVOCATIONS: u32 = 64 * 1024;
const HISTOGRAM_LEN: usize = 4 * HISTOGRAM_BINS;
const WAVEFORM_LEN: usize = 4 * WAVEFORM_COLUMNS * HISTOGRAM_BINS;
const VECTORSCOPE_LEN: usize = VECTORSCOPE_SIZE * VECTORSCOPE_SIZE;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ScopeParams {
    frame_w: u32,
    frame_h: u32,
    columns: u32,
    demand: u32,
    total_threads: u32,
    groups_x: u32,
    pad0: u32,
    pad1: u32,
}

struct Counters {
    histogram: wgpu::Buffer,
    waveform: wgpu::Buffer,
    vectorscope: wgpu::Buffer,
    staging: wgpu::Buffer,
    uniform: wgpu::Buffer,
    thresholds: wgpu::Buffer,
}

struct ScopePipeline {
    bin: wgpu::ComputePipeline,
    histogram_from_waveform: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
    available: Arc<ResidentSlot<Counters>>,
}

static SCOPE_PIPELINE: crate::gpu::context::DeviceCell<&'static ScopePipeline> =
    crate::gpu::context::DeviceCell::new();

fn counter_buffer(ctx: &GpuContext, label: &str, len: usize) -> wgpu::Buffer {
    ctx.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: (len * std::mem::size_of::<u32>()) as u64,
        usage: wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_DST
            | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    })
}

fn build_counters(ctx: &GpuContext) -> Counters {
    // One word after the four planes counts the pixels at the tone curve's black.
    let total = HISTOGRAM_LEN + 1 + WAVEFORM_LEN + VECTORSCOPE_LEN;
    Counters {
        histogram: counter_buffer(ctx, "redlnx-scopes-histogram", HISTOGRAM_LEN + 1),
        waveform: counter_buffer(ctx, "redlnx-scopes-waveform", WAVEFORM_LEN),
        vectorscope: counter_buffer(ctx, "redlnx-scopes-vectorscope", VECTORSCOPE_LEN),
        staging: ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("redlnx-scopes-staging"),
            size: (total * std::mem::size_of::<u32>()) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        }),
        uniform: ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("redlnx-scopes-params"),
            size: std::mem::size_of::<ScopeParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }),
        thresholds: ctx
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("redlnx-scopes-srgb-thresholds"),
                contents: bytemuck::cast_slice(srgb_code_thresholds()),
                usage: wgpu::BufferUsages::STORAGE,
            }),
    }
}

fn build(ctx: &GpuContext) -> ScopePipeline {
    let module = ctx
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("redlnx-presenter-scopes"),
            source: wgpu::ShaderSource::Wgsl(include_str!("scopes.wgsl").into()),
        });
    let storage = |binding: u32, read_only: bool| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    let layout = ctx
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("redlnx-presenter-scopes-bgl"),
            entries: &[
                storage(0, true),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                storage(2, false),
                storage(3, false),
                storage(4, false),
                storage(5, true),
            ],
        });
    let pipeline_layout = ctx
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("redlnx-presenter-scopes-pl"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
    // `bin` clears its whole local histogram before the barrier, so WGSL's
    // implicit zero-fill is dead work that FXC compiles slowly on DX12 (see
    // `plumbing::pipeline_written_workgroup`).
    let make_pipeline = |label: &'static str, entry_point: &'static str| {
        ctx.device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some(entry_point),
                compilation_options: wgpu::PipelineCompilationOptions {
                    zero_initialize_workgroup_memory: false,
                    ..Default::default()
                },
                cache: None,
            })
    };
    let available = Arc::new(ResidentSlot::new());
    available.park(build_counters(ctx));
    ScopePipeline {
        bin: make_pipeline("redlnx-presenter-scopes-bin", "bin"),
        histogram_from_waveform: make_pipeline(
            "redlnx-presenter-scopes-histogram-reduce",
            "histogram_from_waveform",
        ),
        layout,
        available,
    }
}

fn pipeline(ctx: &GpuContext) -> &'static ScopePipeline {
    SCOPE_PIPELINE.get_or_init(ctx, || Box::leak(Box::new(build(ctx))))
}

pub fn warm(ctx: &GpuContext) {
    let _ = pipeline(ctx);
}

#[derive(Clone, Copy)]
struct ReadbackSpan {
    offset: u64,
    bytes: u64,
    len: usize,
}

struct PendingBin {
    counters: Option<Counters>,
    available: Arc<ResidentSlot<Counters>>,
    spans: [ReadbackSpan; 3],
    width: u32,
    height: u32,
    columns: u32,
    mapped_bytes: u64,
    completion: Receiver<Result<(), wgpu::BufferAsyncError>>,
}

enum BinPoll {
    Pending(Box<PendingBin>),
    Ready(Box<ScopeReadout>),
    Failed(String),
}

fn start_bin(
    ctx: &GpuContext,
    frame: &GpuImage,
    demand: ScopeDemand,
) -> Result<PendingBin, String> {
    let built = pipeline(ctx);
    let counters = built
        .available
        .take()
        .unwrap_or_else(|| build_counters(ctx));
    let columns = (WAVEFORM_COLUMNS as u32).min(frame.width);
    let waveform_plane = columns as usize * HISTOGRAM_BINS;
    let desired_groups = TARGET_INVOCATIONS.div_ceil(WORKGROUP).max(1);
    let max_groups = ctx.device.limits().max_compute_workgroups_per_dimension;
    let groups_x = desired_groups.min(max_groups);
    let groups_y = desired_groups.div_ceil(groups_x).min(max_groups);
    let params = ScopeParams {
        frame_w: frame.width,
        frame_h: frame.height,
        columns,
        demand: demand.bits(),
        total_threads: groups_x * groups_y * WORKGROUP,
        groups_x,
        pad0: 0,
        pad1: 0,
    };
    ctx.queue
        .write_buffer(&counters.uniform, 0, bytemuck::bytes_of(&params));
    let bind = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("redlnx-scopes-bg"),
        layout: &built.layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: frame.buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: counters.uniform.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: counters.histogram.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: counters.waveform.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: counters.vectorscope.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: counters.thresholds.as_entire_binding(),
            },
        ],
    });
    let mut encoder = ctx
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("redlnx-scopes"),
        });
    let plan = [
        (&counters.histogram, HISTOGRAM_LEN + 1, demand.histogram),
        (&counters.waveform, 4 * waveform_plane, demand.waveform),
        (&counters.vectorscope, VECTORSCOPE_LEN, demand.vectorscope),
    ];
    for (buffer, len, wanted) in &plan {
        if *wanted {
            encoder.clear_buffer(buffer, 0, Some((len * 4) as u64));
        }
    }
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("redlnx-scopes-bin"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&built.bin);
        pass.set_bind_group(0, &bind, &[]);
        pass.dispatch_workgroups(groups_x, groups_y, 1);
    }
    if demand.histogram && demand.waveform {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("redlnx-scopes-histogram-reduce"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&built.histogram_from_waveform);
        pass.set_bind_group(0, &bind, &[]);
        pass.dispatch_workgroups((HISTOGRAM_LEN as u32).div_ceil(WORKGROUP), 1, 1);
    }
    let mut offset = 0_u64;
    let mut spans = [
        ReadbackSpan {
            offset: 0,
            bytes: 0,
            len: HISTOGRAM_LEN,
        },
        ReadbackSpan {
            offset: 0,
            bytes: 0,
            len: 4 * waveform_plane,
        },
        ReadbackSpan {
            offset: 0,
            bytes: 0,
            len: VECTORSCOPE_LEN,
        },
    ];
    for (index, (buffer, len, wanted)) in plan.iter().enumerate() {
        let bytes = (*len * 4) as u64;
        if *wanted {
            encoder.copy_buffer_to_buffer(buffer, 0, &counters.staging, offset, bytes);
            spans[index].offset = offset;
            spans[index].bytes = bytes;
            offset += bytes;
        }
    }
    ctx.queue.submit(std::iter::once(encoder.finish()));
    let slice = counters.staging.slice(..offset.max(4));
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = tx.send(result);
    });
    Ok(PendingBin {
        counters: Some(counters),
        available: Arc::clone(&built.available),
        spans,
        width: frame.width,
        height: frame.height,
        columns,
        mapped_bytes: offset.max(4),
        completion: rx,
    })
}

fn poll_bin(mut pending: PendingBin) -> BinPoll {
    let mapped_result = match pending.completion.try_recv() {
        Ok(result) => result,
        Err(TryRecvError::Empty) => return BinPoll::Pending(Box::new(pending)),
        Err(TryRecvError::Disconnected) => {
            if let Some(counters) = pending.counters.take() {
                pending.available.park(counters);
            }
            return BinPoll::Failed("scopes readback channel closed".to_string());
        }
    };
    if let Err(error) = mapped_result {
        if let Some(counters) = pending.counters.take() {
            pending.available.park(counters);
        }
        return BinPoll::Failed(format!("scopes readback map failed: {error}"));
    }
    let counters = pending.counters.as_ref().expect("scope counters present");
    let mapped = match counters
        .staging
        .slice(..pending.mapped_bytes)
        .get_mapped_range()
    {
        Ok(mapped) => mapped,
        Err(error) => {
            if let Some(counters) = pending.counters.take() {
                counters.staging.unmap();
                pending.available.park(counters);
            }
            return BinPoll::Failed(format!("scopes readback range failed: {error}"));
        }
    };
    let counts: &[u32] = bytemuck::cast_slice(&mapped);
    let take = |span: ReadbackSpan| -> Option<Vec<u32>> {
        if span.bytes == 0 {
            return None;
        }
        let start = span.offset as usize / 4;
        Some(counts[start..start + span.len].to_vec())
    };
    let histogram =
        take(pending.spans[0]).and_then(|flat| ChannelBins::from_planes(&flat, HISTOGRAM_BINS));
    let has_black = histogram.is_some()
        && crate::scope_readout::has_black(
            u64::from(counts[HISTOGRAM_LEN]),
            u64::from(pending.width) * u64::from(pending.height),
        );
    let waveform_plane = pending.columns as usize * HISTOGRAM_BINS;
    let waveform = take(pending.spans[1])
        .and_then(|flat| ChannelBins::from_planes(&flat, waveform_plane))
        .map(|channels| Waveform {
            columns: pending.columns,
            bins: HISTOGRAM_BINS as u32,
            channels,
        });
    let vectorscope = take(pending.spans[2]);
    drop(mapped);
    counters.staging.unmap();
    let mut readout = ScopeReadout {
        width: pending.width,
        height: pending.height,
        pixels_covered: u64::from(pending.width) * u64::from(pending.height),
        has_black,
        histogram,
        waveform,
        vectorscope,
        ..ScopeReadout::empty(pending.width, pending.height)
    };
    readout.domain.waveform_columns = pending.columns as u16;
    if let Some(counters) = pending.counters.take() {
        pending.available.park(counters);
    }
    BinPoll::Ready(Box::new(readout))
}

pub fn bin(
    ctx: &GpuContext,
    frame: &GpuImage,
    demand: ScopeDemand,
) -> Result<ScopeReadout, String> {
    if demand.is_empty() || frame.width == 0 || frame.height == 0 {
        return Ok(ScopeReadout::empty(frame.width, frame.height));
    }
    let mut pending = start_bin(ctx, frame, demand)?;
    loop {
        context::poll_device(&ctx.device)?;
        match poll_bin(pending) {
            BinPoll::Pending(next) => {
                pending = *next;
                std::thread::yield_now();
            }
            BinPoll::Ready(readout) => return Ok(*readout),
            BinPoll::Failed(error) => return Err(error),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RequestKey {
    generation: u64,
    coherence_id: u64,
    quality: ScopeQuality,
}

impl RequestKey {
    fn from_frame(key: &PreviewFrameKey) -> Self {
        Self {
            generation: key.generation,
            coherence_id: key.coherence_id,
            quality: quality_for(key.tier),
        }
    }

    fn admits(self, candidate: Self) -> bool {
        candidate.generation > self.generation
            || candidate.generation == self.generation
                && candidate.coherence_id == self.coherence_id
                && candidate.quality >= self.quality
    }
}

struct ScopeJob {
    frame: GpuImage,
    key: PreviewFrameKey,
    demand: ScopeDemand,
}

struct ScopeInFlight {
    pending: PendingBin,
    key: PreviewFrameKey,
}

type ScopeNotifier = Arc<dyn Fn(u64, u64, ScopeQuality) + Send + Sync>;
type ScopeNotifierState = Mutex<Option<ScopeNotifier>>;
type ScopeNotifierSlot = Arc<ScopeNotifierState>;

pub struct ScopeTap {
    pending: Arc<ResidentSlot<ScopeJob>>,
    requested: Arc<Mutex<Option<RequestKey>>>,
    latest: Arc<Mutex<Option<ScopeReadout>>>,
    notifier: ScopeNotifierSlot,
    wake: std::sync::mpsc::SyncSender<()>,
}

impl Default for ScopeTap {
    fn default() -> Self {
        let pending = Arc::new(ResidentSlot::new());
        let in_flight = Arc::new(ResidentSlot::new());
        let requested = Arc::new(Mutex::new(None));
        let latest = Arc::new(Mutex::new(None));
        let notifier = Arc::new(Mutex::new(None));
        let (wake, receiver) = std::sync::mpsc::sync_channel(1);
        let worker_pending = Arc::clone(&pending);
        let worker_in_flight = Arc::clone(&in_flight);
        let worker_requested = Arc::clone(&requested);
        let worker_latest = Arc::clone(&latest);
        let worker_notifier = Arc::clone(&notifier);
        std::thread::Builder::new()
            .name("redlnx-scope-tap".to_string())
            .spawn(move || {
                scope_worker(
                    receiver,
                    worker_pending,
                    worker_in_flight,
                    worker_requested,
                    worker_latest,
                    worker_notifier,
                )
            })
            .expect("scope tap worker must start");
        Self {
            pending,
            requested,
            latest,
            notifier,
            wake,
        }
    }
}

impl ScopeTap {
    pub fn request(&self, frame: ScopeTapFrame, demand: ScopeDemand) {
        if demand.is_empty() {
            self.pending.clear();
            *self
                .requested
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = None;
            *self.latest.lock().unwrap_or_else(PoisonError::into_inner) = None;
            return;
        }
        let request = RequestKey::from_frame(&frame.key);
        let mut requested = self
            .requested
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if requested.is_some_and(|current| !current.admits(request)) {
            return;
        }
        *requested = Some(request);
        drop(requested);
        self.pending.park(ScopeJob {
            frame: frame.image,
            key: frame.key,
            demand,
        });
        let _ = self.wake.try_send(());
    }

    pub fn take(&self) -> Option<ScopeReadout> {
        self.latest
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    pub fn set_notifier(&self, notifier: ScopeNotifier) {
        *self.notifier.lock().unwrap_or_else(PoisonError::into_inner) = Some(notifier);
    }

    pub fn clear(&self) {
        self.pending.clear();
        *self
            .requested
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
        *self.latest.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

fn scope_worker(
    receiver: std::sync::mpsc::Receiver<()>,
    pending: Arc<ResidentSlot<ScopeJob>>,
    in_flight: Arc<ResidentSlot<ScopeInFlight>>,
    requested: Arc<Mutex<Option<RequestKey>>>,
    latest: Arc<Mutex<Option<ScopeReadout>>>,
    notifier: ScopeNotifierSlot,
) {
    loop {
        let mut waiting_for_gpu = false;
        let busy = in_flight.map(|_| ()).is_some();
        if !busy && pending.map(|_| ()).is_some() {
            if let Some(ctx) = context::current() {
                if let Some(job) = pending.take() {
                    let key = RequestKey::from_frame(&job.key);
                    let admitted = requested
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .is_some_and(|current| key == current);
                    if admitted && let Ok(started) = start_bin(&ctx, &job.frame, job.demand) {
                        in_flight.park(ScopeInFlight {
                            pending: started,
                            key: job.key,
                        });
                    }
                }
            } else {
                waiting_for_gpu = true;
            }
        }

        if let Some(mut flight) = in_flight.take() {
            if let Some(ctx) = context::current()
                && let Err(error) = context::poll_device(&ctx.device)
            {
                tracing::warn!("scope tap GPU poll failed: {error}");
            }
            match poll_bin(flight.pending) {
                BinPoll::Pending(next) => {
                    flight.pending = *next;
                    in_flight.park(flight);
                }
                BinPoll::Ready(readout) => {
                    publish_completed(*readout, flight.key, &requested, &latest, &notifier);
                }
                BinPoll::Failed(error) => {
                    tracing::warn!("scope tap readback failed: {error}");
                }
            }
        }

        let busy = in_flight.map(|_| ()).is_some();
        // A newer drag frame may have arrived while mapping the previous
        // buckets. Its wake was already consumed; drain the latest slot now.
        if !busy && !waiting_for_gpu && pending.map(|_| ()).is_some() {
            continue;
        }
        let signal = if busy || waiting_for_gpu {
            receiver.recv_timeout(Duration::from_millis(2))
        } else {
            match receiver.recv() {
                Ok(()) => continue,
                Err(_) => break,
            }
        };
        if matches!(signal, Err(std::sync::mpsc::RecvTimeoutError::Disconnected)) {
            break;
        }
    }
}

fn publish_completed(
    readout: ScopeReadout,
    frame_key: PreviewFrameKey,
    requested: &Mutex<Option<RequestKey>>,
    latest: &Mutex<Option<ScopeReadout>>,
    notifier: &ScopeNotifierState,
) {
    let key = RequestKey::from_frame(&frame_key);
    let still_requested = requested
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_some_and(|current| key == current);
    if !still_requested {
        return;
    }
    let readout = readout.identify(
        frame_key.generation,
        frame_key.coherence_id,
        source_tier_for(frame_key.tier),
        key.quality,
    );
    let mut slot = latest.lock().unwrap_or_else(PoisonError::into_inner);
    let replace = slot
        .as_ref()
        .is_none_or(|current| readout.supersedes(current));
    if !replace {
        return;
    }
    *slot = Some(readout);
    drop(slot);
    if let Some(notify) = notifier
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
    {
        notify(key.generation, key.coherence_id, key.quality);
    }
}

const fn quality_for(tier: PreviewTier) -> ScopeQuality {
    match tier {
        PreviewTier::Thumbnail => ScopeQuality::Instant,
        PreviewTier::Progressive2048 => ScopeQuality::Interactive,
        PreviewTier::Full => ScopeQuality::Settled,
    }
}

const fn source_tier_for(tier: PreviewTier) -> ScopeSourceTier {
    match tier {
        PreviewTier::Thumbnail => ScopeSourceTier::Thumbnail,
        PreviewTier::Progressive2048 => ScopeSourceTier::Progressive,
        PreviewTier::Full => ScopeSourceTier::Full,
    }
}
