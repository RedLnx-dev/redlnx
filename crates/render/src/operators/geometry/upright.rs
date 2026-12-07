// File - upright.rs - Upright AUTO: dominant-line detection + perspective solve onto the manual sliders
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
// Algorithm: automatic perspective (darktable ashift AUTO). Idea
// ported from darktable src/iop/ashift.c (GPL-3.0-or-later,
// https://github.com/darktable-org/darktable): detect straight line
// segments (dt embeds LSD, Grompone von Gioi et al.; here an LSD-style
// gradient-orientation region growing, same principle, original
// implementation) and classify near-vertical / near-horizontal. No
// darktable code is copied.
// The automatic modes then estimate the vertical vanishing point on the
// calibrated Gauss sphere and correct with a virtual camera rotation at
// the photo's focal length (Lee et al., "Automatic Upright Adjustment of
// Photographs with Robust Camera Calibration", PAMI 2014), so the
// building keeps its aspect. That rotation is written exactly onto the
// manual sliders through `transform::build_homography`, so the user can
// refine it and there is no second warp engine. RedLnx code: AGPL-3.0.
//
// Modes (on the existing `UprightMode` enum):
//   Level     -> roll only (straighten).
//   Vertical  -> roll + pitch: verticals exactly vertical.
//   Full      -> roll + pitch + yaw from the dominant horizontal family.
//   Auto      -> roll + pitch, balanced: abstains (0) unless a coherent
//                vertical family dominates the scene and, when a gravity
//                prior is given, agrees with it; leaves part of a strong
//                convergence.
//   Guided    -> user lines through the slider-space fit below.
//   Off / Manual -> no solve.
//
// X-Trans: detection only reads the frame (gradient sampling -> a few
// scalars); the correction is the transform.rs homography warp.

use rayon::prelude::*;
use redlnx_common::{GuidedLine, PerspectiveSettings, TransformSettings, UprightMode};

use super::transform::{Mat3, build_homography, crop_to_fill_rect, invert3};
use crate::pipeline::LinearImage;

/// Detection working size: the long edge is box-reduced to at most this
/// many pixels. Fixed regardless of preview/export resolution so the
/// solve is consistent across render sizes.
const DETECT_MAX_DIM: usize = 1440;
/// Minimum pixels for a grown region to be considered a segment.
const MIN_REGION_PX: usize = 20;
/// Minimum segment length, as a fraction of the detection long edge.
const MIN_LEN_FRAC: f32 = 0.025;
/// Maximum rms perpendicular spread (px) for a region to count as a
/// straight line and not a blob.
const MAX_PERP_RMS: f32 = 1.4;
/// Half-width of the strip around the seed's line a region may grow in, px.
const STRIP_PX: f32 = 2.0;
/// Gradient-orientation coherence for region growing, in DOUBLED-angle
/// space (orientation is mod 180°): cos(2·Δθ) ≥ cos(45°) ⇔ Δθ ≤ 22.5°.
const ORI_TOL_COS2: f32 = std::f32::consts::FRAC_1_SQRT_2;
/// Classification cones around the axes, degrees.
const V_CONE_DEG: f32 = 25.0;
const H_CONE_DEG: f32 = 20.0;
/// Keep at most this many (strongest) segments per class.
const MAX_SEGS_PER_CLASS: usize = 60;
/// Vertical cone of the detector, degrees: wider than the Guided one, since
/// a wide lens tilted up leans the frame-edge verticals by ~30°.
const DETECT_V_CONE_DEG: f32 = 35.0;
/// Straighten range, degrees (beyond this it is a composition choice, not a
/// level error — same spirit as the engine auto-level cap). The Guided fit
/// searches it; the automatic modes reject a roll outside it.
const ROT_RANGE: f32 = 15.0;
/// Keystone slider search range of the Guided fit (the sliders clamp at ±100).
const KEY_RANGE: f32 = 100.0;

/// Which axis a detected segment should align to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    Vertical,
    Horizontal,
}

/// A detected dominant line, endpoints in the transform's
/// centred-normalised coordinates (image centre (0,0), half-max-dim 1).
#[derive(Debug, Clone, Copy)]
pub struct Segment {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    /// Fit weight (squared detection-space length).
    pub weight: f32,
    pub axis: Axis,
}

/// Solved Upright correction, in MANUAL slider units — apply with
/// [`apply_to_settings`], refine by hand afterwards.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UprightSolution {
    /// Straighten, degrees (`TransformSettings.rotation`).
    pub rotation: f32,
    /// Vertical keystone slider (`perspective.vertical`); a short focal
    /// may need more than the ±100 a hand drag reaches.
    pub vertical: f32,
    /// Horizontal keystone slider (`perspective.horizontal`).
    pub horizontal: f32,
    /// Aspect, scale and offsets of a camera-rotation solve. `None` (Guided)
    /// leaves those sliders as the user set them.
    pub frame: Option<FrameSliders>,
    /// Detected lines the fit used, per class (confidence signal).
    pub vertical_lines: usize,
    pub horizontal_lines: usize,
}

/// The remaining `perspective` sliders a camera rotation needs so the
/// corrected building keeps its true aspect.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameSliders {
    pub aspect: f32,
    pub scale: f32,
    pub offset_x: f32,
    pub offset_y: f32,
}

/// True for the modes this solver owns.
pub fn is_auto_mode(mode: UprightMode) -> bool {
    matches!(
        mode,
        UprightMode::Auto | UprightMode::Level | UprightMode::Vertical | UprightMode::Full
    )
}

/// A settings copy with the solved correction written into the manual
/// sliders. A camera-rotation solve owns every perspective slider (manual
/// `rotate` is reset); Guided writes rotation + keystones only.
pub fn apply_to_settings(settings: &TransformSettings, sol: &UprightSolution) -> TransformSettings {
    let mut out = *settings;
    out.rotation = sol.rotation;
    out.perspective.vertical = sol.vertical;
    out.perspective.horizontal = sol.horizontal;
    if let Some(frame) = sol.frame {
        out.perspective.rotate = 0.0;
        out.perspective.aspect = frame.aspect;
        out.perspective.scale = frame.scale;
        out.perspective.offset_x = frame.offset_x;
        out.perspective.offset_y = frame.offset_y;
    }
    out
}

/// Long side of the copy an automatic Upright is analysed on: the detection
/// plane itself, so a preview tier and an export analyse the same plane.
pub const ANALYSIS_LONG_SIDE: u32 = DETECT_MAX_DIM as u32;

/// What an automatic Upright's answer depends on besides the frame: the mode,
/// the turn and flips of the frame the transform row receives, and the lens
/// rows that straighten its lines first. In-process key, never persisted.
pub fn analysis_key(
    settings: &TransformSettings,
    orientation: Option<u16>,
    lens: &redlnx_common::LensCorrections,
) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    format!(
        "{:?}|{}|{}|{orientation:?}|{lens:?}",
        settings.upright_mode, settings.flip_horizontal, settings.flip_vertical
    )
    .hash(&mut hasher);
    hasher.finish()
}

/// The answer of `settings`' automatic Upright on `frame`: the frame the
/// transform row receives, fitted inside [`ANALYSIS_LONG_SIDE`] and
/// lens-corrected, before `orientation` and the panel flips turn it.
pub fn analyse(
    mut frame: LinearImage,
    orientation: Option<u16>,
    settings: &TransformSettings,
) -> Option<UprightSolution> {
    if let Some(tag) = orientation {
        crate::operators::orientation::apply(&mut frame, tag);
    }
    if settings.flip_horizontal {
        crate::operators::orientation::apply(&mut frame, 2);
    }
    if settings.flip_vertical {
        crate::operators::orientation::apply(&mut frame, 4);
    }
    solve(&frame, settings.upright_mode)
}

/// `settings` with its automatic Upright's answer written in: the solution in
/// the sliders, or the mode `Off` when there is nothing to straighten. Either
/// way the transform resolves from its parameters alone, so it runs on the
/// device and no later stage asks the frame again.
pub fn settle(
    settings: &TransformSettings,
    solution: Option<&UprightSolution>,
) -> TransformSettings {
    let mut settled = solution.map_or(*settings, |solution| apply_to_settings(settings, solution));
    if super::transform::is_identity_homography(&settled) {
        settled.upright_mode = UprightMode::Off;
    }
    settled
}

// ── detection ───────────────────────────────────────────────────────────────

/// Box-reduce to a grayscale detection plane (≤ DETECT_MAX_DIM long
/// edge). Tone: sqrt of linear luma — edge contrast in the shadows
/// matters as much as in the highlights for line finding.
fn detect_plane(image: &LinearImage) -> (Vec<f32>, usize, usize, usize) {
    let w = image.width as usize;
    let h = image.height as usize;
    let k = w.max(h).div_ceil(DETECT_MAX_DIM).max(1);
    let dw = w / k;
    let dh = h / k;
    let mut plane = vec![0.0_f32; dw * dh];
    plane.par_chunks_mut(dw).enumerate().for_each(|(dy, row)| {
        for (dx, out) in row.iter_mut().enumerate() {
            let mut acc = 0.0_f32;
            for yy in 0..k {
                for xx in 0..k {
                    let p = image.pixels[(dy * k + yy) * w + dx * k + xx];
                    acc += crate::color::luma_linear(p);
                }
            }
            *out = (acc / (k * k) as f32).max(0.0).sqrt();
        }
    });
    (plane, dw, dh, k)
}

