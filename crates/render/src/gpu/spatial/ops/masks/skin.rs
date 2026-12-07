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
// Skin statistics remain device-resident as exact upper medians.
// Hue, lightness and chroma are selected independently, a byte of their keys
// per pass, without sorting the samples; the shader applies the CPU policy
// verbatim, of Skin Tone and of the skin match.

use bytemuck::{Pod, Zeroable};

use crate::gpu::{
    context::GpuContext,
    spatial::{GpuImage, plumbing},
};
use crate::operators::colour::{skin_match, skin_tone};

#[repr(C)]
#[derive(Clone, Copy, Default, Pod, Zeroable)]
struct SkinParams {
    dims: [u32; 4],
    axis: [f32; 4],
    admission: [f32; 4],
    refusal: [f32; 4],
    cloud: [f32; 4],
    goal: [f32; 4],
    shares: [f32; 4],
    /// Sample grid: step in pixels, columns, rows.
    grid: [u32; 4],
}

static PIPELINES: crate::gpu::context::DeviceCell<[wgpu::ComputePipeline; 7]> =
    crate::gpu::context::DeviceCell::new();
const GPU_ANGLE_EPSILON_DEG: f32 = 0.001;
const ROTATION_FINISH: usize = 2;
const MATCH_FINISH: usize = 4;
const TARGET_FINISH: usize = 6;
/// Three 256-bin histograms, then each channel's key prefix and rank.
const SELECTION_LEN: usize = 3 * 256 + 3 + 3;

fn pipelines(ctx: &GpuContext) -> &'static [wgpu::ComputePipeline; 7] {
    PIPELINES.get_or_init(ctx, || {
        let source = [
            include_str!("../../shaders/colour_common.wgsl"),
            include_str!("../../shaders/masks_skin.wgsl"),
        ]
        .concat();
        let module = plumbing::module(&ctx.device, "mask-skin", &source);
        [
            "histogram",
            "select_digit",
            "statistics_finish",
            "rotate_skin",
            "match_finish",
            "match_skin",
            "target_finish",
        ]
        .map(|entry| plumbing::pipeline(&ctx.device, &module, entry))
    })
}

/// Rotate the skin cloud of `weights` by `amount`. Its medians are the frame's
/// own, or on a region the ones a whole frame of the same edit kept for this
/// mask's skin `slot` (see `tone::Statistic::Skin`).
pub(super) fn apply(
    ctx: &GpuContext,
    frame: &GpuImage,
    weights: &wgpu::Buffer,
    amount: f32,
    source: super::tone::ToneSource<'_>,
    slot: usize,
) -> Result<(), String> {
    let Some(mut params) = policy(frame, 1)? else {
        return Ok(());
    };
    params.axis[3] = amount;
    let statistic = super::tone::Statistic::Skin(slot);
    let stats = match source.mapped(ctx, statistic)? {
        Some(stats) => stats,
        None => {
            let stats = statistics(ctx, frame, weights, &mut params, ROTATION_FINISH, &[])?;
            source.keep(ctx, statistic, stats.clone(), (frame.width, frame.height));
            stats
        }
    };
    params.cloud[2] = skin_tone::skin_line_deg();
    // Absorb the observed f32 atan2 boundary error without changing the 5° policy.
    params.cloud[3] = GPU_ANGLE_EPSILON_DEG;
    submit(
        ctx,
        3,
        &params,
        &[(1, &frame.buf), (2, weights), (4, &stats)],
        (frame.width, frame.height),
    )
}

/// The skin match's target: the medians of the skin of `frame` under
/// `weights` (`[admitted, L, C, h°]`), on the device.
pub(super) fn target(
    ctx: &GpuContext,
    frame: &GpuImage,
    weights: &wgpu::Buffer,
) -> Result<wgpu::Buffer, String> {
    let step = skin_match::sample_step(frame.width, frame.height);
    let mut params = policy(frame, step)?.ok_or("skin target on an empty frame")?;
    statistics(ctx, frame, weights, &mut params, TARGET_FINISH, &[])
}

