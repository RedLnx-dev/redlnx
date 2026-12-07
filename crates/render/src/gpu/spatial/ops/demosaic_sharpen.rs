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
// darktable diffuse.c, GPL-3.0-or-later: sharpen demosaicing / AA filter.
// Scalar scratch is reused across RGB channels, staying within export admission.
// Each channel is its own submission, keeping every one well inside the Windows
// TDR on slow GPUs; queue order serialises the scratch and only the last is waited.

use crate::gpu::context::{GpuContext, wait_for_submission};
use crate::operators::detail::{DetailScale, demosaic_sharpen};

use super::super::plumbing::{self, GpuImage, PassParams, make_step};

/// The canvas pixels a region of this row reads around each output pixel. The
/// a-trous decomposition blurs level L with five B3 taps at step 2^L (no
/// decimation, clamped), so the coarsest plane reaches 2(2^levels - 1); the
/// reconstruction reads a 3x3 stencil at each level's step, another
/// 2^levels - 1. Direct sums throughout: no row alignment.
pub(crate) fn region_halo(scale: DetailScale) -> u32 {
    let levels =
        demosaic_sharpen::scale_count(demosaic_sharpen::PRESET_RADIUS * 2.0 * scale.factor());
    3 * ((1u32 << levels) - 1)
}

pub fn apply_resident_cancellable(
    ctx: &GpuContext,
    frame: &GpuImage,
    scale: DetailScale,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Result<bool, String> {
    if should_abort() {
        return Ok(false);
    }
    let n = (frame.width as usize)
        .checked_mul(frame.height as usize)
        .ok_or("demosaic sharpen dimensions overflow")?;
    if n == 0 {
        return Ok(true);
    }
    let levels =
        demosaic_sharpen::scale_count(demosaic_sharpen::PRESET_RADIUS * 2.0 * scale.factor());
    let device = &ctx.device;
    let pipes = plumbing::pipelines(ctx);
    let [input, temporary, coarse_a, coarse_b] =
        plumbing::planes::<4>(device, n, "demosaic-sharpen-work")?;
    let coarse = [&coarse_a, &coarse_b];
    let details = (0..levels)
        .map(|_| plumbing::plane(device, n, "demosaic-sharpen-detail"))
        .collect::<Result<Vec<_>, _>>()?;
    let dims = (frame.width, frame.height);
    let mut submission = None;
    for channel in 0..3 {
        if should_abort() {
            return Ok(false);
        }
        let mut steps = Vec::with_capacity(2 + levels * 3);
        let params = PassParams {
            dw: channel,
            ..PassParams::plane(dims.0, dims.1)
        };
        steps.push(make_step(
            device,
            &pipes.demosaic_extract,
            params,
            &[(6, &frame.buf), (4, &input)],
            dims,
        )?);
        let mut current = &input;
        for (level, detail) in details.iter().enumerate() {
            let target = coarse[level % 2];
            let params = PassParams {
                s: 1 << level,
                ..params
            };
            steps.push(make_step(
                device,
                &pipes.demosaic_blur,
                params,
                &[(1, current), (4, &temporary)],
                dims,
            )?);
            steps.push(make_step(
                device,
                &pipes.demosaic_blur_detail,
                params,
                &[(1, &temporary), (2, current), (3, detail), (4, target)],
                dims,
            )?);
            current = target;
        }
        let mut index = (levels - 1) % 2;
        for level in (0..levels).rev() {
            let (coefficient, regularization) = demosaic_sharpen::coefficients(level, scale);
            let params = PassParams {
                s: 1 << level,
                f0: coefficient,
                f1: regularization,
                ..params
            };
            steps.push(make_step(
                device,
                &pipes.demosaic_pde,
                params,
                &[
                    (1, &details[level]),
                    (2, coarse[index]),
                    (4, coarse[1 - index]),
                ],
                dims,
            )?);
            index = 1 - index;
        }
        steps.push(make_step(
            device,
            &pipes.demosaic_store,
            params,
            &[(1, coarse[index]), (6, &frame.buf)],
            dims,
        )?);
        submission = Some(plumbing::submit_steps_tracked(ctx, &steps)?);
    }
    if let Some(submission) = submission {
        wait_for_submission(device, submission)?;
    }
    Ok(!should_abort())
}
