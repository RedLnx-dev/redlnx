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
// Resident raw corrections between the OPPOSED rebuild and demosaic.
// darktable orders Bayer CA before hotpixels; swapping them changes detection.
// Metrics describe the small synchronization transfers, never a CFA readback.

use super::super::GpuPlane;
use super::{bayer_ca, hotpixels};
use crate::gpu::GpuContext;
use redlnx_core::RawLinearFrame;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(crate) struct Metrics {
    ca: Duration,
    estimate: bayer_ca::Metrics,
    hotpixels: Duration,
    pub(crate) fixes: usize,
    counter_readback: Duration,
}

impl Metrics {
    pub(crate) fn elapsed(&self) -> Duration {
        self.ca + self.hotpixels
    }

    pub(crate) fn fold(&self, timings: &mut Vec<(&'static str, u128)>) {
        if !self.ca.is_zero() {
            timings.push(("bayer_ca_raw_gpu", self.ca.as_micros()));
        }
        timings.push(("hotpixels_gpu", self.hotpixels.as_micros()));
        redlnx_common::trace_event!(
            "resident_raw_correction_synchronization",
            "readbacks={:?} estimate_bytes={} fit_us={} iterations={} hotpixel_fixes={} counter_readback_us={}",
            self.estimate.readbacks,
            self.estimate.transfer_bytes,
            self.estimate.fit.as_micros(),
            self.estimate.applied,
            self.fixes,
            self.counter_readback.as_micros()
        );
    }
}

pub(crate) fn apply(
    ctx: &GpuContext,
    mut plane: GpuPlane,
    raw: &RawLinearFrame,
) -> Result<(GpuPlane, Metrics), String> {
    let started = Instant::now();
    let (corrected, estimate) = bayer_ca::apply_resident(ctx, &plane, raw)?;
    let ca = started.elapsed();
    if let Some(corrected) = corrected {
        plane = corrected;
    }
    let mut metrics = apply_hotpixels(
        ctx,
        &plane,
        raw.cfa().ok_or("raw corrections: missing CFA")?,
    )?;
    metrics.ca = ca;
    metrics.estimate = estimate;
    Ok((plane, metrics))
}

pub(crate) fn apply_hotpixels(
    ctx: &GpuContext,
    plane: &GpuPlane,
    cfa: &rawler::CFA,
) -> Result<Metrics, String> {
    let started = Instant::now();
    let hot = hotpixels::apply_resident(ctx, plane, cfa)?;
    Ok(Metrics {
        hotpixels: started.elapsed(),
        fixes: hot.fixes,
        counter_readback: hot.readback,
        ..Metrics::default()
    })
}
