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
// Device-memory diagnostics for the GPU render stack.
//
// The spatial path's counters (`spatial::plumbing`) count creations, not live
// bytes. The live view is wgpu's allocator report; this module turns it plus
// the run lifecycle into the numbers telemetry and qualification reports read:
//
// - live/reserved device bytes at the sample point (allocator report);
// - a high-water mark of the live bytes seen so far;
// - the allocation-size distribution (p50/p95) of the live allocations;
// - live/high-water normalised to bytes per pixel of the last run;
// - completed and in-flight chain runs.
//
// The high-water mark is the maximum of the live-bytes samples (around chain
// runs and in the app telemetry), not the transient peak: a buffer created
// and dropped inside one run is never sampled.
//
// Nothing here decides admission: that is the fixed budget's declared need
// (`export_admission`).

use std::sync::atomic::{AtomicU64, Ordering};

use super::context::GpuContext;

/// Allocation-size distribution of the live device allocations, in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AllocationQuantiles {
    pub count: u64,
    pub p50_bytes: u64,
    pub p95_bytes: u64,
}

/// One consistent read of the device-memory measurement.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DeviceMemorySnapshot {
    /// Live bytes wgpu's allocator attributes to this device.
    pub live_bytes: u64,
    /// Bytes reserved by the allocator's memory blocks, including free regions.
    pub reserved_bytes: u64,
    /// Largest live-bytes sample seen so far in this process.
    pub high_water_bytes: u64,
    /// Pixel count of the most recent chain run, the B/px denominator.
    pub reference_pixels: u64,
    pub live_bytes_per_pixel: f64,
    pub high_water_bytes_per_pixel: f64,
    pub allocation: AllocationQuantiles,
    pub runs_completed: u64,
    pub runs_in_flight: u64,
}

static HIGH_WATER_BYTES: AtomicU64 = AtomicU64::new(0);
static REFERENCE_PIXELS: AtomicU64 = AtomicU64::new(0);
static RUNS_IN_FLIGHT: AtomicU64 = AtomicU64::new(0);
static RUNS_COMPLETED: AtomicU64 = AtomicU64::new(0);

/// Live device bytes as wgpu's allocator reports them, `0` when the backend
/// does not support the report.
fn device_allocated_bytes(ctx: &GpuContext) -> u64 {
    match ctx.device.generate_allocator_report() {
        Some(report) => {
            note_live_bytes(report.total_allocated_bytes);
            report.total_allocated_bytes
        }
        None => 0,
    }
}

fn note_live_bytes(bytes: u64) {
    let _ = HIGH_WATER_BYTES.try_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
        (bytes > current).then_some(bytes)
    });
}

/// A chain run currently holding device memory. Counting to `in_flight` on
/// entry and to `completed` on drop is what makes an admission overshoot
/// visible: a run that never completed still owns its frames.
pub struct RunScope<'a> {
    ctx: &'a GpuContext,
    pixels: u64,
}

impl<'a> RunScope<'a> {
    pub fn enter(ctx: &'a GpuContext, width: u32, height: u32) -> Self {
        let pixels = u64::from(width) * u64::from(height);
        REFERENCE_PIXELS.store(pixels, Ordering::Relaxed);
        RUNS_IN_FLIGHT.fetch_add(1, Ordering::Relaxed);
        note_live_bytes(device_allocated_bytes(ctx));
        Self { ctx, pixels }
    }
}

impl Drop for RunScope<'_> {
    fn drop(&mut self) {
        note_live_bytes(device_allocated_bytes(self.ctx));
        let _ = self.pixels;
        RUNS_IN_FLIGHT.fetch_sub(1, Ordering::Relaxed);
        RUNS_COMPLETED.fetch_add(1, Ordering::Relaxed);
    }
}

/// Read the current device-memory measurement. The high-water mark and the run
/// counters are process-lifetime; the live/reserved figures are this sample.
pub fn snapshot(ctx: &GpuContext) -> DeviceMemorySnapshot {
    let (live_bytes, reserved_bytes, counts, sizes) = match ctx.device.generate_allocator_report() {
        Some(report) => {
            let mut sizes: Vec<u64> = report.allocations.iter().map(|a| a.size).collect();
            sizes.sort_unstable();
            (
                report.total_allocated_bytes,
                report.total_reserved_bytes,
                report.allocations.len() as u64,
                sizes,
            )
        }
        None => (0, 0, 0, Vec::new()),
    };
    note_live_bytes(live_bytes);

    let high_water_bytes = HIGH_WATER_BYTES.load(Ordering::Relaxed);
    let reference_pixels = REFERENCE_PIXELS.load(Ordering::Relaxed);
    let per_pixel = |bytes: u64| {
        if reference_pixels == 0 {
            0.0
        } else {
            bytes as f64 / reference_pixels as f64
        }
    };

    DeviceMemorySnapshot {
        live_bytes,
        reserved_bytes,
        high_water_bytes,
        reference_pixels,
        live_bytes_per_pixel: per_pixel(live_bytes),
        high_water_bytes_per_pixel: per_pixel(high_water_bytes),
        allocation: AllocationQuantiles {
            count: counts,
            p50_bytes: quantile(&sizes, 0.50),
            p95_bytes: quantile(&sizes, 0.95),
        },
        runs_completed: RUNS_COMPLETED.load(Ordering::Relaxed),
        runs_in_flight: RUNS_IN_FLIGHT.load(Ordering::Relaxed),
    }
}

fn quantile(sorted: &[u64], q: f64) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let index = (((sorted.len() - 1) as f64) * q).round() as usize;
    sorted[index]
}
