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
// Shared plumbing of the GPU spatial ops: the GPU-resident image type and
// the process-wide compiled compute pipelines (one device per process via
// gpu::context, so a OnceLock cache is sound). Per-frame cost is bind +
// dispatch only — shader compilation happens once. Every device allocation
// these ops make is taken here, and refused here (see `allocate`).
//
// The frame stays f32 in both directions (measured on RTX 4070 / Vulkan,
// clarity+dehaze at native resolution on the two canonical RAWs, medians of 3):
//   * half precision saves at most half the upload (51 ms of a 435 ms run at
//     24 MP, 110 of 756 at 40 MP, inside the upload's 49-73 ms spread) and
//     drifts p99 1.1e-4 (Bayer) / 3.3e-4 (X-Trans) from f32: 20-60x over this
//     chain's parity tolerance (5e-6 p99), ~100x over the WYSIWYG canary (1e-5).
//   * an 8-bit readback quantises a scene-linear, mid-develop seam: p99 1.95e-3
//     with samples above 1.0 clipped (0.015% on X-Trans), p99 7.8e-2 in the
//     final render. Output bit depth belongs to the file written at the end.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use bytemuck::{Pod, Zeroable};
use rayon::prelude::*;
use wgpu::util::BufferInitDescriptor;

use super::super::context::{GpuContext, ResidentSlot};
use crate::pipeline::LinearImage;

/// Thread-local wall times: a reference render can separate dispatch from
/// synchronization without counting unrelated background renders.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct DispatchTimings {
    pub pipeline: Duration,
    pub submit: Duration,
    pub wait: Duration,
}

thread_local! {
    static DISPATCH_TIMINGS: std::cell::Cell<DispatchTimings> = const { std::cell::Cell::new(DispatchTimings {
        pipeline: Duration::ZERO, submit: Duration::ZERO, wait: Duration::ZERO,
    }) };
}

impl DispatchTimings {
    pub(crate) fn snapshot() -> Self {
        DISPATCH_TIMINGS.get()
    }

    pub(crate) fn since(self, before: Self) -> Self {
        Self {
            pipeline: self.pipeline.saturating_sub(before.pipeline),
            submit: self.submit.saturating_sub(before.submit),
            wait: self.wait.saturating_sub(before.wait),
        }
    }
}

pub(crate) fn record_wait(duration: Duration) {
    DISPATCH_TIMINGS.with(|slot| {
        let mut value = slot.get();
        value.wait += duration;
        slot.set(value);
    });
}

/// Cumulative device-buffer creation counters for one wgpu label.
///
/// These are intentionally creation counters, not an estimate of live VRAM:
/// wgpu owns the final buffer lifetime. The Linux app telemetry pairs their
/// interval deltas with the driver's per-process resident-memory counters, so
/// a growing DRM allocation can still be attributed to the kind of buffer
/// being created immediately before it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BufferAllocationLabelSnapshot {
    pub label: String,
    pub allocations: u64,
    pub bytes: u64,
}

/// Cumulative buffer creations made by the GPU spatial path.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BufferAllocationSnapshot {
    pub allocations: u64,
    pub bytes: u64,
    pub by_label: Vec<BufferAllocationLabelSnapshot>,
}

#[derive(Clone, Copy, Debug, Default)]
struct BufferAllocationLabelTotals {
    allocations: u64,
    bytes: u64,
}

static BUFFER_ALLOCATIONS: AtomicU64 = AtomicU64::new(0);
static BUFFER_ALLOCATION_BYTES: AtomicU64 = AtomicU64::new(0);
static BUFFER_ALLOCATIONS_BY_LABEL: OnceLock<Mutex<HashMap<String, BufferAllocationLabelTotals>>> =
    OnceLock::new();

fn saturating_add(counter: &AtomicU64, value: u64) {
    let _ = counter.try_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
        Some(current.saturating_add(value))
    });
}

fn record_buffer_allocation(label: Option<&str>, bytes: u64) {
    saturating_add(&BUFFER_ALLOCATIONS, 1);
    saturating_add(&BUFFER_ALLOCATION_BYTES, bytes);

    let labels = BUFFER_ALLOCATIONS_BY_LABEL.get_or_init(|| Mutex::new(HashMap::new()));
    let mut labels = labels.lock().unwrap_or_else(PoisonError::into_inner);
    let entry = labels
        .entry(label.unwrap_or("gpu-buffer").to_string())
        .or_default();
    entry.allocations = entry.allocations.saturating_add(1);
    entry.bytes = entry.bytes.saturating_add(bytes);
}

/// Transfers that crossed one boundary: how many and how many bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TransferTotals {
    pub count: u64,
    pub bytes: u64,
}

impl TransferTotals {
    fn since(self, earlier: Self) -> Self {
        Self {
            count: self.count.saturating_sub(earlier.count),
            bytes: self.bytes.saturating_sub(earlier.bytes),
        }
    }
}

/// Cumulative transfers of the spatial path, split by direction: host→device
/// (frame, plane and initialized-buffer uploads), device→host (every readback)
/// and device→device (frame copies and region crops). A caller takes one
/// snapshot before a render and one after and reads the difference: the trace
/// of which boundaries a render crossed, not only how long its upload took.
/// Process-wide, so concurrent renders share it; read a delta only around a
/// render that owns the device at the time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TransferSnapshot {
    pub host_to_device: TransferTotals,
    pub device_to_host: TransferTotals,
    pub device_to_device: TransferTotals,
}

impl TransferSnapshot {
    pub fn since(&self, earlier: &Self) -> Self {
        Self {
            host_to_device: self.host_to_device.since(earlier.host_to_device),
            device_to_host: self.device_to_host.since(earlier.device_to_host),
            device_to_device: self.device_to_device.since(earlier.device_to_device),
        }
    }
}

struct TransferCounter {
    count: AtomicU64,
    bytes: AtomicU64,
}

impl TransferCounter {
    const fn new() -> Self {
        Self {
            count: AtomicU64::new(0),
            bytes: AtomicU64::new(0),
        }
    }

    fn record(&self, bytes: u64) {
        saturating_add(&self.count, 1);
        saturating_add(&self.bytes, bytes);
    }

    fn totals(&self) -> TransferTotals {
        TransferTotals {
            count: self.count.load(Ordering::Relaxed),
            bytes: self.bytes.load(Ordering::Relaxed),
        }
    }
}

static HOST_TO_DEVICE: TransferCounter = TransferCounter::new();
static DEVICE_TO_HOST: TransferCounter = TransferCounter::new();
static DEVICE_TO_DEVICE: TransferCounter = TransferCounter::new();

pub fn transfer_snapshot() -> TransferSnapshot {
    TransferSnapshot {
        host_to_device: HOST_TO_DEVICE.totals(),
        device_to_host: DEVICE_TO_HOST.totals(),
        device_to_device: DEVICE_TO_DEVICE.totals(),
    }
}

/// Snapshot the successful buffer creations made so far by the spatial path.
///
/// The per-label vector is sorted to keep diagnostic log output stable.
pub fn buffer_allocation_snapshot() -> BufferAllocationSnapshot {
    let labels = BUFFER_ALLOCATIONS_BY_LABEL.get_or_init(|| Mutex::new(HashMap::new()));
    let labels = labels.lock().unwrap_or_else(PoisonError::into_inner);
    let mut by_label: Vec<_> = labels
        .iter()
        .map(|(label, totals)| BufferAllocationLabelSnapshot {
            label: label.clone(),
            allocations: totals.allocations,
            bytes: totals.bytes,
        })
        .collect();
    by_label.sort_unstable_by(|left, right| left.label.cmp(&right.label));

    BufferAllocationSnapshot {
        allocations: BUFFER_ALLOCATIONS.load(Ordering::Relaxed),
        bytes: BUFFER_ALLOCATION_BYTES.load(Ordering::Relaxed),
        by_label,
    }
}

/// Every device allocation of the spatial path goes through here. Without an
/// error scope wgpu panics the process on a failed allocation (a 4 GB card
/// fails on the first 40 MP frame at 16 B/px). Inside the scope it is an `Err`:
/// the caller's image is written only by the final readback (chain.rs), so the
/// run re-executes on the CPU rows. The message names buffer and bytes for
/// user bug reports.
fn allocate(
    device: &wgpu::Device,
    label: Option<&str>,
    bytes: u64,
    make: impl FnOnce() -> wgpu::Buffer,
) -> Result<wgpu::Buffer, String> {
    let validation_scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let oom_scope = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let buffer = make();
    let oom = pollster::block_on(oom_scope.pop());
    let validation = pollster::block_on(validation_scope.pop());
    let name = label.unwrap_or("gpu buffer");
    if let Some(err) = oom {
        return Err(format!("gpu out-of-memory: {name} ({bytes} bytes): {err}"));
    }
    if let Some(err) = validation {
        return Err(format!(
            "gpu validation error: {name} ({bytes} bytes): {err}"
        ));
    }
    record_buffer_allocation(label, bytes);
    Ok(buffer)
}

pub fn create_buffer_checked(
    device: &wgpu::Device,
    desc: &wgpu::BufferDescriptor,
) -> Result<wgpu::Buffer, String> {
    allocate(device, desc.label, desc.size, || device.create_buffer(desc))
}

/// [`create_buffer_checked`] for initialized contents. wgpu's
/// `create_buffer_init` maps the buffer before an error scope can be popped,
/// so a failed allocation panics inside wgpu; this redoes its work (same
/// 4-byte padding) on a checked allocation instead of using `DeviceExt`.
pub(crate) fn create_buffer_init_checked(
    device: &wgpu::Device,
    desc: &BufferInitDescriptor,
) -> Result<wgpu::Buffer, String> {
    let unpadded = desc.contents.len() as u64;
    if unpadded == 0 {
        return create_buffer_checked(
            device,
            &wgpu::BufferDescriptor {
                label: desc.label,
                size: 0,
                usage: desc.usage,
                mapped_at_creation: false,
            },
        );
    }
    let buffer = create_buffer_checked(
        device,
        &wgpu::BufferDescriptor {
            label: desc.label,
            size: unpadded.next_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT),
            usage: desc.usage,
            mapped_at_creation: true,
        },
    )?;
    let mut mapped = buffer.slice(..).get_mapped_range_mut().map_err(|error| {
        format!(
            "gpu initialized buffer map failed for {} ({} bytes): {error}",
            desc.label.unwrap_or("gpu buffer"),
            unpadded
        )
    })?;
    mapped
        .slice(..desc.contents.len())
        .copy_from_slice(desc.contents);
    drop(mapped);
    buffer.unmap();
    HOST_TO_DEVICE.record(unpadded);
    Ok(buffer)
}

/// The two costs inside one readback, which a caller timing the round-trip
/// otherwise reads as a single number: `wait` runs from the submit of the
/// device-to-host copy to the mapped range being readable (the transfer
/// itself), `copy` is the host-side repack that follows it. The readback
/// buffer allocation, before the submit, is in neither.
#[derive(Clone, Copy, Debug, Default)]
pub struct ReadbackSplit {
    pub wait: Duration,
    pub copy: Duration,
}

/// Pack `image` into a mapped RGBA-f32 frame range, a whole pixel per store:
/// byte-wise writes to mapped GPU memory prevent efficient stores on discrete
/// adapters.
fn write_rgba_pixels(mapped: &mut wgpu::BufferViewMut, image: &LinearImage) {
    mapped.slice(..).into_chunks::<16>().0.write_iter(
        image
            .pixels
            .iter()
            .map(|pixel| bytemuck::cast::<[f32; 4], [u8; 16]>([pixel[0], pixel[1], pixel[2], 1.0])),
    );
}

/// The upload twin of the readback pool: one host-visible staging buffer kept
/// across uploads. Creating a mapped frame buffer per upload costs more than
/// writing it (measured, RTX 4070 / Vulkan, 40 MP / 637 MB: 85-290 ms per
/// creation vs 40-65 ms of writing); a reused staging buffer maps, writes and
/// copies in ~80 ms. The device frame itself is created unmapped (~2 ms).
struct ReusableUpload {
    buffer: wgpu::Buffer,
    capacity_bytes: u64,
    submission: Option<wgpu::SubmissionIndex>,
}