/// Move the skin of `weights` in `frame` toward `target` (see [`target`]) by
/// `shares`. Its medians are those of `source`, the frozen pre-mask frame, or
/// on a region the plan a whole frame of the same edit kept
/// (`tone::Statistic::SkinMatch`); without either it abstains.
pub(super) fn apply_match(
    ctx: &GpuContext,
    source: &GpuImage,
    frame: &GpuImage,
    weights: &wgpu::Buffer,
    shares: [f32; 3],
    target: Option<&wgpu::Buffer>,
    tone: super::tone::ToneSource<'_>,
) -> Result<(), String> {
    let step = skin_match::sample_step(frame.width, frame.height);
    let Some(mut params) = policy(frame, step)? else {
        return Ok(());
    };
    let [hue_share, chroma_share, lightness_share] = shares;
    params.goal = [0.0, 0.0, 0.0, skin_match::MAX_GAIN];
    params.shares = [
        hue_share,
        chroma_share,
        lightness_share,
        skin_match::CHROMA_FULL,
    ];
    let statistic = super::tone::Statistic::SkinMatch;
    let stats = match tone.mapped(ctx, statistic)? {
        Some(stats) => stats,
        None => {
            let Some(target) = target else {
                return Ok(());
            };
            let stats = statistics(
                ctx,
                source,
                weights,
                &mut params,
                MATCH_FINISH,
                &[(6, target)],
            )?;
            tone.keep(ctx, statistic, stats.clone(), (frame.width, frame.height));
            stats
        }
    };
    params.cloud = [
        skin_match::MEMBER_FULL_DEG.to_radians().cos(),
        skin_match::MEMBER_NONE_DEG.to_radians().cos(),
        skin_match::MEMBER_NONE_SATURATION,
        skin_match::MEMBER_FULL_SATURATION,
    ];
    submit(
        ctx,
        5,
        &params,
        &[(1, &frame.buf), (2, weights), (4, &stats)],
        (frame.width, frame.height),
    )
}

/// The policy block over `frame`, its samples on a grid of `step` pixels
/// (Skin Tone reads every pixel); `None` for an empty frame.
fn policy(frame: &GpuImage, step: u32) -> Result<Option<SkinParams>, String> {
    let grid = [frame.width.div_ceil(step), frame.height.div_ceil(step)];
    let count = grid[0]
        .checked_mul(grid[1])
        .ok_or("skin sample count overflow")?;
    if count == 0 {
        return Ok(None);
    }
    Ok(Some(SkinParams {
        dims: [frame.width, frame.height, count, 0],
        grid: [step, grid[0], grid[1], 0],
        axis: [
            skin_tone::SKIN_AXIS_A,
            skin_tone::SKIN_AXIS_B,
            skin_tone::SKIN_ACCEPT_COS,
            0.0,
        ],
        admission: [
            skin_tone::MASK_MEMBERSHIP_FLOOR,
            skin_tone::CHROMA_FLOOR,
            skin_tone::MIN_SKIN_FRACTION,
            skin_tone::MIN_SKIN_SAMPLES as f32,
        ],
        refusal: [
            skin_tone::ABSTAIN_CHROMA,
            skin_tone::ABSTAIN_DEVIATION_DEG,
            skin_tone::MAX_ROTATION_DEG,
            skin_tone::DEADBAND_DEG,
        ],
        cloud: [
            skin_tone::CLOUD_INNER_DEG.to_radians().cos(),
            skin_tone::CLOUD_OUTER_DEG.to_radians().cos(),
            0.0,
            0.0,
        ],
        ..SkinParams::default()
    }))
}

/// The exact upper medians of the skin samples under `weights`, on the
/// device, reduced by the `finish` entry (with its `extra` bindings) to its
/// statistics.
fn statistics(
    ctx: &GpuContext,
    frame: &GpuImage,
    weights: &wgpu::Buffer,
    params: &mut SkinParams,
    finish: usize,
    extra: &[(u32, &wgpu::Buffer)],
) -> Result<wgpu::Buffer, String> {
    let count = params.dims[2];
    let selection = plumbing::plane(&ctx.device, SELECTION_LEN, "mask-skin-selection")?;
    let stats_len = if finish == MATCH_FINISH { 7 } else { 4 };
    let stats = plumbing::plane(&ctx.device, stats_len, "mask-skin-statistics")?;
    let tally = plumbing::plane(&ctx.device, 2, "mask-skin-tally")?;
    let target = (frame.width, count.div_ceil(frame.width));
    let mut passes = Vec::new();
    for shift in [24, 16, 8, 0] {
        params.grid[3] = shift;
        passes.push(plumbing::make_step_params(
            &ctx.device,
            &pipelines(ctx)[0],
            &*params,
            &[(1, &frame.buf), (2, weights), (3, &selection), (5, &tally)],
            target,
        )?);
        passes.push(plumbing::make_step_params(
            &ctx.device,
            &pipelines(ctx)[1],
            &*params,
            &[(3, &selection), (5, &tally)],
            (1, 1),
        )?);
    }
    plumbing::submit_steps(ctx, &passes)?;

    params.cloud[2] = skin_tone::skin_line_deg();
    params.cloud[3] = GPU_ANGLE_EPSILON_DEG;
    let mut bindings = vec![(3, &*selection), (4, &*stats), (5, &*tally)];
    bindings.extend_from_slice(extra);
    submit(ctx, finish, params, &bindings, (1, 1))?;
    Ok(stats.into_buffer())
}

fn submit(
    ctx: &GpuContext,
    entry: usize,
    params: &SkinParams,
    bindings: &[(u32, &wgpu::Buffer)],
    dims: (u32, u32),
) -> Result<(), String> {
    plumbing::submit_steps(
        ctx,
        &[plumbing::make_step_params(
            &ctx.device,
            &pipelines(ctx)[entry],
            params,
            bindings,
            dims,
        )?],
    )
}

pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipelines(ctx);
}
