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
// Brush-mask weight map: rasterizes the stroke polylines into a pure 0..1
// per-pixel map, the `range_weight` pattern applied to geometry. Dabs are
// stamped along each stroke's polyline at a fixed fraction of the radius;
// paint dabs accumulate saturating (probabilistic union), eraser dabs
// subtract multiplicatively, and the mask `density` scales the final ceiling.
//
// Dab falloff is a port of darktable `src/develop/masks/brush.c`
// (`_brush_falloff`): a solid core sized by the hard-centre fraction of the
// radius, then a linear falloff to zero at the radius. License: GPL-3.0 →
// AGPL-3.0 compatible (idea/formula ported, not a C copy).
//
// Geometry convention matches `masks::radial_weight_map`: stroke points are
// 0-1 normalized in display orientation, `size` is the XMP `crs:Radius`
// (normalized, not px, despite the field doc) scaled by min(width, height):
// resolution-invariant, so the map scales with the render and `DetailScale`
// stays coherent.
//
// Auto Mask gates each dab by perceptual distance from the frozen pre-mask
// colour under its centre. That retains chromatic edges even when their
// luminance matches, while preserving the same ordered paint/erase fold.

use rayon::prelude::*;
use redlnx_common::{BrushMask, BrushStroke};

use crate::operators::orientation;
use crate::pipeline::LinearImage;

/// Distance between consecutive dab centres, as a fraction of the dab radius.
const DAB_SPACING: f32 = 0.25;
pub(crate) const AUTO_MASK_FULL_DISTANCE: f32 = 0.04;
pub(crate) const AUTO_MASK_ZERO_DISTANCE: f32 = 0.12;

/// Per-pixel selection weight (0..1) for a Brush mask. Pure: no image access,
/// no mutation. An empty, eraser-only or zero-density mask yields all zeros.
pub fn brush_weight_map_oriented(
    width: u32,
    height: u32,
    mask: &BrushMask,
    exif_orientation: Option<u16>,
) -> Vec<f32> {
    let n = (width as usize) * (height as usize);
    let mut map = vec![0.0_f32; n];
    if n == 0 {
        return map;
    }
    for stroke in &mask.strokes {
        stamp_stroke(&mut map, width, height, stroke, exif_orientation);
    }
    let density = (mask.density / 100.0).clamp(0.0, 1.0);
    if density < 1.0 {
        for w in &mut map {
            *w *= density;
        }
    }
    map
}

/// Resolve a brush against the immutable pre-mask source. Auto Mask is a
/// RedLnx-native colour-affinity gate; imported coordinates and stroke order
/// keep their normal brush semantics.
pub fn brush_weight_map_from_source(
    source: &LinearImage,
    mask: &BrushMask,
    exif_orientation: Option<u16>,
) -> Vec<f32> {
    if !mask.auto_mask {
        return brush_weight_map_oriented(source.width, source.height, mask, exif_orientation);
    }
    if source.width == 0 || source.height == 0 || source.pixels.is_empty() {
        return Vec::new();
    }
    let labs: Vec<[f32; 3]> = source
        .pixels
        .par_iter()
        .map(|rgb| crate::oklab::linear_rgb_to_oklab(rgb[0], rgb[1], rgb[2]))
        .collect();
    let mut map = vec![0.0; source.pixel_count()];
    for stroke in &mask.strokes {
        for dab in resolve_dabs(source.width, source.height, stroke, exif_orientation) {
            let rx = (dab[0] + 0.5)
                .floor()
                .clamp(0.0, source.width.saturating_sub(1) as f32) as usize;
            let ry = (dab[1] + 0.5)
                .floor()
                .clamp(0.0, source.height.saturating_sub(1) as f32) as usize;
            stamp_dab_with_affinity(
                &mut map,
                &labs,
                source.width,
                [dab[0], dab[1]],
                dab[2],
                &Dab {
                    radius: dab[3],
                    solid: dab[4],
                    eraser: dab[5] != 0.0,
                },
                labs[ry * source.width as usize + rx],
            );
        }
    }
    let density = (mask.density / 100.0).clamp(0.0, 1.0);
    if density < 1.0 {
        map.par_iter_mut().for_each(|weight| *weight *= density);
    }
    map
}

/// Stamp one stroke's dabs into `map`, in stroke order (paint accumulates,
/// eraser subtracts what earlier strokes painted).
fn stamp_stroke(
    map: &mut [f32],
    width: u32,
    height: u32,
    stroke: &BrushStroke,
    exif_orientation: Option<u16>,
) {
    if stroke.points.is_empty() {
        return;
    }
    for dab in resolve_dabs(width, height, stroke, exif_orientation) {
        stamp_dab(
            map,
            width,
            [dab[0], dab[1]],
            dab[2],
            &Dab {
                radius: dab[3],
                solid: dab[4],
                eraser: dab[5] != 0.0,
            },
        );
    }
}

/// EXIF orientation of a frame that was never rotated. An absent orientation
/// means "already upright" and resolves only here: the CPU weight map and the
/// GPU dab upload both enter through [`resolve_dabs`], so a second default on
/// either side would let them disagree on where a stroke lands.
const UPRIGHT_ORIENTATION: u16 = 1;