static UPLOAD_POOL: OnceLock<ResidentSlot<ReusableUpload>> = OnceLock::new();

fn upload_pool() -> &'static ResidentSlot<ReusableUpload> {
    UPLOAD_POOL.get_or_init(ResidentSlot::new)
}

/// A staging buffer of at least `bytes`, mapped for writing. `None` = the
/// caller keeps the mapped-at-creation path (map or allocation failure). The
/// map waits for the copy of the upload that last used the buffer.
fn acquire_upload(ctx: &GpuContext, bytes: u64) -> Option<ReusableUpload> {
    if let Some(entry) = upload_pool()
        .take()
        .filter(|entry| entry.capacity_bytes >= bytes)
    {
        let (tx, rx) = std::sync::mpsc::channel();
        entry
            .buffer
            .slice(..bytes)
            .map_async(wgpu::MapMode::Write, move |result| {
                let _ = tx.send(result);
            });
        let wait = match entry.submission.clone() {
            Some(submission) => crate::gpu::context::wait_for_submission(&ctx.device, submission),
            None => crate::gpu::context::poll_device(&ctx.device),
        };
        return match wait {
            Ok(()) if matches!(rx.recv(), Ok(Ok(()))) => Some(entry),
            _ => None,
        };
    }
    let buffer = create_buffer_checked(
        &ctx.device,
        &wgpu::BufferDescriptor {
            label: Some("redlnx-gpu-upload-staging"),
            size: bytes,
            usage: wgpu::BufferUsages::MAP_WRITE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: true,
        },
    )
    .ok()?;
    Some(ReusableUpload {
        buffer,
        capacity_bytes: bytes,
        submission: None,
    })
}

/// A fresh, unmapped device buffer of `size` bytes filled by `write` through
/// the reusable staging buffer. `None` = no staging buffer could be mapped;
/// the caller creates its buffer mapped instead.
fn upload_staged(
    ctx: &GpuContext,
    label: &'static str,
    size: u64,
    usage: wgpu::BufferUsages,
    write: impl FnOnce(&mut wgpu::BufferViewMut),
) -> Result<Option<wgpu::Buffer>, String> {
    let Some(mut staging) = acquire_upload(ctx, size) else {
        return Ok(None);
    };
    let buf = create_buffer_checked(
        &ctx.device,
        &wgpu::BufferDescriptor {
            label: Some(label),
            size,
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        },
    )?;
    {
        let mut mapped = staging
            .buffer
            .slice(..size)
            .get_mapped_range_mut()
            .map_err(|error| format!("gpu upload map failed: {error}"))?;
        write(&mut mapped);
    }
    staging.buffer.unmap();
    let mut encoder = ctx
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("redlnx-gpu-upload-copy"),
        });
    encoder.copy_buffer_to_buffer(&staging.buffer, 0, &buf, 0, size);
    staging.submission = Some(ctx.queue.submit(std::iter::once(encoder.finish())));
    release_upload(staging);
    Ok(Some(buf))
}

fn release_upload(entry: ReusableUpload) {
    reclaim_transport_under_pressure();
    let _ = upload_pool().replace_or_keep(entry, |current, candidate| {
        current.capacity_bytes >= candidate.capacity_bytes
    });
}

struct ReusableReadback {
    buffer: wgpu::Buffer,
    capacity_bytes: u64,
}

impl Drop for ReusableReadback {
    fn drop(&mut self) {
        record_eviction();
    }
}

static READBACK_POOL: OnceLock<ResidentSlot<ReusableReadback>> = OnceLock::new();

#[cfg(feature = "render-audit")]
static READBACK_HITS: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "render-audit")]
static READBACK_MISSES: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "render-audit")]
static READBACK_ALLOCATIONS: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "render-audit")]
static READBACK_EVICTIONS: AtomicU64 = AtomicU64::new(0);

#[cfg(feature = "render-audit")]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ReadbackPoolCounters {
    pub hits: u64,
    pub misses: u64,
    pub allocations: u64,
    pub evictions: u64,
}

fn readback_pool() -> &'static ResidentSlot<ReusableReadback> {
    READBACK_POOL.get_or_init(ResidentSlot::new)
}

#[cfg(feature = "render-audit")]
fn increment(counter: &AtomicU64) {
    counter.fetch_add(1, Ordering::Relaxed);
}

fn record_hit() {
    #[cfg(feature = "render-audit")]
    increment(&READBACK_HITS);
}

fn record_miss() {
    #[cfg(feature = "render-audit")]
    increment(&READBACK_MISSES);
}

fn record_allocation() {
    #[cfg(feature = "render-audit")]
    increment(&READBACK_ALLOCATIONS);
}

fn record_eviction() {
    #[cfg(feature = "render-audit")]
    increment(&READBACK_EVICTIONS);
}

fn acquire_readback(
    ctx: &GpuContext,
    requested_bytes: u64,
    label: &'static str,
) -> Result<ReusableReadback, String> {
    match readback_pool().take() {
        Some(entry) if entry.capacity_bytes >= requested_bytes => {
            record_hit();
            return Ok(entry);
        }
        _ => {}
    }
    record_miss();
    let buffer = create_buffer_checked(
        &ctx.device,
        &wgpu::BufferDescriptor {
            label: Some(label),
            size: requested_bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        },
    )?;
    record_allocation();
    Ok(ReusableReadback {
        buffer,
        capacity_bytes: requested_bytes,
    })
}

fn release_readback(entry: ReusableReadback) {
    if entry.capacity_bytes == 0 {
        return;
    }
    reclaim_transport_under_pressure();
    let _ = readback_pool().replace_or_keep(entry, |current, candidate| {
        current.capacity_bytes >= candidate.capacity_bytes
    });
}

/// A pooled transport buffer lives in host-visible memory between runs; each
/// pool keeps one, the largest frame it moved, since a cap below a frame
/// allocates every full-resolution transfer anew. A waiter on the render part
/// that the device's room does not hold takes both back.
fn reclaim_transport_under_pressure() {
    use redlnx_common::resource_budget::{Part, device_room, vram};
    static RECLAIMER: std::sync::Once = std::sync::Once::new();
    RECLAIMER.call_once(|| {
        vram(Part::Render).register_reclaimer(|need| {
            if device_room().is_some_and(|room| room < need) {
                upload_pool().clear();
                readback_pool().clear();
            }
        });
    });
}

struct ReadbackLabels {
    buffer: &'static str,
    encoder: &'static str,
    channel_error: &'static str,
    map_error: &'static str,
    phase_marks: bool,
}

fn readback<T>(
    ctx: &GpuContext,
    source: &wgpu::Buffer,
    requested_bytes: u64,
    labels: ReadbackLabels,
    copy_mapped: impl FnOnce(&[u8]) -> Result<T, String>,
) -> Result<(T, ReadbackSplit), String> {
    if requested_bytes == 0 {
        let started = Instant::now();
        let result = copy_mapped(&[])?;
        return Ok((
            result,
            ReadbackSplit {
                wait: Duration::ZERO,
                copy: started.elapsed(),
            },
        ));
    }
    let (entry, wait) = map_for_read(ctx, source, requested_bytes, &labels)?;
    let slice = entry.buffer.slice(0..requested_bytes);
    let mapped = match slice.get_mapped_range() {
        Ok(mapped) => mapped,
        Err(error) => {
            entry.buffer.unmap();
            release_readback(entry);
            return Err(format!("{}: {error}", labels.map_error));
        }
    };
    let started = Instant::now();
    let result = copy_mapped(&mapped);
    let copy = started.elapsed();
    drop(mapped);
    entry.buffer.unmap();
    let result = result?;
    release_readback(entry);
    if labels.phase_marks {
        crate::phase_marks::mark("gpu_readback_released");
    }
    Ok((result, ReadbackSplit { wait, copy }))
}

/// The device-to-host copy of `source` into a pooled readback buffer, mapped
/// for reading: the half of [`readback`] the bus pays, with the wait it took.
fn map_for_read(
    ctx: &GpuContext,
    source: &wgpu::Buffer,
    requested_bytes: u64,
    labels: &ReadbackLabels,
) -> Result<(ReusableReadback, Duration), String> {
    let entry = acquire_readback(ctx, requested_bytes, labels.buffer)?;
    if labels.phase_marks {
        crate::phase_marks::mark("gpu_readback_allocated");
    }

    let validation_scope = ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut encoder = ctx
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some(labels.encoder),
        });
    encoder.copy_buffer_to_buffer(source, 0, &entry.buffer, 0, requested_bytes);

    let started = Instant::now();
    let submission = ctx.queue.submit(std::iter::once(encoder.finish()));
    let slice = entry.buffer.slice(0..requested_bytes);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = tx.send(result);
    });
    let poll_result = crate::gpu::context::wait_for_submission(&ctx.device, submission);
    let map_result = match poll_result {
        Ok(()) => rx
            .recv()
            .map_err(|err| format!("{}: {err}", labels.channel_error)),
        Err(error) => Err(error),
    };
    let wait = started.elapsed();
    let validation = pollster::block_on(validation_scope.pop());

    let mapped = matches!(map_result, Ok(Ok(())));
    if let Some(err) = validation {
        if mapped {
            entry.buffer.unmap();
        }
        return Err(format!("gpu readback validation error: {err}"));
    }
    match map_result {
        Ok(Ok(())) => {}
        Ok(Err(err)) => {
            return Err(format!("{}: {err}", labels.map_error));
        }
        Err(err) => {
            return Err(err);
        }
    }
    if labels.phase_marks {
        crate::phase_marks::mark("gpu_readback_mapped");
    }
    DEVICE_TO_HOST.record(requested_bytes);
    Ok((entry, wait))
}

/// A frame read back into mapped host memory and kept there unconverted: the
/// export's host checkpoint at a run boundary. The 16 -> 12 B/px repack runs
/// only when a host row or the atomic fallback reads it ([`Self::write_into`]).
pub(crate) struct MappedFrame {
    entry: Option<ReusableReadback>,
    bytes: u64,
    pub width: u32,
    pub height: u32,
}

impl MappedFrame {
    /// Repack the kept frame into `image`, resized to it.
    pub(crate) fn write_into(&self, image: &mut LinearImage) -> Result<Duration, String> {
        let entry = self.entry.as_ref().ok_or("mapped frame already released")?;
        let mapped = entry
            .buffer
            .slice(0..self.bytes)
            .get_mapped_range()
            .map_err(|error| format!("readback map failed: {error}"))?;
        let started = Instant::now();
        let source: &[[f32; 4]] = bytemuck::try_cast_slice(&mapped)
            .map_err(|err| format!("readback payload is not RGBA f32: {err}"))?;
        image.width = self.width;
        image.height = self.height;
        image.pixels.resize(source.len(), [0.0; 3]);
        image
            .pixels
            .par_iter_mut()
            .zip(source.par_iter())
            .for_each(|(dst, src)| *dst = [src[0], src[1], src[2]]);
        Ok(started.elapsed())
    }
}

impl Drop for MappedFrame {
    fn drop(&mut self) {
        if let Some(entry) = self.entry.take() {
            entry.buffer.unmap();
            release_readback(entry);
        }
    }
}

#[cfg(feature = "render-audit")]
pub(crate) fn readback_pool_counters() -> ReadbackPoolCounters {
    ReadbackPoolCounters {
        hits: READBACK_HITS.load(Ordering::Relaxed),
        misses: READBACK_MISSES.load(Ordering::Relaxed),
        allocations: READBACK_ALLOCATIONS.load(Ordering::Relaxed),
        evictions: READBACK_EVICTIONS.load(Ordering::Relaxed),
    }
}

#[cfg(feature = "render-audit")]
pub(crate) fn clear_readback_pool_audit() {
    readback_pool().clear();
}

