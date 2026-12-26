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

use redlnx_common::{BrushPoint, RetouchSpot, TransformSettings};

use crate::operators::detail::DetailScale;
use crate::operators::geometry::transform::{
    display_to_pre_geometry_normalized_oriented_unclamped, final_display_dimensions,
};

const DAB_SPACING: f32 = 0.25;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Dab {
    pub x: f32,
    pub y: f32,
    pub alpha: f32,
    /// Exact pre-geometry pixel -> display-local transform. A unit circle in
    /// this coordinate system is the displayed brush circle, including under
    /// keystone geometry.
    pub pre_to_local: [[f32; 3]; 3],
    bounds: [f32; 4],
}

impl Dab {
    pub(crate) fn normalized_distance(self, x: f32, y: f32) -> f32 {
        let matrix = self.pre_to_local;
        let w = matrix[2][0] * x + matrix[2][1] * y + matrix[2][2];
        if !w.is_finite() || w.abs() < 1.0e-8 {
            return f32::INFINITY;
        }
        let u = (matrix[0][0] * x + matrix[0][1] * y + matrix[0][2]) / w;
        let v = (matrix[1][0] * x + matrix[1][1] * y + matrix[1][2]) / w;
        u.hypot(v)
    }

    pub(crate) fn bounds(self) -> (f32, f32, f32, f32) {
        (
            self.bounds[0],
            self.bounds[1],
            self.bounds[2],
            self.bounds[3],
        )
    }
}

pub(crate) fn resolve_dabs(
    spot: &RetouchSpot,
    width: u32,
    height: u32,
    transform: &TransformSettings,
    scale: DetailScale,
    exif_orientation: Option<u16>,
) -> Vec<Dab> {
    let Some(stroke) = spot.stroke.as_ref() else {
        return Vec::new();
    };
    // Strokes are smoothed once, as they are recorded: every renderer draws the
    // recorded points.
    let points = &stroke.points;
    if points.is_empty() {
        return Vec::new();
    }
    let (display_width, display_height) =
        final_display_dimensions(width, height, transform, scale, exif_orientation);
    let display_radius = (spot.radius * display_width.min(display_height) as f32).max(1.0);
    let spacing = (display_radius * DAB_SPACING).max(1.0);
    let mut display_dabs = vec![points[0].clone()];
    let mut traversed = 0.0_f32;
    let mut next_dab = spacing;
    for segment in points.windows(2) {
        let (start, end) = (&segment[0], &segment[1]);
        let dx = (end.x - start.x) * display_width as f32;
        let dy = (end.y - start.y) * display_height as f32;
        let length = dx.hypot(dy);
        if length <= f32::EPSILON {
            continue;
        }
        let segment_end = traversed + length;
        while next_dab <= segment_end + 1.0e-7 {
            let amount = ((next_dab - traversed) / length).clamp(0.0, 1.0);
            display_dabs.push(BrushPoint {
                x: start.x + (end.x - start.x) * amount,
                y: start.y + (end.y - start.y) * amount,
                pressure: start.pressure + (end.pressure - start.pressure) * amount,
                timestamp: start.timestamp
                    + ((end.timestamp.saturating_sub(start.timestamp)) as f32 * amount) as u64,
            });
            next_dab += spacing;
        }
        traversed = segment_end;
    }
    display_dabs
        .into_iter()
        .filter_map(|point| {
            resolve_dab(
                point.x,
                point.y,
                flow_alpha(stroke.flow, point.pressure),
                spot.radius,
                width,
                height,
                transform,
                scale,
                exif_orientation,
            )
        })
        .collect()
}

pub(crate) fn resolve_target_dab(
    spot: &RetouchSpot,
    width: u32,
    height: u32,
    transform: &TransformSettings,
    scale: DetailScale,
    exif_orientation: Option<u16>,
) -> Option<Dab> {
    resolve_dab(
        spot.center.x,
        spot.center.y,
        1.0,
        spot.radius,
        width,
        height,
        transform,
        scale,
        exif_orientation,
    )
}

#[allow(clippy::too_many_arguments)]
fn resolve_dab(
    x: f32,
    y: f32,
    alpha: f32,
    radius: f32,
    width: u32,
    height: u32,
    transform: &TransformSettings,
    scale: DetailScale,
    exif_orientation: Option<u16>,
) -> Option<Dab> {
    let (display_width, display_height) =
        final_display_dimensions(width, height, transform, scale, exif_orientation);
    let display_min = display_width.min(display_height).max(1) as f32;
    let rx = radius * display_min / display_width.max(1) as f32;
    let ry = radius * display_min / display_height.max(1) as f32;
    let pixel_scale = [
        width.saturating_sub(1) as f32,
        height.saturating_sub(1) as f32,
    ];
    let display_square = [
        (x - rx, y - ry),
        (x + rx, y - ry),
        (x + rx, y + ry),
        (x - rx, y + ry),
    ];
    let mut mapped = [(0.0_f32, 0.0_f32); 4];
    for (out, point) in mapped.iter_mut().zip(display_square) {
        let point = display_to_pre_geometry_normalized_oriented_unclamped(
            point.0,
            point.1,
            width,
            height,
            transform,
            exif_orientation,
        )?;
        *out = (point.0 * pixel_scale[0], point.1 * pixel_scale[1]);
    }
    let local = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
    let local_to_pre = super::source_transform::solve_homography(local, mapped)?;
    let pre_to_local = invert3(local_to_pre)?;
    let center = project(local_to_pre, 0.0, 0.0)?;
    let bounds = mapped.iter().fold(
        [
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        ],
        |mut bounds, &(px, py)| {
            bounds[0] = bounds[0].min(px);
            bounds[1] = bounds[1].min(py);
            bounds[2] = bounds[2].max(px);
            bounds[3] = bounds[3].max(py);
            bounds
        },
    );
    Some(Dab {
        x: center.0,
        y: center.1,
        alpha,
        pre_to_local,
        bounds,
    })
}

