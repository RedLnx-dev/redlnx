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

// SPDX-License-Identifier: GPL-3.0-or-later
//! Orchestration: reusable scratch + the full reduce → remap → collapse pass.

use super::curve::{apply_curve_plane, blend_collapse_level};
use super::pyramid::{gauss_expand, gauss_reduce, pad_luma_input};
use super::util::checked_len;
use super::{GAMMA, LocalContrastError, LocalContrastParams, MAX_LEVELS, NUM_GAMMA};

/// Reusable processor for scene-linear luma local contrast.
///
/// Keep one instance per worker/thread and call process for each frame/tile to
/// reuse allocated scratch memory.
#[derive(Debug, Default)]
pub struct LocalContrastLuma {
    input_pyr: Vec<Vec<f32>>,
    output_pyr: Vec<Vec<f32>>,
    remap_pyr: Vec<Vec<Vec<f32>>>,
    reduce_tmp: Vec<f32>,
}

impl LocalContrastLuma {
    pub fn new() -> Self {
        Self::default()
    }

    /// Process one width * height luma plane.
    ///
    /// Input and output are scene-linear luma. The output remains scene-linear.
    pub fn process(
        &mut self,
        input: &[f32],
        output: &mut [f32],
        width: usize,
        height: usize,
        params: LocalContrastParams,
    ) -> Result<(), LocalContrastError> {
        let len = checked_len(width, height)?;
        if input.len() < len {
            return Err(LocalContrastError::InputTooSmall {
                expected: len,
                actual: input.len(),
            });
        }
        if output.len() < len {
            return Err(LocalContrastError::OutputTooSmall {
                expected: len,
                actual: output.len(),
            });
        }

        if width <= 1 || height <= 1 {
            output[..len].copy_from_slice(&input[..len]);
            return Ok(());
        }

        let Some(plan) = super::resolve_plan(width, height, params)? else {
            output[..len].copy_from_slice(&input[..len]);
            return Ok(());
        };
        let params = plan.params;
        let max_support = plan.max_support;
        let last_level = plan.widths.len() - 1;
        let padded_w = plan.widths[0];
        let padded_h = plan.heights[0];

        let mut widths = [0usize; MAX_LEVELS];
        let mut heights = [0usize; MAX_LEVELS];
        widths[..=last_level].copy_from_slice(&plan.widths);
        heights[..=last_level].copy_from_slice(&plan.heights);

        self.ensure_layout(&widths, &heights, last_level)?;

        pad_luma_input(
            &input[..len],
            &mut self.input_pyr[0],
            width,
            height,
            max_support,
            padded_w,
            padded_h,
            params.domain,
        );

        for level in 1..=last_level {
            let (previous_levels, current_and_rest) = self.input_pyr.split_at_mut(level);
            gauss_reduce(
                &previous_levels[level - 1],
                &mut current_and_rest[0],
                widths[level - 1],
                heights[level - 1],
                &mut self.reduce_tmp,
            );
        }

        self.output_pyr[last_level].copy_from_slice(&self.input_pyr[last_level]);

        #[allow(clippy::needless_range_loop)]
        for k in 0..NUM_GAMMA {
            apply_curve_plane(
                &mut self.remap_pyr[k][0],
                &self.input_pyr[0],
                GAMMA[k],
                params,
            );

            for level in 1..=last_level {
                let (previous_levels, current_and_rest) = self.remap_pyr[k].split_at_mut(level);
                gauss_reduce(
                    &previous_levels[level - 1],
                    &mut current_and_rest[0],
                    widths[level - 1],
                    heights[level - 1],
                    &mut self.reduce_tmp,
                );
            }
        }

        for level in (0..last_level).rev() {
            let pw = widths[level];
            let ph = heights[level];

            let (fine_levels, coarse_levels) = self.output_pyr.split_at_mut(level + 1);
            let fine = &mut fine_levels[level];
            gauss_expand(&coarse_levels[0], fine, pw, ph);

            blend_collapse_level(fine, &self.input_pyr[level], &self.remap_pyr, level, pw, ph);
        }

        let finest = &self.output_pyr[0];
        for y in 0..height {
            let src = (y + max_support) * padded_w + max_support;
            let dst = y * width;
            for x in 0..width {
                output[dst + x] = params.domain.decode(finest[src + x]);
            }
        }

        Ok(())
    }

    fn ensure_layout(
        &mut self,
        widths: &[usize; MAX_LEVELS],
        heights: &[usize; MAX_LEVELS],
        last_level: usize,
    ) -> Result<(), LocalContrastError> {
        self.input_pyr.resize_with(last_level + 1, Vec::new);
        self.output_pyr.resize_with(last_level + 1, Vec::new);
        self.remap_pyr
            .resize_with(NUM_GAMMA, || Vec::with_capacity(last_level + 1));

        for level in 0..=last_level {
            let len = checked_len(widths[level], heights[level])?;
            self.input_pyr[level].resize(len, 0.0);
            self.output_pyr[level].resize(len, 0.0);
        }
        self.input_pyr.truncate(last_level + 1);
        self.output_pyr.truncate(last_level + 1);

        for remap in self.remap_pyr.iter_mut().take(NUM_GAMMA) {
            remap.resize_with(last_level + 1, Vec::new);
            for level in 0..=last_level {
                let len = checked_len(widths[level], heights[level])?;
                remap[level].resize(len, 0.0);
            }
            remap.truncate(last_level + 1);
        }

        Ok(())
    }
}
