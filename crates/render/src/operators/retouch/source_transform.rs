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
// Perspective-clone mapping follows GIMP's perspective-clone pattern
// (gimpperspectiveclone.c, GPL-3.0+, commit 00d79ace26f0cea2c3b4f12cbbcb637383efe392).

use redlnx_common::{RetouchPoint, RetouchSourceMode, RetouchSpot, TransformSettings};

use crate::operators::detail::DetailScale;
use crate::operators::geometry::transform::{
    display_to_pre_geometry_normalized_oriented_unclamped, final_display_dimensions,
};

pub(crate) type Mat3 = [[f32; 3]; 3];

#[derive(Clone, Copy, Debug)]
pub(crate) enum SourceTransform {
    Translation { sx: f32, sy: f32, tx: f32, ty: f32 },
    Perspective { matrix: Mat3, fallback: [f32; 2] },
}

impl SourceTransform {
    pub(crate) fn resolve(
        spot: &RetouchSpot,
        width: u32,
        height: u32,
        settings: &TransformSettings,
        scale: DetailScale,
        exif_orientation: Option<u16>,
    ) -> Option<Self> {
        let target = map_point(spot.center, width, height, settings, exif_orientation)?;
        let source = map_point(spot.source_point, width, height, settings, exif_orientation)?;
        let tx = target.0 * (width - 1) as f32;
        let ty = target.1 * (height - 1) as f32;
        let sx = source.0 * (width - 1) as f32;
        let sy = source.1 * (height - 1) as f32;
        let translation = Self::Translation { sx, sy, tx, ty };
        if spot.source_mode != RetouchSourceMode::Perspective {
            return Some(translation);
        }
        let Some(quad) = spot.source_quad else {
            return Some(translation);
        };
        let (display_width, display_height) =
            final_display_dimensions(width, height, settings, scale, exif_orientation);
        let display_min = display_width.min(display_height).max(1) as f32;
        // This is the UI's normalized target-square construction. Pixel-center
        // sampling still uses width-1 after the square is mapped back.
        let rx = spot.radius * display_min / display_width.max(1) as f32;
        let ry = spot.radius * display_min / display_height.max(1) as f32;
        let target_display = [
            RetouchPoint {
                x: spot.center.x - rx,
                y: spot.center.y - ry,
            },
            RetouchPoint {
                x: spot.center.x + rx,
                y: spot.center.y - ry,
            },
            RetouchPoint {
                x: spot.center.x + rx,
                y: spot.center.y + ry,
            },
            RetouchPoint {
                x: spot.center.x - rx,
                y: spot.center.y + ry,
            },
        ];
        let Some(target) = map_quad(target_display, width, height, settings, exif_orientation)
        else {
            return Some(translation);
        };
        let Some(source) = map_quad(quad, width, height, settings, exif_orientation) else {
            return Some(translation);
        };
        solve_homography(target, source)
            .map(|matrix| Self::Perspective {
                matrix,
                fallback: [sx - tx, sy - ty],
            })
            .or(Some(translation))
    }

    #[inline]
    pub(super) fn sample(self, x: f32, y: f32) -> Option<(f32, f32)> {
        match self {
            Self::Translation { sx, sy, tx, ty } => Some((sx + (x - tx), sy + (y - ty))),
            Self::Perspective {
                matrix: m,
                fallback,
            } => {
                let w = m[2][0] * x + m[2][1] * y + m[2][2];
                if !w.is_finite() || w.abs() < 1.0e-8 {
                    return Some((x + fallback[0], y + fallback[1]));
                }
                let sx = (m[0][0] * x + m[0][1] * y + m[0][2]) / w;
                let sy = (m[1][0] * x + m[1][1] * y + m[1][2]) / w;
                if sx.is_finite() && sy.is_finite() {
                    Some((sx, sy))
                } else {
                    Some((x + fallback[0], y + fallback[1]))
                }
            }
        }
    }

    pub(crate) fn validated_for_bounds(
        self,
        min_x: f32,
        min_y: f32,
        max_x: f32,
        max_y: f32,
    ) -> Self {
        let Self::Perspective { matrix, fallback } = self else {
            return self;
        };
        let mut sign = 0.0_f32;
        for (x, y) in [
            (min_x, min_y),
            (max_x, min_y),
            (max_x, max_y),
            (min_x, max_y),
        ] {
            let w = matrix[2][0] * x + matrix[2][1] * y + matrix[2][2];
            if !w.is_finite() || w.abs() < 1.0e-6 || (sign != 0.0 && w.signum() != sign) {
                return Self::Translation {
                    sx: fallback[0],
                    sy: fallback[1],
                    tx: 0.0,
                    ty: 0.0,
                };
            }
            sign = w.signum();
        }
        self
    }