/// Detect dominant near-vertical / near-horizontal segments.
/// LSD-style: Sobel gradients, threshold on magnitude, region-grow by
/// gradient-orientation coherence, PCA line fit, straightness gate.
pub fn detect_segments(image: &LinearImage) -> Vec<Segment> {
    let w = image.width as usize;
    let h = image.height as usize;
    if w < 32 || h < 32 {
        return Vec::new();
    }
    let (plane, dw, dh, k) = detect_plane(image);
    if dw < 16 || dh < 16 {
        return Vec::new();
    }

    // Sobel, row-parallel.
    let mut gx = vec![0.0_f32; dw * dh];
    let mut gy = vec![0.0_f32; dw * dh];
    let mut mag = vec![0.0_f32; dw * dh];
    gx.par_chunks_mut(dw)
        .zip(gy.par_chunks_mut(dw))
        .zip(mag.par_chunks_mut(dw))
        .enumerate()
        .filter(|(y, _)| *y >= 1 && *y + 1 < dh)
        .for_each(|(y, ((gx, gy), mag))| {
            for x in 1..dw - 1 {
                let i = y * dw + x;
                let p = |dx: isize, dy: isize| plane[(i as isize + dy * dw as isize + dx) as usize];
                let sx =
                    (p(1, -1) + 2.0 * p(1, 0) + p(1, 1)) - (p(-1, -1) + 2.0 * p(-1, 0) + p(-1, 1));
                let sy =
                    (p(-1, 1) + 2.0 * p(0, 1) + p(1, 1)) - (p(-1, -1) + 2.0 * p(0, -1) + p(1, -1));
                gx[x] = sx;
                gy[x] = sy;
                mag[x] = (sx * sx + sy * sy).sqrt();
            }
        });

    // Magnitude threshold: upper quantile with an absolute floor (flat
    // frames must yield no lines, not noise lines).
    let mut mags: Vec<f32> = mag.iter().copied().filter(|&m| m > 0.0).collect();
    if mags.len() < 64 {
        return Vec::new();
    }
    let qi = ((mags.len() as f32 * 0.93) as usize).min(mags.len() - 1);
    let (_, q, _) = mags.select_nth_unstable_by(qi, f32::total_cmp);
    let tau = q.max(0.04);
    let tau_low = tau * 0.25;

    // Seeds: strong pixels, strongest first.
    let mut seeds: Vec<usize> = (0..dw * dh).filter(|&i| mag[i] >= tau).collect();
    seeds.par_sort_unstable_by(|&a, &b| mag[b].total_cmp(&mag[a]));

    let min_len = (dw.max(dh) as f32 * MIN_LEN_FRAC).max(12.0);
    let mut visited = vec![false; dw * dh];
    // (centre, direction, extent, axis) of each straight region, refined
    // only once the strongest per class are known.
    let mut candidates: Vec<(Point, Point, Point, Axis)> = Vec::new();
    let mut region: Vec<usize> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();

    for &seed in &seeds {
        if visited[seed] {
            continue;
        }
        // Grow by orientation coherence (doubled-angle running mean).
        region.clear();
        stack.clear();
        visited[seed] = true;
        stack.push(seed);
        let (seed_x, seed_y) = ((seed % dw) as f32, (seed / dw) as f32);
        let (mut c2, mut s2) = {
            let n = mag[seed].max(1e-12);
            let (c, s) = (gx[seed] / n, gy[seed] / n);
            (c * c - s * s, 2.0 * c * s) // cos2θ, sin2θ
        };
        // Gradient direction of the region, refreshed every 16 pixels.
        let mut across_dir = {
            let n = mag[seed].max(1e-12);
            (gx[seed] / n, gy[seed] / n)
        };
        while let Some(i) = stack.pop() {
            region.push(i);
            let x = i % dw;
            let y = i / dw;
            for (nx, ny) in [
                (x.wrapping_sub(1), y.wrapping_sub(1)),
                (x, y.wrapping_sub(1)),
                (x + 1, y.wrapping_sub(1)),
                (x.wrapping_sub(1), y),
                (x + 1, y),
                (x.wrapping_sub(1), y + 1),
                (x, y + 1),
                (x + 1, y + 1),
            ] {
                if nx >= dw || ny >= dh {
                    continue;
                }
                let j = ny * dw + nx;
                if visited[j] || mag[j] < tau_low {
                    continue;
                }
                let n = mag[j].max(1e-12);
                let (c, s) = (gx[j] / n, gy[j] / n);
                let (jc2, js2) = (c * c - s * s, 2.0 * c * s);
                let norm = (c2 * c2 + s2 * s2).sqrt().max(1e-12);
                if (jc2 * c2 + js2 * s2) / norm < ORI_TOL_COS2 {
                    continue;
                }
                // Stay on the seed's line: dense parallel edges (facade ribs)
                // would otherwise merge into one blob and be discarded.
                let across =
                    (nx as f32 - seed_x) * across_dir.0 + (ny as f32 - seed_y) * across_dir.1;
                if across.abs() > STRIP_PX {
                    continue;
                }
                visited[j] = true;
                // Running (unnormalised) orientation mean.
                c2 += jc2;
                s2 += js2;
                stack.push(j);
                if (region.len() + stack.len()).is_multiple_of(16) {
                    let theta = 0.5 * s2.atan2(c2);
                    across_dir = (theta.cos(), theta.sin());
                }
            }
        }
        if region.len() < MIN_REGION_PX {
            continue;
        }

        // Weighted PCA line fit.
        let mut sw = 0.0_f32;
        let (mut mx, mut my) = (0.0_f32, 0.0_f32);
        for &i in &region {
            let wgt = mag[i];
            sw += wgt;
            mx += wgt * (i % dw) as f32;
            my += wgt * (i / dw) as f32;
        }
        mx /= sw;
        my /= sw;
        let (mut cxx, mut cxy, mut cyy) = (0.0_f32, 0.0_f32, 0.0_f32);
        for &i in &region {
            let wgt = mag[i];
            let dx = (i % dw) as f32 - mx;
            let dy = (i / dw) as f32 - my;
            cxx += wgt * dx * dx;
            cxy += wgt * dx * dy;
            cyy += wgt * dy * dy;
        }
        cxx /= sw;
        cxy /= sw;
        cyy /= sw;
        let tr = cxx + cyy;
        let det = (cxx - cyy) * (cxx - cyy) + 4.0 * cxy * cxy;
        let l1 = 0.5 * (tr + det.sqrt());
        let l2 = 0.5 * (tr - det.sqrt());
        if l2.max(0.0).sqrt() > MAX_PERP_RMS {
            continue; // a blob, not a line
        }
        // Principal direction.
        let (dxv, dyv) = if cxy.abs() > 1e-9 {
            (l1 - cyy, cxy)
        } else if cxx >= cyy {
            (1.0, 0.0)
        } else {
            (0.0, 1.0)
        };
        let dn = (dxv * dxv + dyv * dyv).sqrt().max(1e-12);
        let (ux, uy) = (dxv / dn, dyv / dn);
        // Extent along the principal direction.
        let (mut tmin, mut tmax) = (f32::INFINITY, f32::NEG_INFINITY);
        for &i in &region {
            let t = ((i % dw) as f32 - mx) * ux + ((i / dw) as f32 - my) * uy;
            tmin = tmin.min(t);
            tmax = tmax.max(t);
        }
        let len = tmax - tmin;
        if len < min_len {
            continue;
        }
        if let Some(axis) = classify(ux, uy) {
            candidates.push(((mx, my), (ux, uy), (tmin, tmax), axis));
        }
    }

    // Keep the longest per class, then refine them to sub-pixel.
    let cx = (w as f32 - 1.0) * 0.5;
    let cy = (h as f32 - 1.0) * 0.5;
    let half = cx.max(cy).max(1.0);
    let off = (k as f32 - 1.0) * 0.5;
    let mut out = Vec::new();
    for class in [Axis::Vertical, Axis::Horizontal] {
        let mut kept: Vec<_> = candidates.iter().filter(|c| c.3 == class).collect();
        kept.sort_unstable_by(|a, b| (b.2.1 - b.2.0).total_cmp(&(a.2.1 - a.2.0)));
        kept.truncate(MAX_SEGS_PER_CLASS);
        for &&(centre, dir, extent, _) in &kept {
            let ((mx, my), (ux, uy), (tmin, tmax)) =
                refine_line(&plane, dw, dh, centre, dir, extent).unwrap_or((centre, dir, extent));
            let Some(axis) = classify(ux, uy) else {
                continue;
            };
            // Endpoints back in FULL-RES centred-normalised coords.
            let up = |t: f32| -> (f32, f32) {
                let px = (mx + ux * t) * k as f32 + off;
                let py = (my + uy * t) * k as f32 + off;
                ((px - cx) / half, (py - cy) / half)
            };
            let (x0, y0) = up(tmin);
            let (x1, y1) = up(tmax);
            let len = tmax - tmin;
            out.push(Segment {
                x0,
                y0,
                x1,
                y1,
                // Cubed length, about the inverse variance of a detected line's
                // angle: long structural lines (facades, poles) must dominate
                // short incidental edges (people, foliage) in the fit.
                weight: len * len * len,
                axis,
            });
        }
    }
    out
}

/// Upright class of a line direction, `None` for a diagonal (no evidence).
fn classify(ux: f32, uy: f32) -> Option<Axis> {
    let mut phi = uy.atan2(ux).to_degrees();
    if phi >= 90.0 {
        phi -= 180.0;
    } else if phi < -90.0 {
        phi += 180.0;
    }
    if phi.abs() >= 90.0 - DETECT_V_CONE_DEG {
        Some(Axis::Vertical)
    } else if phi.abs() <= H_CONE_DEG {
        Some(Axis::Horizontal)
    } else {
        None
    }
}

