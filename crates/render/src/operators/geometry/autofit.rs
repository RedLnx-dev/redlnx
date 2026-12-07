// File - autofit.rs - crop-to-fill: largest valid axis-aligned rect after a geometric remap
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
// Algorithm: after an inverse-map resample (perspective homography,
// radial lens remap) some destination pixels sample outside the source
// frame — the black-border wedge. The fix is to auto-scale and crop to the
// largest axis-aligned rectangle of valid pixels (darktable ashift
// "automatic cropping", crop.c auto-crop). Idea ported from
// darktable src/iop/ashift.c `do_crop` (GPL-3.0-or-later,
// https://github.com/darktable-org/darktable): dt optimises a
// (centre, scale) rect against the warped frame edges with a simplex;
// here the same fit is a deterministic coarse-to-fine centre grid +
// binary search on scale, against a caller-supplied validity predicate
// (works for both the projective quad and the radial lens region). No
// darktable code is copied. RedLnx code: AGPL-3.0.
//
// Both fit modes exist, as in dt: aspect-locked ("original format") and free
// ("largest area").

/// Half-open destination pixel rect `[x0, x1) x [y0, y1)` of valid
/// (non-border) pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FitRect {
    pub x0: usize,
    pub y0: usize,
    pub x1: usize,
    pub y1: usize,
}

impl FitRect {
    #[inline]
    pub fn width(&self) -> usize {
        self.x1 - self.x0
    }
    #[inline]
    pub fn height(&self) -> usize {
        self.y1 - self.y0
    }
}

/// Samples per rect edge (corners included) for the validity check.
/// The projective valid region is a convex quad (corners would suffice);
/// the radial lens region is only star-shaped, so dense edge sampling
/// keeps the check safe for both.
const EDGE_SAMPLES: usize = 33;
/// Binary-search iterations on the rect scale (sub-pixel precision on
/// a 24MP frame: (0.25 span) * 6000px / 2^18 << 1px).
const SCALE_ITERS: usize = 18;
/// Minimum accepted rect side, in pixels.
const MIN_SIDE: f32 = 8.0;

/// True when every sampled border point of `[x0,x1] x [y0,y1]` (f32
/// pixel-centre coords, inclusive) is inside the frame AND `valid`.
fn rect_border_valid(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    w: usize,
    h: usize,
    valid: &(dyn Fn(f32, f32) -> bool + Sync),
) -> bool {
    if x0 < 0.0
        || y0 < 0.0
        || x1 > w as f32 - 1.0
        || y1 > h as f32 - 1.0
        || x1 - x0 < MIN_SIDE
        || y1 - y0 < MIN_SIDE
    {
        return false;
    }
    let n = (EDGE_SAMPLES - 1) as f32;
    for i in 0..EDGE_SAMPLES {
        let t = i as f32 / n;
        let x = x0 + (x1 - x0) * t;
        let y = y0 + (y1 - y0) * t;
        if !valid(x, y0) || !valid(x, y1) || !valid(x0, y) || !valid(x1, y) {
            return false;
        }
    }
    true
}

