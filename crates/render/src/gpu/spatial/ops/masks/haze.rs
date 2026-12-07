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
// Device ambient order statistics feed the existing dehaze spatial kernels.
// The probe lattice and thresholds remain the CPU operator's resolved choices.

use super::weights::Params;
use crate::gpu::{
    context::GpuContext,
    spatial::{
        GpuImage,
        ops::dehaze as gpu,
        plumbing::{self, PassParams, make_step},
    },
};
use crate::operators::{basic::dehaze, detail::DetailScale};
static PIPELINES: crate::gpu::context::DeviceCell<[wgpu::ComputePipeline; 12]> =
    crate::gpu::context::DeviceCell::new();
fn pipelines(ctx: &GpuContext) -> &'static [wgpu::ComputePipeline; 12] {
    PIPELINES.get_or_init(ctx, || {
        let module = plumbing::module(
            &ctx.device,
            "mask-haze",
            include_str!("../../shaders/masks_haze.wgsl"),
        );
        [
            "probes",
            "sort_probes",
            "brightness_critical",
            "brightness_mark",
            "ambient_critical",
            "ambient_mark",
            "ambient_reduce_data",
            "ambient_reduce_partial",
            "ambient_finish",
            "normalize",
            "recover",
            "mark_clipped",
        ]
        .map(|entry| plumbing::pipeline(&ctx.device, &module, entry))
    })
}
fn pass(
    ctx: &GpuContext,
    entry: usize,
    p: &Params,
    bindings: &[(u32, &wgpu::Buffer)],
    dims: (u32, u32),
) -> Result<(), String> {
    plumbing::submit_steps(
        ctx,
        &[plumbing::make_step_params(
            &ctx.device,
            &pipelines(ctx)[entry],
            p,
            bindings,
            dims,
        )?],
    )
}
fn sort(
    ctx: &GpuContext,
    p: &mut Params,
    data: &wgpu::Buffer,
    dims: (u32, u32),
) -> Result<(), String> {
    let mut steps = Vec::new();
    let mut k = 2;
    while k <= p.dims[3] {
        let mut j = k / 2;
        while j > 0 {
            p.b[0] = k as f32;
            p.b[1] = j as f32;
            steps.push(plumbing::make_step_params(
                &ctx.device,
                &pipelines(ctx)[1],
                p,
                &[(3, data)],
                dims,
            )?);
            j /= 2;
        }
        if k == p.dims[3] {
            break;
        }
        k *= 2;
    }
    plumbing::submit_steps(ctx, &steps)
}
/// The haze removal of one mask's candidate frame. Its ambient statistics are
/// the frame's own, or on a region the ones a whole frame of the same edit
/// kept (`source`); the guided transmission interpolates on canvas
/// coordinates (`place`).
pub(super) fn apply(
    ctx: &GpuContext,
    frame: &GpuImage,
    params: &dehaze::DehazeParams,
    scale: DetailScale,
    place: super::weights::Place,
    source: super::tone::ToneSource<'_>,
) -> Result<(), String> {
    let dims = (frame.width, frame.height);
    let n = dims.0 as usize * dims.1 as usize;
    let pl = plumbing::pipelines(ctx);
    let horizontal = plumbing::plane(&ctx.device, n, "mask-haze-horizontal")?;
    let dark = plumbing::plane(&ctx.device, n, "mask-haze-dark")?;
    let min_params = PassParams {
        radius: dehaze::patch_radius(scale) as u32,
        ..PassParams::plane(dims.0, dims.1)
    };
    let stride = dehaze::ambient_probe_stride(n, dims.0 as usize);
    let count = n.div_ceil(stride) as u32;
    let padded = count
        .checked_next_power_of_two()
        .ok_or("haze sort capacity overflow")?;
    let mut p = Params {
        dims: [dims.0, dims.1, count, padded],
        a: [
            stride as f32,
            params.amount * dehaze::dehaze_strength_max(),
            dehaze::dehaze_distance(),
            0.0,
        ],
        c: [
            crate::color::LUMA_R,
            crate::color::LUMA_G,
            crate::color::LUMA_B,
            dehaze::A0_CHROMA_KEEP,
        ],
        d: [
            dehaze::CLIPPED_PROBE_FRACTION,
            dehaze::A0_FLOOR,
            dehaze::A0_CEIL,
            dehaze::CLIPPED_PROBE_DARK,
        ],
        ..Params::default()
    };
    let stats = match source.mapped(ctx, super::tone::Statistic::Haze)? {
        Some(stats) => stats,
        None => {
            let stats = ambient(ctx, frame, &mut p, min_params, &horizontal, &dark)?;
            source.keep(
                ctx,
                super::tone::Statistic::Haze,
                stats.clone(),
                (frame.width, frame.height),
            );
            stats
        }
    };
    let norm = plumbing::plane(&ctx.device, n, "mask-haze-norm")?;
    pass(
        ctx,
        9,
        &p,
        &[(1, &frame.buf), (4, &stats), (5, &norm)],
        dims,
    )?;
    let raw = plumbing::plane(&ctx.device, n, "mask-haze-raw")?;
    let luma = plumbing::plane(&ctx.device, n, "mask-haze-luma")?;
    let transmission = plumbing::plane(&ctx.device, n, "mask-haze-transmission")?;
    let mut steps = vec![
        make_step(
            &ctx.device,
            &pl.dehaze_min_h,
            min_params,
            &[(2, &norm), (4, &horizontal)],
            dims,
        )?,
        make_step(
            &ctx.device,
            &pl.dehaze_min_v,
            min_params,
            &[(2, &horizontal), (4, &dark)],
            dims,
        )?,
        make_step(
            &ctx.device,
            &pl.dehaze_transmission,
            PassParams {
                f0: p.a[1],
                ..PassParams::plane(dims.0, dims.1)
            },
            &[(2, &dark), (4, &raw)],
            dims,
        )?,
        make_step(
            &ctx.device,
            &pl.luma_from_rgba,
            PassParams {
                f0: crate::color::LUMA_R,
                f1: crate::color::LUMA_G,
                f2: crate::color::LUMA_B,
                ..PassParams::plane(dims.0, dims.1)
            },
            &[(1, &frame.buf), (4, &luma)],
            dims,
        )?,
    ];
    gpu::push_guided_cross_in(
        &mut steps,
        ctx,
        &luma,
        &raw,
        &transmission,
        (dims.0 as usize, dims.1 as usize),
        scale.px_floored(dehaze::TRANSMISSION_GUIDE_SIGMA),
        place.origin,
    )?;
    plumbing::submit_steps(ctx, &steps)?;
    pass(
        ctx,
        10,
        &p,
        &[(1, &frame.buf), (2, &transmission), (4, &stats), (5, &norm)],
        dims,
    )
}

