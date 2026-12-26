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

//! The part of a photo a printed page shows, at the size the page prints it.
//!
//! A photo zoomed in its cell can be many times the page: only the window that
//! shows is computed. The filter is a Lanczos3, widened when it reduces, on the
//! encoded 8-bit values a page is made of. The device runs it; this module lays
//! the taps for both and keeps the reference the device path is written from,
//! which also runs where there is no device.

use crate::export_cancel;

/// Source pixels and weights of each output sample of one axis: `stride` of them
/// from `first`, always inside the source.
pub(crate) struct Taps {
    pub first: Vec<u32>,
    pub stride: u32,
    pub weights: Vec<f32>,
}

/// The taps of the output samples `from..from + count` of an axis resized from
/// `src` to `dst`.
fn lanczos3_taps(src: u32, dst: u32, (from, count): (u32, u32)) -> Taps {
    let ratio = f64::from(src) / f64::from(dst);
    let spread = ratio.max(1.0);
    let stride = ((6.0 * spread).ceil() as u32 + 2).min(src);
    let sinc = |x: f64| {
        let a = x * std::f64::consts::PI;
        if a == 0.0 { 1.0 } else { a.sin() / a }
    };
    let mut taps = Taps {
        first: Vec::with_capacity(count as usize),
        stride,
        weights: Vec::with_capacity(count as usize * stride as usize),
    };
    for index in from..from + count {
        let centre = (f64::from(index) + 0.5) * ratio;
        let first = ((centre - 3.0 * spread).floor().max(0.0) as u32).min(src - stride);
        let weight = |tap: u32| {
            let x = (f64::from(first + tap) + 0.5 - centre) / spread;
            if x.abs() < 3.0 {
                sinc(x) * sinc(x / 3.0)
            } else {
                0.0
            }
        };
        let total: f64 = (0..stride).map(weight).sum();
        taps.first.push(first);
        taps.weights
            .extend((0..stride).map(|tap| (weight(tap) / total) as f32));
    }
    taps
}

/// The window `across` by `down` (start and length on each axis) of the RGB8
/// photo `src`, `size` pixels, resized to `full`. Fails only when the export of
/// this thread is cancelled ([`export_cancel`]).
pub fn resize_window(
    src: &[u8],
    size: (u32, u32),
    full: (u32, u32),
    across: (u32, u32),
    down: (u32, u32),
) -> Result<Vec<u8>, String> {
    let columns = lanczos3_taps(size.0, full.0, across);
    let rows = lanczos3_taps(size.1, full.1, down);
    let cancel = export_cancel::current();
    let cancelled = || export_cancel::raised(&cancel);
    #[cfg(feature = "gpu")]
    if let Some(ctx) = crate::gpu::context::current() {
        match crate::gpu::spatial::ops::print_window::resize(
            &ctx, src, size.0, &columns, &rows, &cancelled,
        ) {
            Ok(window) => return Ok(window),
            Err(error) if cancelled() => return Err(error),
            Err(error) => tracing::warn!(%error, "print resize falls back to the CPU"),
        }
    }
    on_cpu(src, size.0, &columns, &rows, &cancelled)
}

fn on_cpu(
    src: &[u8],
    src_width: u32,
    columns: &Taps,
    rows: &Taps,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<u8>, String> {
    let (left, right) = columns_read(columns);
    let stride = src_width as usize * 3;
    let width = columns.first.len();
    let mut line = vec![0.0_f32; (right - left) as usize * 3];
    let mut out = vec![0_u8; width * rows.first.len() * 3];
    for ((top, weights), target) in rows
        .first
        .iter()
        .zip(rows.weights.chunks_exact(rows.stride as usize))
        .zip(out.chunks_exact_mut(width * 3))
    {
        if cancelled() {
            return Err(export_cancel::CANCELLED.to_string());
        }
        line.fill(0.0);
        for (offset, weight) in weights.iter().enumerate() {
            let row =
                &src[(*top as usize + offset) * stride..][left as usize * 3..right as usize * 3];
            for (sum, value) in line.iter_mut().zip(row) {
                *sum += f32::from(*value) * weight;
            }
        }
        for ((first, weights), pixel) in columns
            .first
            .iter()
            .zip(columns.weights.chunks_exact(columns.stride as usize))
            .zip(target.as_chunks_mut::<3>().0)
        {
            let mut sum = [0.0_f32; 3];
            let read = &line[(first - left) as usize * 3..];
            for (value, weight) in read.as_chunks::<3>().0.iter().zip(weights) {
                for channel in 0..3 {
                    sum[channel] += value[channel] * weight;
                }
            }
            *pixel = sum.map(|value| value.round().clamp(0.0, 255.0) as u8);
        }
    }
    Ok(out)
}

/// The source columns the window reads, first and past the last.
pub(crate) fn columns_read(columns: &Taps) -> (u32, u32) {
    let first = columns.first.iter().copied().min().unwrap_or(0);
    let last = columns.first.iter().copied().max().unwrap_or(0);
    (first, last + columns.stride)
}