/// GPU-resident scene-linear image: `array<vec4<f32>>` (RGB + pad-1.0), the
/// buffer every spatial op reads/writes in place so chained ops need no
/// per-op readback.
pub struct GpuImage {
    pub(crate) buf: Arc<wgpu::Buffer>,
    pub width: u32,
    pub height: u32,
}

impl GpuImage {
    /// Upload `image` into a fresh resident buffer. The vec4 packing is written
    /// straight into the mapped buffer: an intermediate `Vec<[f32; 4]>` would
    /// be a second full frame (~640 MB at 40 MP).
    ///
    /// An empty image yields a zero-sized buffer: `mapped_at_creation` rejects
    /// size 0, and the ops early-return on empty dims.
    pub fn upload(ctx: &GpuContext, image: &LinearImage) -> Result<Self, String> {
        let usage = wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_SRC
            | wgpu::BufferUsages::COPY_DST;
        let size = (image.pixels.len() * std::mem::size_of::<[f32; 4]>()) as u64;
        let buf = if size == 0 {
            create_buffer_checked(
                &ctx.device,
                &wgpu::BufferDescriptor {
                    label: Some("redlnx-gpu-spatial-image"),
                    size: 0,
                    usage,
                    mapped_at_creation: false,
                },
            )?
        } else if let Some(buf) =
            upload_staged(ctx, "redlnx-gpu-spatial-image", size, usage, |mapped| {
                crate::phase_marks::mark("gpu_upload_mapped");
                write_rgba_pixels(mapped, image);
            })?
        {
            crate::phase_marks::mark("gpu_upload_unmapped");
            buf
        } else {
            let buf = create_buffer_checked(
                &ctx.device,
                &wgpu::BufferDescriptor {
                    label: Some("redlnx-gpu-spatial-image"),
                    size,
                    usage,
                    mapped_at_creation: true,
                },
            )?;
            crate::phase_marks::mark("gpu_upload_mapped");
            {
                let mut mapped = buf
                    .slice(..)
                    .get_mapped_range_mut()
                    .map_err(|error| format!("gpu upload map failed: {error}"))?;
                write_rgba_pixels(&mut mapped, image);
            }
            buf.unmap();
            crate::phase_marks::mark("gpu_upload_unmapped");
            buf
        };
        if size > 0 {
            HOST_TO_DEVICE.record(size);
        }
        Ok(Self {
            buf: Arc::new(buf),
            width: image.width,
            height: image.height,
        })
    }

    /// A resident frame with no contents yet — the target a producer stage
    /// (the CFA demosaic) writes before anyone reads it.
    pub fn allocate(ctx: &GpuContext, width: u32, height: u32) -> Result<Self, String> {
        let size = (width as u64) * (height as u64) * std::mem::size_of::<[f32; 4]>() as u64;
        let buf = create_buffer_checked(
            &ctx.device,
            &wgpu::BufferDescriptor {
                label: Some("redlnx-gpu-spatial-image"),
                size,
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_SRC
                    | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            },
        )?;
        Ok(Self {
            buf: Arc::new(buf),
            width,
            height,
        })
    }

    /// Allocate an equal working frame and copy this image entirely on-device.
    /// The expected dimensions bind the copy to the checkpoint identity that
    /// selected it; a mismatch fails before allocation or submission.
    pub fn copy_checked(
        &self,
        ctx: &GpuContext,
        expected_width: u32,
        expected_height: u32,
    ) -> Result<Self, String> {
        self.copy_byte_size(expected_width, expected_height)?;
        let target = Self::allocate(ctx, self.width, self.height)?;
        self.copy_into(ctx, &target)?;
        Ok(target)
    }

    fn copy_byte_size(&self, expected_width: u32, expected_height: u32) -> Result<u64, String> {
        if (self.width, self.height) != (expected_width, expected_height) {
            return Err(format!(
                "gpu image copy dimension mismatch: source {}x{}, expected {expected_width}x{expected_height}",
                self.width, self.height
            ));
        }
        u64::from(self.width)
            .checked_mul(u64::from(self.height))
            .and_then(|pixels| pixels.checked_mul(std::mem::size_of::<[f32; 4]>() as u64))
            .ok_or_else(|| {
                format!(
                    "gpu image copy byte size overflow for {}x{}",
                    self.width, self.height
                )
            })
    }

    /// Refresh an existing working frame without allocating another buffer.
    /// Copy failures remain scoped errors for the chain's atomic recovery.
    pub fn copy_into(&self, ctx: &GpuContext, target: &GpuImage) -> Result<(), String> {
        let bytes = self.copy_byte_size(target.width, target.height)?;
        if bytes == 0 {
            return Ok(());
        }

        let validation_scope = ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let oom_scope = ctx.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let mut encoder = ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("redlnx-gpu-checkpoint-copy"),
            });
        encoder.copy_buffer_to_buffer(&self.buf, 0, &target.buf, 0, bytes);
        let submission = ctx.queue.submit(std::iter::once(encoder.finish()));
        let completion = crate::gpu::context::wait_for_submission(&ctx.device, submission);
        let oom = pollster::block_on(oom_scope.pop());
        let validation = pollster::block_on(validation_scope.pop());
        if let Some(error) = oom {
            return Err(format!("gpu checkpoint copy out-of-memory: {error}"));
        }
        if let Some(error) = validation {
            return Err(format!("gpu checkpoint copy validation error: {error}"));
        }
        completion?;
        DEVICE_TO_DEVICE.record(bytes);
        Ok(())
    }

    /// A new frame holding `region` of this one, copied row by row on the
    /// device. The region must lie inside this frame.
    pub(crate) fn crop(
        &self,
        ctx: &GpuContext,
        region: crate::frame_context::FrameRegion,
    ) -> Result<Self, String> {
        let region = region
            .validated((self.width, self.height))
            .map_err(|error| format!("gpu image crop outside the frame: {error:?}"))?;
        let buf = crop_rows(
            ctx,
            &self.buf,
            self.width,
            region,
            std::mem::size_of::<[f32; 4]>() as u64,
            "redlnx-gpu-region-image",
        )?;
        Ok(Self {
            buf: Arc::new(buf),
            width: region.width,
            height: region.height,
        })
    }

    /// A second handle on the same device allocation, for an immutable holder
    /// (a checkpoint and its twin): whoever writes must copy first.
    pub(crate) fn share(&self) -> Self {
        Self {
            buf: Arc::clone(&self.buf),
            width: self.width,
            height: self.height,
        }
    }

    /// Read the buffer back into a new host image of the frame's dimensions.
    pub(crate) fn download(&self, ctx: &GpuContext) -> Result<LinearImage, String> {
        let mut image = LinearImage {
            width: self.width,
            height: self.height,
            pixels: vec![[0.0; 3]; (self.width as usize) * (self.height as usize)],
        };
        self.download_into(ctx, &mut image)?;
        Ok(image)
    }

    /// Read the buffer back into `image` (dims must match the upload).
    pub fn download_into(
        &self,
        ctx: &GpuContext,
        image: &mut LinearImage,
    ) -> Result<ReadbackSplit, String> {
        let n = (self.width as usize) * (self.height as usize);
        if image.pixels.len() != n {
            return Err(format!(
                "download size mismatch: image {} px, gpu {} px",
                image.pixels.len(),
                n
            ));
        }
        let size = (n as u64)
            .checked_mul(std::mem::size_of::<[f32; 4]>() as u64)
            .ok_or_else(|| format!("readback byte size overflow for {n} pixels"))?;
        let (_, split) = readback(
            ctx,
            &self.buf,
            size,
            ReadbackLabels {
                buffer: "redlnx-gpu-spatial-readback",
                encoder: "redlnx-gpu-spatial-download",
                channel_error: "readback channel closed",
                map_error: "readback map failed",
                phase_marks: true,
            },
            |mapped| {
                if n == 0 {
                    return Ok(());
                }
                let result: &[[f32; 4]] = bytemuck::try_cast_slice(mapped)
                    .map_err(|err| format!("readback payload is not RGBA f32: {err}"))?;
                if result.len() != n {
                    return Err(format!(
                        "readback payload mismatch: mapped {} px, expected {n}",
                        result.len()
                    ));
                }
                image
                    .pixels
                    .par_iter_mut()
                    .zip(result.par_iter())
                    .for_each(|(dst, src)| {
                        dst[0] = src[0];
                        dst[1] = src[1];
                        dst[2] = src[2];
                    });
                Ok(())
            },
        )?;
        Ok(split)
    }

    /// [`Self::download_into`] without the repack: the frame stays in mapped
    /// host memory until [`MappedFrame::write_into`] asks for it.
    pub(crate) fn download_mapped(
        &self,
        ctx: &GpuContext,
    ) -> Result<(MappedFrame, Duration), String> {
        let n = (self.width as usize) * (self.height as usize);
        let bytes = (n as u64)
            .checked_mul(std::mem::size_of::<[f32; 4]>() as u64)
            .filter(|bytes| *bytes > 0)
            .ok_or_else(|| format!("readback byte size invalid for {n} pixels"))?;
        let (entry, wait) = map_for_read(
            ctx,
            &self.buf,
            bytes,
            &ReadbackLabels {
                buffer: "redlnx-gpu-spatial-readback",
                encoder: "redlnx-gpu-spatial-download",
                channel_error: "readback channel closed",
                map_error: "readback map failed",
                phase_marks: true,
            },
        )?;
        Ok((
            MappedFrame {
                entry: Some(entry),
                bytes,
                width: self.width,
                height: self.height,
            },
            wait,
        ))
    }
}

/// GPU-resident single-channel f32 plane: the input of a stage that starts
/// from a plane instead of a frame. [`plane`] is the work-plane counterpart
/// (no host source).
pub struct GpuPlane {
    pub(crate) buf: wgpu::Buffer,
    pub width: u32,
    pub height: u32,
}

impl GpuPlane {
    /// Upload `values` (row-major, `width * height`) into a fresh resident
    /// buffer: a plain memcpy of the contiguous slice, no per-pixel repack.
    pub fn upload(
        ctx: &GpuContext,
        values: &[f32],
        width: u32,
        height: u32,
    ) -> Result<Self, String> {
        let expected = (width as usize) * (height as usize);
        if values.len() != expected {
            return Err(format!(
                "plane upload size mismatch: {} values, {width}x{height}",
                values.len()
            ));
        }
        let contents: &[u8] = bytemuck::cast_slice(values);
        let usage = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC;
        // Through the frames' staging buffer: a fresh mapped 160 MB plane cost
        // 60-90 ms of allocation per base at 40 MP, the copy far less.
        let staged = if contents.is_empty() {
            None
        } else {
            upload_staged(
                ctx,
                "redlnx-gpu-cfa-plane",
                contents.len() as u64,
                usage,
                |mapped| mapped.slice(..).copy_from_slice(contents),
            )?
        };
        let buf = match staged {
            Some(buf) => {
                HOST_TO_DEVICE.record(contents.len() as u64);
                buf
            }
            None => create_buffer_init_checked(
                &ctx.device,
                &BufferInitDescriptor {
                    label: Some("redlnx-gpu-cfa-plane"),
                    contents,
                    usage,
                },
            )?,
        };
        Ok(Self { buf, width, height })
    }

    /// A plane with no contents yet: the target of a stage that produces the
    /// CFA the demosaic then reads (the raw-domain rebuild).
    pub fn allocate(ctx: &GpuContext, width: u32, height: u32) -> Result<Self, String> {
        let len = (width as usize) * (height as usize);
        let buf = plane(&ctx.device, len, "redlnx-gpu-cfa-plane")?.into_buffer();
        Ok(Self { buf, width, height })
    }
}