type Point = (f32, f32);

/// Sub-pixel re-fit of a grown region's line: along the line, the edge is
/// located at the centroid of the cross-line derivative peak, and the line is
/// fitted to those points. The region's PCA follows the
/// pixel staircase; the peaks follow the edge. `None` keeps the PCA line.
fn refine_line(
    plane: &[f32],
    dw: usize,
    dh: usize,
    centre: Point,
    dir: Point,
    extent: Point,
) -> Option<(Point, Point, Point)> {
    const REACH: i32 = 10; // quarter-pixel steps each side of the PCA line
    let sample = |x: f32, y: f32| -> Option<f32> {
        if x < 0.0 || y < 0.0 || x > (dw - 1) as f32 || y > (dh - 1) as f32 {
            return None;
        }
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(dw - 1), (y0 + 1).min(dh - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let top = plane[y0 * dw + x0] * (1.0 - fx) + plane[y0 * dw + x1] * fx;
        let bottom = plane[y1 * dw + x0] * (1.0 - fx) + plane[y1 * dw + x1] * fx;
        Some(top * (1.0 - fy) + bottom * fy)
    };
    let normal = (-dir.1, dir.0);
    let mut points: Vec<(f32, f32, f32)> = Vec::new();
    const WIDTH: usize = 2 * REACH as usize + 1;
    let mut t = extent.0 + 2.0;
    while t <= extent.1 - 2.0 {
        let (px, py) = (centre.0 + dir.0 * t, centre.1 + dir.1 * t);
        t += 2.0;
        // Quarter-pixel samples across the line; the derivative at offset s
        // is sample(s + 0.5) - sample(s - 0.5), two quarter steps each way.
        let mut across = [0.0_f32; WIDTH + 4];
        let mut inside = true;
        for (i, value) in across.iter_mut().enumerate() {
            let o = (i as i32 - REACH - 2) as f32 * 0.25;
            match sample(px + normal.0 * o, py + normal.1 * o) {
                Some(v) => *value = v,
                None => {
                    inside = false;
                    break;
                }
            }
        }
        if !inside {
            continue;
        }
        let profile: [f32; WIDTH] = std::array::from_fn(|i| (across[i + 4] - across[i]).abs());
        let (peak, &value) = profile
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))?;
        if peak == 0 || peak == profile.len() - 1 || value <= 1e-6 {
            continue;
        }
        // Centroid of the peak above half its height: a parabola through
        // bilinear samples locks onto pixel centres.
        let (mut lo, mut hi) = (peak, peak);
        while lo > 0 && profile[lo - 1] >= 0.5 * value {
            lo -= 1;
        }
        while hi + 1 < profile.len() && profile[hi + 1] >= 0.5 * value {
            hi += 1;
        }
        if lo == 0 || hi == profile.len() - 1 {
            continue;
        }
        let (mut moment, mut mass) = (0.0_f32, 0.0_f32);
        for (i, &d) in profile.iter().enumerate().take(hi + 1).skip(lo) {
            let weight = d - 0.5 * value;
            moment += weight * (i as i32 - REACH) as f32;
            mass += weight;
        }
        let s = moment / mass.max(1e-12) * 0.25;
        points.push((px + normal.0 * s, py + normal.1 * s, value));
    }
    let fit = |points: &[(f32, f32, f32)]| -> Option<(Point, Point)> {
        let sw: f32 = points.iter().map(|p| p.2).sum();
        if points.len() < 8 || sw <= 0.0 {
            return None;
        }
        let mx = points.iter().map(|p| p.2 * p.0).sum::<f32>() / sw;
        let my = points.iter().map(|p| p.2 * p.1).sum::<f32>() / sw;
        let (mut cxx, mut cxy, mut cyy) = (0.0_f32, 0.0_f32, 0.0_f32);
        for &(x, y, w) in points {
            cxx += w * (x - mx) * (x - mx);
            cxy += w * (x - mx) * (y - my);
            cyy += w * (y - my) * (y - my);
        }
        let angle = 0.5 * (2.0 * cxy).atan2(cxx - cyy);
        let (mut ux, mut uy) = (angle.cos(), angle.sin());
        if ux * dir.0 + uy * dir.1 < 0.0 {
            (ux, uy) = (-ux, -uy);
        }
        Some(((mx, my), (ux, uy)))
    };
    let (mut c, mut u) = fit(&points)?;
    // One rejection pass: texture beside the edge can win a few profiles.
    let kept: Vec<(f32, f32, f32)> = points
        .iter()
        .copied()
        .filter(|&(x, y, _)| ((x - c.0) * -u.1 + (y - c.1) * u.0).abs() <= 0.75)
        .collect();
    if kept.len() * 2 >= points.len() {
        (c, u) = fit(&kept)?;
    }
    let along = |t: f32| {
        let (x, y) = (centre.0 + dir.0 * t, centre.1 + dir.1 * t);
        (x - c.0) * u.0 + (y - c.1) * u.1
    };
    Some((c, u, (along(extent.0), along(extent.1))))
}

// ── solve ───────────────────────────────────────────────────────────────────

#[inline]
fn map_point(m: &Mat3, x: f32, y: f32) -> Option<(f32, f32)> {
    let den = m[2][0] * x + m[2][1] * y + m[2][2];
    if den <= 1e-6 {
        return None; // behind / on the horizon line
    }
    Some((
        (m[0][0] * x + m[0][1] * y + m[0][2]) / den,
        (m[1][0] * x + m[1][1] * y + m[1][2]) / den,
    ))
}

/// Angular deviation (degrees) of the TRANSFORMED segment from its
/// target axis; `None` when the candidate homography folds it over the
/// horizon (hard-reject those candidates).
fn deviation(m: &Mat3, s: &Segment) -> Option<f32> {
    let (ax, ay) = map_point(m, s.x0, s.y0)?;
    let (bx, by) = map_point(m, s.x1, s.y1)?;
    let (dx, dy) = (bx - ax, by - ay);
    let mut d = match s.axis {
        Axis::Vertical => dx.atan2(dy).to_degrees(),
        Axis::Horizontal => dy.atan2(dx).to_degrees(),
    };
    if d > 90.0 {
        d -= 180.0;
    } else if d < -90.0 {
        d += 180.0;
    }
    Some(d)
}

/// Candidate parameter vector, in slider units.
#[derive(Clone, Copy)]
struct Params {
    rotation: f32,
    vertical: f32,
    horizontal: f32,
}

/// The candidate sliders as actuator input.
fn settings_from(p: &Params) -> TransformSettings {
    TransformSettings {
        rotation: p.rotation,
        perspective: PerspectiveSettings {
            vertical: p.vertical,
            horizontal: p.horizontal,
            ..Default::default()
        },
        ..Default::default()
    }
}

fn cost(p: &Params, segs: &[Segment]) -> f32 {
    let m = build_homography(&settings_from(p));
    let mut acc = 0.0_f32;
    let mut wsum = 0.0_f32;
    for s in segs {
        match deviation(&m, s) {
            Some(d) => {
                acc += s.weight * d * d;
                wsum += s.weight;
            }
            None => return f32::INFINITY,
        }
    }
    if wsum <= 0.0 {
        return f32::INFINITY;
    }
    // Weighted mean squared deviation (deg²) + a small pull toward the
    // minimal correction (tie-break; ~0.25 deg² at slider 50).
    acc / wsum + 1e-4 * (p.vertical * p.vertical + p.horizontal * p.horizontal)
}

/// 1-D minimisation: coarse scan then golden-section refinement around
/// the best coarse cell. Deterministic.
fn minimise_1d(f: impl Fn(f32) -> f32, lo: f32, hi: f32) -> f32 {
    const SCAN: usize = 33;
    let mut best_x = lo;
    let mut best_c = f32::INFINITY;
    for i in 0..SCAN {
        let x = lo + (hi - lo) * i as f32 / (SCAN - 1) as f32;
        let c = f(x);
        if c < best_c {
            best_c = c;
            best_x = x;
        }
    }
    let step = (hi - lo) / (SCAN - 1) as f32;
    let (mut a, mut b) = ((best_x - step).max(lo), (best_x + step).min(hi));
    const PHI: f32 = 0.618_034;
    let (mut x1, mut x2) = (b - PHI * (b - a), a + PHI * (b - a));
    let (mut f1, mut f2) = (f(x1), f(x2));
    for _ in 0..40 {
        if f1 <= f2 {
            b = x2;
            x2 = x1;
            f2 = f1;
            x1 = b - PHI * (b - a);
            f1 = f(x1);
        } else {
            a = x1;
            x1 = x2;
            f1 = f2;
            x2 = a + PHI * (b - a);
            f2 = f(x2);
        }
    }
    0.5 * (a + b)
}

/// Cyclic coordinate descent over the active sliders.
fn descend(segs: &[Segment], solve_v: bool, solve_h: bool) -> Params {
    let mut p = Params {
        rotation: 0.0,
        vertical: 0.0,
        horizontal: 0.0,
    };
    for _ in 0..4 {
        p.rotation = minimise_1d(
            |r| cost(&Params { rotation: r, ..p }, segs),
            -ROT_RANGE,
            ROT_RANGE,
        );
        if solve_v {
            p.vertical = minimise_1d(
                |v| cost(&Params { vertical: v, ..p }, segs),
                -KEY_RANGE,
                KEY_RANGE,
            );
        }
        if solve_h {
            p.horizontal = minimise_1d(
                |hh| {
                    cost(
                        &Params {
                            horizontal: hh,
                            ..p
                        },
                        segs,
                    )
                },
                -KEY_RANGE,
                KEY_RANGE,
            );
        }
    }
    p
}

