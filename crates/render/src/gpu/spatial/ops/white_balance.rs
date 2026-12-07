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
// GPU arm of the Basic-panel CAT16 white balance. The CPU resolves the
// slider/as-shot relation into the reference operator's full 3x3 adaptation;
// the shader only applies that pointwise matrix to the resident frame.

use std::time::{Duration, Instant};

use bytemuck::{Pod, Zeroable};

use crate::operators::basic::white_balance;
use crate::pipeline::LinearImage;

use super::super::super::context::GpuContext;
use super::super::plumbing::{self, GpuImage, make_step_params};

/// The white balance row: the balance matrix (absent As Shot) and then the
/// camera profile's HueSatMap on the balanced colour.
#[derive(Clone, Debug)]
pub(crate) struct Payload {
    matrix: Option<[[f32; 3]; 3]>,
    hue_sat: Option<crate::operators::dcp::CameraHueSat>,
    /// A RAW decode ended with the reference gamut compression: the balance runs
    /// on the decompressed colour and compresses again (`white_balance::apply_with_white`).
    under_compression: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct WhiteBalanceParams {
    r0: [f32; 4],
    r1: [f32; 4],
    r2: [f32; 4],
    dims: [u32; 4],
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WhiteBalanceTimings {
    pub upload: Duration,
    pub submit: Duration,
    pub readback: Duration,
}

static PIPELINE: crate::gpu::context::DeviceCell<wgpu::ComputePipeline> =
    crate::gpu::context::DeviceCell::new();

fn pipeline(ctx: &GpuContext) -> &'static wgpu::ComputePipeline {
    PIPELINE.get_or_init(ctx, || {
        let module = plumbing::module(
            &ctx.device,
            "redlnx-gpu-white-balance",
            include_str!("../shaders/white_balance.wgsl"),
        );
        plumbing::pipeline(&ctx.device, &module, "white_balance")
    })
}

pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipeline(ctx);
}

pub(crate) fn resolve_with_white(
    temperature_k: i32,
    tint: i32,
    as_shot_cct: f32,
    as_shot_tint: f32,
    capture_white: Option<redlnx_core::CaptureWhite>,
    hue_sat: Option<&crate::operators::dcp::CameraHueSat>,
) -> Option<Payload> {
    // The CPU owns the slider→matrix decision; this payload only carries it to
    // the shader, so the two backends apply the identical adaptation.
    let under_compression = capture_white.is_some();
    let matrix = white_balance::resolve_matrix_with_white(
        temperature_k,
        tint,
        as_shot_cct,
        as_shot_tint,
        capture_white,
    );
    (matrix.is_some() || hue_sat.is_some()).then(|| Payload {
        matrix,
        hue_sat: hue_sat.cloned(),
        under_compression,
    })
}

pub(crate) fn apply_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    payload: &Payload,
) -> Result<(), String> {
    if frame.width == 0 || frame.height == 0 {
        return Ok(());
    }
    if let Some(matrix) = payload.matrix {
        apply_matrix_resident(ctx, frame, matrix, payload.under_compression)?;
    }
    match &payload.hue_sat {
        Some(hue_sat) => super::dcp::apply_hue_sat_resident(ctx, frame, hue_sat),
        None => Ok(()),
    }
}

fn apply_matrix_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    matrix: [[f32; 3]; 3],
    under_compression: bool,
) -> Result<(), String> {
    let row = |index: usize| [matrix[index][0], matrix[index][1], matrix[index][2], 0.0];
    let params = WhiteBalanceParams {
        r0: row(0),
        r1: row(1),
        r2: row(2),
        dims: [frame.width, frame.height, u32::from(under_compression), 0],
    };
    let step = make_step_params(
        &ctx.device,
        pipeline(ctx),
        &params,
        &[(1, &frame.buf)],
        (frame.width, frame.height),
    )?;
    plumbing::submit_steps(ctx, &[step])
}

pub fn apply_linear(
    ctx: &GpuContext,
    image: &mut LinearImage,
    temperature_k: i32,
    tint: i32,
    as_shot_cct: f32,
    as_shot_tint: f32,
) -> Result<WhiteBalanceTimings, String> {
    apply_linear_with_white(
        ctx,
        image,
        temperature_k,
        tint,
        as_shot_cct,
        as_shot_tint,
        None,
    )
}

pub fn apply_linear_with_white(
    ctx: &GpuContext,
    image: &mut LinearImage,
    temperature_k: i32,
    tint: i32,
    as_shot_cct: f32,
    as_shot_tint: f32,
    capture_white: Option<redlnx_core::CaptureWhite>,
) -> Result<WhiteBalanceTimings, String> {
    let mut timings = WhiteBalanceTimings::default();
    let Some(payload) = resolve_with_white(
        temperature_k,
        tint,
        as_shot_cct,
        as_shot_tint,
        capture_white,
        None,
    ) else {
        return Ok(timings);
    };
    let started = Instant::now();
    let frame = GpuImage::upload(ctx, image)?;
    timings.upload = started.elapsed();
    let started = Instant::now();
    apply_resident(ctx, &frame, &payload)?;
    timings.submit = started.elapsed();
    let started = Instant::now();
    frame.download_into(ctx, image)?;
    timings.readback = started.elapsed();
    Ok(timings)
}