/// One uniform layout shared by every spatial-op shader: plane dims + the
/// low-res dims/factor of subsampled stages + a radius + four generic
/// floats (per-entry meaning documented at each dispatch site).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Pod, Zeroable)]
pub(crate) struct PassParams {
    pub w: u32,
    pub h: u32,
    pub dw: u32,
    pub dh: u32,
    pub s: u32,
    pub radius: u32,
    pub pad0: u32,
    pub pad1: u32,
    pub f0: f32,
    pub f1: f32,
    pub f2: f32,
    pub f3: f32,
}

impl PassParams {
    pub fn plane(w: u32, h: u32) -> Self {
        Self {
            w,
            h,
            ..Self::default()
        }
    }
}

/// The compiled compute pipelines of the spatial ops (auto bind-group
/// layouts: each entry point's layout covers exactly the bindings it uses).
pub(crate) struct Pipelines {
    // clarity_planes.wgsl
    pub luma_from_rgba: wgpu::ComputePipeline,
    pub gradient: wgpu::ComputePipeline,
    pub smoothstep_map: wgpu::ComputePipeline,
    pub guided_fit: wgpu::ComputePipeline,
    pub combine_full: wgpu::ComputePipeline,
    pub downsample_box: wgpu::ComputePipeline,
    pub upsample_combine: wgpu::ComputePipeline,
    pub ll_pad_plane: wgpu::ComputePipeline,
    pub ll_pad_context: wgpu::ComputePipeline,
    pub ll_tail_curve: wgpu::ComputePipeline,
    pub ll_accumulate: wgpu::ComputePipeline,
    pub ll_collapse: wgpu::ComputePipeline,
    pub ll_seed: wgpu::ComputePipeline,
    // box_gauss1d.wgsl
    pub box_h: wgpu::ComputePipeline,
    pub box_h_sq: wgpu::ComputePipeline,
    pub box_v: wgpu::ComputePipeline,
    pub box_v_running: wgpu::ComputePipeline,
    pub conv_h: wgpu::ComputePipeline,
    pub conv_v: wgpu::ComputePipeline,
    // clarity_kick.wgsl
    pub kick: wgpu::ComputePipeline,
    // nr_planes.wgsl
    pub nr_chroma_split: wgpu::ComputePipeline,
    pub nr_level_seed: wgpu::ComputePipeline,
    pub nr_smooth: wgpu::ComputePipeline,
    pub nr_shrink: wgpu::ComputePipeline,
    pub nr_shrink_quarter: wgpu::ComputePipeline,
    pub nr_reduce: wgpu::ComputePipeline,
    pub nr_add_quarter: wgpu::ComputePipeline,
    // lens_warp.wgsl
    pub lens_remap: wgpu::ComputePipeline,
    pub lens_devignette: wgpu::ComputePipeline,
    // usm_kick.wgsl
    pub usm_kick: wgpu::ComputePipeline,
    pub usm_material: wgpu::ComputePipeline,
    pub native_detail_highpass: wgpu::ComputePipeline,
    pub native_detail_pack: wgpu::ComputePipeline,
    pub native_detail_split: wgpu::ComputePipeline,
    // demosaic_sharpen.wgsl
    pub demosaic_extract: wgpu::ComputePipeline,
    pub demosaic_blur: wgpu::ComputePipeline,
    pub demosaic_blur_detail: wgpu::ComputePipeline,
    pub demosaic_pde: wgpu::ComputePipeline,
    pub demosaic_store: wgpu::ComputePipeline,
    // capture_sharpen.wgsl
    pub capture_ratio: wgpu::ComputePipeline,
    pub capture_update: wgpu::ComputePipeline,
    pub capture_kick: wgpu::ComputePipeline,
    // output_sharpen.wgsl
    pub output_sharpen_kick: wgpu::ComputePipeline,
    // starved_chroma.wgsl
    pub starved_probe: wgpu::ComputePipeline,
    pub starved_shrink: wgpu::ComputePipeline,
    // defringe_planes.wgsl
    pub defringe_chroma: wgpu::ComputePipeline,
    pub defringe_edge: wgpu::ComputePipeline,
    pub defringe_desat: wgpu::ComputePipeline,
    // defringe_auto.wgsl
    pub defringe_auto_extreme_h: wgpu::ComputePipeline,
    pub defringe_auto_extreme_v: wgpu::ComputePipeline,
    pub defringe_auto_cells: wgpu::ComputePipeline,
    pub defringe_auto_apply: wgpu::ComputePipeline,
    pub dehaze_channel_min: wgpu::ComputePipeline,
    pub dehaze_norm_min: wgpu::ComputePipeline,
    pub dehaze_min_h: wgpu::ComputePipeline,
    pub dehaze_min_v: wgpu::ComputePipeline,
    pub dehaze_ambient_probe: wgpu::ComputePipeline,
    pub dehaze_ambient_mark: wgpu::ComputePipeline,
    pub dehaze_transmission: wgpu::ComputePipeline,
    pub dehaze_product: wgpu::ComputePipeline,
    pub dehaze_guided_fit: wgpu::ComputePipeline,
    pub dehaze_recover: wgpu::ComputePipeline,
    pub dehaze_negative: wgpu::ComputePipeline,
}

static PIPELINES: crate::gpu::context::DeviceCell<Pipelines> =
    crate::gpu::context::DeviceCell::new();

pub(crate) fn pipelines(ctx: &GpuContext) -> &'static Pipelines {
    PIPELINES.get_or_init(ctx, || Pipelines::build(&ctx.device))
}

impl Pipelines {
    fn build(device: &wgpu::Device) -> Self {
        let planes = module(
            device,
            "redlnx-gpu-clarity-planes",
            include_str!("shaders/clarity_planes.wgsl"),
        );
        let boxes = module(
            device,
            "redlnx-gpu-box-gauss1d",
            include_str!("shaders/box_gauss1d.wgsl"),
        );
        let kick = module(
            device,
            "redlnx-gpu-clarity-kick",
            include_str!("shaders/clarity_kick.wgsl"),
        );
        let dehaze = module(
            device,
            "redlnx-gpu-dehaze",
            include_str!("shaders/dehaze_planes.wgsl"),
        );
        let nr = module(
            device,
            "redlnx-gpu-nr-planes",
            include_str!("shaders/nr_planes.wgsl"),
        );
        let lens = module(
            device,
            "redlnx-gpu-lens-warp",
            include_str!("shaders/lens_warp.wgsl"),
        );
        let usm = module(
            device,
            "redlnx-gpu-usm-kick",
            include_str!("shaders/usm_kick.wgsl"),
        );
        let demosaic_sharpen = module(
            device,
            "redlnx-demosaic-sharpen",
            include_str!("shaders/demosaic_sharpen.wgsl"),
        );
        let capture_sharpen = module(
            device,
            "redlnx-gpu-capture-sharpen",
            include_str!("shaders/capture_sharpen.wgsl"),
        );
        let output_sharpen = module(
            device,
            "redlnx-gpu-output-sharpen",
            include_str!("shaders/output_sharpen.wgsl"),
        );
        let defringe = module(
            device,
            "redlnx-gpu-defringe-planes",
            include_str!("shaders/defringe_planes.wgsl"),
        );
        let defringe_auto = module(
            device,
            "redlnx-gpu-defringe-auto",
            include_str!("shaders/defringe_auto.wgsl"),
        );
        let starved = module(
            device,
            "redlnx-gpu-starved-chroma",
            include_str!("shaders/starved_chroma.wgsl"),
        );
        let p = |m: &wgpu::ShaderModule, entry: &'static str| pipeline(device, m, entry);
        Self {
            luma_from_rgba: p(&planes, "luma_from_rgba"),
            gradient: p(&planes, "gradient"),
            smoothstep_map: p(&planes, "smoothstep_map"),
            guided_fit: p(&planes, "guided_fit"),
            combine_full: p(&planes, "combine_full"),
            downsample_box: p(&planes, "downsample_box"),
            upsample_combine: p(&planes, "upsample_combine"),
            ll_pad_plane: p(&planes, "ll_pad_plane"),
            ll_pad_context: p(&planes, "ll_pad_context"),
            ll_tail_curve: p(&planes, "ll_tail_curve"),
            ll_accumulate: p(&planes, "ll_accumulate"),
            ll_collapse: p(&planes, "ll_collapse"),
            ll_seed: p(&planes, "ll_seed"),
            box_h: p(&boxes, "box_h"),
            box_h_sq: p(&boxes, "box_h_sq"),
            box_v: p(&boxes, "box_v"),
            box_v_running: p(&boxes, "box_v_running"),
            conv_h: p(&boxes, "conv_h"),
            conv_v: p(&boxes, "conv_v"),
            kick: p(&kick, "kick"),
            nr_chroma_split: p(&nr, "nr_chroma_split"),
            nr_level_seed: p(&nr, "nr_level_seed"),
            nr_smooth: p(&nr, "nr_smooth"),
            nr_shrink: p(&nr, "nr_shrink"),
            nr_shrink_quarter: p(&nr, "nr_shrink_quarter"),
            nr_reduce: p(&nr, "nr_reduce"),
            nr_add_quarter: p(&nr, "nr_add_quarter"),
            lens_remap: p(&lens, "lens_remap"),
            lens_devignette: p(&lens, "devignette_pa"),
            usm_kick: p(&usm, "usm_kick"),
            usm_material: p(&usm, "usm_material"),
            native_detail_highpass: p(&usm, "native_detail_highpass"),
            native_detail_pack: p(&usm, "native_detail_pack"),
            native_detail_split: p(&usm, "native_detail_split"),
            demosaic_extract: p(&demosaic_sharpen, "extract"),
            demosaic_blur: p(&demosaic_sharpen, "blur"),
            demosaic_blur_detail: p(&demosaic_sharpen, "blur_detail"),
            demosaic_pde: p(&demosaic_sharpen, "pde"),
            demosaic_store: p(&demosaic_sharpen, "store_channel"),
            capture_ratio: p(&capture_sharpen, "rl_ratio"),
            capture_update: p(&capture_sharpen, "rl_update"),
            capture_kick: p(&capture_sharpen, "capture_kick"),
            output_sharpen_kick: p(&output_sharpen, "output_sharpen_kick"),
            starved_probe: p(&starved, "starved_probe"),
            starved_shrink: p(&starved, "starved_shrink"),
            defringe_chroma: p(&defringe, "defringe_chroma"),
            defringe_edge: p(&defringe, "defringe_edge"),
            defringe_desat: p(&defringe, "defringe_desat"),
            defringe_auto_extreme_h: p(&defringe_auto, "auto_extreme_h"),
            defringe_auto_extreme_v: p(&defringe_auto, "auto_extreme_v"),
            defringe_auto_cells: p(&defringe_auto, "auto_cells"),
            defringe_auto_apply: p(&defringe_auto, "auto_apply"),
            dehaze_channel_min: p(&dehaze, "channel_min"),
            dehaze_norm_min: p(&dehaze, "normalized_channel_min"),
            dehaze_min_h: p(&dehaze, "min_h"),
            dehaze_min_v: p(&dehaze, "min_v"),
            dehaze_ambient_probe: p(&dehaze, "ambient_probe"),
            dehaze_ambient_mark: p(&dehaze, "ambient_mark_clipped"),
            dehaze_transmission: p(&dehaze, "transmission"),
            dehaze_product: p(&dehaze, "product"),
            dehaze_guided_fit: p(&dehaze, "guided_fit_cross"),
            dehaze_recover: p(&dehaze, "recover"),
            dehaze_negative: p(&dehaze, "negative_veil"),
        }
    }
}

pub(crate) fn module(device: &wgpu::Device, label: &str, src: &str) -> wgpu::ShaderModule {
    let started = Instant::now();
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(src.into()),
    });
    DISPATCH_TIMINGS.with(|slot| {
        let mut value = slot.get();
        value.pipeline += started.elapsed();
        slot.set(value);
    });
    module
}

pub(crate) fn pipeline(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
    entry: &'static str,
) -> wgpu::ComputePipeline {
    build_pipeline(device, module, entry, true)
}

