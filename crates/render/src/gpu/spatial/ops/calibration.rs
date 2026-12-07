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
// GPU arm of Camera Calibration. CPU planning resolves the primaries matrix
// and the shadow tint gains into a compact uniform: each `axes` row is a row
// of the matrix with that channel's tint exponent in `w`; `values.x` is the
// tint's luminance knee.

use bytemuck::{Pod, Zeroable};
use redlnx_common::CameraCalibration;

use crate::operators::colour::calibration::{self, SHADOW_TINT_KNEE};
use crate::pipeline::LinearImage;

use super::super::super::context::GpuContext;
use super::super::plumbing::{self, GpuImage, make_step_params};

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Params {
    dims: [u32; 4],
    axes: [[f32; 4]; 3],
    values: [f32; 4],
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Payload {
    params: Params,
}

impl Payload {
    pub(super) fn axes(self) -> [[f32; 4]; 3] {
        self.params.axes
    }

    pub(super) fn values(self) -> [f32; 4] {
        self.params.values
    }
}

static PIPELINE: crate::gpu::context::DeviceCell<wgpu::ComputePipeline> =
    crate::gpu::context::DeviceCell::new();

fn pipeline(ctx: &GpuContext) -> &'static wgpu::ComputePipeline {
    PIPELINE.get_or_init(ctx, || {
        let module = super::colour_shader::colour_module(
            &ctx.device,
            "redlnx-gpu-calibration",
            include_str!("../shaders/calibration.wgsl"),
        );
        plumbing::pipeline(&ctx.device, &module, "calibration")
    })
}

pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipeline(ctx);
}

pub(crate) fn resolve(cal: &CameraCalibration) -> Option<Payload> {
    let resolved = calibration::resolve(cal)?;
    let axes = std::array::from_fn(|row| {
        let [r, g, b] = resolved.matrix[row];
        [r, g, b, resolved.tint[row]]
    });
    Some(Payload {
        params: Params {
            dims: [0; 4],
            axes,
            values: [SHADOW_TINT_KNEE, 0.0, 0.0, 0.0],
        },
    })
}

pub(crate) fn apply_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    payload: Payload,
) -> Result<(), String> {
    if frame.width == 0 || frame.height == 0 {
        return Ok(());
    }
    let mut params = payload.params;
    params.dims = [frame.width, frame.height, 0, 0];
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
    params: &CameraCalibration,
) -> Result<(), String> {
    let Some(payload) = resolve(params) else {
        return Ok(());
    };
    let frame = GpuImage::upload(ctx, image)?;
    apply_resident(ctx, &frame, payload)?;
    frame.download_into(ctx, image)?;
    Ok(())
}
