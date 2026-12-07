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
// Readback-pool counters and cold/warm transport measures.
// Upload and operator execution are deliberately outside every timed sample.

use std::time::Instant;

use crate::gpu::context::GpuContext;
use crate::gpu::spatial::plumbing::{self, GpuImage};
use crate::pipeline::LinearImage;

const SIZES: [TransportSize; 3] = [
    TransportSize {
        label: "2048",
        width: 2048,
        height: 1365,
    },
    TransportSize {
        label: "24MP",
        width: 6000,
        height: 4000,
    },
    TransportSize {
        label: "45MP",
        width: 8256,
        height: 5504,
    },
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PoolCounters {
    pub hits: u64,
    pub misses: u64,
    pub allocations: u64,
    pub evictions: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct TransportSize {
    pub label: &'static str,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug)]
pub struct TransportMeasurement {
    pub size: TransportSize,
    pub samples: usize,
    pub cold_p50_ms: f64,
    pub cold_p95_ms: f64,
    pub warm_p50_ms: f64,
    pub warm_p95_ms: f64,
}

impl TransportMeasurement {
    pub fn p50_ratio(&self) -> f64 {
        self.warm_p50_ms / self.cold_p50_ms
    }
}

pub fn counters() -> PoolCounters {
    let counters = plumbing::readback_pool_counters();
    PoolCounters {
        hits: counters.hits,
        misses: counters.misses,
        allocations: counters.allocations,
        evictions: counters.evictions,
    }
}

pub fn measure(ctx: &GpuContext, samples: usize) -> Result<Vec<TransportMeasurement>, String> {
    if samples == 0 {
        return Err("transport audit requires at least one sample".to_owned());
    }
    let mut measurements = Vec::with_capacity(SIZES.len());
    for size in SIZES {
        let pixels = (size.width as usize) * (size.height as usize);
        let source = GpuImage::allocate(ctx, size.width, size.height)?;
        let mut destination = LinearImage {
            width: size.width,
            height: size.height,
            pixels: vec![[0.0; 3]; pixels],
        };

        let mut cold = Vec::with_capacity(samples);
        for _ in 0..samples {
            plumbing::clear_readback_pool_audit();
            cold.push(sample(ctx, &source, &mut destination)?);
        }

        plumbing::clear_readback_pool_audit();
        source.download_into(ctx, &mut destination)?;
        let mut warm = Vec::with_capacity(samples);
        for _ in 0..samples {
            warm.push(sample(ctx, &source, &mut destination)?);
        }

        measurements.push(TransportMeasurement {
            size,
            samples,
            cold_p50_ms: quantile(&mut cold, 0.50),
            cold_p95_ms: quantile(&mut cold, 0.95),
            warm_p50_ms: quantile(&mut warm, 0.50),
            warm_p95_ms: quantile(&mut warm, 0.95),
        });
    }
    Ok(measurements)
}

fn sample(
    ctx: &GpuContext,
    source: &GpuImage,
    destination: &mut LinearImage,
) -> Result<f64, String> {
    let started = Instant::now();
    source.download_into(ctx, destination)?;
    Ok(started.elapsed().as_secs_f64() * 1000.0)
}

fn quantile(samples: &mut [f64], q: f64) -> f64 {
    samples.sort_by(f64::total_cmp);
    let index = ((samples.len() - 1) as f64 * q).round() as usize;
    samples[index]
}
