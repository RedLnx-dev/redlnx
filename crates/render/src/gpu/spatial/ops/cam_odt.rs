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
// GPU transport for the unified CAM/ODT display transform. The CPU operator
// remains the reference; this module uploads its per-render tone LUT, the limit
// profile's hue tables and output matrix, binds an optional host or resident
// chroma plane, and dispatches one pointwise shader. Readback happens only after
// the whole transform succeeds.
//
// The shader owns no colour data: the limit gamut arrives entirely through the
// params block and the table buffer, so CPU and GPU cannot drift onto different
// primaries.

use std::sync::OnceLock;
use std::time::Instant;

use bytemuck::{Pod, Zeroable};
use wgpu::util::BufferInitDescriptor;

use crate::color::OutputProfile;
use crate::operators::colour::cam_odt_tables::{ODT_TABLE_SIZE, OdtLimitProfile};
use crate::operators::colour::tone_curve_lut::UnifiedToneCurve;
use crate::pipeline::LinearImage;

use super::super::super::context::GpuContext;
use super::super::chain::ChainTimings;
use super::super::plumbing::{self, GpuImage, make_step_params};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CamOdtParams {
    width: u32,
    height: u32,
    tone_len: u32,
    has_chroma: u32,
    search_lo: i32,
    search_hi: i32,
    _pad0: u32,
    _pad1: u32,
    /// CAM16-c -> linear output RGB, rows padded to vec4 for the uniform layout.
    cam16c_to_rgb: [[f32; 4]; 3],
    rendered_precurve: [f32; 4],
}

fn padded_rows(m: &[[f32; 3]; 3]) -> [[f32; 4]; 3] {
    [
        [m[0][0], m[0][1], m[0][2], 0.0],
        [m[1][0], m[1][1], m[1][2], 0.0],
        [m[2][0], m[2][1], m[2][2], 0.0],
    ]
}

static PIPELINE: crate::gpu::context::DeviceCell<wgpu::ComputePipeline> =
    crate::gpu::context::DeviceCell::new();

fn pipeline(ctx: &GpuContext) -> &'static wgpu::ComputePipeline {
    PIPELINE.get_or_init(ctx, || {
        let module = plumbing::module(
            &ctx.device,
            "redlnx-gpu-cam-odt",
            &[
                include_str!("../shaders/colour_common.wgsl"),
                "\n",
                include_str!("../shaders/cam_jmh.wgsl"),
                "\n",
                include_str!("../shaders/cam_odt.wgsl"),
            ]
            .concat(),
        );
        plumbing::pipeline(&ctx.device, &module, "cam_odt")
    })
}

pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipeline(ctx);
}

#[derive(Clone, Debug)]
pub(crate) struct Payload {
    rendered_precurve: Option<[f32; 2]>,
    tone_values: Vec<[f32; 2]>,
    table_values: &'static [[f32; 4]],
    profile: OutputProfile,
}

pub(crate) fn resolve_owned(curve: &UnifiedToneCurve, profile: OutputProfile) -> Payload {
    Payload {
        rendered_precurve: curve.rendered_precurve(),
        tone_values: curve.gpu_samples(),
        table_values: packed_tables(profile),
        profile,
    }
}

fn storage_buffer<T: Pod>(
    ctx: &GpuContext,
    label: &'static str,
    values: &[T],
) -> Result<wgpu::Buffer, String> {
    plumbing::create_buffer_init_checked(
        &ctx.device,
        &BufferInitDescriptor {
            label: Some(label),
            contents: bytemuck::cast_slice(values),
            usage: wgpu::BufferUsages::STORAGE,
        },
    )
}

/// One packed copy per profile, built on first use. The tables are `static`, so
/// the pack is a pure function of the profile and the cache cannot make two
/// frames disagree.
fn packed_tables(profile: OutputProfile) -> &'static [[f32; 4]] {
    static PACKED: [OnceLock<Vec<[f32; 4]>>; 4] = [
        OnceLock::new(),
        OnceLock::new(),
        OnceLock::new(),
        OnceLock::new(),
    ];
    let slot = match profile {
        OutputProfile::Srgb => 0,
        OutputProfile::AdobeRgb => 1,
        OutputProfile::DisplayP3 => 2,
        // ProPhoto closes on the Rec.2020 tables.
        OutputProfile::Rec2020 | OutputProfile::ProPhoto => 3,
    };
    PACKED[slot].get_or_init(|| {
        let limit = OdtLimitProfile::for_output(profile);
        let mut values = Vec::with_capacity(ODT_TABLE_SIZE * 2);
        for i in 0..ODT_TABLE_SIZE {
            let cusp = limit.cusps[i];
            values.push([cusp[0], cusp[1], cusp[2], limit.reach_m[i]]);
        }
        for i in 0..ODT_TABLE_SIZE {
            values.push([limit.hues[i], limit.upper_hull_gamma[i], 0.0, 0.0]);
        }
        values
    })
}

