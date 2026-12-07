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

//! Resident DCP table/curve application. CPU owns spline and matrix preparation.
use super::super::plumbing::{self, GpuImage, make_step_params};
use crate::{color::OutputProfile, gpu::context::GpuContext, operators::dcp};
use bytemuck::{Pod, Zeroable};
use redlnx_common::{DcpHsvTable, DcpLook};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    to: [[f32; 4]; 3],
    from: [[f32; 4]; 3],
    dims: [u32; 4],
    width: u32,
    height: u32,
    curve_len: u32,
    encoding: u32,
    gain: f32,
    scene_linear: u32,
    pad: [u32; 2],
}
static PIPELINE: crate::gpu::context::DeviceCell<wgpu::ComputePipeline> =
    crate::gpu::context::DeviceCell::new();
/// Camera HueSatMap on the balanced frame, which already carries the decode's
/// scene-grey gain: the table reads the colour before that gain, as
/// [`dcp::CameraHueSat::apply`] does. The explicit entry point keeps even a
/// curve-less display LookTable on its existing SDR path.
pub fn apply_hue_sat_resident(
    ctx: &GpuContext,
    image: &GpuImage,
    hue_sat: &dcp::CameraHueSat,
) -> Result<(), String> {
    apply_resident_in_domain(
        ctx,
        image,
        &DcpLook {
            table: Some(DcpHsvTable::clone(&hue_sat.table)),
            ..Default::default()
        },
        OutputProfile::Rec2020,
        1.0 / hue_sat.gain,
        hue_sat.gain,
        true,
    )
}

pub fn apply_resident(
    ctx: &GpuContext,
    image: &GpuImage,
    look: &DcpLook,
    space: OutputProfile,
    gain: f32,
) -> Result<(), String> {
    apply_resident_in_domain(ctx, image, look, space, 1.0, gain, false)
}

fn apply_resident_in_domain(
    ctx: &GpuContext,
    image: &GpuImage,
    look: &DcpLook,
    space: OutputProfile,
    input_scale: f32,
    gain: f32,
    scene_linear: bool,
) -> Result<(), String> {
    let pipeline = PIPELINE.get_or_init(ctx, || {
        let module = plumbing::module(
            &ctx.device,
            "redlnx-dcp",
            include_str!("../shaders/dcp.wgsl"),
        );
        plumbing::pipeline(&ctx.device, &module, "apply_profile")
    });
    let (to, from) = dcp::matrices(space);
    let to = to.map(|row| row.map(|v| v * input_scale));
    let rows = |m: [[f32; 3]; 3]| m.map(|r| [r[0], r[1], r[2], 0.0]);
    let mut curve = dcp::tone_lut(&look.tone_curve);
    let curve_len = curve.len() as u32;
    if curve.is_empty() {
        curve.push(0.0)
    }
    let entries: Vec<[f32; 4]> = look.table.as_ref().map_or_else(
        || vec![[0.0, 1.0, 1.0, 0.0]],
        |t| t.entries.iter().map(|p| [p[0], p[1], p[2], 0.0]).collect(),
    );
    let params = Params {
        to: rows(to),
        from: rows(from),
        dims: look
            .table
            .as_ref()
            .map_or([0; 4], |t| [t.dims[0], t.dims[1], t.dims[2], 0]),
        width: image.width,
        height: image.height,
        curve_len,
        encoding: look
            .table
            .as_ref()
            .is_some_and(|t| t.srgb_encoding && t.dims[2] > 1) as u32,
        gain,
        scene_linear: scene_linear as u32,
        pad: [0; 2],
    };
    let storage = |label, bytes| {
        plumbing::create_buffer_init_checked(
            &ctx.device,
            &wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents: bytes,
                usage: wgpu::BufferUsages::STORAGE,
            },
        )
    };
    let table = storage("dcp-table", bytemuck::cast_slice(&entries))?;
    let curve = storage("dcp-tone-curve", bytemuck::cast_slice(&curve))?;
    let step = make_step_params(
        &ctx.device,
        pipeline,
        &params,
        &[(1, &image.buf), (2, &table), (3, &curve)],
        (image.width, image.height),
    )?;
    plumbing::submit_steps(ctx, &[step])
}