/// Largest valid axis-aligned rect for a `w x h` destination frame.
///
/// `aspect = Some(w/h)` locks the rect aspect (dt "original format");
/// `None` maximises area (dt "largest area"). `None` when the full frame
/// is already valid (a no-op for the caller) or when no rect of at least
/// `MIN_SIDE` fits.
pub(crate) fn largest_valid_rect(
    w: usize,
    h: usize,
    aspect: Option<f32>,
    valid: &(dyn Fn(f32, f32) -> bool + Sync),
) -> Option<FitRect> {
    if w < MIN_SIDE as usize || h < MIN_SIDE as usize {
        return None;
    }
    let wf = w as f32 - 1.0;
    let hf = h as f32 - 1.0;
    if rect_border_valid(0.0, 0.0, wf, hf, w, h, valid) {
        return None; // full frame valid: no black border to trim
    }

    // Aspect-locked (centre, scale) fit. The free fit starts from the
    // frame-aspect solution and relaxes each edge independently.
    let a = aspect.unwrap_or(wf / hf.max(1.0));
    let (hw0, hh0) = if wf / hf >= a {
        (hf * 0.5 * a, hf * 0.5)
    } else {
        (wf * 0.5, wf * 0.5 / a)
    };

    // Max scale for a candidate centre: binary search (monotone — a
    // smaller concentric rect of a valid rect stays valid for the
    // convex/star-shaped regions this is used on).
    let fit_scale = |cx: f32, cy: f32| -> f32 {
        let ok = |s: f32| {
            rect_border_valid(
                cx - hw0 * s,
                cy - hh0 * s,
                cx + hw0 * s,
                cy + hh0 * s,
                w,
                h,
                valid,
            )
        };
        let s_min = (MIN_SIDE * 1.1 / (2.0 * hw0.min(hh0))).min(1.0);
        if !ok(s_min) {
            return 0.0;
        }
        let (mut lo, mut hi) = (s_min, 1.0_f32);
        if ok(hi) {
            return hi;
        }
        for _ in 0..SCALE_ITERS {
            let mid = 0.5 * (lo + hi);
            if ok(mid) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        lo
    };

    // Coarse-to-fine centre grid (deterministic simplex stand-in).
    let mut best = (0.0_f32, wf * 0.5, hf * 0.5); // (scale, cx, cy)
    let mut span_x = wf * 0.25;
    let mut span_y = hf * 0.25;
    let mut centre = (wf * 0.5, hf * 0.5);
    for round in 0..4 {
        let grid = if round == 0 { 7 } else { 5 };
        let g = (grid - 1) as f32;
        for iy in 0..grid {
            for ix in 0..grid {
                let cx = centre.0 - span_x + 2.0 * span_x * ix as f32 / g;
                let cy = centre.1 - span_y + 2.0 * span_y * iy as f32 / g;
                let s = fit_scale(cx, cy);
                if s > best.0 {
                    best = (s, cx, cy);
                }
            }
        }
        if best.0 == 0.0 && round == 0 {
            // No fit anywhere near the centre: widen once before refining.
            span_x = wf * 0.45;
            span_y = hf * 0.45;
            continue;
        }
        centre = (best.1, best.2);
        span_x *= 0.3;
        span_y *= 0.3;
    }
    if best.0 <= 0.0 {
        return None;
    }
    let (s, cx, cy) = best;
    let (mut fx0, mut fy0, mut fx1, mut fy1) =
        (cx - hw0 * s, cy - hh0 * s, cx + hw0 * s, cy + hh0 * s);

    // Free-aspect: greedily push each edge outwards (area max).
    if aspect.is_none() {
        for _ in 0..3 {
            for edge in 0..4 {
                let ok = |v: f32| match edge {
                    0 => rect_border_valid(v, fy0, fx1, fy1, w, h, valid),
                    1 => rect_border_valid(fx0, fy0, v, fy1, w, h, valid),
                    2 => rect_border_valid(fx0, v, fx1, fy1, w, h, valid),
                    _ => rect_border_valid(fx0, fy0, fx1, v, w, h, valid),
                };
                let (mut lo, limit) = match edge {
                    0 => (fx0, 0.0),
                    1 => (fx1, wf),
                    2 => (fy0, 0.0),
                    _ => (fy1, hf),
                };
                let mut hi = limit;
                if ok(hi) {
                    lo = hi;
                } else {
                    for _ in 0..SCALE_ITERS {
                        let mid = 0.5 * (lo + hi);
                        if ok(mid) {
                            lo = mid;
                        } else {
                            hi = mid;
                        }
                    }
                }
                match edge {
                    0 => fx0 = lo,
                    1 => fx1 = lo,
                    2 => fy0 = lo,
                    _ => fy1 = lo,
                }
            }
        }
    }

    // Integer rect, shrunk inwards so every pixel CENTRE stays valid;
    // final verify with a small shrink loop for f32 slack.
    let ix0 = fx0.ceil().max(0.0) as usize;
    let iy0 = fy0.ceil().max(0.0) as usize;
    let ix1 = (fx1.floor() as usize).min(w - 1);
    let iy1 = (fy1.floor() as usize).min(h - 1);
    for shrink in 0..4_usize {
        let (x0, y0) = (ix0 + shrink, iy0 + shrink);
        let (x1, y1) = (ix1.saturating_sub(shrink), iy1.saturating_sub(shrink));
        if x1 <= x0 + MIN_SIDE as usize || y1 <= y0 + MIN_SIDE as usize {
            return None;
        }
        if rect_border_valid(x0 as f32, y0 as f32, x1 as f32, y1 as f32, w, h, valid) {
            return Some(FitRect {
                x0,
                y0,
                x1: x1 + 1,
                y1: y1 + 1,
            });
        }
    }
    None
}