/// Solve the Upright correction for `mode` on `image` from its lines alone
/// (no focal, no gravity prior: the render-time path). `None` when the mode
/// is not an auto mode, the evidence is missing, or Auto abstains.
/// Deterministic; runs on a fixed ≤`DETECT_MAX_DIM` detection plane so
/// preview and export solve alike.
pub fn solve(image: &LinearImage, mode: UprightMode) -> Option<UprightSolution> {
    if !is_auto_mode(mode) {
        return None;
    }
    decide(&analyze(image, &AutoOptions::default()), mode, true).solution
}

/// Solve from user-drawn normalised guide lines without persisting the gesture.
pub fn solve_with_segments(
    image_dims: (u32, u32),
    lines: &[GuidedLine],
    mode: UprightMode,
) -> Option<UprightSolution> {
    if mode != UprightMode::Guided || image_dims.0 < 2 || image_dims.1 < 2 {
        return None;
    }
    let segments: Vec<Segment> = lines
        .iter()
        .filter_map(|line| segment_from_guided(image_dims, line))
        .collect();
    solve_guided(segments)
}

fn segment_from_guided(image_dims: (u32, u32), line: &GuidedLine) -> Option<Segment> {
    let values = [line.x1, line.y1, line.x2, line.y2];
    if values
        .iter()
        .any(|value| !value.is_finite() || !(0.0..=1.0).contains(value))
    {
        return None;
    }
    let w = image_dims.0 as f32;
    let h = image_dims.1 as f32;
    let dx = (line.x2 - line.x1) * (w - 1.0);
    let dy = (line.y2 - line.y1) * (h - 1.0);
    let weight = dx * dx + dy * dy;
    if weight < 4.0 {
        return None;
    }
    let mut phi = dy.atan2(dx).to_degrees();
    if phi >= 90.0 {
        phi -= 180.0;
    } else if phi < -90.0 {
        phi += 180.0;
    }
    let axis = if phi.abs() >= 90.0 - V_CONE_DEG {
        Axis::Vertical
    } else if phi.abs() <= H_CONE_DEG {
        Axis::Horizontal
    } else {
        return None;
    };
    let cx = (w - 1.0) * 0.5;
    let cy = (h - 1.0) * 0.5;
    let half = cx.max(cy).max(1.0);
    let map = |x: f32, y: f32| (((x * (w - 1.0)) - cx) / half, ((y * (h - 1.0)) - cy) / half);
    let (x0, y0) = map(line.x1, line.y1);
    let (x1, y1) = map(line.x2, line.y2);
    Some(Segment {
        x0,
        y0,
        x1,
        y1,
        weight,
        axis,
    })
}

/// Guided: slider-space fit over the user's lines.
fn solve_guided(fit_segs: Vec<Segment>) -> Option<UprightSolution> {
    let n_v = fit_segs.iter().filter(|s| s.axis == Axis::Vertical).count();
    let n_h = fit_segs
        .iter()
        .filter(|s| s.axis == Axis::Horizontal)
        .count();
    let (solve_v, solve_h) = (n_v >= 2, n_h >= 2);
    if !solve_v && n_v + n_h < 2 {
        return None;
    }

    let first = descend(&fit_segs, solve_v, solve_h);

    // One robust re-fit: drop outlier lines (structural diagonals that
    // survived the cones), keep if enough evidence remains.
    let m = build_homography(&settings_from(&first));
    let mut residuals: Vec<f32> = fit_segs
        .iter()
        .map(|s| deviation(&m, s).map_or(f32::INFINITY, f32::abs))
        .collect();
    let mut sorted = residuals.clone();
    sorted.sort_unstable_by(|a, b| a.partial_cmp(b).unwrap());
    let med = sorted[sorted.len() / 2];
    let cut = (3.0 * med).max(2.0);
    let inliers: Vec<Segment> = fit_segs
        .iter()
        .zip(residuals.drain(..))
        .filter(|(_, r)| *r <= cut)
        .map(|(s, _)| *s)
        .collect();
    let p = if inliers.len() >= 2 && inliers.len() * 10 >= fit_segs.len() * 6 {
        descend(&inliers, solve_v, solve_h)
    } else {
        first
    };

    // Zero-snap noise-level corrections.
    let snap = |v: f32, eps: f32| if v.abs() < eps { 0.0 } else { v };
    Some(UprightSolution {
        rotation: snap(p.rotation, 0.05),
        vertical: snap(p.vertical, 0.5),
        horizontal: snap(p.horizontal, 0.5),
        frame: None,
        vertical_lines: n_v,
        horizontal_lines: n_h,
    })
}

// ── automatic modes: camera-rotation solve ──────────────────────────────────

/// 35 mm-equivalent focal assumed when the photo carries none. Only the
/// corrected aspect depends on it: the vanishing point, and so the
/// straightness of the lines, does not.
const DEFAULT_FOCAL_35MM: f64 = 35.0;
/// A segment joins the vertical family the gravity prior predicts when it
/// points within this angle of the prior's vertical at its midpoint.
const PRIOR_GATE_DEG: f64 = 6.0;
/// Angle noise of a detected line LINE_NOISE_LEN detection pixels long,
/// degrees; it scales as len^-1.5 (measured on York Urban frames rotated by
/// a known angle: 0.14° at 85 px, 0.02° at 200 px).
const LINE_NOISE_DEG: f64 = 0.1;
const LINE_NOISE_LEN: f64 = 100.0;
/// Cauchy scale of the robust line fits, degrees.
const ROBUST_DEG: f64 = 0.5;
/// A line is an inlier of its family within this angle, degrees.
const INLIER_DEG: f64 = 1.0;
/// Full: a yaw beyond this is not a facade seen at an angle, degrees.
const YAW_LIMIT_DEG: f64 = 25.0;
/// Pitch beyond this is not a converging-verticals photo, degrees.
const PITCH_LIMIT_DEG: f64 = 60.0;
/// Auto: minimum inlier lines of a coherent vertical family.
const AUTO_MIN_VERTICALS: usize = 3;
/// Auto: share of the family weight its inliers must carry.
const AUTO_MIN_INLIER_WEIGHT: f64 = 0.6;
/// Auto: minimum summed length of the family's inliers, in long edges, and
/// maximum scatter of those inliers around their vanishing point, degrees.
/// On the do-not-rotate set the people photos whose family is otherwise
/// coherent stay below 2.6 or, like a door beside a tilted mirror, scatter
/// by 0.44°; street architecture shot level starts at 3.6.
const AUTO_MIN_SUPPORT: f64 = 3.5;
const AUTO_MAX_RMS_DEG: f64 = 0.4;
/// Auto: a strong, well measured convergence (pitch at least this, settled
/// as AUTO_MAX_EDGE_TILT_DEG asks) marks an architecture photo shot upward;
/// its family then needs only this much support. People photos on the
/// do-not-rotate set have small or uncertain pitch.
const AUTO_CONVERGING_PITCH_DEG: f64 = 10.0;
const AUTO_CONVERGING_SUPPORT: f64 = 1.5;
/// Auto: maximum standard error of the roll the lines imply, degrees.
const AUTO_MAX_SIGMA_ROLL_DEG: f64 = 0.1;
/// Auto: the pitch is corrected only when its standard error tilts the
/// verticals at the frame's side edges by at most this, degrees (the tilt
/// scales with the edge's distance over the focal: a long lens tolerates a
/// larger pitch error); otherwise Auto straightens the roll alone. On York
/// Urban frames it equals a 0.3° pitch error.
const AUTO_MAX_EDGE_TILT_DEG: f64 = 0.15;
/// Auto: lines and gravity prior agree within these roll and pitch gaps,
/// degrees (GeoCalib roll errs 0.6° median, its pitch 0.9-1.9°).
const AUTO_AGREE_ROLL_DEG: f64 = 1.5;
const AUTO_AGREE_PITCH_DEG: f64 = 3.0;
/// Auto without lines: the prior alone is trusted from this mean field
/// confidence up. The do-not-rotate set peaks at 0.072, where GeoCalib alone
/// still tilts 55 of 58 straight photos by more than 0.3°.
const AUTO_PRIOR_ONLY_CONFIDENCE: f32 = 0.1;
/// Auto and Full keep at least this share of the frame after crop-to-fill:
/// a stronger convergence is corrected only in part and Full drops a yaw
/// that crops more (Vertical corrects fully); Auto leaves a roll that alone
/// crops more to the user.
const MIN_AREA: f64 = 0.7;
/// Vertical and Full: the vertical family sets the pitch only with at least
/// this support (long edges) and within this pitch gap from the gravity
/// prior, degrees; otherwise they straighten the level alone. Grass blades
/// and a fisheye's curves stay below 0.15, a telephoto railing whose pitch
/// GeoCalib contradicts by 40° above the gap.
const VERTICAL_MIN_SUPPORT: f64 = 0.5;
const VERTICAL_VETO_PITCH_DEG: f64 = 10.0;
/// Level: vertical and horizontal families further apart than this,
/// degrees, are arbitrated by the gravity prior.
const LEVEL_DISAGREE_DEG: f64 = 1.0;
/// Corrections below these are noise: Auto reports the photo straight.
const STRAIGHT_ROLL_DEG: f64 = 0.02;
const STRAIGHT_PITCH_DEG: f64 = 0.02;

