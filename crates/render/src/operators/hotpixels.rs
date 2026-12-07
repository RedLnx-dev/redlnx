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
// Hot/dead-pixel removal at the pre-demosaic CFA seam.
//
// darktable-anchored port of src/iop/hotpixels.c (GPL-3.0-or-later,
// darktable developers 2011-2026; re-implemented as original AGPL-3.0
// code, attribution in NOTICE). Detection: a photosite brighter than
// `threshold` whose four nearest same-colour CFA neighbours are all
// dimmer than `value * strength / 2` is a candidate. A scene-support
// guard preserves candidates supported by an adjacent photosite at that ratio,
// including tiny highlights whose same-colour neighbours are black.
// An isolated candidate is replaced by the brightest of those dimmer
// neighbours (the max produces fewer artifacts than a mean when a non-hot
// pixel is caught). Runs on the
// camera-native normalized CFA (pre-WB, pre-highlights), so later WB edits
// do not alter either the same-colour ratios or the cross-colour support test.
//
// Same-colour neighbours are indexed from the CFA pattern: Bayer gets
// the exact ±2 offsets; any larger pattern (X-Trans 6x6) gets the four
// radially-nearest same-colour sites, precomputed per pattern cell from
// the ordered search ring below.
//
// Always compiled, default on with darktable's stock parameters
// (threshold 0.05, strength 0.25 — conservative: only a photosite ~8x
// brighter than all four same-colour neighbours is touched). Detection
// is a read-only pass returning the fix list; the pipeline clones the
// CFA plane only when the list is non-empty, so a clean frame keeps the
// borrowed byte-identical fast path.

use rayon::prelude::*;
use redlnx_core::RawLinearFrame;

/// darktable `dt_iop_hotpixels_params_t` defaults.
pub const THRESHOLD: f32 = 0.05;
pub const STRENGTH: f32 = 0.25;
/// Non-permissive detection: all four same-colour neighbours must be dimmer.
const MIN_NEIGHBOURS: usize = 4;

/// One detected hot photosite: active-crop coordinates + replacement value
/// (the brightest of the dimmer same-colour neighbours).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HotPixelFix {
    pub x: usize,
    pub y: usize,
    pub value: f32,
}

/// Read-only detection over the active CFA crop with the default (darktable
/// stock) parameters. Returns the fixes in row-major order; empty for
/// non-CFA / non-RGB / degenerate frames.
pub fn detect(frame: &RawLinearFrame) -> Vec<HotPixelFix> {
    detect_with_params(frame, THRESHOLD, STRENGTH)
}

/// Apply previously detected fixes. `set_raw_value` bounds-checks and
/// re-clamps, so a stale fix can never write outside the active crop.
pub fn apply_fixes(frame: &mut RawLinearFrame, fixes: &[HotPixelFix]) {
    for fix in fixes {
        frame.set_raw_value(fix.x, fix.y, fix.value);
    }
}

fn detect_with_params(frame: &RawLinearFrame, threshold: f32, strength: f32) -> Vec<HotPixelFix> {
    // darktable disables the module outright at strength == 0.
    if strength <= 0.0 || frame.cpp() != 1 || frame.width < 5 || frame.height < 5 {
        return Vec::new();
    }
    let Some(cfa) = frame.cfa().filter(|cfa| cfa.is_rgb()) else {
        return Vec::new();
    };
    let multiplier = strength / 2.0;
    let plane = CfaPlane {
        data: frame.data(),
        stride: frame.data_width(),
        crop: frame.crop_offset(),
        width: frame.width,
        height: frame.height,
    };
    if cfa.width <= 2 && cfa.height <= 2 {
        detect_rows(&plane, threshold, multiplier, |x, y| {
            [
                (x as isize - 2, y as isize),
                (x as isize + 2, y as isize),
                (x as isize, y as isize - 2),
                (x as isize, y as isize + 2),
            ]
        })
    } else {
        let Some(offsets) = same_colour_offsets(cfa) else {
            return Vec::new();
        };
        let (pw, ph) = (cfa.width, cfa.height);
        detect_rows(&plane, threshold, multiplier, move |x, y| {
            offsets[y % ph][x % pw]
                .map(|(dx, dy)| (x as isize + dx as isize, y as isize + dy as isize))
        })
    }
}

