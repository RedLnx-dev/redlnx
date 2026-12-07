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
// GPU arm of the post-develop look LUTs (`pipeline::apply_post_luts`, the
// reference). The whole stack of cubes rides one upload and one readback, one
// dispatch each, in the order the CPU applies them.
//
// Cube residency: a cube is per-edit state, not per-frame, so its device buffer
// is cached and reused across renders. The key is the `Arc<Lut3D>` address and
// the cache holds that Arc, which is what makes the address unambiguous — a
// freed cube could otherwise have its allocation reused by a different one. The
// cache lives in a `ResidentSlot`: device memory kept across two leases has to
// be reachable by an external-compute pause (see `gpu::context`).
//
// The generation of the cubes stays on the CPU: this module never bakes, mixes
// or resamples a look, it only transports one.

use std::sync::{Arc, OnceLock};
use std::time::Instant;

use bytemuck::{Pod, Zeroable};
use wgpu::util::BufferInitDescriptor;

use crate::PostLut;
use crate::operators::lut3d::{Lut3D, LutEncoding};
use crate::pipeline::LinearImage;

use super::super::super::context::{GpuContext, ResidentSlot};
use super::super::chain::ChainTimings;
use super::super::plumbing::{self, GpuImage, make_step_params};

/// Cubes kept resident. A look stack is one or two entries (extracted look +
/// pinned pack); the ceiling bounds the cache at ~2.3 MB of 33³ cubes when an
/// edit session cycles through several looks.
const MAX_RESIDENT_CUBES: usize = 4;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PostLutParams {
    dims: [u32; 4],
    domain_min: [f32; 4],
    inv_range: [f32; 4],
    blend: [f32; 4],
}

struct CachedCube {
    key: usize,
    /// Pins the address the key is derived from for as long as the entry lives.
    _cube: Arc<Lut3D>,
    buffer: wgpu::Buffer,
}

static PIPELINE: crate::gpu::context::DeviceCell<wgpu::ComputePipeline> =
    crate::gpu::context::DeviceCell::new();
static CUBES: OnceLock<ResidentSlot<Vec<CachedCube>>> = OnceLock::new();

fn pipeline(ctx: &GpuContext) -> &'static wgpu::ComputePipeline {
    PIPELINE.get_or_init(ctx, || {
        let module = plumbing::module(
            &ctx.device,
            "redlnx-gpu-post-lut",
            include_str!("../shaders/post_lut.wgsl"),
        );
        plumbing::pipeline(&ctx.device, &module, "post_lut")
    })
}

pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipeline(ctx);
}

fn cubes() -> &'static ResidentSlot<Vec<CachedCube>> {
    CUBES.get_or_init(ResidentSlot::new)
}

/// Whether the stack has anything to apply — the planner's read-only question,
/// asked before a payload is built. Delegates to [`PostLut::is_engaged`] so the
/// device arm and the host arm cannot disagree about which looks exist.
pub fn any_engaged(post_luts: &[PostLut]) -> bool {
    crate::any_post_lut_engaged(post_luts)
}

fn engaged(post_lut: &PostLut) -> bool {
    post_lut.is_engaged()
}

/// `lut3d::apply::safe_inv`.
fn safe_inv(value: f32) -> f32 {
    if value.abs() < f32::EPSILON {
        0.0
    } else {
        1.0 / value
    }
}

fn upload_cube(ctx: &GpuContext, cube: &Lut3D) -> Result<wgpu::Buffer, String> {
    let nodes: Vec<[f32; 4]> = cube
        .data
        .iter()
        .map(|node| [node[0], node[1], node[2], 0.0])
        .collect();
    plumbing::create_buffer_init_checked(
        &ctx.device,
        &BufferInitDescriptor {
            label: Some("redlnx-gpu-post-lut-cube"),
            contents: bytemuck::cast_slice(&nodes),
            usage: wgpu::BufferUsages::STORAGE,
        },
    )
}