type Vec3 = [f64; 3];
type Mat3d = [[f64; 3]; 3];

fn dot3(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross3(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize3(a: Vec3) -> Option<Vec3> {
    let n = dot3(a, a).sqrt();
    (n.is_finite() && n > 1e-12).then(|| [a[0] / n, a[1] / n, a[2] / n])
}

fn mul3(a: &Mat3d, b: &Mat3d) -> Mat3d {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}

fn apply3(m: &Mat3d, v: Vec3) -> Vec3 {
    std::array::from_fn(|i| dot3(m[i], v))
}

fn rot_x(a: f64) -> Mat3d {
    let (s, c) = a.sin_cos();
    [[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]]
}

fn rot_y(a: f64) -> Mat3d {
    let (s, c) = a.sin_cos();
    [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]]
}

fn rot_z(a: f64) -> Mat3d {
    let (s, c) = a.sin_cos();
    [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]]
}

/// Fold an angle between two undirected lines into (-90°, 90°], radians.
fn fold(a: f64) -> f64 {
    let half = std::f64::consts::FRAC_PI_2;
    if a > half {
        a - std::f64::consts::PI
    } else if a <= -half {
        a + std::f64::consts::PI
    } else {
        a
    }
}

/// Focal length in this module's normalised units (pixels per half long
/// edge) from a 35 mm-equivalent focal, measured on the diagonal.
pub fn focal_from_35mm(focal_35mm: f64, width: u32, height: u32) -> Option<f32> {
    let (w, h) = (f64::from(width), f64::from(height));
    if !focal_35mm.is_finite() || focal_35mm <= 0.0 || w < 2.0 || h < 2.0 {
        return None;
    }
    let pixels = focal_35mm * w.hypot(h) / 36.0_f64.hypot(24.0);
    Some((pixels / ((w.max(h) - 1.0) * 0.5)) as f32)
}

/// Camera gravity from a learned estimator (GeoCalib), in this module's
/// camera frame: x right, y down, z forward, `up` toward the sky. `focal`
/// is the estimator's focal in normalised units, `confidence` its mean
/// field confidence.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GravityPrior {
    pub up: [f32; 3],
    pub focal: f32,
    pub confidence: f32,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct AutoOptions {
    /// Photo focal in normalised units ([`focal_from_35mm`]).
    pub focal: Option<f32>,
    pub gravity: Option<GravityPrior>,
}

/// The source that produced an applied correction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    Lines,
    LinesAndModel,
    Model,
}

/// Why Auto left the photo as shot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Abstention {
    /// Nothing to measure: no line family and no trusted prior.
    NoEvidence,
    /// Lines exist but do not form a coherent family.
    Incoherent,
    /// The lines ask for a roll or pitch beyond a plausible level error.
    AtLimit,
    /// Lines and gravity prior disagree.
    Disagree,
    /// The measured correction is below noise.
    Straight,
}

/// The camera rotation behind a solution, degrees, for reports.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Correction {
    pub roll: f32,
    pub pitch: f32,
    pub yaw: f32,
    /// Share of the measured pitch applied (Auto balancing).
    pub pitch_fraction: f32,
    /// Largest corner gap between the slider homography and the exact
    /// camera rotation, in normalised units (0 when representable).
    pub slider_residual: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UprightDecision {
    pub solution: Option<UprightSolution>,
    pub engine: Option<Engine>,
    pub abstention: Option<Abstention>,
    pub correction: Option<Correction>,
}

/// Vertical vanishing direction fitted to a line family.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VerticalFit {
    /// Camera ray of the vertical vanishing point, unit, pointing up.
    pub up: [f64; 3],
    pub lines: usize,
    pub inliers: usize,
    /// Share of the family weight carried by the inliers.
    pub inlier_weight: f64,
    /// Weighted rms angle of the inliers to the vanishing point, degrees.
    pub rms_deg: f64,
    /// Summed inlier length in long edges: how much of the scene the
    /// family spans.
    pub support: f64,
    /// Standard errors of the roll and pitch `up` implies, degrees.
    pub sigma_roll_deg: f64,
    pub sigma_pitch_deg: f64,
}

/// Dominant level of the near-horizontal lines.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HorizonFit {
    /// Weighted angle of the family, degrees (y down).
    pub angle_deg: f64,
    pub lines: usize,
    pub inliers: usize,
    pub inlier_weight: f64,
    pub rms_deg: f64,
}

/// Everything the automatic modes decide from: detected once per photo.
#[derive(Debug, Clone)]
pub struct UprightAnalysis {
    pub width: u32,
    pub height: u32,
    /// Focal used by the camera model, normalised units.
    pub focal: f64,
    pub gravity: Option<GravityPrior>,
    pub segments: Vec<Segment>,
    pub vertical: Option<VerticalFit>,
    pub horizon: Option<HorizonFit>,
    /// Roll and pitch gaps between the vertical family and the prior, degrees.
    pub agreement_deg: Option<(f64, f64)>,
}

impl UprightAnalysis {
    fn extent(&self) -> (f64, f64) {
        let half = ((f64::from(self.width.max(self.height)) - 1.0) * 0.5).max(1.0);
        (
            (f64::from(self.width) - 1.0) * 0.5 / half,
            (f64::from(self.height) - 1.0) * 0.5 / half,
        )
    }
}

/// Image point (normalised homogeneous) of a camera ray at `focal`.
fn project(ray: Vec3, focal: f64) -> Vec3 {
    [focal * ray[0], focal * ray[1], ray[2]]
}

/// Signed angle (radians) between a segment and the line from its midpoint
/// to the image point `vp`.
fn vp_residual(s: &Segment, vp: Vec3) -> f64 {
    let (x0, y0, x1, y1) = (
        f64::from(s.x0),
        f64::from(s.y0),
        f64::from(s.x1),
        f64::from(s.y1),
    );
    let (mx, my) = ((x0 + x1) * 0.5, (y0 + y1) * 0.5);
    let (ux, uy) = (x1 - x0, y1 - y0);
    let (ex, ey) = (vp[0] - mx * vp[2], vp[1] - my * vp[2]);
    if ex.hypot(ey) < 1e-12 {
        return 0.0;
    }
    fold((ux * ey - uy * ex).atan2(ux * ex + uy * ey))
}

/// Smallest-eigenvalue eigenvector of a symmetric 3×3 (cyclic Jacobi).
fn smallest_eigenvector(m: Mat3d) -> Option<Vec3> {
    let mut a = m;
    let mut v: Mat3d = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..32 {
        let off = a[0][1].abs() + a[0][2].abs() + a[1][2].abs();
        if off < 1e-15 {
            break;
        }
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            if a[p][q].abs() < 1e-18 {
                continue;
            }
            let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
            let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
            let t = if theta == 0.0 { 1.0 } else { t };
            let c = 1.0 / (t * t + 1.0).sqrt();
            let s = t * c;
            let mut rot: Mat3d = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
            rot[p][p] = c;
            rot[q][q] = c;
            rot[p][q] = s;
            rot[q][p] = -s;
            let rt: Mat3d = std::array::from_fn(|i| std::array::from_fn(|j| rot[j][i]));
            a = mul3(&mul3(&rt, &a), &rot);
            v = mul3(&v, &rot);
        }
    }
    let k = (0..3).min_by(|&i, &j| a[i][i].total_cmp(&a[j][j]))?;
    normalize3([v[0][k], v[1][k], v[2][k]])
}

/// Tangent basis of the unit sphere at `d`.
fn tangent_basis(d: Vec3) -> (Vec3, Vec3) {
    let helper = if d[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 0.0, 1.0]
    };
    let t1 = normalize3(cross3(d, helper)).unwrap_or([0.0, 0.0, 1.0]);
    (t1, cross3(d, t1))
}