/// [`pipeline`] for an entry that writes every `var<workgroup>` element it
/// reads before any invocation reads it, so WGSL's implicit zero-fill is dead
/// work. On DX12 it is costly: FXC compiled the HSL blur (864-texel tile) in
/// 346 s with the fill and 0.1 s without (measured, RTX 4070).
pub(crate) fn pipeline_written_workgroup(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
    entry: &'static str,
) -> wgpu::ComputePipeline {
    build_pipeline(device, module, entry, false)
}

fn build_pipeline(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
    entry: &'static str,
    zero_initialize_workgroup_memory: bool,
) -> wgpu::ComputePipeline {
    let started = Instant::now();
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some(entry),
        layout: None,
        module,
        entry_point: Some(entry),
        compilation_options: wgpu::PipelineCompilationOptions {
            zero_initialize_workgroup_memory,
            ..Default::default()
        },
        cache: None,
    });
    DISPATCH_TIMINGS.with(|slot| {
        let mut value = slot.get();
        value.pipeline += started.elapsed();
        slot.set(value);
    });
    pipeline
}

/// A work plane from [`plane`]. Inside a [`PlanePool`] a dropped plane goes
/// back to the pool for the next operator of the run instead of to the device.
pub(crate) struct Plane(Option<wgpu::Buffer>);

impl Plane {
    /// The buffer itself, for a holder that outlives the run: it never goes
    /// back to the pool.
    pub(crate) fn into_buffer(mut self) -> wgpu::Buffer {
        self.0
            .take()
            .expect("a plane holds its buffer until dropped")
    }
}

impl std::ops::Deref for Plane {
    type Target = wgpu::Buffer;

    fn deref(&self) -> &wgpu::Buffer {
        self.0
            .as_ref()
            .expect("a plane holds its buffer until dropped")
    }
}

impl Drop for Plane {
    fn drop(&mut self) {
        if let Some(buffer) = self.0.take() {
            PLANE_POOL.with(|pool| {
                if let Some(pool) = pool.borrow_mut().as_mut() {
                    if pool.free_bytes + buffer.size() <= pool.bound {
                        pool.free_bytes += buffer.size();
                        pool.free.push(buffer);
                    } else {
                        pool.in_flight += buffer.size();
                    }
                }
            });
        }
    }
}

struct PlanePoolState {
    queue: Arc<wgpu::Queue>,
    free: Vec<wgpu::Buffer>,
    free_bytes: u64,
    /// Per buffer, the live steps that bind it and were never submitted. A
    /// freed plane with any is not handed out: its clear would be queued
    /// before those steps, and the new user would read what they write.
    unsubmitted: std::collections::HashMap<wgpu::Buffer, u32>,
    /// Bytes of freed planes the pool could not keep: the device frees them
    /// only once the submissions that read them complete.
    in_flight: u64,
    /// The run's latest submission on this thread.
    last: Option<wgpu::SubmissionIndex>,
    /// The device the planes belong to (`context::generation`).
    generation: u64,
    /// What the pool keeps and lets queued work hold, at most.
    bound: u64,
}

/// Count a new step's storages as bound by unsubmitted work, inside a pool.
fn hold_bindings(storages: &[(u32, &wgpu::Buffer)]) -> Vec<wgpu::Buffer> {
    PLANE_POOL.with(|pool| {
        let mut pool = pool.borrow_mut();
        let Some(pool) = pool.as_mut() else {
            return Vec::new();
        };
        storages
            .iter()
            .map(|(_, buffer)| {
                *pool.unsubmitted.entry((*buffer).clone()).or_insert(0) += 1;
                (*buffer).clone()
            })
            .collect()
    })
}

fn release_bindings(buffers: Vec<wgpu::Buffer>) {
    if buffers.is_empty() {
        return;
    }
    PLANE_POOL.with(|pool| {
        let mut pool = pool.borrow_mut();
        let Some(pool) = pool.as_mut() else {
            return;
        };
        for buffer in buffers {
            if let std::collections::hash_map::Entry::Occupied(mut held) =
                pool.unsubmitted.entry(buffer)
            {
                *held.get_mut() -= 1;
                if *held.get() == 0 {
                    held.remove();
                }
            }
        }
    });
}

thread_local! {
    static PLANE_POOL: std::cell::RefCell<Option<PlanePoolState>> =
        const { std::cell::RefCell::new(None) };
}

/// Freed planes a run keeps for its next operators, at most; also the most a
/// run lets the device hold of planes it freed while their submissions run
/// ([`plane`] waits for them past it).
const PLANE_POOL_BYTES: u64 = 2 << 30;

/// [`PLANE_POOL_BYTES`] per pixel of the run's frame: the share of
/// `need::CHAIN` the pooled and queued planes take, so the declared need
/// holds at every frame size. Measured on reference renders: at 40 MP the
/// whole bound is 54 B/px within the 110 of a chain run.
const PLANE_POOL_BYTES_PER_PIXEL: u64 = 54;

/// Plane reuse across the operators of one run on this thread. A fresh
/// full-res plane is an allocation the driver zeroes, ~7 ms per 160 MB at
/// 40 MP: the Sharpen Demosaic alone spent 68 of its 142 ms allocating nine.
/// At the end of the scope the free planes go to the stash for the next run
/// ([`PlaneStash`]), and a refused allocation gives them back to the device
/// before retrying.
pub(crate) struct PlanePool {
    owner: bool,
}

impl PlanePool {
    pub(crate) fn enter(ctx: &GpuContext, (width, height): (u32, u32)) -> Self {
        let owner = PLANE_POOL.with(|pool| {
            let mut pool = pool.borrow_mut();
            if pool.is_some() {
                return false;
            }
            // The planes the last run let go of, from any thread: the run takes
            // them over inside its own admission and the stash's MiB go back.
            let free = plane_stash()
                .take()
                .map(|stash| stash.buffers)
                .unwrap_or_default();
            *pool = Some(PlanePoolState {
                queue: Arc::clone(&ctx.queue),
                free_bytes: free.iter().map(wgpu::Buffer::size).sum(),
                free,
                unsubmitted: std::collections::HashMap::new(),
                in_flight: 0,
                last: None,
                generation: ctx.generation,
                bound: (u64::from(width) * u64::from(height) * PLANE_POOL_BYTES_PER_PIXEL)
                    .min(PLANE_POOL_BYTES),
            });
            true
        });
        Self { owner }
    }
}

impl Drop for PlanePool {
    fn drop(&mut self) {
        if self.owner
            && let Some(state) = PLANE_POOL.with(|pool| pool.borrow_mut().take())
        {
            stash_planes(state);
        }
    }
}

/// Freed planes kept between runs: a frame allocates the same planes as the
/// one before it, and a fresh plane costs far more on DX12 than on Vulkan
/// (measured, Z8 at 1280 px, RTX 4070: 352 vs 74 us per buffer, 29 vs 4 ms for
/// bayer_ca's four). The stash holds MiB of the device
/// render part while nobody runs; a waiter on that part, or on the preview
/// one, drops it first, and an external-compute pause empties its slot.
struct PlaneStash {
    buffers: Vec<wgpu::Buffer>,
    _held: redlnx_common::resource_budget::Permit,
}

fn plane_stash() -> &'static ResidentSlot<PlaneStash> {
    static STASH: OnceLock<ResidentSlot<PlaneStash>> = OnceLock::new();
    STASH.get_or_init(|| {
        use redlnx_common::resource_budget::{Part, vram};
        fn reclaim(_need: u64) {
            plane_stash().clear();
        }
        vram(Part::Render).register_reclaimer(reclaim);
        vram(Part::Preview).register_reclaimer(reclaim);
        ResidentSlot::new()
    })
}

/// Keep a finished run's free planes for the next one when the render part
/// spares their MiB right now; otherwise they go back to the device. A plane
/// a never-submitted step still binds is not kept.
fn stash_planes(state: PlanePoolState) {
    if state.generation != crate::gpu::context::generation() {
        return;
    }
    let buffers: Vec<wgpu::Buffer> = state
        .free
        .into_iter()
        .filter(|buffer| !state.unsubmitted.contains_key(buffer))
        .collect();
    let bytes: u64 = buffers.iter().map(wgpu::Buffer::size).sum();
    if bytes == 0 {
        return;
    }
    let stash = plane_stash();
    if let Some(held) =
        redlnx_common::resource_budget::vram(redlnx_common::resource_budget::Part::Render)
            .try_acquire(bytes)
    {
        stash.park(PlaneStash {
            buffers,
            _held: held,
        });
    }
}

/// A full-res or low-res f32 work plane, zeroed like a fresh buffer. A pooled
/// plane is reused only once every step of its previous user has reached the
/// queue, so the clear submitted here runs after them and before any step of
/// the new user.
pub(crate) fn plane(device: &wgpu::Device, len: usize, label: &str) -> Result<Plane, String> {
    let size = (len * std::mem::size_of::<f32>()) as u64;
    let reused = PLANE_POOL.with(|pool| {
        let mut pool = pool.borrow_mut();
        let pool = pool.as_mut()?;
        let at = pool
            .free
            .iter()
            .position(|buffer| buffer.size() == size && !pool.unsubmitted.contains_key(buffer))?;
        let buffer = pool.free.swap_remove(at);
        pool.free_bytes -= size;
        Some((buffer, Arc::clone(&pool.queue)))
    });
    if let Some((buffer, queue)) = reused {
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("redlnx-plane-reuse-clear"),
        });
        encoder.clear_buffer(&buffer, 0, None);
        queue.submit(std::iter::once(encoder.finish()));
        return Ok(Plane(Some(buffer)));
    }
    // A run records its operators ahead of the device: the planes it freed
    // and the pool could not keep live until their submissions complete.
    // Past the pool's bound the run waits for them before it allocates more,
    // so what it holds stays within the pool's bytes and its operator's own.
    let settle = PLANE_POOL.with(|pool| {
        let mut pool = pool.borrow_mut();
        let pool = pool.as_mut()?;
        (pool.in_flight > 0 && pool.free_bytes + pool.in_flight + size > pool.bound)
            .then(|| {
                pool.in_flight = 0;
                pool.last.clone()
            })
            .flatten()
    });
    if let Some(last) = settle {
        crate::gpu::context::wait_for_submission(device, last)?;
    }
    // A miss when the device's room does not hold the new plane gives the free
    // planes back first: none has this size, so none serves it.
    let released = PLANE_POOL.with(|pool| {
        let mut pool = pool.borrow_mut();
        let pool = pool.as_mut()?;
        (!pool.free.is_empty()
            && redlnx_common::resource_budget::device_room().is_some_and(|room| room < size))
        .then(|| {
            pool.free_bytes = 0;
            std::mem::take(&mut pool.free)
        })
    });
    if let Some(released) = released {
        drop(released);
        let _ = device.poll(wgpu::PollType::Poll);
    }
    let desc = wgpu::BufferDescriptor {
        label: Some(label),
        size,
        usage: wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_SRC
            | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    };
    match create_buffer_checked(device, &desc) {
        Ok(buffer) => Ok(Plane(Some(buffer))),
        Err(error) => {
            let released = PLANE_POOL.with(|pool| {
                pool.borrow_mut().as_mut().is_some_and(|pool| {
                    let any = !pool.free.is_empty();
                    pool.free.clear();
                    pool.free_bytes = 0;
                    any
                })
            });
            if !released {
                return Err(error);
            }
            let _ = device.poll(wgpu::PollType::Poll);
            create_buffer_checked(device, &desc).map(|buffer| Plane(Some(buffer)))
        }
    }
}

/// `N` work planes of the same size, all-or-nothing: the first refusal stops
/// the set and the ones already taken are released with it.
pub(crate) fn planes<const N: usize>(
    device: &wgpu::Device,
    len: usize,
    label: &str,
) -> Result<[Plane; N], String> {
    let mut made: Vec<Plane> = Vec::with_capacity(N);
    for _ in 0..N {
        made.push(plane(device, len, label)?);
    }
    made.try_into()
        .map_err(|_| format!("{label}: expected {N} planes"))
}