/// The frame's ambient order statistics, reduced on the device into the
/// statistics plane `normalize` and `recover` read.
fn ambient(
    ctx: &GpuContext,
    frame: &GpuImage,
    p: &mut Params,
    min_params: PassParams,
    horizontal: &wgpu::Buffer,
    dark: &wgpu::Buffer,
) -> Result<wgpu::Buffer, String> {
    let dims = (frame.width, frame.height);
    let n = dims.0 as usize * dims.1 as usize;
    let pl = plumbing::pipelines(ctx);
    let padded = p.dims[3];
    let channel = plumbing::plane(&ctx.device, n, "mask-haze-channel")?;
    // Zero-initialised by wgpu: the 0.0 floor of the frame's peak.
    let peak = plumbing::plane(&ctx.device, 3, "mask-haze-peak")?;
    plumbing::submit_steps(
        ctx,
        &[
            make_step(
                &ctx.device,
                &pl.dehaze_channel_min,
                PassParams::plane(dims.0, dims.1),
                &[(1, &frame.buf), (4, &channel), (6, &peak)],
                dims,
            )?,
            make_step(
                &ctx.device,
                &pl.dehaze_min_h,
                min_params,
                &[(2, &channel), (4, horizontal)],
                dims,
            )?,
            make_step(
                &ctx.device,
                &pl.dehaze_min_v,
                min_params,
                &[(2, horizontal), (4, dark)],
                dims,
            )?,
        ],
    )?;
    let samples = plumbing::plane(&ctx.device, padded as usize * 4, "mask-haze-probes")?;
    let stats = plumbing::plane(&ctx.device, 8, "mask-haze-stats")?;
    let tally = plumbing::plane(&ctx.device, 1, "mask-haze-tally")?;
    let target = (dims.0, padded.div_ceil(dims.0));
    pass(
        ctx,
        0,
        p,
        &[(1, &frame.buf), (2, dark), (3, &samples)],
        target,
    )?;
    pass(ctx, 11, p, &[(3, &samples), (9, &peak)], target)?;
    sort(ctx, p, &samples, target)?;
    pass(ctx, 2, p, &[(3, &samples), (4, &stats)], (1, 1))?;
    pass(
        ctx,
        3,
        p,
        &[(3, &samples), (4, &stats), (6, &tally)],
        target,
    )?;
    sort(ctx, p, &samples, target)?;
    pass(
        ctx,
        4,
        p,
        &[(3, &samples), (4, &stats), (6, &tally)],
        (1, 1),
    )?;
    pass(
        ctx,
        5,
        p,
        &[(3, &samples), (4, &stats), (6, &tally)],
        target,
    )?;
    let mut partial_count = padded.div_ceil(256);
    let mut reduced = plumbing::plane(
        &ctx.device,
        partial_count as usize * 4,
        "mask-haze-ambient-reduction",
    )?;
    pass(
        ctx,
        6,
        p,
        &[(3, &samples), (8, &reduced)],
        (partial_count, 1),
    )?;
    while partial_count > 1 {
        p.dims[2] = partial_count;
        let next_count = partial_count.div_ceil(256);
        let next = plumbing::plane(
            &ctx.device,
            next_count as usize * 4,
            "mask-haze-ambient-reduction",
        )?;
        pass(ctx, 7, p, &[(7, &reduced), (8, &next)], (next_count, 1))?;
        reduced = next;
        partial_count = next_count;
    }
    pass(ctx, 8, p, &[(4, &stats), (7, &reduced), (9, &peak)], (1, 1))?;
    Ok(stats.into_buffer())
}

pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipelines(ctx);
}