/// Robust vertical vanishing direction of `family` at `focal`.
fn fit_vertical(family: &[Segment], focal: f64) -> Option<VerticalFit> {
    if family.len() < 2 {
        return None;
    }
    // Linear start: the direction closest to every line's great circle.
    let mut scatter = [[0.0; 3]; 3];
    for s in family {
        let a = [f64::from(s.x0) / focal, f64::from(s.y0) / focal, 1.0];
        let b = [f64::from(s.x1) / focal, f64::from(s.y1) / focal, 1.0];
        let Some(n) = normalize3(cross3(a, b)) else {
            continue;
        };
        for (row, &ni) in scatter.iter_mut().zip(&n) {
            for (cell, &nj) in row.iter_mut().zip(&n) {
                *cell += f64::from(s.weight) * ni * nj;
            }
        }
    }
    let mut up = smallest_eigenvector(scatter)?;
    let orient = |d: Vec3| if d[1] > 0.0 { d.map(|v| -v) } else { d };
    up = orient(up);

    // IRLS Gauss-Newton on the image-angle residuals, Cauchy weights.
    let scale = ROBUST_DEG.to_radians();
    let residuals = |d: Vec3| -> Vec<f64> {
        let vp = project(d, focal);
        family.iter().map(|s| vp_residual(s, vp)).collect()
    };
    let mut normal = [[0.0; 2]; 2];
    for _ in 0..20 {
        let r = residuals(up);
        let (t1, t2) = tangent_basis(up);
        let eps = 1e-7;
        let r1 = residuals(normalize3(std::array::from_fn(|i| up[i] + eps * t1[i]))?);
        let r2 = residuals(normalize3(std::array::from_fn(|i| up[i] + eps * t2[i]))?);
        let (mut a, mut g) = ([[0.0; 2]; 2], [0.0; 2]);
        for (((s, &ri), &r1i), &r2i) in family.iter().zip(&r).zip(&r1).zip(&r2) {
            let w = f64::from(s.weight) / (1.0 + (ri / scale).powi(2));
            let (j1, j2) = (fold(r1i - ri) / eps, fold(r2i - ri) / eps);
            g[0] += w * j1 * ri;
            g[1] += w * j2 * ri;
            a[0][0] += w * j1 * j1;
            a[0][1] += w * j1 * j2;
            a[1][0] += w * j2 * j1;
            a[1][1] += w * j2 * j2;
        }
        normal = a;
        let det = a[0][0] * a[1][1] - a[0][1] * a[1][0];
        if !det.is_finite() || det.abs() < 1e-30 {
            return None;
        }
        let d1 = -(a[1][1] * g[0] - a[0][1] * g[1]) / det;
        let d2 = -(a[0][0] * g[1] - a[1][0] * g[0]) / det;
        up = orient(normalize3(std::array::from_fn(|i| {
            up[i] + d1 * t1[i] + d2 * t2[i]
        }))?);
        if d1.hypot(d2) < 1e-12 {
            break;
        }
    }

    let r = residuals(up);
    let total: f64 = family.iter().map(|s| f64::from(s.weight)).sum();
    let (mut inliers, mut w_in, mut sq, mut length) = (0, 0.0, 0.0, 0.0);
    for (s, &ri) in family.iter().zip(&r) {
        if ri.abs().to_degrees() <= INLIER_DEG {
            inliers += 1;
            w_in += f64::from(s.weight);
            sq += f64::from(s.weight) * ri * ri;
            length += f64::from(s.x1 - s.x0).hypot(f64::from(s.y1 - s.y0));
        }
    }
    let rms = if w_in > 0.0 { (sq / w_in).sqrt() } else { 0.0 };
    // Covariance from the measured line noise (weights are len³, the inverse
    // angle variance up to LINE_NOISE), inflated when the lines scatter more
    // than that noise: two lines meeting exactly are not certainty.
    let unit = LINE_NOISE_DEG.to_radians().powi(2) * LINE_NOISE_LEN.powi(3);
    let chi2 = sq / unit / (inliers.max(3) - 2) as f64;
    let n: [[f64; 2]; 2] = normal.map(|row| row.map(|v| v / unit));
    let det = n[0][0] * n[1][1] - n[0][1] * n[1][0];
    let (sigma_roll, sigma_pitch) = if det > 0.0 {
        let scale = chi2.max(1.0) / det;
        let cov = [
            [n[1][1] * scale, -n[0][1] * scale],
            [-n[1][0] * scale, n[0][0] * scale],
        ];
        // Propagate the tangent-plane covariance to (roll, pitch).
        let (t1, t2) = tangent_basis(up);
        let (roll, pitch) = roll_pitch(up);
        let eps = 1e-7;
        let column = |t: Vec3| -> Option<(f64, f64)> {
            let (r, p) = roll_pitch(normalize3(std::array::from_fn(|i| up[i] + eps * t[i]))?);
            Some(((r - roll) / eps, (p - pitch) / eps))
        };
        match (column(t1), column(t2)) {
            (Some(a), Some(b)) => {
                let variance = |x: f64, y: f64| {
                    x * x * cov[0][0] + (x * y) * (cov[0][1] + cov[1][0]) + y * y * cov[1][1]
                };
                (variance(a.0, b.0).sqrt(), variance(a.1, b.1).sqrt())
            }
            _ => (f64::INFINITY, f64::INFINITY),
        }
    } else {
        (f64::INFINITY, f64::INFINITY)
    };
    Some(VerticalFit {
        up,
        lines: family.len(),
        inliers,
        inlier_weight: if total > 0.0 { w_in / total } else { 0.0 },
        rms_deg: rms.to_degrees(),
        support: length * 0.5,
        sigma_roll_deg: sigma_roll.to_degrees(),
        sigma_pitch_deg: sigma_pitch.to_degrees(),
    })
}

/// Robust level of the near-horizontal lines.
fn fit_horizon(family: &[Segment]) -> Option<HorizonFit> {
    if family.len() < 2 {
        return None;
    }
    let angles: Vec<(f64, f64)> = family
        .iter()
        .map(|s| {
            let a = fold(f64::from(s.y1 - s.y0).atan2(f64::from(s.x1 - s.x0)));
            (a, f64::from(s.weight))
        })
        .collect();
    let total: f64 = angles.iter().map(|(_, w)| w).sum();
    let mut sorted = angles.clone();
    sorted.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let mut acc = 0.0;
    let mut mean = sorted[0].0;
    for (a, w) in &sorted {
        acc += w;
        if acc >= total * 0.5 {
            mean = *a;
            break;
        }
    }
    let scale = ROBUST_DEG.to_radians();
    for _ in 0..20 {
        let (num, den) = angles.iter().fold((0.0, 0.0), |(n, d), (a, w)| {
            let r = a - mean;
            let rw = w / (1.0 + (r / scale).powi(2));
            (n + rw * r, d + rw)
        });
        if den <= 0.0 {
            return None;
        }
        mean += num / den;
        if (num / den).abs() < 1e-12 {
            break;
        }
    }
    let (mut inliers, mut w_in, mut sq) = (0, 0.0, 0.0);
    for (a, w) in &angles {
        let r = a - mean;
        if r.abs().to_degrees() <= INLIER_DEG {
            inliers += 1;
            w_in += w;
            sq += w * r * r;
        }
    }
    Some(HorizonFit {
        angle_deg: mean.to_degrees(),
        lines: family.len(),
        inliers,
        inlier_weight: if total > 0.0 { w_in / total } else { 0.0 },
        rms_deg: if w_in > 0.0 {
            (sq / w_in).sqrt().to_degrees()
        } else {
            0.0
        },
    })
}

/// Detect the lines of `image` and fit its line families. The gravity
/// prior, when given, chooses which segments form the vertical family.
pub fn analyze(image: &LinearImage, options: &AutoOptions) -> UprightAnalysis {
    analyze_segments(image.width, image.height, detect_segments(image), options)
}

/// [`analyze`] over already detected segments.
pub fn analyze_segments(
    width: u32,
    height: u32,
    segments: Vec<Segment>,
    options: &AutoOptions,
) -> UprightAnalysis {
    let focal = options
        .focal
        .or(options.gravity.map(|g| g.focal))
        .map(f64::from)
        .filter(|f| f.is_finite() && *f > 0.0)
        .or_else(|| focal_from_35mm(DEFAULT_FOCAL_35MM, width, height).map(f64::from))
        .unwrap_or(1.0);
    let prior_vp = options
        .gravity
        .map(|g| project(g.up.map(f64::from), f64::from(g.focal)));
    let verticals: Vec<Segment> = segments
        .iter()
        .copied()
        .filter(|s| {
            s.axis == Axis::Vertical
                && prior_vp.is_none_or(|vp| vp_residual(s, vp).abs().to_degrees() <= PRIOR_GATE_DEG)
        })
        .collect();
    let horizontals: Vec<Segment> = segments
        .iter()
        .copied()
        .filter(|s| s.axis == Axis::Horizontal)
        .collect();
    let vertical = fit_vertical(&verticals, focal);
    let horizon = fit_horizon(&horizontals);
    let mut analysis = UprightAnalysis {
        width,
        height,
        focal,
        gravity: options.gravity,
        segments,
        vertical,
        horizon,
        agreement_deg: None,
    };
    if let (Some(fit), Some(prior)) = (vertical, options.gravity) {
        let (roll, pitch) = roll_pitch(fit.up);
        let (prior_roll, prior_pitch) = roll_pitch(prior.up.map(f64::from));
        analysis.agreement_deg = Some((
            (roll - prior_roll).abs().to_degrees(),
            (pitch - prior_pitch).abs().to_degrees(),
        ));
    }
    analysis
}

/// Roll that makes `up` project onto the image vertical, then the pitch
/// that brings it into the image plane: R = Rx(pitch)·Rz(roll).
fn roll_pitch(up: Vec3) -> (f64, f64) {
    let roll = (up[0] / up[1]).atan();
    let r = apply3(&rot_z(roll), up);
    (roll, (-r[2] / r[1]).atan())
}

fn roll_of_prior(g: &GravityPrior) -> f64 {
    roll_pitch(g.up.map(f64::from)).0
}

/// Gains of the slider actuator, read from `build_homography` itself so the
/// conversion follows the actuator if its constants are retuned.
fn slider_gains() -> (f64, f64, f64) {
    let probe = |perspective: PerspectiveSettings| {
        build_homography(&TransformSettings {
            perspective,
            ..Default::default()
        })
    };
    let key = probe(PerspectiveSettings {
        vertical: 100.0,
        ..Default::default()
    })[2][1];
    let aspect = probe(PerspectiveSettings {
        aspect: 100.0,
        ..Default::default()
    })[0][0]
        - 1.0;
    let offset = probe(PerspectiveSettings {
        offset_x: 100.0,
        ..Default::default()
    })[0][2];
    (f64::from(key), f64::from(aspect), f64::from(offset))
}