/// Copy `region` of a canvas-wide buffer of `texel`-byte elements (`canvas_width`
/// per row) into a fresh region-sized buffer: one device copy per region row,
/// one submission, nothing crosses the host. `region` must already be
/// validated against the canvas the buffer covers.
pub(crate) fn crop_rows(
    ctx: &GpuContext,
    source: &wgpu::Buffer,
    canvas_width: u32,
    region: crate::frame_context::FrameRegion,
    texel: u64,
    label: &str,
) -> Result<wgpu::Buffer, String> {
    let row_bytes = u64::from(region.width) * texel;
    let size = row_bytes * u64::from(region.height);
    let last_byte = (u64::from(region.y0 + region.height.max(1) - 1) * u64::from(canvas_width)
        + u64::from(region.x0 + region.width))
        * texel;
    if size > 0 && last_byte > source.size() {
        return Err(format!(
            "{label}: region ends at byte {last_byte}, source holds {}",
            source.size()
        ));
    }
    let target = create_buffer_checked(
        &ctx.device,
        &wgpu::BufferDescriptor {
            label: Some(label),
            size,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        },
    )?;
    if size == 0 {
        return Ok(target);
    }
    let validation_scope = ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let oom_scope = ctx.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let mut encoder = ctx
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some(label) });
    for row in 0..u64::from(region.height) {
        let origin =
            ((u64::from(region.y0) + row) * u64::from(canvas_width) + u64::from(region.x0)) * texel;
        encoder.copy_buffer_to_buffer(source, origin, &target, row * row_bytes, row_bytes);
    }
    let submission = ctx.queue.submit(std::iter::once(encoder.finish()));
    let completion = crate::gpu::context::wait_for_submission(&ctx.device, submission);
    let oom = pollster::block_on(oom_scope.pop());
    let validation = pollster::block_on(validation_scope.pop());
    if let Some(error) = oom {
        return Err(format!("{label}: crop out-of-memory: {error}"));
    }
    if let Some(error) = validation {
        return Err(format!("{label}: crop validation error: {error}"));
    }
    completion?;
    DEVICE_TO_DEVICE.record(size);
    Ok(target)
}

pub(crate) fn download_plane(
    ctx: &GpuContext,
    source: &wgpu::Buffer,
    len: usize,
) -> Result<Vec<f32>, String> {
    let size = (len as u64)
        .checked_mul(std::mem::size_of::<f32>() as u64)
        .ok_or_else(|| format!("plane readback byte size overflow for {len} values"))?;
    readback(
        ctx,
        source,
        size,
        ReadbackLabels {
            buffer: "redlnx-gpu-plane-readback",
            encoder: "redlnx-gpu-plane-download",
            channel_error: "plane readback channel closed",
            map_error: "plane readback map failed",
            phase_marks: false,
        },
        |mapped| {
            if len == 0 {
                return Ok(Vec::new());
            }
            let values = bytemuck::try_cast_slice::<u8, f32>(mapped)
                .map_err(|err| format!("plane readback payload is not f32: {err}"))?;
            if values.len() != len {
                return Err(format!(
                    "plane readback payload mismatch: mapped {}, expected {len}",
                    values.len()
                ));
            }
            Ok(values.to_vec())
        },
    )
    .map(|(values, _)| values)
}

/// Read back `len` u32 counters (a device histogram).
pub(crate) fn download_u32(
    ctx: &GpuContext,
    source: &wgpu::Buffer,
    len: usize,
) -> Result<Vec<u32>, String> {
    let size = (len as u64)
        .checked_mul(std::mem::size_of::<u32>() as u64)
        .ok_or_else(|| format!("counter readback byte size overflow for {len} values"))?;
    readback(
        ctx,
        source,
        size,
        ReadbackLabels {
            buffer: "redlnx-gpu-counter-readback",
            encoder: "redlnx-gpu-counter-download",
            channel_error: "counter readback channel closed",
            map_error: "counter readback map failed",
            phase_marks: false,
        },
        |mapped| {
            if len == 0 {
                return Ok(Vec::new());
            }
            let values = bytemuck::try_cast_slice::<u8, u32>(mapped)
                .map_err(|err| format!("counter readback payload is not u32: {err}"))?;
            if values.len() != len {
                return Err(format!(
                    "counter readback payload mismatch: mapped {}, expected {len}",
                    values.len()
                ));
            }
            Ok(values.to_vec())
        },
    )
    .map(|(values, _)| values)
}

/// A full-res RGBA (vec4<f32>) scratch buffer — the gather source of the
/// warp ops (a scattered-gather resample cannot run in place).
pub(crate) fn rgba_scratch(
    device: &wgpu::Device,
    n: usize,
    label: &str,
) -> Result<wgpu::Buffer, String> {
    create_buffer_checked(
        device,
        &wgpu::BufferDescriptor {
            label: Some(label),
            size: (n * std::mem::size_of::<[f32; 4]>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        },
    )
}

/// Encoder-level buffer copy, submitted on its own (a copy cannot be
/// recorded inside a compute pass).
pub(crate) fn copy_buffer(ctx: &GpuContext, src: &wgpu::Buffer, dst: &wgpu::Buffer, size: u64) {
    let mut encoder = ctx
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("redlnx-gpu-spatial-copy"),
        });
    encoder.copy_buffer_to_buffer(src, 0, dst, 0, size);
    ctx.queue.submit(std::iter::once(encoder.finish()));
    DEVICE_TO_DEVICE.record(size);
}

pub(crate) fn kernel_buffer(device: &wgpu::Device, taps: &[f32]) -> Result<wgpu::Buffer, String> {
    create_buffer_init_checked(
        device,
        &BufferInitDescriptor {
            label: Some("redlnx-gpu-conv-kernel"),
            contents: bytemuck::cast_slice(taps),
            usage: wgpu::BufferUsages::STORAGE,
        },
    )
}

/// One recorded dispatch: pipeline + its bind group + workgroup counts.
/// Steps are built first (owning their bind groups), then recorded into a
/// single compute pass in order — WebGPU synchronizes storage writes between
/// dispatches, so the step order is the data-dependency order.
pub(crate) struct PassStep {
    pipeline: &'static wgpu::ComputePipeline,
    bind: wgpu::BindGroup,
    geometry: PassGeometry,
    band_uniform: Option<BandUniform>,
    _uniform: PassUniform,
    /// The storages this step binds while it is still unsubmitted, counted in
    /// the thread's [`PlanePool`]; empty once submitted or outside a pool.
    unsubmitted: std::cell::RefCell<Vec<wgpu::Buffer>>,
}

impl PassStep {
    /// The step reached the queue: a plane it binds can go to its next user,
    /// whose clear is queued after this step.
    fn mark_submitted(&self) {
        release_bindings(self.unsubmitted.take());
    }
}

impl Drop for PassStep {
    fn drop(&mut self) {
        release_bindings(self.unsubmitted.take());
    }
}

#[derive(Clone, Copy)]
struct PassGeometry {
    width: u32,
    height: u32,
    layers: u32,
    y_base: u32,
    y_count: u32,
    groups_x: u32,
    groups_y: u32,
    group_rows: u32,
}

impl PassGeometry {
    fn full((width, height): (u32, u32)) -> Self {
        Self::full_groups(
            (width, height),
            (width.div_ceil(16), height.div_ceil(16)),
            16,
        )
    }

    fn full_groups(
        (width, height): (u32, u32),
        (groups_x, groups_y): (u32, u32),
        group_rows: u32,
    ) -> Self {
        Self {
            width,
            height,
            layers: 1,
            y_base: 0,
            y_count: height,
            groups_x,
            groups_y,
            group_rows,
        }
    }

    fn full_layers((width, height): (u32, u32), layers: u32) -> Self {
        Self {
            layers,
            ..Self::full((width, height))
        }
    }

    fn full_group_layers(
        (width, height): (u32, u32),
        (groups_x, groups_y): (u32, u32),
        group_rows: u32,
        layers: u32,
    ) -> Self {
        Self {
            layers,
            ..Self::full_groups((width, height), (groups_x, groups_y), group_rows)
        }
    }

    fn groups(self) -> (u32, u32, u32) {
        if self.y_base == 0 && self.y_count == self.height {
            (self.groups_x, self.groups_y, self.layers)
        } else {
            debug_assert_eq!(self.y_base % self.group_rows, 0);
            (
                self.groups_x,
                self.y_count.div_ceil(self.group_rows),
                self.layers,
            )
        }
    }
}

struct BandUniform {
    buffer: wgpu::Buffer,
    params: PassParams,
}

/// Build a step. `storages` are (binding, buffer) pairs matching exactly the
/// bindings the entry point uses; the uniform always sits at binding 0.
/// `target` is the output plane's (width, height) — workgroups are 16×16.
pub(crate) fn make_step(
    device: &wgpu::Device,
    pipeline: &'static wgpu::ComputePipeline,
    params: PassParams,
    storages: &[(u32, &wgpu::Buffer)],
    target: (u32, u32),
) -> Result<PassStep, String> {
    make_step_inner(
        device,
        pipeline,
        &params,
        storages,
        PassGeometry::full(target),
        Some(params),
    )
}

/// [`make_step`] for several same-sized planes packed consecutively in one
/// buffer. One dispatch covers every plane through the workgroup Z dimension.
pub(crate) fn make_step_layers(
    device: &wgpu::Device,
    pipeline: &'static wgpu::ComputePipeline,
    params: PassParams,
    storages: &[(u32, &wgpu::Buffer)],
    target: (u32, u32),
    layers: u32,
) -> Result<PassStep, String> {
    make_step_inner(
        device,
        pipeline,
        &params,
        storages,
        PassGeometry::full_layers(target, layers),
        Some(params),
    )
}

/// Build a step with explicit full-frame group counts. `group_rows` preserves
/// that grid when a cancellable schedule splits the pass into row bands.
pub(crate) fn make_step_groups(
    device: &wgpu::Device,
    pipeline: &'static wgpu::ComputePipeline,
    params: PassParams,
    storages: &[(u32, &wgpu::Buffer)],
    target: (u32, u32),
    groups: (u32, u32),
    group_rows: u32,
) -> Result<PassStep, String> {
    make_step_inner(
        device,
        pipeline,
        &params,
        storages,
        PassGeometry::full_groups(target, groups, group_rows),
        Some(params),
    )
}

fn make_step_vertical_layers(
    device: &wgpu::Device,
    pipeline: &'static wgpu::ComputePipeline,
    params: PassParams,
    storages: &[(u32, &wgpu::Buffer)],
    target: (u32, u32),
    layers: u32,
) -> Result<PassStep, String> {
    make_step_inner(
        device,
        pipeline,
        &params,
        storages,
        PassGeometry::full_group_layers(
            target,
            (target.0.div_ceil(64), target.1.div_ceil(64)),
            64,
            layers,
        ),
        Some(params),
    )
}

/// [`make_step`] for a shader with its own uniform layout (any Pod struct
/// mirroring the WGSL block, e.g. the lens warp's LensParams).
pub(crate) fn make_step_params<P: Pod>(
    device: &wgpu::Device,
    pipeline: &'static wgpu::ComputePipeline,
    params: &P,
    storages: &[(u32, &wgpu::Buffer)],
    target: (u32, u32),
) -> Result<PassStep, String> {
    make_step_inner(
        device,
        pipeline,
        params,
        storages,
        PassGeometry::full(target),
        None,
    )
}

