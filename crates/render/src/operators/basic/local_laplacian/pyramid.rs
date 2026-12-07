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
//! Gaussian pyramid plumbing: padded input, [1 4 6 4 1]/256 reduce/expand,
//! and the darktable-matching level-count selection.

use super::LocalContrastParams;
use super::boundary::{fill_boundary1, fill_boundary2};
use super::domain::WorkingDomain;
use super::util::floor_log2_usize;

/// Choose the deepest pyramid level and its support radius.
///
/// Matches darktable's `local_laplacian_internal`:
///   num_levels = MIN(max_levels, 31 - clz32(MIN(wd, ht)))  == min(max_levels, floor_log2)
///   last_level = num_levels - 1;  max_supp = 1 << last_level
pub(super) fn choose_last_level(
    width: usize,
    height: usize,
    params: LocalContrastParams,
) -> (usize, usize) {
    let min_dim = width.min(height).max(1);
    // `floor_log2_usize` is 31 - clz32 promoted to usize, i.e. darktable's
    // `num_levels`; one more octave would diverge from the golden.
    let num_levels = floor_log2_usize(min_dim).min(params.max_levels.max(1));
    let natural_last = num_levels.saturating_sub(1);
    // Deliberate deviation, kept available: cap the pyramid support by
    // `max_radius` so RAW-sized frames stay bounded. Neutralised (radius huge)
    // for the darktable golden, where the natural level count governs.
    let radius_last = floor_log2_usize(params.max_radius.max(1));
    let last = natural_last.min(radius_last);
    (last, 1usize << last)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn pad_luma_input(
    input: &[f32],
    out: &mut [f32],
    width: usize,
    height: usize,
    padding: usize,
    padded_w: usize,
    padded_h: usize,
    domain: WorkingDomain,
) {
    debug_assert_eq!(out.len(), padded_w * padded_h);
    debug_assert_eq!(input.len(), width * height);
    debug_assert_eq!(padded_w, width + 2 * padding);
    debug_assert_eq!(padded_h, height + 2 * padding);

    for y in 0..height {
        let src = y * width;
        let dst = (y + padding) * padded_w;
        let first = domain.encode(input[src]);
        let last = domain.encode(input[src + width - 1]);

        out[dst..dst + padding].fill(first);
        for x in 0..width {
            out[dst + padding + x] = domain.encode(input[src + x]);
        }
        out[dst + padding + width..dst + padded_w].fill(last);
    }

    let first_valid = padding;
    let last_valid = padding + height - 1;
    for y in 0..padding {
        let top_dst = y * padded_w;
        let bottom_dst = (padding + height + y) * padded_w;
        out.copy_within(
            first_valid * padded_w..(first_valid + 1) * padded_w,
            top_dst,
        );
        out.copy_within(
            last_valid * padded_w..(last_valid + 1) * padded_w,
            bottom_dst,
        );
    }
}

pub(super) fn gauss_reduce(
    input: &[f32],
    coarse: &mut [f32],
    width: usize,
    height: usize,
    tmp: &mut Vec<f32>,
) {
    let coarse_w = (width - 1) / 2 + 1;
    let coarse_h = (height - 1) / 2 + 1;
    debug_assert_eq!(coarse.len(), coarse_w * coarse_h);

    coarse.fill(0.0);
    tmp.resize(width, 0.0);

    if coarse_w > 2 && coarse_h > 2 && width >= 5 && height >= 5 {
        for y in 1..coarse_h - 1 {
            let fy = 2 * y;
            let r0 = (fy - 2) * width;
            let r1 = (fy - 1) * width;
            let r2 = fy * width;
            let r3 = (fy + 1) * width;
            let r4 = (fy + 2) * width;

            for x in 0..width {
                tmp[x] = input[r0 + x]
                    + 4.0 * (input[r1 + x] + input[r3 + x])
                    + 6.0 * input[r2 + x]
                    + input[r4 + x];
            }

            let out_row = y * coarse_w;
            for x in 1..coarse_w - 1 {
                let fx = 2 * x;
                coarse[out_row + x] =
                    (tmp[fx - 2] + 4.0 * (tmp[fx - 1] + tmp[fx + 1]) + 6.0 * tmp[fx] + tmp[fx + 2])
                        * (1.0 / 256.0);
            }
        }
    }

    fill_boundary1(coarse, coarse_w, coarse_h);
}

pub(super) fn gauss_expand(coarse: &[f32], fine: &mut [f32], width: usize, height: usize) {
    debug_assert_eq!(fine.len(), width * height);
    fine.fill(0.0);

    if width > 2 && height > 2 {
        let j_end = (height - 1) & !1usize;
        let i_end = (width - 1) & !1usize;
        for y in 1..j_end {
            let row = y * width;
            for x in 1..i_end {
                fine[row + x] = expand_gaussian_sample(coarse, x, y, width);
            }
        }
    }

    fill_boundary2(fine, width, height);
}

#[inline(always)]
pub(super) fn expand_gaussian_sample(coarse: &[f32], x: usize, y: usize, fine_w: usize) -> f32 {
    let coarse_w = (fine_w - 1) / 2 + 1;
    let ind = (y / 2) * coarse_w + x / 2;

    match (x & 1) + 2 * (y & 1) {
        0 => {
            (4.0 / 256.0)
                * (6.0
                    * (coarse[ind - coarse_w]
                        + coarse[ind - 1]
                        + 6.0 * coarse[ind]
                        + coarse[ind + 1]
                        + coarse[ind + coarse_w])
                    + coarse[ind - coarse_w - 1]
                    + coarse[ind - coarse_w + 1]
                    + coarse[ind + coarse_w - 1]
                    + coarse[ind + coarse_w + 1])
        }
        1 => {
            (4.0 / 256.0)
                * (24.0 * (coarse[ind] + coarse[ind + 1])
                    + 4.0
                        * (coarse[ind - coarse_w]
                            + coarse[ind - coarse_w + 1]
                            + coarse[ind + coarse_w]
                            + coarse[ind + coarse_w + 1]))
        }
        2 => {
            (4.0 / 256.0)
                * (24.0 * (coarse[ind] + coarse[ind + coarse_w])
                    + 4.0
                        * (coarse[ind - 1]
                            + coarse[ind + 1]
                            + coarse[ind + coarse_w - 1]
                            + coarse[ind + coarse_w + 1]))
        }
        _ => {
            0.25 * (coarse[ind]
                + coarse[ind + 1]
                + coarse[ind + coarse_w]
                + coarse[ind + coarse_w + 1])
        }
    }
}