/// Write the camera rotation `r` (focal `focal`) onto the manual sliders.
///
/// `build_homography` spans rotation·anisotropic scale, a projective row
/// and a translation. The rotation homography K·R·K⁻¹ is matched up to a
/// free output scale and translation (framing only): the projective row
/// fixes the keystones, and the translation is chosen as close as possible
/// to keeping the image centre in place while making the remaining 2×2
/// block a rotation times a diagonal scale. Returns the sliders and the
/// largest corner gap to the exact rotation (0 when representable; a yaw
/// can leave a residual, then the closest block is used).
fn sliders_for_rotation(
    r: &Mat3d,
    focal: f64,
    extent: (f64, f64),
) -> Option<(f32, PerspectiveSettings, f64)> {
    let k: Mat3d = [[focal, 0.0, 0.0], [0.0, focal, 0.0], [0.0, 0.0, 1.0]];
    let k_inv: Mat3d = [
        [1.0 / focal, 0.0, 0.0],
        [0.0, 1.0 / focal, 0.0],
        [0.0, 0.0, 1.0],
    ];
    let mut h = mul3(&mul3(&k, r), &k_inv);
    if h[2][2] < 0.05 {
        return None;
    }
    let n = h[2][2];
    h = h.map(|row| row.map(|v| v / n));
    let g = [h[2][0], h[2][1]];
    let h1 = [h[0][0], h[1][0]];
    let h2 = [h[0][1], h[1][1]];
    let h3 = [h[0][2], h[1][2]];
    let column = |hc: [f64; 2], gc: f64, w: [f64; 2]| [hc[0] + gc * w[0], hc[1] + gc * w[1]];
    let constraint = |w: [f64; 2]| {
        let (b1, b2) = (column(h1, g[0], w), column(h2, g[1], w));
        b1[0] * b2[0] + b1[1] * b2[1]
    };
    // Lagrange-Newton: minimise |w + h3|² subject to b1·b2 = 0.
    let mut w = [-h3[0], -h3[1]];
    let mut lambda = 0.0;
    for _ in 0..30 {
        let (b1, b2) = (column(h1, g[0], w), column(h2, g[1], w));
        let grad = [g[0] * b2[0] + g[1] * b1[0], g[0] * b2[1] + g[1] * b1[1]];
        let f = b1[0] * b2[0] + b1[1] * b2[1];
        let rows = [
            [2.0 - 2.0 * lambda * g[0] * g[1], 0.0, -grad[0]],
            [0.0, 2.0 - 2.0 * lambda * g[0] * g[1], -grad[1]],
            [grad[0], grad[1], 0.0],
        ];
        let rhs = [
            -(2.0 * (w[0] + h3[0]) - lambda * grad[0]),
            -(2.0 * (w[1] + h3[1]) - lambda * grad[1]),
            -f,
        ];
        let Some(step) = solve3(rows, rhs) else {
            break;
        };
        w = [w[0] + step[0], w[1] + step[1]];
        lambda += step[2];
        if step[0].hypot(step[1]) < 1e-14 {
            break;
        }
    }
    if !w.iter().all(|v| v.is_finite()) || constraint(w).abs() > 1e-9 {
        w = [-h3[0], -h3[1]];
    }
    let (b1, b2) = (column(h1, g[0], w), column(h2, g[1], w));
    let psi = b1[1].atan2(b1[0]);
    let (sx, sy) = (b1[0].hypot(b1[1]), -psi.sin() * b2[0] + psi.cos() * b2[1]);
    if sx <= 1e-6 || sy <= 1e-6 {
        return None;
    }
    let sigma = 2.0 / (sx + sy);
    let t = [sigma * (h3[0] + w[0]), sigma * (h3[1] + w[1])];
    let (key, aspect_gain, offset_gain) = slider_gains();
    let perspective = PerspectiveSettings {
        vertical: (g[1] / key * 100.0) as f32,
        horizontal: (g[0] / key * 100.0) as f32,
        rotate: 0.0,
        scale: 100.0,
        aspect: ((sigma * sx - 1.0) / aspect_gain * 100.0) as f32,
        offset_x: (t[0] / offset_gain * 100.0) as f32,
        offset_y: (t[1] / offset_gain * 100.0) as f32,
    };
    let rotation = psi.to_degrees() as f32;

    // Exact target: output scale·translation of H, against the sliders.
    let target: Mat3d = [
        [
            sigma * h[0][0] + w[0] * sigma * g[0],
            sigma * h[0][1] + w[0] * sigma * g[1],
            t[0],
        ],
        [
            sigma * h[1][0] + w[1] * sigma * g[0],
            sigma * h[1][1] + w[1] * sigma * g[1],
            t[1],
        ],
        [g[0], g[1], 1.0],
    ];
    let built = build_homography(&TransformSettings {
        rotation,
        perspective,
        ..Default::default()
    });
    let mut residual = 0.0_f64;
    for (x, y) in [
        (-extent.0, -extent.1),
        (extent.0, -extent.1),
        (extent.0, extent.1),
        (-extent.0, extent.1),
    ] {
        let a = apply3(&target, [x, y, 1.0]);
        let b = apply3(&built.map(|row| row.map(f64::from)), [x, y, 1.0]);
        if a[2].abs() < 1e-9 || b[2].abs() < 1e-9 {
            return None;
        }
        residual = residual.max((a[0] / a[2] - b[0] / b[2]).hypot(a[1] / a[2] - b[1] / b[2]));
    }
    Some((rotation, perspective, residual))
}

fn solve3(a: [[f64; 3]; 3], b: [f64; 3]) -> Option<[f64; 3]> {
    let det = |m: &[[f64; 3]; 3]| {
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    };
    let d = det(&a);
    if !d.is_finite() || d.abs() < 1e-300 {
        return None;
    }
    let mut out = [0.0; 3];
    for (col, value) in out.iter_mut().enumerate() {
        let mut m = a;
        for (row, &value) in m.iter_mut().zip(&b) {
            row[col] = value;
        }
        *value = det(&m) / d;
    }
    Some(out)
}

/// Share of the frame left by crop-to-fill under `sol`.
fn kept_area(sol: &UprightSolution, width: u32, height: u32, constrain_crop: bool) -> f64 {
    let settings = apply_to_settings(
        &TransformSettings {
            constrain_crop,
            ..Default::default()
        },
        sol,
    );
    let Some(inverse) = invert3(&build_homography(&settings)) else {
        return 0.0;
    };
    let long = 160.0 / f64::from(width.max(height)).max(1.0);
    let (w, h) = (
        ((f64::from(width) * long).round() as usize).max(8),
        ((f64::from(height) * long).round() as usize).max(8),
    );
    let (cx, cy) = ((w as f32 - 1.0) * 0.5, (h as f32 - 1.0) * 0.5);
    let half = cx.max(cy);
    let inside = |x: f32, y: f32| {
        let (u, v) = ((x - cx) / half, (y - cy) / half);
        let den = inverse[2][0] * u + inverse[2][1] * v + inverse[2][2];
        if den.abs() < 1e-12 {
            return false;
        }
        let sx = (inverse[0][0] * u + inverse[0][1] * v + inverse[0][2]) / den * half + cx;
        let sy = (inverse[1][0] * u + inverse[1][1] * v + inverse[1][2]) / den * half + cy;
        sx >= 0.0 && sy >= 0.0 && sx <= w as f32 - 1.0 && sy <= h as f32 - 1.0
    };
    if [
        (0.0, 0.0),
        (w as f32 - 1.0, 0.0),
        (0.0, h as f32 - 1.0),
        (w as f32 - 1.0, h as f32 - 1.0),
    ]
    .into_iter()
    .all(|(x, y)| inside(x, y))
    {
        return 1.0;
    }
    crop_to_fill_rect(w, h, &inverse, &settings).map_or(0.0, |rect| {
        (rect.width() * rect.height()) as f64 / (w * h) as f64
    })
}