struct CfaPlane<'a> {
    data: &'a [f32],
    stride: usize,
    crop: (usize, usize),
    width: usize,
    height: usize,
}

impl CfaPlane<'_> {
    #[inline]
    fn at(&self, x: usize, y: usize) -> f32 {
        self.data[(self.crop.1 + y) * self.stride + self.crop.0 + x]
    }
}

/// Row-parallel scan: `neighbours(x, y)` yields the four same-colour sites.
/// The 2-photosite margin mirrors darktable (offsets never exceed ±2).
fn detect_rows(
    plane: &CfaPlane<'_>,
    threshold: f32,
    multiplier: f32,
    neighbours: impl Fn(usize, usize) -> [(isize, isize); 4] + Sync,
) -> Vec<HotPixelFix> {
    (2..plane.height.saturating_sub(2))
        .into_par_iter()
        .flat_map_iter(|y| {
            let neighbours = &neighbours;
            (2..plane.width - 2).filter_map(move |x| {
                let value = plane.at(x, y);
                if value <= threshold {
                    return None;
                }
                let mid = value * multiplier;
                let mut dimmer = 0usize;
                let mut max_dimmer = 0.0f32;
                for (nx, ny) in neighbours(x, y) {
                    let other = plane.at(nx as usize, ny as usize);
                    if mid > other {
                        dimmer += 1;
                        if other > max_dimmer {
                            max_dimmer = other;
                        }
                    }
                }
                if dimmer < MIN_NEIGHBOURS {
                    return None;
                }
                // Cross-colour support distinguishes a tiny scene highlight
                // from an isolated sensor defect without another threshold.
                for dy in -1isize..=1 {
                    for dx in -1isize..=1 {
                        if (dx != 0 || dy != 0)
                            && plane.at((x as isize + dx) as usize, (y as isize + dy) as usize)
                                >= mid
                        {
                            return None;
                        }
                    }
                }
                Some(HotPixelFix {
                    x,
                    y,
                    value: max_dimmer,
                })
            })
        })
        .collect()
}

/// For every cell of the CFA pattern, the four radially-nearest same-colour
/// offsets, found by walking darktable's ordered search ring (all offsets
/// within ±2, nearest first). `None` when some cell cannot find four
/// same-colour sites in the ring (no real RGB CFA does that — defensive).
#[allow(clippy::type_complexity)]
pub(crate) fn same_colour_offsets(cfa: &rawler::CFA) -> Option<Vec<Vec<[(i8, i8); 4]>>> {
    const SEARCH: [(i8, i8); 20] = [
        (-1, 0),
        (1, 0),
        (0, -1),
        (0, 1),
        (-1, -1),
        (-1, 1),
        (1, -1),
        (1, 1),
        (-2, 0),
        (2, 0),
        (0, -2),
        (0, 2),
        (-2, -1),
        (-2, 1),
        (2, -1),
        (2, 1),
        (-1, -2),
        (1, -2),
        (-1, 2),
        (1, 2),
    ];
    let (pw, ph) = (cfa.width, cfa.height);
    let colour = |row: isize, col: isize| -> usize {
        cfa.color_at(
            row.rem_euclid(ph as isize) as usize,
            col.rem_euclid(pw as isize) as usize,
        )
    };
    let mut table = vec![vec![[(0i8, 0i8); 4]; pw]; ph];
    for (j, row) in table.iter_mut().enumerate() {
        for (i, cell) in row.iter_mut().enumerate() {
            let c = colour(j as isize, i as isize);
            let mut found = 0usize;
            for &(dx, dy) in SEARCH.iter() {
                if colour(j as isize + dy as isize, i as isize + dx as isize) == c {
                    cell[found] = (dx, dy);
                    found += 1;
                    if found == 4 {
                        break;
                    }
                }
            }
            if found < 4 {
                return None;
            }
        }
    }
    Some(table)
}

#[cfg(test)]
#[path = "hotpixels_tests.rs"]
mod tests;