pub(crate) fn resolve_dabs(
    width: u32,
    height: u32,
    stroke: &BrushStroke,
    orientation: Option<u16>,
) -> Vec<[f32; 8]> {
    let orientation = orientation.unwrap_or(UPRIGHT_ORIENTATION);
    if stroke.points.is_empty() {
        return Vec::new();
    }
    let radius = (stroke.size * width.min(height) as f32).max(1.0);
    let solid = radius * (stroke.feather / 100.0).clamp(0.0, 1.0);
    // A falloff under a pixel wide aliases; widened to one pixel about the same
    // edge, sampled at pixel centres it is the pixels' area under the edge.
    let edge = (solid + radius) / 2.0;
    let (inner, outer) = if radius - solid < 1.0 {
        (edge - 0.5, edge + 0.5)
    } else {
        (solid, radius)
    };
    dab_centres(
        stroke,
        width as f32,
        height as f32,
        (radius * DAB_SPACING).max(1.0),
        orientation,
    )
    .into_iter()
    .map(|[x, y, p]| {
        [
            x,
            y,
            crate::operators::retouch::brush::flow_alpha(stroke.flow, p),
            outer,
            inner,
            if stroke.eraser { 1.0 } else { 0.0 },
            0.0,
            0.0,
        ]
    })
    .collect()
}

/// Per-stroke dab shape: full weight up to `solid`, linear falloff to zero at
/// `radius` (darktable `_brush_falloff`).
struct Dab {
    radius: f32,
    solid: f32,
    eraser: bool,
}

/// Dab centres along the stroke polyline in pixel coordinates, one every
/// `spacing` px of arc length, pressure lerped between the recorded points.
fn dab_centres(
    stroke: &BrushStroke,
    w: f32,
    h: f32,
    spacing: f32,
    exif_orientation: u16,
) -> Vec<[f32; 3]> {
    let pts: Vec<[f32; 3]> = stroke
        .points
        .iter()
        .map(|p| {
            let (x, y) = orientation::display_to_source_normalized(p.x, p.y, exif_orientation);
            [x * w, y * h, p.pressure.clamp(0.0, 1.0)]
        })
        .collect();
    let mut dabs = vec![pts[0]];
    let mut to_next = spacing;
    for seg in pts.windows(2) {
        let (a, b) = (seg[0], seg[1]);
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let len = (dx * dx + dy * dy).sqrt();
        if len <= f32::EPSILON {
            continue;
        }
        let mut t = to_next;
        while t <= len {
            let f = t / len;
            dabs.push([a[0] + dx * f, a[1] + dy * f, a[2] + (b[2] - a[2]) * f]);
            t += spacing;
        }
        to_next = t - len;
    }
    dabs
}

/// Stamp one dab at `centre`, its profile scaled by `strength`.
fn stamp_dab(map: &mut [f32], width: u32, centre: [f32; 2], strength: f32, dab: &Dab) {
    stamp_dab_impl(map, None, width, centre, strength, dab, [0.0; 3]);
}

fn stamp_dab_with_affinity(
    map: &mut [f32],
    labs: &[[f32; 3]],
    width: u32,
    centre: [f32; 2],
    strength: f32,
    dab: &Dab,
    reference: [f32; 3],
) {
    stamp_dab_impl(map, Some(labs), width, centre, strength, dab, reference);
}

fn stamp_dab_impl(
    map: &mut [f32],
    labs: Option<&[[f32; 3]]>,
    width: u32,
    centre: [f32; 2],
    strength: f32,
    dab: &Dab,
    reference: [f32; 3],
) {
    if strength <= 0.0 {
        return;
    }
    let [cx, cy] = centre;
    let height = map.len() / width as usize;
    let x0 = (cx - dab.radius).floor().max(0.0) as usize;
    let y0 = (cy - dab.radius).floor().max(0.0) as usize;
    let x1 = ((cx + dab.radius).ceil().max(0.0) as usize).min(width.saturating_sub(1) as usize);
    let y1 = ((cy + dab.radius).ceil().max(0.0) as usize).min(height.saturating_sub(1));
    if x0 > x1 || y0 > y1 {
        return;
    }
    for y in y0..=y1 {
        let row = y * width as usize;
        for x in x0..=x1 {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let d = (dx * dx + dy * dy).sqrt();
            let profile = if d <= dab.solid {
                1.0
            } else if d >= dab.radius {
                0.0
            } else {
                1.0 - (d - dab.solid) / (dab.radius - dab.solid)
            };
            let affinity = labs.map_or(1.0, |labs| {
                let lab = labs[row + x];
                let dl = lab[0] - reference[0];
                let da = lab[1] - reference[1];
                let db = lab[2] - reference[2];
                let distance = (dl * dl + da * da + db * db).sqrt();
                let t = ((distance - AUTO_MASK_FULL_DISTANCE)
                    / (AUTO_MASK_ZERO_DISTANCE - AUTO_MASK_FULL_DISTANCE))
                    .clamp(0.0, 1.0);
                1.0 - t * t * (3.0 - 2.0 * t)
            });
            let s = strength * profile * affinity;
            if s <= 0.0 {
                continue;
            }
            let px = &mut map[row + x];
            *px = if dab.eraser {
                *px * (1.0 - s)
            } else {
                *px + s * (1.0 - *px)
            };
        }
    }
}