/// The decision of `mode` on an analysed photo. `constrain_crop` is the
/// photo's crop-to-fill aspect lock, which the Auto balance measures with.
pub fn decide(
    analysis: &UprightAnalysis,
    mode: UprightMode,
    constrain_crop: bool,
) -> UprightDecision {
    let abstain = |reason| UprightDecision {
        solution: None,
        engine: None,
        abstention: Some(reason),
        correction: None,
    };
    let roll_limit = f64::from(ROT_RANGE).to_radians();
    let pitch_limit = PITCH_LIMIT_DEG.to_radians();
    let vertical = analysis.vertical.filter(|fit| fit.inliers >= 2);
    let horizon = analysis.horizon.filter(|fit| fit.inliers >= 2);
    let prior_roll = analysis.gravity.as_ref().map(roll_of_prior);
    let within = |roll: f64, pitch: f64| roll.abs() <= roll_limit && pitch.abs() <= pitch_limit;
    let (extent_x, _) = analysis.extent();
    let pitch_settled = |fit: &VerticalFit| {
        fit.sigma_pitch_deg * extent_x / analysis.focal <= AUTO_MAX_EDGE_TILT_DEG
    };

    // (roll, pitch, yaw, engine), radians.
    let level = || -> Option<(f64, Engine)> {
        let from_verticals = vertical
            .map(|fit| roll_pitch(fit.up))
            .filter(|&(roll, pitch)| within(roll, pitch))
            .map(|(roll, _)| roll);
        let from_horizon = horizon
            .map(|fit| -fit.angle_deg.to_radians())
            .filter(|roll| roll.abs() <= roll_limit);
        // Where the two families disagree, the gravity prior picks the one
        // that is the level (sparse railings or grass blades are not).
        let lines = match (from_verticals, from_horizon, prior_roll) {
            (Some(v), Some(h), Some(prior))
                if (v - h).abs() > LEVEL_DISAGREE_DEG.to_radians()
                    && (h - prior).abs() < (v - prior).abs() =>
            {
                Some(h)
            }
            (Some(v), _, _) => Some(v),
            (None, h, _) => h,
        };
        lines.map(|roll| (roll, Engine::Lines)).or_else(|| {
            prior_roll
                .filter(|roll| roll.abs() <= roll_limit)
                .map(|roll| (roll, Engine::Model))
        })
    };
    let chosen: (f64, f64, f64, Engine) = match mode {
        UprightMode::Level => match level() {
            Some((roll, engine)) => (roll, 0.0, 0.0, engine),
            None => return abstain(Abstention::NoEvidence),
        },
        UprightMode::Vertical | UprightMode::Full => {
            // A pitch from a few short lines (grass blades, a fisheye's
            // curves) or one the gravity prior contradicts is not a
            // converging-verticals photo: straighten the level alone.
            let camera = vertical
                .filter(|fit| {
                    fit.support >= VERTICAL_MIN_SUPPORT
                        && analysis
                            .agreement_deg
                            .is_none_or(|(_, pitch_gap)| pitch_gap <= VERTICAL_VETO_PITCH_DEG)
                })
                .map(|fit| roll_pitch(fit.up))
                .filter(|&(roll, pitch)| within(roll, pitch));
            match (camera, level()) {
                (Some((roll, pitch)), _) => {
                    let yaw = if mode == UprightMode::Full {
                        fit_yaw(analysis, &mul3(&rot_x(pitch), &rot_z(roll)))
                    } else {
                        0.0
                    };
                    (roll, pitch, yaw, Engine::Lines)
                }
                (None, Some((roll, engine))) => (roll, 0.0, 0.0, engine),
                (None, None) => return abstain(Abstention::NoEvidence),
            }
        }
        UprightMode::Auto => {
            // Lines decide only where they dominate the scene: a coherent
            // family on a portrait (a door, a mirror) is not a level error.
            let coherent = analysis.vertical.filter(|fit| {
                fit.inliers >= AUTO_MIN_VERTICALS
                    && fit.inlier_weight >= AUTO_MIN_INLIER_WEIGHT
                    && fit.sigma_roll_deg <= AUTO_MAX_SIGMA_ROLL_DEG
                    && fit.rms_deg <= AUTO_MAX_RMS_DEG
                    && (fit.support >= AUTO_MIN_SUPPORT
                        || (fit.support >= AUTO_CONVERGING_SUPPORT
                            && pitch_settled(fit)
                            && roll_pitch(fit.up).1.abs().to_degrees()
                                >= AUTO_CONVERGING_PITCH_DEG))
            });
            if let Some(fit) = coherent {
                let (roll, pitch) = roll_pitch(fit.up);
                if !within(roll, pitch) {
                    return abstain(Abstention::AtLimit);
                }
                let pitch = if pitch_settled(&fit) { pitch } else { 0.0 };
                // A pitch left uncorrected does not need the prior's consent.
                match analysis.agreement_deg {
                    Some((roll_gap, pitch_gap))
                        if roll_gap > AUTO_AGREE_ROLL_DEG
                            || (pitch != 0.0 && pitch_gap > AUTO_AGREE_PITCH_DEG) =>
                    {
                        return abstain(Abstention::Disagree);
                    }
                    Some(_) => (roll, pitch, 0.0, Engine::LinesAndModel),
                    None => (roll, pitch, 0.0, Engine::Lines),
                }
            } else if let Some(prior) = analysis
                .gravity
                .filter(|g| g.confidence >= AUTO_PRIOR_ONLY_CONFIDENCE)
            {
                let roll = roll_of_prior(&prior);
                if roll.abs() > roll_limit {
                    return abstain(Abstention::AtLimit);
                }
                (roll, 0.0, 0.0, Engine::Model)
            } else if analysis.vertical.is_some() || analysis.horizon.is_some() {
                return abstain(Abstention::Incoherent);
            } else {
                return abstain(Abstention::NoEvidence);
            }
        }
        _ => return abstain(Abstention::NoEvidence),
    };
    let (mut roll, mut pitch, mut yaw, engine) = chosen;
    if roll.abs() < STRAIGHT_ROLL_DEG.to_radians() {
        roll = 0.0;
    }
    if pitch.abs() < STRAIGHT_PITCH_DEG.to_radians() {
        pitch = 0.0;
    }
    if mode == UprightMode::Auto && roll == 0.0 && pitch == 0.0 {
        return abstain(Abstention::Straight);
    }
    let lines = |axis| analysis.segments.iter().filter(|s| s.axis == axis).count();
    let extent = analysis.extent();
    let build = |fraction: f64, yaw: f64| -> Option<(UprightSolution, f64)> {
        let r = mul3(&rot_y(yaw), &mul3(&rot_x(pitch * fraction), &rot_z(roll)));
        let (rotation, perspective, residual) = sliders_for_rotation(&r, analysis.focal, extent)?;
        Some((
            UprightSolution {
                rotation,
                vertical: perspective.vertical,
                horizontal: perspective.horizontal,
                frame: Some(FrameSliders {
                    aspect: perspective.aspect,
                    scale: perspective.scale,
                    offset_x: perspective.offset_x,
                    offset_y: perspective.offset_y,
                }),
                vertical_lines: lines(Axis::Vertical),
                horizontal_lines: lines(Axis::Horizontal),
            },
            residual,
        ))
    };
    let kept = |solved: &(UprightSolution, f64)| {
        kept_area(&solved.0, analysis.width, analysis.height, constrain_crop)
    };
    if mode == UprightMode::Auto
        && build(0.0, 0.0).is_none_or(|level_only| kept(&level_only) < MIN_AREA)
    {
        return abstain(Abstention::AtLimit);
    }
    // Full turns to the facade only while the frame survives it.
    if mode == UprightMode::Full
        && yaw != 0.0
        && build(1.0, yaw).is_none_or(|turned| kept(&turned) < MIN_AREA)
    {
        yaw = 0.0;
    }
    let mut fraction = 1.0;
    let Some(mut solved) = build(fraction, yaw) else {
        return abstain(Abstention::AtLimit);
    };
    if matches!(mode, UprightMode::Auto | UprightMode::Full)
        && pitch != 0.0
        && kept(&solved) < MIN_AREA
    {
        // Balanced: the largest share of the pitch that keeps MIN_AREA.
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..12 {
            let mid = 0.5 * (lo + hi);
            match build(mid, yaw) {
                Some(candidate) if kept(&candidate) >= MIN_AREA => lo = mid,
                _ => hi = mid,
            }
        }
        fraction = lo;
        solved = match build(fraction, yaw) {
            Some(candidate) => candidate,
            None => return abstain(Abstention::AtLimit),
        };
    }
    UprightDecision {
        solution: Some(solved.0),
        engine: Some(engine),
        abstention: None,
        correction: Some(Correction {
            roll: roll.to_degrees() as f32,
            pitch: pitch.to_degrees() as f32,
            yaw: yaw.to_degrees() as f32,
            pitch_fraction: fraction as f32,
            slider_residual: solved.1 as f32,
        }),
    }
}

/// Yaw that makes the dominant horizontal family horizontal once `upright`
/// (roll + pitch) is applied. 0 without two consistent horizontal lines.
fn fit_yaw(analysis: &UprightAnalysis, upright: &Mat3d) -> f64 {
    let focal = analysis.focal;
    let rays: Vec<(Vec3, Vec3, f64)> = analysis
        .segments
        .iter()
        .filter(|s| s.axis == Axis::Horizontal)
        .map(|s| {
            let a = apply3(
                upright,
                [f64::from(s.x0) / focal, f64::from(s.y0) / focal, 1.0],
            );
            let b = apply3(
                upright,
                [f64::from(s.x1) / focal, f64::from(s.y1) / focal, 1.0],
            );
            (a, b, f64::from(s.weight))
        })
        .collect();
    let scale = ROBUST_DEG.to_radians();
    let angle = |yaw: f64, a: Vec3, b: Vec3| -> Option<f64> {
        let rot = rot_y(yaw);
        let (a, b) = (apply3(&rot, a), apply3(&rot, b));
        if a[2] <= 1e-6 || b[2] <= 1e-6 {
            return None;
        }
        Some(fold(
            (b[1] / b[2] - a[1] / a[2]).atan2(b[0] / b[2] - a[0] / a[2]),
        ))
    };
    let cost = |yaw: f32| -> f32 {
        let yaw = f64::from(yaw).to_radians();
        let mut acc = 0.0;
        for &(a, b, w) in &rays {
            acc += match angle(yaw, a, b) {
                Some(r) => w * (1.0 + (r / scale).powi(2)).ln(),
                None => return f32::INFINITY,
            };
        }
        acc as f32
    };
    if rays.len() < 2 {
        return 0.0;
    }
    let limit = YAW_LIMIT_DEG as f32;
    let yaw_deg = minimise_1d(cost, -limit, limit);
    let yaw = f64::from(yaw_deg).to_radians();
    let total: f64 = rays.iter().map(|r| r.2).sum();
    let (inliers, weight) = rays
        .iter()
        .filter(|&&(a, b, _)| angle(yaw, a, b).is_some_and(|r| r.abs().to_degrees() <= INLIER_DEG))
        .fold((0, 0.0), |(n, w), r| (n + 1, w + r.2));
    // A minimum on the search bound, or carried by a few lines, is ornament
    // (cornices, friezes), not a facade.
    let credible = yaw_deg.abs() < limit - 1.0 && inliers >= 4 && weight >= 0.5 * total;
    if credible { yaw } else { 0.0 }
}