fn make_step_inner<P: Pod>(
    device: &wgpu::Device,
    pipeline: &'static wgpu::ComputePipeline,
    params: &P,
    storages: &[(u32, &wgpu::Buffer)],
    geometry: PassGeometry,
    band_params: Option<PassParams>,
) -> Result<PassStep, String> {
    let uniforms = pass_uniform(device, bytemuck::bytes_of(params))?;
    let mut entries = vec![wgpu::BindGroupEntry {
        binding: 0,
        resource: uniforms.buffer().as_entire_binding(),
    }];
    entries.extend(storages.iter().map(|(binding, buf)| wgpu::BindGroupEntry {
        binding: *binding,
        resource: buf.as_entire_binding(),
    }));
    let bind_scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("redlnx-gpu-pass-bind"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries,
    });
    if let Some(error) = pollster::block_on(bind_scope.pop()) {
        return Err(format!("gpu bind group rejected: {error}"));
    }
    drop(entries);
    Ok(PassStep {
        pipeline,
        bind,
        geometry,
        band_uniform: band_params.map(|params| BandUniform {
            buffer: uniforms.buffer().clone(),
            params,
        }),
        _uniform: uniforms,
        unsubmitted: std::cell::RefCell::new(hold_bindings(storages)),
    })
}

/// Bytes of a recycled pass uniform: every parameter block of the pass
/// shaders fits, and DX12 constant buffers come in 256-byte multiples.
const PASS_UNIFORM_BYTES: u64 = 256;

/// Recycled pass uniforms the pool keeps at most (256 KiB).
const PASS_UNIFORM_POOL: usize = 1024;

/// Pass-parameter uniforms recycled across passes and frames. A frame plans
/// hundreds of passes; a fresh mapped buffer per pass costs 74 us on Vulkan
/// and 352 us on DX12 (measured, RTX 4070, Z8 at 1280 px). A recycled one
/// is rewritten through the queue, whose write lands before the next
/// submission: the submissions already queued read the old contents.
static PASS_UNIFORMS: Mutex<Vec<wgpu::Buffer>> = Mutex::new(Vec::new());

/// A pass's uniform, back to the pool when the pass is dropped.
pub(crate) struct PassUniform(Option<wgpu::Buffer>, bool);

impl PassUniform {
    fn buffer(&self) -> &wgpu::Buffer {
        self.0
            .as_ref()
            .expect("a pass uniform holds its buffer until dropped")
    }
}

impl Drop for PassUniform {
    fn drop(&mut self) {
        if let Some(buffer) = self.0.take().filter(|_| self.1) {
            let mut pool = PASS_UNIFORMS.lock().unwrap_or_else(PoisonError::into_inner);
            if pool.len() < PASS_UNIFORM_POOL {
                pool.push(buffer);
            }
        }
    }
}

fn pass_uniform(device: &wgpu::Device, contents: &[u8]) -> Result<PassUniform, String> {
    let recycled = (contents.len() as u64 <= PASS_UNIFORM_BYTES)
        .then(crate::gpu::context::current)
        .flatten()
        .filter(|ctx| *ctx.device == *device);
    let Some(ctx) = recycled else {
        let buffer = create_buffer_init_checked(
            device,
            &BufferInitDescriptor {
                label: Some("redlnx-gpu-pass-params"),
                contents,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            },
        )?;
        return Ok(PassUniform(Some(buffer), false));
    };
    let pooled = PASS_UNIFORMS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .pop();
    let buffer = match pooled {
        Some(buffer) => buffer,
        None => create_buffer_checked(
            device,
            &wgpu::BufferDescriptor {
                label: Some("redlnx-gpu-pass-params"),
                size: PASS_UNIFORM_BYTES,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            },
        )?,
    };
    ctx.queue.write_buffer(&buffer, 0, contents);
    Ok(PassUniform(Some(buffer), true))
}

/// Record the box-blur pass sequence on one plane: the radius sequence
/// horizontally, then vertically (the H,H,H|V,V,V grouping of
/// `filters::box_blur_3pass`), ping-ponging `ping`/`pong`. The pass count is
/// 2·len (even), so the result lands in `pong`. `square_first`
/// squares the source taps in the first pass (a corr plane's `i·i` map fused
/// in). Shared by the guided-filter pipelines (clarity, dehaze) and the
/// σ > 10 branch of [`push_gaussian_blur`].
#[allow(clippy::too_many_arguments)] // src/ping/pong + the pass plan, mirrors the CPU call shape
pub(crate) fn push_box_passes(
    steps: &mut Vec<PassStep>,
    device: &wgpu::Device,
    pl: &'static Pipelines,
    src: &wgpu::Buffer,
    ping: &wgpu::Buffer,
    pong: &wgpu::Buffer,
    dims: (u32, u32),
    radii: &[usize],
    square_first: bool,
) -> Result<(), String> {
    push_box_passes_with(
        steps,
        device,
        pl,
        src,
        ping,
        pong,
        dims,
        radii,
        square_first,
        ColumnSum::Running,
    )
}

/// How the vertical box passes sum a column.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ColumnSum {
    /// A running sum restarted every 64 rows: O(1) per pixel for large radii,
    /// but each row carries the rounding history of its block start.
    Running,
    /// Every tap summed at every row: O(radius) per pixel, and a row depends on
    /// its own taps only — the regional support is the radius.
    Direct,
}

/// [`push_box_passes`] with the column sum chosen by the caller.
#[allow(clippy::too_many_arguments)]
pub(crate) fn push_box_passes_with(
    steps: &mut Vec<PassStep>,
    device: &wgpu::Device,
    pl: &'static Pipelines,
    src: &wgpu::Buffer,
    ping: &wgpu::Buffer,
    pong: &wgpu::Buffer,
    dims: (u32, u32),
    radii: &[usize],
    square_first: bool,
    column: ColumnSum,
) -> Result<(), String> {
    debug_assert!(!radii.is_empty());
    let mut cur = src;
    let mut to_ping = true;
    for (pass_idx, &radius) in radii.iter().chain(radii.iter()).enumerate() {
        let pipeline = if pass_idx < radii.len() {
            if pass_idx == 0 && square_first {
                &pl.box_h_sq
            } else {
                &pl.box_h
            }
        } else if column == ColumnSum::Direct {
            &pl.box_v
        } else {
            &pl.box_v_running
        };
        let target = if to_ping { ping } else { pong };
        let params = PassParams {
            radius: radius as u32,
            ..PassParams::plane(dims.0, dims.1)
        };
        steps.push(if pass_idx < radii.len() || column == ColumnSum::Direct {
            make_step(device, pipeline, params, &[(1, cur), (2, target)], dims)?
        } else {
            make_step_groups(
                device,
                pipeline,
                params,
                &[(1, cur), (2, target)],
                dims,
                (dims.0.div_ceil(64), dims.1.div_ceil(64)),
                64,
            )?
        });
        cur = target;
        to_ping = !to_ping;
    }
    Ok(())
}

/// Record `filters::gaussian_blur` on one plane: `src` → `out`, with `tmp` as
/// the ping scratch (all `dims`-sized). Mirrors the CPU dispatch: σ > 10 uses
/// the 3-pass box approximation (Wells radii, H,H,H then V,V,V as
/// `box_blur_3pass`; f32 tap sums vs the CPU's f64 running windows, so parity
/// is within tolerance), σ ≤ 10 the exact convolution with the
/// `gaussian_kernel_for_sigma` taps in the same order.
#[allow(clippy::too_many_arguments)] // src/tmp/out + the blur plan, mirrors the CPU call shape
pub(crate) fn push_gaussian_blur(
    steps: &mut Vec<PassStep>,
    device: &wgpu::Device,
    pl: &'static Pipelines,
    src: &wgpu::Buffer,
    tmp: &wgpu::Buffer,
    out: &wgpu::Buffer,
    dims: (u32, u32),
    sigma: f32,
) -> Result<(), String> {
    if sigma > 10.0 {
        let radii: Vec<usize> = crate::filters::compute_box_radii_for_sigma(sigma, 3)
            .into_iter()
            .filter(|&r| r > 0)
            .collect();
        if radii.is_empty() {
            // The CPU path degenerates to identity here; not worth a GPU
            // copy pass — the caller falls back to the CPU operator.
            return Err(format!("gaussian σ={sigma}: all box radii 0 (degenerate)"));
        }
        push_box_passes(steps, device, pl, src, tmp, out, dims, &radii, false)?;
        return Ok(());
    }
    let (taps, r) = crate::filters::gaussian_kernel_for_sigma(sigma);
    let kern = kernel_buffer(device, &taps)?;
    let conv_params = PassParams {
        radius: r as u32,
        ..PassParams::plane(dims.0, dims.1)
    };
    steps.push(make_step(
        device,
        &pl.conv_h,
        conv_params,
        &[(1, src), (2, tmp), (3, &kern)],
        dims,
    )?);
    steps.push(make_step(
        device,
        &pl.conv_v,
        conv_params,
        &[(1, tmp), (2, out), (3, &kern)],
        dims,
    )?);
    Ok(())
}

/// Record `filters::gaussian_blur_rows` on one plane: the row passes of
/// [`push_gaussian_blur`] alone, from `src` through `ping` and `pong`. Returns
/// the plane the result lands in (`src` itself when no pass runs).
#[allow(clippy::too_many_arguments)] // src/ping/pong + the blur plan, as push_gaussian_blur
pub(crate) fn push_gaussian_blur_rows<'a>(
    steps: &mut Vec<PassStep>,
    device: &wgpu::Device,
    pl: &'static Pipelines,
    src: &'a wgpu::Buffer,
    ping: &'a wgpu::Buffer,
    pong: &'a wgpu::Buffer,
    dims: (u32, u32),
    sigma: f32,
) -> Result<&'a wgpu::Buffer, String> {
    if sigma > 10.0 {
        let (mut cur, mut target, mut spare) = (src, ping, pong);
        for radius in crate::filters::compute_box_radii_for_sigma(sigma, 3)
            .into_iter()
            .filter(|&r| r > 0)
        {
            let params = PassParams {
                radius: radius as u32,
                ..PassParams::plane(dims.0, dims.1)
            };
            steps.push(make_step(
                device,
                &pl.box_h,
                params,
                &[(1, cur), (2, target)],
                dims,
            )?);
            cur = target;
            std::mem::swap(&mut target, &mut spare);
        }
        return Ok(cur);
    }
    let (taps, r) = crate::filters::gaussian_kernel_for_sigma(sigma);
    let kern = kernel_buffer(device, &taps)?;
    let params = PassParams {
        radius: r as u32,
        ..PassParams::plane(dims.0, dims.1)
    };
    steps.push(make_step(
        device,
        &pl.conv_h,
        params,
        &[(1, src), (2, ping), (3, &kern)],
        dims,
    )?);
    Ok(ping)
}

/// The regional support of [`push_gaussian_blur_rows`] at `sigma`: how far
/// along its row a pixel reads. The box passes sum their taps directly, so no
/// alignment comes with it.
pub(crate) fn gaussian_rows_support(sigma: f32) -> u32 {
    if sigma > 10.0 {
        return crate::filters::compute_box_radii_for_sigma(sigma, 3)
            .into_iter()
            .map(|radius| radius as u32)
            .sum();
    }
    crate::filters::gaussian_kernel_for_sigma(sigma).1 as u32
}

/// The canvas window a regional run binds on the rows that place or size
/// pixels on the canvas: `(canvas, region)` of the buffer.
pub(crate) type CanvasWindow = Option<((u32, u32), crate::frame_context::FrameRegion)>;

/// `(canvas, origin)` of `frame` under `window`: the bound canvas when the frame
/// is the region it was bound for, the frame itself otherwise (a geometry row
/// resized it, or no window was bound) — as the CPU rows read their frame.
pub(crate) fn window_of(window: CanvasWindow, frame: &GpuImage) -> ((u32, u32), (u32, u32)) {
    match window {
        Some((canvas, region)) if region.extent() == (frame.width, frame.height) => {
            (canvas, region.origin())
        }
        _ => ((frame.width, frame.height), (0, 0)),
    }
}

/// Least common multiple of two row alignments (both at least 1).
pub(crate) fn lcm(a: u32, b: u32) -> u32 {
    let (mut x, mut y) = (a.max(1), b.max(1));
    while y != 0 {
        (x, y) = (y, x % y);
    }
    a.max(1) / x * b.max(1)
}