    pub(crate) fn matrix_or_translation(self) -> Mat3 {
        match self {
            Self::Perspective { matrix, .. } => matrix,
            Self::Translation { sx, sy, tx, ty } => {
                [[1.0, 0.0, sx - tx], [0.0, 1.0, sy - ty], [0.0, 0.0, 1.0]]
            }
        }
    }
}

fn map_point(
    point: RetouchPoint,
    width: u32,
    height: u32,
    settings: &TransformSettings,
    exif_orientation: Option<u16>,
) -> Option<(f32, f32)> {
    display_to_pre_geometry_normalized_oriented_unclamped(
        point.x,
        point.y,
        width,
        height,
        settings,
        exif_orientation,
    )
}

fn map_quad(
    points: [RetouchPoint; 4],
    width: u32,
    height: u32,
    settings: &TransformSettings,
    exif_orientation: Option<u16>,
) -> Option<[(f32, f32); 4]> {
    let mut mapped = [(0.0, 0.0); 4];
    for (out, point) in mapped.iter_mut().zip(points) {
        let (x, y) = display_to_pre_geometry_normalized_oriented_unclamped(
            point.x,
            point.y,
            width,
            height,
            settings,
            exif_orientation,
        )?;
        *out = (
            x * width.saturating_sub(1) as f32,
            y * height.saturating_sub(1) as f32,
        );
    }
    Some(mapped)
}

/// Eight-equation projective solve. Partial pivoting rejects a collapsed or
/// numerically singular quad, which the caller turns into translation.
pub(crate) fn solve_homography(from: [(f32, f32); 4], to: [(f32, f32); 4]) -> Option<Mat3> {
    if !is_strictly_convex(from) || !is_strictly_convex(to) {
        return None;
    }
    let mut a = [[0.0_f64; 9]; 8];
    for (i, ((x, y), (u, v))) in from.into_iter().zip(to).enumerate() {
        let (x, y, u, v) = (x as f64, y as f64, u as f64, v as f64);
        if ![x, y, u, v].into_iter().all(f64::is_finite) {
            return None;
        }
        a[i * 2] = [x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y, u];
        a[i * 2 + 1] = [0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y, v];
    }
    for col in 0..8 {
        let pivot =
            (col..8).max_by(|&lhs, &rhs| a[lhs][col].abs().total_cmp(&a[rhs][col].abs()))?;
        if a[pivot][col].abs() < 1.0e-10 {
            return None;
        }
        a.swap(col, pivot);
        let divisor = a[col][col];
        for value in &mut a[col][col..] {
            *value /= divisor;
        }
        for row in 0..8 {
            if row == col {
                continue;
            }
            let factor = a[row][col];
            let pivot_row = a[col];
            for (value, pivot) in a[row][col..].iter_mut().zip(&pivot_row[col..]) {
                *value -= factor * pivot;
            }
        }
    }
    let h = [
        [a[0][8] as f32, a[1][8] as f32, a[2][8] as f32],
        [a[3][8] as f32, a[4][8] as f32, a[5][8] as f32],
        [a[6][8] as f32, a[7][8] as f32, 1.0],
    ];
    if !h.into_iter().flatten().all(f32::is_finite) {
        return None;
    }
    // A pole crossing the target patch makes an otherwise finite solution
    // explode while an interactive handle is dragged. The projective
    // denominator is linear, so equal non-zero corner signs prove it cannot
    // cross the convex target quad.
    let mut denominator_sign = 0.0_f32;
    for (x, y) in from {
        let w = h[2][0] * x + h[2][1] * y + h[2][2];
        if !w.is_finite() || w.abs() < 1.0e-6 {
            return None;
        }
        if denominator_sign == 0.0 {
            denominator_sign = w.signum();
        } else if w.signum() != denominator_sign {
            return None;
        }
    }
    Some(h)
}

fn is_strictly_convex(points: [(f32, f32); 4]) -> bool {
    let span = points
        .iter()
        .flat_map(|&(x, y)| [x.abs(), y.abs()])
        .fold(1.0_f32, f32::max);
    let tolerance = span * span * 1.0e-6;
    let mut sign = 0.0_f32;
    for index in 0..4 {
        let a = points[index];
        let b = points[(index + 1) % 4];
        let c = points[(index + 2) % 4];
        let cross = (b.0 - a.0) * (c.1 - b.1) - (b.1 - a.1) * (c.0 - b.0);
        if !cross.is_finite() || cross.abs() <= tolerance {
            return false;
        }
        if sign == 0.0 {
            sign = cross.signum();
        } else if cross.signum() != sign {
            return false;
        }
    }
    true
}