fn params_for(post_lut: &PostLut, frame: &GpuImage) -> PostLutParams {
    let cube = &post_lut.lut;
    PostLutParams {
        dims: [frame.width, frame.height, cube.size as u32, 0],
        domain_min: [
            cube.domain_min[0],
            cube.domain_min[1],
            cube.domain_min[2],
            0.0,
        ],
        inv_range: [
            safe_inv(cube.domain_max[0] - cube.domain_min[0]),
            safe_inv(cube.domain_max[1] - cube.domain_min[1]),
            safe_inv(cube.domain_max[2] - cube.domain_min[2]),
            0.0,
        ],
        blend: [
            post_lut.weight.clamp(0.0, 1.0),
            if cube.encoding == LutEncoding::Srgb {
                1.0
            } else {
                0.0
            },
            0.0,
            0.0,
        ],
    }
}

pub(crate) fn apply_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    post_luts: &[PostLut],
) -> Result<(), String> {
    if frame.width == 0 || frame.height == 0 {
        return Ok(());
    }
    let engaged: Vec<&PostLut> = post_luts.iter().filter(|lut| engaged(lut)).collect();
    if engaged.is_empty() {
        return Ok(());
    }

    let mut cache = cubes().take().unwrap_or_default();
    let mut slots = Vec::with_capacity(engaged.len());
    for post_lut in &engaged {
        let key = Arc::as_ptr(&post_lut.lut) as usize;
        let slot = match cache.iter().position(|entry| entry.key == key) {
            Some(index) => index,
            None => {
                let buffer = upload_cube(ctx, &post_lut.lut)?;
                cache.push(CachedCube {
                    key,
                    _cube: post_lut.lut.clone(),
                    buffer,
                });
                cache.len() - 1
            }
        };
        slots.push(slot);
    }

    let outcome = (|| {
        let mut steps = Vec::with_capacity(engaged.len());
        for (post_lut, slot) in engaged.iter().zip(&slots) {
            steps.push(make_step_params(
                &ctx.device,
                pipeline(ctx),
                &params_for(post_lut, frame),
                &[(1, &frame.buf), (2, &cache[*slot].buffer)],
                (frame.width, frame.height),
            )?);
        }
        plumbing::submit_steps(ctx, &steps)
    })();

    if cache.len() > MAX_RESIDENT_CUBES {
        cache.drain(..cache.len() - MAX_RESIDENT_CUBES);
    }
    cubes().park(cache);
    outcome
}

pub fn apply_linear(
    ctx: &GpuContext,
    image: &mut LinearImage,
    post_luts: &[PostLut],
) -> Result<ChainTimings, String> {
    let mut timings = ChainTimings::default();
    if image.pixels.is_empty() || !post_luts.iter().any(engaged) {
        return Ok(timings);
    }
    let started = Instant::now();
    let frame = GpuImage::upload(ctx, image)?;
    timings.upload = started.elapsed();
    let started = Instant::now();
    apply_resident(ctx, &frame, post_luts)?;
    timings.ops = started.elapsed();
    let readback = frame.download_into(ctx, image)?;
    timings.readback_wait = readback.wait;
    timings.readback_copy = readback.copy;
    Ok(timings)
}

/// The display seam dispatch through the shared resident-chain policy. `false`
/// leaves `image` untouched and the CPU row runs.
pub fn try_apply(image: &mut LinearImage, post_luts: &[PostLut]) -> bool {
    let run = super::super::chain::plan_post_lut(post_luts);
    let Some(first) = run.kinds().first().copied() else {
        super::super::chain::record_routing(
            super::super::chain::GpuRoutingReason::UnsupportedCase,
            "post-lut",
        );
        return false;
    };
    let mut chains = super::super::chain::PlannedChains::new(
        vec![run],
        super::super::chain::ResidentLifetime::Run,
    );
    chains.advance(first, image)
}