/// The regional support of [`push_gaussian_blur`] (and its batched form) at
/// `sigma`, as `(halo, row alignment)`: the canvas pixels a region must be
/// developed with, and the multiple its first row must sit on, for the blur of
/// the region to be the blur of the whole canvas there.
///
/// The exact taps reach `radius` pixels. The box passes reach their radius
/// across; down the columns `box_v_running` restarts its running sum every 64
/// rows, so a row's sum carries the rounding history of its block start: the
/// blocks must fall on the same canvas rows (alignment 64), and the block that
/// holds a row must start where the input is already valid (63 rows more).
pub(crate) fn gaussian_support(sigma: f32) -> (u32, u32) {
    if sigma > 10.0 {
        let halo = crate::filters::compute_box_radii_for_sigma(sigma, 3)
            .into_iter()
            .filter(|&radius| radius > 0)
            .map(|radius| radius as u32 + 63)
            .sum();
        return (halo, 64);
    }
    (crate::filters::gaussian_kernel_for_sigma(sigma).1 as u32, 1)
}

/// Batched [`push_gaussian_blur`] for consecutive scalar planes. The same
/// pipelines dispatch once per pass with one workgroup layer per plane; the
/// even pass count leaves the result back in `src`.
#[allow(clippy::too_many_arguments)] // src/scratch + layer-aware blur plan mirrors the scalar call
pub(crate) fn push_gaussian_blur_layers(
    steps: &mut Vec<PassStep>,
    device: &wgpu::Device,
    pl: &'static Pipelines,
    src: &wgpu::Buffer,
    scratch: &wgpu::Buffer,
    dims: (u32, u32),
    layers: u32,
    sigma: f32,
) -> Result<(), String> {
    debug_assert!(layers > 0);
    if sigma > 10.0 {
        let radii: Vec<usize> = crate::filters::compute_box_radii_for_sigma(sigma, 3)
            .into_iter()
            .filter(|&r| r > 0)
            .collect();
        if radii.is_empty() {
            return Err(format!("gaussian σ={sigma}: all box radii 0 (degenerate)"));
        }
        let mut cur = src;
        let mut target = scratch;
        for (pass_idx, &radius) in radii.iter().chain(radii.iter()).enumerate() {
            let params = PassParams {
                radius: radius as u32,
                ..PassParams::plane(dims.0, dims.1)
            };
            steps.push(if pass_idx < radii.len() {
                make_step_layers(
                    device,
                    &pl.box_h,
                    params,
                    &[(1, cur), (2, target)],
                    dims,
                    layers,
                )?
            } else {
                make_step_vertical_layers(
                    device,
                    &pl.box_v_running,
                    params,
                    &[(1, cur), (2, target)],
                    dims,
                    layers,
                )?
            });
            std::mem::swap(&mut cur, &mut target);
        }
        debug_assert!(std::ptr::eq(cur, src));
        return Ok(());
    }
    let (taps, radius) = crate::filters::gaussian_kernel_for_sigma(sigma);
    let kernel = kernel_buffer(device, &taps)?;
    let params = PassParams {
        radius: radius as u32,
        ..PassParams::plane(dims.0, dims.1)
    };
    steps.push(make_step_layers(
        device,
        &pl.conv_h,
        params,
        &[(1, src), (2, scratch), (3, &kernel)],
        dims,
        layers,
    )?);
    steps.push(make_step_layers(
        device,
        &pl.conv_v,
        params,
        &[(1, scratch), (2, src), (3, &kernel)],
        dims,
        layers,
    )?);
    Ok(())
}

/// Record every step into one compute pass and submit. Validation and OOM
/// errors are surfaced as `Err` (never a silent wrong buffer): the error
/// scopes cover pipeline binding and dispatch of the whole batch.
pub(crate) fn submit_steps(ctx: &GpuContext, steps: &[PassStep]) -> Result<(), String> {
    submit_step_iter(ctx, steps.iter()).map(drop)
}

pub(crate) fn submit_steps_tracked(
    ctx: &GpuContext,
    steps: &[PassStep],
) -> Result<wgpu::SubmissionIndex, String> {
    submit_step_iter(ctx, steps.iter())
}

/// Four megapixels bounds one non-preemptible dispatch without encoding a
/// backend-specific timing model; rows remain aligned to the 16x16 kernels.
pub(crate) const MAX_CANCELLABLE_CHUNK_PIXELS: u64 = 4_194_304;

pub(crate) struct ChunkSubmission {
    pub completed: bool,
    pub submitted: usize,
}

struct PassChunk<'a> {
    step: &'a PassStep,
    geometry: PassGeometry,
}

pub(crate) struct PassChunkSchedule<'a> {
    chunks: Vec<PassChunk<'a>>,
    bands_per_pass: usize,
}

impl<'a> PassChunkSchedule<'a> {
    pub fn banded(steps: &'a [PassStep], max_pixels: u64) -> Result<Self, String> {
        let Some(first) = steps.first() else {
            return Ok(Self {
                chunks: Vec::new(),
                bands_per_pass: 0,
            });
        };
        let geometry = first.geometry;
        if geometry.width == 0 || geometry.height == 0 {
            return Err("banded GPU schedule requires non-zero geometry".to_owned());
        }
        if steps.iter().any(|step| {
            step.geometry.width != geometry.width
                || step.geometry.height != geometry.height
                || step.geometry.layers != geometry.layers
        }) {
            return Err("banded GPU schedule requires one shared pass geometry".to_owned());
        }

        let workgroup_rows = steps
            .iter()
            .map(|step| step.geometry.group_rows)
            .max()
            .unwrap_or(16);
        let rows_for = |pixels: u64| {
            let raw_rows = (pixels / u64::from(geometry.width)).max(1) as u32;
            raw_rows.max(workgroup_rows) / workgroup_rows * workgroup_rows
        };
        // The first write commits a fresh scratch plane. A quarter-sized lead
        // band bounds that one-time memory touch; later bands use the full cap.
        let first_rows = rows_for(max_pixels / 4);
        let rows = rows_for(max_pixels);
        let remaining = geometry.height.saturating_sub(first_rows);
        let bands_per_pass = 1 + remaining.div_ceil(rows) as usize;
        let mut chunks = Vec::with_capacity(steps.len() * bands_per_pass);
        for step in steps {
            let mut y_base = 0;
            while y_base < geometry.height {
                let band_rows = if y_base == 0 { first_rows } else { rows };
                let y_count = band_rows.min(geometry.height - y_base);
                chunks.push(PassChunk {
                    step,
                    geometry: PassGeometry {
                        y_base,
                        y_count,
                        ..step.geometry
                    },
                });
                y_base += y_count;
            }
        }
        Ok(Self {
            chunks,
            bands_per_pass,
        })
    }

    pub fn bands_per_pass(&self) -> usize {
        self.bands_per_pass
    }
}

pub(crate) fn submit_chunks_cancellable(
    ctx: &GpuContext,
    schedule: &PassChunkSchedule<'_>,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Result<ChunkSubmission, String> {
    let mut submitted = 0;
    if should_abort() {
        return Ok(ChunkSubmission {
            completed: false,
            submitted,
        });
    }
    // One chunk stays queued behind the one being waited for, so the GPU does
    // not idle through each wait. A uniform rewrite lands at the next submit,
    // after the chunks already queued. Finished or cancelled, the schedule
    // returns with nothing of it left on the queue.
    let mut in_flight = None;
    let mut completed = true;
    for chunk in &schedule.chunks {
        if submitted > 0 && should_abort() {
            completed = false;
            break;
        }
        let Some(uniform) = chunk.step.band_uniform.as_ref() else {
            return Err("GPU pass does not expose band geometry".to_owned());
        };
        let mut params = uniform.params;
        params.pad0 = chunk.geometry.y_base;
        params.pad1 = chunk.geometry.y_count;
        ctx.queue
            .write_buffer(&uniform.buffer, 0, bytemuck::bytes_of(&params));
        let submission = submit_dispatch_iter(ctx, std::iter::once((chunk.step, chunk.geometry)))?;
        submitted += 1;
        if let Some(previous) = in_flight.replace(submission) {
            crate::gpu::context::wait_for_submission(&ctx.device, previous)?;
        }
    }
    if let Some(last) = in_flight {
        crate::gpu::context::wait_for_submission(&ctx.device, last)?;
        completed = completed && !should_abort();
    }
    Ok(ChunkSubmission {
        completed,
        submitted,
    })
}

/// Submit `steps` in order for an operator whose passes carry no band
/// geometry. Past [`MAX_CANCELLABLE_CHUNK_PIXELS`] each step is its own
/// submission and `should_abort` is read between them; as in
/// [`submit_chunks_cancellable`], one step stays queued behind the one being
/// waited for and nothing is left on the queue. Returns whether every step ran
/// with no abort after the last.
pub(crate) fn submit_steps_cancellable(
    ctx: &GpuContext,
    steps: &[PassStep],
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Result<bool, String> {
    if should_abort() {
        return Ok(false);
    }
    let pixels = steps.first().map_or(0, |step| {
        u64::from(step.geometry.width) * u64::from(step.geometry.height)
    });
    if pixels <= MAX_CANCELLABLE_CHUNK_PIXELS {
        let submission = submit_steps_tracked(ctx, steps)?;
        crate::gpu::context::wait_for_submission(&ctx.device, submission)?;
        return Ok(!should_abort());
    }
    let mut in_flight = None;
    let mut completed = true;
    for step in steps {
        if in_flight.is_some() && should_abort() {
            completed = false;
            break;
        }
        let submission = submit_step_iter(ctx, std::iter::once(step))?;
        if let Some(previous) = in_flight.replace(submission) {
            crate::gpu::context::wait_for_submission(&ctx.device, previous)?;
        }
    }
    if let Some(last) = in_flight {
        crate::gpu::context::wait_for_submission(&ctx.device, last)?;
    }
    Ok(completed && !should_abort())
}

/// Submit a pre-sized schedule of references to reusable pass templates.
/// Capture RL uses this to repeat its two ping-pong transitions without
/// allocating new bind groups or uniform buffers per iteration.
pub(crate) fn submit_step_refs(ctx: &GpuContext, steps: &[&PassStep]) -> Result<(), String> {
    submit_step_iter(ctx, steps.iter().copied()).map(drop)
}

fn submit_step_iter<'a>(
    ctx: &GpuContext,
    steps: impl IntoIterator<Item = &'a PassStep>,
) -> Result<wgpu::SubmissionIndex, String> {
    submit_dispatch_iter(ctx, steps.into_iter().map(|step| (step, step.geometry)))
}

fn submit_dispatch_iter<'a>(
    ctx: &GpuContext,
    dispatches: impl IntoIterator<Item = (&'a PassStep, PassGeometry)>,
) -> Result<wgpu::SubmissionIndex, String> {
    let started = Instant::now();
    let device = &ctx.device;
    let validation_scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let oom_scope = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("redlnx-gpu-spatial-encoder"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("redlnx-gpu-spatial-pass"),
            timestamp_writes: None,
        });
        for (step, geometry) in dispatches {
            step.mark_submitted();
            pass.set_pipeline(step.pipeline);
            pass.set_bind_group(0, &step.bind, &[]);
            let groups = geometry.groups();
            pass.dispatch_workgroups(groups.0, groups.1, groups.2);
        }
    }
    let submission = ctx.queue.submit(std::iter::once(encoder.finish()));
    PLANE_POOL.with(|pool| {
        if let Some(pool) = pool.borrow_mut().as_mut() {
            pool.last = Some(submission.clone());
        }
    });
    DISPATCH_TIMINGS.with(|slot| {
        let mut value = slot.get();
        value.submit += started.elapsed();
        slot.set(value);
    });
    let oom = pollster::block_on(oom_scope.pop());
    let validation = pollster::block_on(validation_scope.pop());
    if let Some(err) = oom {
        return Err(format!("gpu out-of-memory: {err}"));
    }
    if let Some(err) = validation {
        return Err(format!("gpu validation error: {err}"));
    }
    Ok(submission)
}