fn project(matrix: [[f32; 3]; 3], x: f32, y: f32) -> Option<(f32, f32)> {
    let w = matrix[2][0] * x + matrix[2][1] * y + matrix[2][2];
    if !w.is_finite() || w.abs() < 1.0e-8 {
        return None;
    }
    let px = (matrix[0][0] * x + matrix[0][1] * y + matrix[0][2]) / w;
    let py = (matrix[1][0] * x + matrix[1][1] * y + matrix[1][2]) / w;
    (px.is_finite() && py.is_finite()).then_some((px, py))
}

fn invert3(matrix: [[f32; 3]; 3]) -> Option<[[f32; 3]; 3]> {
    let m = matrix;
    let c00 = m[1][1] * m[2][2] - m[1][2] * m[2][1];
    let c01 = m[1][2] * m[2][0] - m[1][0] * m[2][2];
    let c02 = m[1][0] * m[2][1] - m[1][1] * m[2][0];
    let determinant = m[0][0] * c00 + m[0][1] * c01 + m[0][2] * c02;
    if !determinant.is_finite() || determinant.abs() < 1.0e-10 {
        return None;
    }
    let inv = 1.0 / determinant;
    Some([
        [
            c00 * inv,
            (m[0][2] * m[2][1] - m[0][1] * m[2][2]) * inv,
            (m[0][1] * m[1][2] - m[0][2] * m[1][1]) * inv,
        ],
        [
            c01 * inv,
            (m[0][0] * m[2][2] - m[0][2] * m[2][0]) * inv,
            (m[0][2] * m[1][0] - m[0][0] * m[1][2]) * inv,
        ],
        [
            c02 * inv,
            (m[0][1] * m[2][0] - m[0][0] * m[2][1]) * inv,
            (m[0][0] * m[1][1] - m[0][1] * m[1][0]) * inv,
        ],
    ])
}

/// Half the thickness of what `dabs` cover together, in pixels: the farthest a
/// covered point of `x0..x1` x `y0..y1` lies from an uncovered one. A stroke that
/// goes back and forth covers an area far thicker than its brush.
pub(crate) fn half_thickness(dabs: &[Dab], [x0, y0, x1, y1]: [u32; 4]) -> f32 {
    /// Cells on the long side of the grid it is measured on.
    const CELLS: u32 = 64;
    let step = (x1 - x0).max(y1 - y0).div_ceil(CELLS).max(1) as f32;
    let columns = ((x1 - x0) as f32 / step).ceil() as usize + 2;
    let rows = ((y1 - y0) as f32 / step).ceil() as usize + 2;
    // Distances in cells to an uncovered one, the grid's border always uncovered.
    let mut far = vec![0.0_f32; columns * rows];
    for dab in dabs {
        let (min_x, min_y, max_x, max_y) = dab.bounds();
        let cells = |min: f32, max: f32, start: u32, count: usize| {
            let first = ((min - start as f32) / step).floor().max(0.0) as usize + 1;
            let last = ((max - start as f32) / step).ceil().max(0.0) as usize + 1;
            first..last.min(count - 1)
        };
        for row in cells(min_y, max_y, y0, rows) {
            for column in cells(min_x, max_x, x0, columns) {
                let cell = &mut far[row * columns + column];
                let centre = |index: usize, start: u32| (index as f32 - 0.5) * step + start as f32;
                if *cell == 0.0
                    && dab.normalized_distance(centre(column, x0), centre(row, y0)) < 1.0
                {
                    *cell = f32::INFINITY;
                }
            }
        }
    }
    let near = |far: &mut [f32], at: usize, around: [(usize, f32); 4]| {
        for (other, away) in around {
            far[at] = far[at].min(far[other] + away);
        }
    };
    const DIAGONAL: f32 = std::f32::consts::SQRT_2;
    for row in 1..rows - 1 {
        for column in 1..columns - 1 {
            let at = row * columns + column;
            let above = at - columns;
            near(
                &mut far,
                at,
                [
                    (at - 1, 1.0),
                    (above, 1.0),
                    (above - 1, DIAGONAL),
                    (above + 1, DIAGONAL),
                ],
            );
        }
    }
    for row in (1..rows - 1).rev() {
        for column in (1..columns - 1).rev() {
            let at = row * columns + column;
            let below = at + columns;
            near(
                &mut far,
                at,
                [
                    (at + 1, 1.0),
                    (below, 1.0),
                    (below - 1, DIAGONAL),
                    (below + 1, DIAGONAL),
                ],
            );
        }
    }
    (far.into_iter().fold(0.0, f32::max) * step).max(1.0)
}

/// A dab's alpha for flow (0-100) at `pressure`, for the retouch and the mask
/// brush alike: the dabs over one radius of travel compound to the flow, and
/// full flow paints full coverage at once.
pub(crate) fn flow_alpha(flow: f32, pressure: f32) -> f32 {
    let coverage = (flow / 100.0 * pressure).clamp(0.0, 1.0);
    1.0 - (1.0 - coverage).powf(DAB_SPACING)
}