pub fn apply_linear(
    ctx: &GpuContext,
    image: &mut LinearImage,
    curve: &UnifiedToneCurve,
    chroma_scales: Option<&[f32]>,
    profile: OutputProfile,
) -> Result<ChainTimings, String> {
    let mut timings = ChainTimings::default();
    if image.pixels.is_empty() {
        return Ok(timings);
    }
    if chroma_scales.is_some_and(|values| values.len() != image.pixels.len()) {
        return Err("CAM ODT chroma plane size does not match the image".to_owned());
    }

    let tone_values = curve.gpu_samples();
    let table_values = packed_tables(profile);
    let t = Instant::now();
    let frame = GpuImage::upload(ctx, image)?;
    let frame_upload = t.elapsed();
    let resident = apply_resident_source(
        ctx,
        &frame,
        &tone_values,
        table_values,
        profile,
        chroma_scales.map(ChromaSource::Slice),
        curve.rendered_precurve(),
    )?;
    timings.upload = frame_upload + resident.upload;
    timings.ops = resident.ops;

    let readback = frame.download_into(ctx, image)?;
    timings.readback_wait = readback.wait;
    timings.readback_copy = readback.copy;
    Ok(timings)
}

pub(crate) fn apply_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    payload: &Payload,
    chroma_scales: Option<&wgpu::Buffer>,
) -> Result<(), String> {
    apply_resident_source(
        ctx,
        frame,
        &payload.tone_values,
        payload.table_values,
        payload.profile,
        chroma_scales.map(ChromaSource::Buffer),
        payload.rendered_precurve,
    )
    .map(|_| ())
}

struct ResidentTimings {
    upload: std::time::Duration,
    ops: std::time::Duration,
}

#[derive(Clone, Copy)]
enum ChromaSource<'a> {
    Slice(&'a [f32]),
    Buffer(&'a wgpu::Buffer),
}

#[allow(clippy::too_many_arguments)]
fn apply_resident_source(
    ctx: &GpuContext,
    frame: &GpuImage,
    tone_values: &[[f32; 2]],
    table_values: &[[f32; 4]],
    profile: OutputProfile,
    chroma_source: Option<ChromaSource<'_>>,
    rendered_precurve: Option<[f32; 2]>,
) -> Result<ResidentTimings, String> {
    let pixels = (frame.width as usize) * (frame.height as usize);
    if matches!(chroma_source, Some(ChromaSource::Slice(values)) if values.len() != pixels) {
        return Err("CAM ODT chroma plane size does not match the image".to_owned());
    }
    let started = Instant::now();
    let tone = storage_buffer(ctx, "redlnx-gpu-cam-odt-tone", tone_values)?;
    let tables = storage_buffer(ctx, "redlnx-gpu-cam-odt-tables", table_values)?;
    let chroma_default = [1.0_f32];
    let uploaded_chroma = match chroma_source {
        Some(ChromaSource::Slice(values)) => {
            Some(storage_buffer(ctx, "redlnx-gpu-cam-odt-chroma", values)?)
        }
        None => Some(storage_buffer(
            ctx,
            "redlnx-gpu-cam-odt-chroma-default",
            &chroma_default,
        )?),
        Some(ChromaSource::Buffer(_)) => None,
    };
    let chroma = match chroma_source {
        Some(ChromaSource::Buffer(buffer)) => buffer,
        _ => uploaded_chroma
            .as_ref()
            .expect("slice and default chroma allocate a binding"),
    };
    let limit = OdtLimitProfile::for_output(profile);
    let step = make_step_params(
        &ctx.device,
        pipeline(ctx),
        &CamOdtParams {
            width: frame.width,
            height: frame.height,
            tone_len: tone_values.len() as u32,
            has_chroma: u32::from(chroma_source.is_some()),
            search_lo: limit.hue_linearity_search_range[0],
            search_hi: limit.hue_linearity_search_range[1],
            _pad0: u32::from(rendered_precurve.is_some()),
            _pad1: 0,
            cam16c_to_rgb: rendered_precurve.map_or_else(
                || padded_rows(limit.cam16c_to_rgb),
                |_| {
                    let m = profile.working_to_output();
                    padded_rows(&[
                        [m[0][0], m[1][0], m[2][0]],
                        [m[0][1], m[1][1], m[2][1]],
                        [m[0][2], m[1][2], m[2][2]],
                    ])
                },
            ),
            rendered_precurve: rendered_precurve.map_or([0.0; 4], |[exposure, contrast]| {
                [exposure, contrast, 0.0, 0.0]
            }),
        },
        &[(1, &frame.buf), (2, &tone), (3, chroma), (4, &tables)],
        (frame.width, frame.height),
    )?;
    let upload = started.elapsed();
    let started = Instant::now();
    plumbing::submit_steps(ctx, &[step])?;
    Ok(ResidentTimings {
        upload,
        ops: started.elapsed(),
    })
}
