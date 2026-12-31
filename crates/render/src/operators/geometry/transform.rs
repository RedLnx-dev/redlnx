// File - transform.rs - Geometry: flip + straighten + manual perspective (homography resample) + axis crop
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
// Algorithm: manual geometry of the crs: transform fields: flip,
// Straighten, manual Perspective (the 7 sliders), then the axis crop.
// Original RedLnx implementation. Inspired by darktable's ashift.c
// (manual perspective) + crop.c (GPL-3.0+,
// https://github.com/darktable-org/darktable). No darktable code is
// copied: ashift's homography construction is different and its auto-fit
// is CV-based. RedLnx code: AGPL-3.0.
//
// Input is `TransformSettings` only: crop rect/angle, Straighten, the
// Perspective sliders, flips and the Upright mode, whose automatic modes
// are solved by `upright` onto the same sliders. Manual lens distortion
// is a separate row (geometry/lens.rs).
//
// X-Trans: a pure geometric remap (homography + Lanczos3 resample), no
// local kernel or colour selectivity, so it cannot amplify the demosaic
// maze.
//
// The slider constants below are eye-tuned.

use redlnx_common::{CropSettings, RetouchPoint, RetouchSpot, TransformSettings};

use super::autofit::{self, FitRect};
use super::resample;
use super::upright;
use crate::operators::crop_rect;
use crate::operators::detail::DetailScale;
use crate::operators::orientation;
use crate::pipeline::LinearImage;

/// Full-slider perspective-rotate -> degrees (subtle fine rotation).
const ROT_K: f32 = 10.0;
/// Full-slider aspect -> per-axis scale fraction.
const ASP_K: f32 = 0.25;
/// Full-slider keystone -> projective coefficient (in centered-
/// normalised coords where the half-image is 1.0).
const KEY_K: f32 = 0.35;
/// Full-slider perspective offset -> fraction of half-dimension.
const OFF_K: f32 = 0.5;

/// 3x3 row-major homography (centred-normalised coords: the image
/// centre is (0,0) and the half-width/height map to ~1.0). `pub(super)`
/// so the Upright solver drives the same actuator it fills sliders for.
pub(crate) type Mat3 = [[f32; 3]; 3];

pub(crate) fn invert3(m: &Mat3) -> Option<Mat3> {
    let a = m[0][0];
    let b = m[0][1];
    let c = m[0][2];
    let d = m[1][0];
    let e = m[1][1];
    let f = m[1][2];
    let g = m[2][0];
    let h = m[2][1];
    let i = m[2][2];
    let det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
    if det.abs() < 1e-12 {
        return None;
    }
    let inv = 1.0 / det;
    Some([
        [
            (e * i - f * h) * inv,
            (c * h - b * i) * inv,
            (b * f - c * e) * inv,
        ],
        [
            (f * g - d * i) * inv,
            (a * i - c * g) * inv,
            (c * d - a * f) * inv,
        ],
        [
            (d * h - e * g) * inv,
            (b * g - a * h) * inv,
            (a * e - b * d) * inv,
        ],
    ])
}

/// Build the forward homography (source centred-normalised -> dest
/// centred-normalised) from the Straighten + Perspective sliders.
pub(crate) fn build_homography(t: &TransformSettings) -> Mat3 {
    // Straighten: transform.rotation, else crop.angle for sidecars that only
    // carry CropAngle; never both (double rotation).
    let straighten = if t.rotation.abs() > 1e-4 {
        t.rotation
    } else {
        t.crop.angle
    };
    let p = &t.perspective;
    let phi = (straighten + p.rotate / 100.0 * ROT_K).to_radians();
    let s = (p.scale / 100.0).clamp(0.05, 4.0);
    let sx = s * (1.0 + p.aspect / 100.0 * ASP_K);
    let sy = s * (1.0 - p.aspect / 100.0 * ASP_K);
    let (sn, cs) = phi.sin_cos();
    // Keystone: vertical -> projective y term, horizontal -> x term.
    let gx = p.horizontal / 100.0 * KEY_K;
    let gy = p.vertical / 100.0 * KEY_K;
    let tx = p.offset_x / 100.0 * OFF_K;
    let ty = p.offset_y / 100.0 * OFF_K;
    [
        [sx * cs, -sy * sn, tx],
        [sx * sn, sy * cs, ty],
        [gx, gy, 1.0],
    ]
}

#[inline]
pub(crate) fn is_identity_homography(t: &TransformSettings) -> bool {
    let straighten = if t.rotation.abs() > 1e-4 {
        t.rotation
    } else {
        t.crop.angle
    };
    let p = &t.perspective;
    straighten.abs() < 1e-4
        && p.rotate.abs() < 1e-4
        && (p.scale - 100.0).abs() < 1e-4
        && p.aspect.abs() < 1e-4
        && p.vertical.abs() < 1e-4
        && p.horizontal.abs() < 1e-4
        && p.offset_x.abs() < 1e-4
        && p.offset_y.abs() < 1e-4
}

#[inline]
// cohesive params; struct-ifying is a separate refactor
#[allow(clippy::too_many_arguments)]
fn warp_pixel(
    sref: &[[f32; 3]],
    w: usize,
    h: usize,
    cx: f32,
    cy: f32,
    half: f32,
    m: &Mat3,
    affine: bool,
    x: f32,
    y: f32,
    clamp: bool,
) -> [f32; 3] {
    let dvy = (y - cy) / half;
    let dvx = (x - cx) / half;
    let (su, sv) = if affine {
        (
            m[0][0] * dvx + m[0][1] * dvy + m[0][2],
            m[1][0] * dvx + m[1][1] * dvy + m[1][2],
        )
    } else {
        let den = m[2][0] * dvx + m[2][1] * dvy + m[2][2];
        if den.abs() < 1e-12 {
            return [0.0_f32; 3];
        }
        let inv = 1.0 / den;
        (
            (m[0][0] * dvx + m[0][1] * dvy + m[0][2]) * inv,
            (m[1][0] * dvx + m[1][1] * dvy + m[1][2]) * inv,
        )
    };
    let mut fx = su * half + cx;
    let mut fy = sv * half + cy;
    if clamp {
        fx = fx.clamp(0.0, w as f32 - 1.0);
        fy = fy.clamp(0.0, h as f32 - 1.0);
    }
    if fx < 0.0 || fy < 0.0 || fx > (w as f32 - 1.0) || fy > (h as f32 - 1.0) {
        return [0.0_f32; 3];
    }
    resample::sample_lanczos3(sref, w, h, fx, fy, [0, 1, 2])
}

/// The crop-to-fill rect carried to a buffer: resolved once on the native
/// extent, so it cuts the same part of the photo at every tier. `x0`/`y0` are
/// the buffer position of its first pixel, fractional below native size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FitWindow {
    pub x0: f32,
    pub y0: f32,
    pub width: usize,
    pub height: usize,
}

impl FitWindow {
    fn whole(width: usize, height: usize) -> Self {
        Self {
            x0: 0.0,
            y0: 0.0,
            width,
            height,
        }
    }

    /// The crop tool's canvas: a crop neither enabled nor constrained that
    /// reaches past the frame is a window on the warp, not a cut of it. On whole
    /// pixels, so a photo that is not turned stays as sharp as it is. Around the
    /// photo its edge repeats: local tone reads its surroundings, and black there
    /// would shift it. The display hides it (`uncropped_source_quad`).
    fn around(crop: &CropSettings, buffer: (u32, u32)) -> Option<Self> {
        let [left, top, right, bottom] = canvas_window(crop);
        if [left, top, right, bottom] == [0.0, 0.0, 1.0, 1.0] {
            return None;
        }
        let (width, height) = (buffer.0 as f32, buffer.1 as f32);
        Some(Self {
            x0: (left * width).round(),
            y0: (top * height).round(),
            width: ((right - left) * width).round() as usize,
            height: ((bottom - top) * height).round() as usize,
        })
    }

    /// `rect` of the `native` extent on a `buffer` scaled from it, on the
    /// pixel-edge convention of [`crop_rect::resolve`].
    fn scaled(rect: FitRect, native: (u32, u32), buffer: (u32, u32)) -> Self {
        if native == buffer {
            return Self {
                x0: rect.x0 as f32,
                y0: rect.y0 as f32,
                width: rect.width(),
                height: rect.height(),
            };
        }
        let sx = buffer.0 as f32 / native.0.max(1) as f32;
        let sy = buffer.1 as f32 / native.1.max(1) as f32;
        Self {
            x0: rect.x0 as f32 * sx,
            y0: rect.y0 as f32 * sy,
            width: ((rect.width() as f32 * sx).round() as usize).clamp(1, buffer.0 as usize),
            height: ((rect.height() as f32 * sy).round() as usize).clamp(1, buffer.1 as usize),
        }
    }
}

/// Inverse-map Lanczos3 resample through `hinv` (dest->source in
/// centred-normalised coords). Out-of-source maps to 0 (black); the
/// axis crop trims the resulting wedge. With a `fit`
/// rect (crop-to-fill) only that destination window is rendered, so the
/// crop costs less than the full warp, not an extra pass. The fit is valid on
/// the native extent; on a smaller tier its edge may land up to a pixel past
/// the tier's outermost pixel centres, which then clamp instead of going black.
fn warp(image: &mut LinearImage, hinv: &Mat3, fit: Option<FitWindow>) {
    let w = image.width as usize;
    let h = image.height as usize;
    if w == 0 || h == 0 {
        return;
    }
    let cx = (w as f32 - 1.0) * 0.5;
    let cy = (h as f32 - 1.0) * 0.5;
    let half = cx.max(cy).max(1.0); // shared normaliser (isotropic)
    let src = std::mem::take(&mut image.pixels);
    let sref: &[[f32; 3]] = &src;
    let m = hinv;
    // Affine fast path: without a projective row (no keystone, the common
    // case) the per-pixel division vanishes. Branch once, not per pixel.
    let affine = m[2][0].abs() < 1e-9 && m[2][1].abs() < 1e-9 && (m[2][2] - 1.0).abs() < 1e-9;
    let clamp = fit.is_some();
    let fit = fit.unwrap_or(FitWindow::whole(w, h));
    let (fw, fh) = (fit.width, fit.height);
    let mut out = vec![[0.0_f32; 3]; fw * fh];
    resample::fill_tiled(&mut out, fw, fh, |x, y| {
        warp_pixel(
            sref,
            w,
            h,
            cx,
            cy,
            half,
            m,
            affine,
            x as f32 + fit.x0,
            y as f32 + fit.y0,
            clamp,
        )
    });
    image.width = fw as u32;
    image.height = fh as u32;
    image.pixels = out;
}

/// Crop-to-fill rect for the warped frame: the largest destination rect
/// whose every pixel samples inside the source (no black wedge). `None`
/// when nothing needs trimming (or no rect fits). Validity mirrors
/// `warp_pixel`'s in-bounds test exactly. `constrain_crop` locks the
/// rect to the frame aspect (dt "original format"); off = max area
/// (dt "largest area").
pub(crate) fn crop_to_fill_rect(
    w: usize,
    h: usize,
    hinv: &Mat3,
    settings: &TransformSettings,
) -> Option<FitRect> {
    let aspect = settings
        .constrain_crop
        .then_some((w as f32 - 1.0) / (h as f32 - 1.0).max(1.0));
    fit_crop_window(w, h, hinv, full_fit_rect(w, h), aspect)
}

fn fit_crop_window(
    w: usize,
    h: usize,
    hinv: &Mat3,
    window: FitRect,
    aspect: Option<f32>,
) -> Option<FitRect> {
    if w == 0 || h == 0 {
        return None;
    }
    type Asked = (usize, usize, Mat3, FitRect, Option<f32>);
    // A brush maps every dab through the same geometry, and each asks again.
    thread_local! {
        static LAST: std::cell::RefCell<Vec<(Asked, Option<FitRect>)>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }
    const KEPT: usize = 4;
    let asked = (w, h, *hinv, window, aspect);
    let known = LAST.with_borrow(|last| last.iter().find(|(key, _)| *key == asked).copied());
    if let Some((_, fit)) = known {
        return fit;
    }
    let fit = search_crop_window(w, h, hinv, window, aspect);
    LAST.with_borrow_mut(|last| {
        last.insert(0, (asked, fit));
        last.truncate(KEPT);
    });
    fit
}

fn search_crop_window(
    w: usize,
    h: usize,
    hinv: &Mat3,
    window: FitRect,
    aspect: Option<f32>,
) -> Option<FitRect> {
    let in_source = source_bounds(w, h, hinv);
    let valid = |x: f32, y: f32| in_source(x + window.x0 as f32, y + window.y0 as f32);
    autofit::largest_valid_rect(window.width(), window.height(), aspect, &valid).map(|rect| {
        FitRect {
            x0: rect.x0 + window.x0,
            y0: rect.y0 + window.y0,
            x1: rect.x1 + window.x0,
            y1: rect.y1 + window.y0,
        }
    })
}

fn source_bounds(w: usize, h: usize, hinv: &Mat3) -> impl Fn(f32, f32) -> bool + Sync + use<> {
    let cx = (w as f32 - 1.0) * 0.5;
    let cy = (h as f32 - 1.0) * 0.5;
    let half = cx.max(cy).max(1.0);
    let m = *hinv;
    move |x: f32, y: f32| -> bool {
        let dvx = (x - cx) / half;
        let dvy = (y - cy) / half;
        let den = m[2][0] * dvx + m[2][1] * dvy + m[2][2];
        if den.abs() < 1e-12 {
            return false;
        }
        let su = (m[0][0] * dvx + m[0][1] * dvy + m[0][2]) / den;
        let sv = (m[1][0] * dvx + m[1][1] * dvy + m[1][2]) / den;
        let fx = su * half + cx;
        let fy = sv * half + cy;
        fx >= 0.0 && fy >= 0.0 && fx <= (w as f32 - 1.0) && fy <= (h as f32 - 1.0)
    }
}

/// Resolve the manual crop on the oriented native canvas. Already valid XMP
/// rectangles remain unchanged: fitting the whole image first would crop twice.
/// Preview, export and the crop overlay all use these same source coordinates.
pub fn constrained_crop(width: u32, height: u32, settings: &TransformSettings) -> CropSettings {
    let crop = settings.crop;
    if !crop.enabled || !crop.constrain_to_image || width < 2 || height < 2 {
        return crop;
    }
    let Some(inverse) = (!is_identity_homography(settings))
        .then(|| invert3(&build_homography(settings)))
        .flatten()
    else {
        return crop;
    };
    let (w, h) = (width as usize, height as usize);
    let window = FitRect {
        x0: (crop.left.clamp(0.0, 1.0) * width as f32).round() as usize,
        y0: (crop.top.clamp(0.0, 1.0) * height as f32).round() as usize,
        x1: (crop.right.clamp(0.0, 1.0) * width as f32).round() as usize,
        y1: (crop.bottom.clamp(0.0, 1.0) * height as f32).round() as usize,
    };
    if window.x1 <= window.x0 || window.y1 <= window.y0 {
        return crop;
    }
    let valid = source_bounds(w, h, &inverse);
    // Rounding the rect to whole pixels moves an edge up to half a pixel
    // outward: a rect valid before that rounding (a straightened crop drawn
    // to the image edge) stays where it is.
    let corners = |lo: usize, hi: usize| [lo as f32 + 0.5, (hi - 1) as f32 - 0.5];
    if corners(window.x0, window.x1).into_iter().all(|x| {
        corners(window.y0, window.y1)
            .into_iter()
            .all(|y| valid(x, y))
    }) {
        return crop;
    }
    let aspect = Some(
        window.width().saturating_sub(1) as f32 / window.height().saturating_sub(1).max(1) as f32,
    );
    // A crop dragged wholly into an empty wedge has no valid local centre.
    // Bring it back onto the image instead of returning that empty window.
    let Some(mut fit) = fit_crop_window(w, h, &inverse, window, aspect)
        .or_else(|| fit_crop_window(w, h, &inverse, full_fit_rect(w, h), aspect))
    else {
        return crop;
    };
    let scale = (window.width() as f32 / fit.width() as f32)
        .min(window.height() as f32 / fit.height() as f32)
        .min(1.0);
    if scale < 1.0 {
        let width = (fit.width() as f32 * scale).floor().max(1.0) as usize;
        let height = (fit.height() as f32 * scale).floor().max(1.0) as usize;
        fit.x0 += (fit.width() - width) / 2;
        fit.y0 += (fit.height() - height) / 2;
        fit.x1 = fit.x0 + width;
        fit.y1 = fit.y0 + height;
    }
    CropSettings {
        left: fit.x0 as f32 / width as f32,
        top: fit.y0 as f32 / height as f32,
        right: fit.x1 as f32 / width as f32,
        bottom: fit.y1 as f32 / height as f32,
        ..crop
    }
}

pub(crate) fn identity_homography() -> Mat3 {
    [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
}

pub(crate) fn full_fit_rect(width: usize, height: usize) -> FitRect {
    FitRect {
        x0: 0,
        y0: 0,
        x1: width,
        y1: height,
    }
}

/// Upright Auto with neutral sliders: the transform row solves it on the frame
/// it renders, so no parameter-only inverse describes that geometry.
pub fn upright_needs_pixels(settings: &TransformSettings) -> bool {
    upright::is_auto_mode(settings.upright_mode) && is_identity_homography(settings)
}

/// The native extent in the coordinate system the Transform operates in.
///
/// `native` is the RAW extent the buffer was sampled from, measured before EXIF
/// orientation. Orientations 5..=8 transpose the buffer, so the axis crop reads
/// the transposed pair; the raw pair frames a portrait crop on the wrong axes.
/// Derived once, here: a plan resolved post-EXIF already carries the transposed
/// extent and must not be transposed again, and the axes are never inferred
/// from a width/height comparison.
pub(crate) fn transform_native(
    native: Option<(u32, u32)>,
    exif_orientation: Option<u16>,
) -> Option<(u32, u32)> {
    native.map(|(width, height)| {
        orientation::display_dimensions(width, height, exif_orientation.unwrap_or(1))
    })
}

/// The manual geometry resolved once against a buffer extent and pipe scale:
/// inverse homography, crop-to-fill rect and axis-crop window. The frame warp,
/// the tool inverse maps and the mask/selection transport all consume it, so a
/// selection crosses the same transform as the photo and Upright is never
/// re-estimated on a grayscale weight raster.
///
/// Flips are not part of the plan: they keep the extent, so the plan is the
/// same either way. [`apply_scaled_resolved`] flips first (Upright solves on
/// the flipped frame) and the selection transport applies the same flips
/// before reusing the plan.
#[derive(Clone, Debug)]
pub(crate) struct ResolvedTransform {
    source_width: u32,
    source_height: u32,
    /// The true native extent the buffer was sampled from, when the caller
    /// carried it; `None` = reconstructed from the pipe ratio.
    native: Option<(u32, u32)>,
    inverse: Option<Mat3>,
    fit: Option<FitWindow>,
    crop: Option<crop_rect::CropWindow>,
}

impl ResolvedTransform {
    /// Resolve `settings` against a `width`×`height` buffer at pipe `scale`.
    /// Pure: no pixels, no Upright solve (that one needs the frame and is done
    /// by [`apply_scaled_resolved`]).
    pub(crate) fn resolve(
        width: u32,
        height: u32,
        settings: &TransformSettings,
        scale: DetailScale,
        native: Option<(u32, u32)>,
    ) -> Self {
        if width == 0 || height == 0 {
            return Self {
                source_width: width,
                source_height: height,
                native,
                inverse: None,
                fit: None,
                crop: None,
            };
        }
        let inverse = warps(settings)
            .then(|| invert3(&build_homography(settings)))
            .flatten();
        let (native_width, native_height) = native.unwrap_or_else(|| {
            (
                (width as f32 / scale.factor()).round() as u32,
                (height as f32 / scale.factor()).round() as u32,
            )
        });
        // Fitted on the native extent: a fit solved per tier cuts on whole
        // tier pixels, so the framing moved between tiers.
        let fit = inverse.as_ref().and_then(|inverse| {
            if settings.crop.enabled {
                return None;
            }
            if !settings.crop.constrain_to_image {
                return FitWindow::around(&settings.crop, (width, height));
            }
            crop_to_fill_rect(
                native_width as usize,
                native_height as usize,
                inverse,
                settings,
            )
            .map(|rect| FitWindow::scaled(rect, (native_width, native_height), (width, height)))
        });
        let (intermediate_width, intermediate_height) = fit
            .map(|fit| (fit.width as u32, fit.height as u32))
            .unwrap_or((width, height));
        let constrained = constrained_crop(native_width, native_height, settings);
        let crop = settings
            .crop
            .enabled
            .then(|| {
                crop_rect::resolve(
                    intermediate_width as usize,
                    intermediate_height as usize,
                    &constrained,
                    scale,
                    native,
                )
            })
            .flatten();
        Self {
            source_width: width,
            source_height: height,
            native,
            inverse,
            fit,
            crop,
        }
    }

    /// The extent the plan was resolved against (before flips, which do not
    /// change it). A consumer whose buffer does not match must re-resolve.
    pub(crate) fn source_dimensions(&self) -> (u32, u32) {
        (self.source_width, self.source_height)
    }

    /// The true native extent the plan was resolved with, so the device
    /// selection transport uses the same crop spans the frame did.
    pub(crate) fn native(&self) -> Option<(u32, u32)> {
        self.native
    }

    /// The final pixel dimensions this plan produces.
    pub(crate) fn output_dimensions(&self) -> (u32, u32) {
        if let Some(window) = self.crop.as_ref() {
            return (window.width as u32, window.height as u32);
        }
        if let Some(fit) = self.fit {
            return (fit.width as u32, fit.height as u32);
        }
        (self.source_width, self.source_height)
    }

    /// The inverse homography, `None` for an identity homography (or a singular
    /// forward matrix, which the caller treats as unresolvable).
    pub(crate) fn inverse(&self) -> Option<&Mat3> {
        self.inverse.as_ref()
    }

    /// The crop-to-fill rect when the homography engaged and no manual crop
    /// overrides it.
    pub(crate) fn fit(&self) -> Option<FitWindow> {
        self.fit
    }

    #[cfg(feature = "gpu")]
    pub(crate) fn crop_window(&self) -> Option<&crop_rect::CropWindow> {
        self.crop.as_ref()
    }

    /// Apply the resolved warp and crop. The caller owns flips.
    pub(crate) fn apply_warp_crop(&self, image: &mut LinearImage) {
        if let Some(inverse) = self.inverse.as_ref() {
            warp(image, inverse, self.fit);
        }
        if let Some(window) = self.crop.as_ref() {
            crop_rect::apply(image, window);
        }
    }
}

/// Map a normalized point from the final display-oriented geometry back to
/// this operator's pre-geometry image. Retouch and click tools use this exact
/// inverse instead of duplicating homography math in the UI.
pub fn display_to_pre_geometry_normalized(
    x: f32,
    y: f32,
    width: u32,
    height: u32,
    settings: &TransformSettings,
) -> Option<(f32, f32)> {
    let (sx, sy) = display_to_pre_geometry_normalized_unclamped(
        x.clamp(0.0, 1.0),
        y.clamp(0.0, 1.0),
        width,
        height,
        settings,
    )?;
    Some((sx.clamp(0.0, 1.0), sy.clamp(0.0, 1.0)))
}

/// The same inverse as [`display_to_pre_geometry_normalized`], preserving
/// finite coordinates beyond the display boundary. Perspective retouch uses
/// this for source-quad and target-square corners, then clamps each sampled
/// pixel at the image boundary; clamping the handles first would collapse the
/// projective shape of an edge patch.
pub fn display_to_pre_geometry_normalized_unclamped(
    x: f32,
    y: f32,
    width: u32,
    height: u32,
    settings: &TransformSettings,
) -> Option<(f32, f32)> {
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 {
        return None;
    }
    let mut dx = x * (w.saturating_sub(1)) as f32;
    let mut dy = y * (h.saturating_sub(1)) as f32;
    if settings.crop.enabled {
        let crop = constrained_crop(width, height, settings);
        dx = (crop.left + x * (crop.right - crop.left)) * (w.saturating_sub(1)) as f32;
        dy = (crop.top + y * (crop.bottom - crop.top)) * (h.saturating_sub(1)) as f32;
    }
    if warps(settings) {
        let plan = ResolvedTransform::resolve(width, height, settings, DetailScale::NATIVE, None);
        let inverse = *plan.inverse()?;
        if !settings.crop.enabled
            && let Some(fit) = plan.fit()
        {
            dx = fit.x0 + x * fit.width.saturating_sub(1) as f32;
            dy = fit.y0 + y * fit.height.saturating_sub(1) as f32;
        }
        let cx = (w as f32 - 1.0) * 0.5;
        let cy = (h as f32 - 1.0) * 0.5;
        let half = cx.max(cy).max(1.0);
        let ux = (dx - cx) / half;
        let uy = (dy - cy) / half;
        let den = inverse[2][0] * ux + inverse[2][1] * uy + inverse[2][2];
        if den.abs() < 1.0e-12 {
            return None;
        }
        dx = ((inverse[0][0] * ux + inverse[0][1] * uy + inverse[0][2]) / den) * half + cx;
        dy = ((inverse[1][0] * ux + inverse[1][1] * uy + inverse[1][2]) / den) * half + cy;
    }
    let mut sx = dx / (w.saturating_sub(1).max(1)) as f32;
    let mut sy = dy / (h.saturating_sub(1).max(1)) as f32;
    if settings.flip_vertical {
        sy = 1.0 - sy;
    }
    if settings.flip_horizontal {
        sx = 1.0 - sx;
    }
    (sx.is_finite() && sy.is_finite()).then_some((sx, sy))
}

/// The forward of [`display_to_pre_geometry_normalized_unclamped`]: a point of
/// the oriented canvas to where it lands on the final display, unclamped. For
/// importers whose coordinates live on the uncropped canvas; Upright Auto with
/// neutral sliders has no parameter-only forward, exactly as it has no inverse.
pub fn pre_geometry_to_display_normalized_unclamped(
    x: f32,
    y: f32,
    width: u32,
    height: u32,
    settings: &TransformSettings,
) -> Option<(f32, f32)> {
    let (w, h) = (width as usize, height as usize);
    if w < 2 || h < 2 {
        return None;
    }
    let (mut sx, mut sy) = (x, y);
    if settings.flip_vertical {
        sy = 1.0 - sy;
    }
    if settings.flip_horizontal {
        sx = 1.0 - sx;
    }
    let (wm, hm) = ((w - 1) as f32, (h - 1) as f32);
    let (mut dx, mut dy) = (sx * wm, sy * hm);
    if warps(settings) {
        let forward = build_homography(settings);
        let cx = wm * 0.5;
        let cy = hm * 0.5;
        let half = cx.max(cy).max(1.0);
        let ux = (dx - cx) / half;
        let uy = (dy - cy) / half;
        let den = forward[2][0] * ux + forward[2][1] * uy + forward[2][2];
        if den.abs() < 1.0e-12 {
            return None;
        }
        dx = ((forward[0][0] * ux + forward[0][1] * uy + forward[0][2]) / den) * half + cx;
        dy = ((forward[1][0] * ux + forward[1][1] * uy + forward[1][2]) / den) * half + cy;
        if !settings.crop.enabled
            && let Some(fit) =
                ResolvedTransform::resolve(width, height, settings, DetailScale::NATIVE, None).fit()
        {
            let span_x = fit.width.saturating_sub(1).max(1) as f32;
            let span_y = fit.height.saturating_sub(1).max(1) as f32;
            return Some(((dx - fit.x0) / span_x, (dy - fit.y0) / span_y));
        }
    }
    let (mut px, mut py) = (dx / wm, dy / hm);
    if settings.crop.enabled {
        let crop = constrained_crop(width, height, settings);
        let (span_x, span_y) = (crop.right - crop.left, crop.bottom - crop.top);
        if span_x.abs() < f32::EPSILON || span_y.abs() < f32::EPSILON {
            return None;
        }
        px = (px - crop.left) / span_x;
        py = (py - crop.top) / span_y;
    }
    (px.is_finite() && py.is_finite()).then_some((px, py))
}

/// Map from the final display through manual geometry and the EXIF orientation
/// back into the pre-orientation buffer where retouch executes.
pub fn display_to_pre_geometry_normalized_oriented(
    x: f32,
    y: f32,
    width: u32,
    height: u32,
    settings: &TransformSettings,
    exif_orientation: Option<u16>,
) -> Option<(f32, f32)> {
    let (x, y) = display_to_pre_geometry_normalized_oriented_unclamped(
        x.clamp(0.0, 1.0),
        y.clamp(0.0, 1.0),
        width,
        height,
        settings,
        exif_orientation,
    )?;
    Some((x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)))
}

pub fn display_to_pre_geometry_normalized_oriented_unclamped(
    x: f32,
    y: f32,
    width: u32,
    height: u32,
    settings: &TransformSettings,
    exif_orientation: Option<u16>,
) -> Option<(f32, f32)> {
    let tag = exif_orientation.unwrap_or(1);
    let (oriented_width, oriented_height) = orientation::display_dimensions(width, height, tag);
    let oriented = display_to_pre_geometry_normalized_unclamped(
        x,
        y,
        oriented_width,
        oriented_height,
        settings,
    )?;
    Some(orientation::display_to_source_normalized(
        oriented.0, oriented.1, tag,
    ))
}

/// A retouch spot as the final display shows it. Spots are stored as masks
/// are, on the oriented canvas before flips, perspective and crop, with the
/// radius a fraction of the canvas short side, so a crop never moves them; the
/// retouch code places and sizes its round patch on the display. `width` and
/// `height` are the pre-orientation buffer's. The radius is the display length
/// of one canvas radius along x at the centre, as the overlay measures it.
pub fn spot_on_display(
    spot: &RetouchSpot,
    width: u32,
    height: u32,
    settings: &TransformSettings,
    scale: DetailScale,
    exif_orientation: Option<u16>,
) -> Option<RetouchSpot> {
    if !settings.crop.enabled
        && !settings.flip_horizontal
        && !settings.flip_vertical
        && !warps(settings)
    {
        return Some(spot.clone());
    }
    let (w, h) = orientation::display_dimensions(width, height, exif_orientation.unwrap_or(1));
    let to_display = |x: f32, y: f32| {
        pre_geometry_to_display_normalized_unclamped(x, y, w, h, settings)
            .map(|(x, y)| RetouchPoint { x, y })
    };
    let center = to_display(spot.center.x, spot.center.y)?;
    let step = spot.radius * w.min(h) as f32 / w.max(1) as f32;
    let probe = to_display(spot.center.x + step, spot.center.y)?;
    let (dw, dh) = display_dimensions(w, h, settings, scale);
    let radius = ((probe.x - center.x) * dw as f32).hypot((probe.y - center.y) * dh as f32)
        / dw.min(dh).max(1) as f32;
    let mut display = spot.clone();
    display.center = center;
    display.source_point = to_display(spot.source_point.x, spot.source_point.y)?;
    display.radius = radius;
    for point in display.source_quad.iter_mut().flatten() {
        *point = to_display(point.x, point.y)?;
    }
    for point in display
        .stroke
        .iter_mut()
        .flat_map(|stroke| &mut stroke.points)
    {
        (point.x, point.y) = to_display(point.x, point.y).map(|p| (p.x, p.y))?;
    }
    Some(display)
}

/// The projective maps of oriented-canvas points onto the final display and
/// back, for a `width`×`height` oriented canvas. Flips, the homography and the
/// crop or crop-to-fill are each projective, so four corners fix them exactly.
/// `None` for an Upright still to be solved on pixels.
pub fn canvas_display_maps(
    width: u32,
    height: u32,
    settings: &TransformSettings,
) -> Option<(Mat3, Mat3)> {
    if upright_needs_pixels(settings) {
        return None;
    }
    let canvas = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
    let mut display = [(0.0, 0.0); 4];
    for (out, (x, y)) in display.iter_mut().zip(canvas) {
        *out = pre_geometry_to_display_normalized_unclamped(x, y, width, height, settings)?;
    }
    let solve = crate::operators::retouch::source_transform::solve_homography;
    Some((solve(canvas, display)?, solve(display, canvas)?))
}

/// Pixel dimensions of the final geometry for tools whose coordinates live in
/// display-normalized space. This mirrors the transform GPU payload resolver,
/// including crop-to-fill and the tier-scaled explicit crop.
pub fn display_dimensions(
    width: u32,
    height: u32,
    settings: &TransformSettings,
    scale: DetailScale,
) -> (u32, u32) {
    if width == 0 || height == 0 {
        return (width, height);
    }
    ResolvedTransform::resolve(width, height, settings, scale, None).output_dimensions()
}

pub fn final_display_dimensions(
    width: u32,
    height: u32,
    settings: &TransformSettings,
    scale: DetailScale,
    exif_orientation: Option<u16>,
) -> (u32, u32) {
    let (width, height) =
        orientation::display_dimensions(width, height, exif_orientation.unwrap_or(1));
    display_dimensions(width, height, settings, scale)
}

/// The long side to shrink a `width`×`height` frame to before the develop so
/// that the photo comes out of the crop at most `max_dimension` long, and that
/// long whenever it has the pixels. The shrink runs before the geometry, so
/// capping it at `max_dimension` itself would cut the crop out of a frame that
/// is already the final size.
///
/// An automatic Upright is solved on the pixels, after this: what its fit trims
/// is not counted, and the photo comes out that much shorter.
pub fn max_dimension_before_crop(
    width: u32,
    height: u32,
    settings: &TransformSettings,
    exif_orientation: Option<u16>,
    max_dimension: u32,
) -> u32 {
    let (width, height) =
        orientation::display_dimensions(width, height, exif_orientation.unwrap_or(1));
    let native_long = width.max(height);
    let output_long = |cap: u32| {
        let (w, h) =
            crate::pipeline::resize_dimensions(width, height, cap).unwrap_or((width, height));
        let scale = DetailScale::from_dims(native_long, w.max(h));
        let (w, h) = ResolvedTransform::resolve(w, h, settings, scale, Some((width, height)))
            .output_dimensions();
        w.max(h)
    };
    let native_output = output_long(native_long);
    if max_dimension == 0 || native_output <= max_dimension {
        return max_dimension.max(native_long);
    }
    let estimate =
        (u64::from(max_dimension) * u64::from(native_long)).div_ceil(u64::from(native_output));
    // The crop rounds to whole pixels: step down from just above the estimate
    // to the first size that fits.
    let start = u32::try_from(estimate + 2).map_or(native_long, |cap| cap.min(native_long));
    (1..=start)
        .rev()
        .find(|cap| output_long(*cap) <= max_dimension)
        .unwrap_or(max_dimension)
}

/// The warp has work: the geometry moves the photo, or the crop tool's canvas
/// reaches past the frame and holds the same place whatever the angle, zero included.
fn warps(t: &TransformSettings) -> bool {
    !is_identity_homography(t) || canvas_window(&t.crop) != [0.0, 0.0, 1.0, 1.0]
}

/// The canvas of a crop that is not enabled, in fractions of the frame: the
/// frame, or the window past it that the crop tool asks for. Never more than one
/// frame past each side, whatever the snapshot carries.
fn canvas_window(crop: &CropSettings) -> [f32; 4] {
    if crop.enabled || crop.constrain_to_image {
        return [0.0, 0.0, 1.0, 1.0];
    }
    [
        crop.left.clamp(-1.0, 0.0),
        crop.top.clamp(-1.0, 0.0),
        crop.right.clamp(1.0, 2.0),
        crop.bottom.clamp(1.0, 2.0),
    ]
}

/// Photo footprint on the crop editor's uncropped transform canvas, `width`×`height`.
/// Display compositing uses this geometry, never pixel colour, to hide warp padding.
pub fn uncropped_source_quad(
    width: u32,
    height: u32,
    settings: &TransformSettings,
) -> Option<[[f32; 2]; 4]> {
    if width < 2 || height < 2 {
        return None;
    }
    let [left, top, right, bottom] = canvas_window(&settings.crop);
    let (span_x, span_y) = (right - left, bottom - top);
    let cx = (width as f32 / span_x - 1.0) * 0.5;
    let cy = (height as f32 / span_y - 1.0) * 0.5;
    let half = cx.max(cy).max(1.0);
    let m = build_homography(settings);
    let mut quad = [[0.0; 2]; 4];
    for (out, [x, y]) in quad.iter_mut().zip([
        [0.0, 0.0],
        [2.0 * cx, 0.0],
        [2.0 * cx, 2.0 * cy],
        [0.0, 2.0 * cy],
    ]) {
        let u = (x - cx) / half;
        let v = (y - cy) / half;
        let den = m[2][0] * u + m[2][1] * v + m[2][2];
        if den <= 1e-6 {
            return None;
        }
        *out = [
            (((m[0][0] * u + m[0][1] * v + m[0][2]) / den * half + cx) / (2.0 * cx) - left)
                / span_x,
            (((m[1][0] * u + m[1][1] * v + m[1][2]) / den * half + cy) / (2.0 * cy) - top) / span_y,
        ];
    }
    quad.iter().flatten().all(|v| v.is_finite()).then_some(quad)
}

/// Axis-aligned crop, on the shared crop window.
#[cfg(test)]
fn crop(image: &mut LinearImage, t: &TransformSettings, scale: DetailScale) {
    let (w, h) = (image.width as usize, image.height as usize);
    if let Some(window) = crop_rect::resolve(w, h, &t.crop, scale, None) {
        crop_rect::apply(image, &window);
    }
}

/// Apply manual geometry: flips, then the Straighten+Perspective homography
/// (one inverse-map Lanczos3 resample), then the axis crop. With the
/// homography engaged and no manual crop, the warp crops to the largest
/// valid rect (no black wedge); an enabled manual crop wins instead, since
/// XMP sidecars already carry the constrained rect and cropping first would
/// crop twice.
pub fn apply(image: &mut LinearImage, settings: &TransformSettings) {
    apply_scaled(image, settings, DetailScale::NATIVE);
}

/// `scale` is the pipe ratio of the buffer being rendered: it keeps the crop
/// rect the same across preview tiers ([`crop_rect`]).
pub fn apply_scaled(image: &mut LinearImage, settings: &TransformSettings, scale: DetailScale) {
    let _ = apply_scaled_resolved(image, settings, scale, None);
}

/// [`apply_scaled`] returning the geometry it resolved, so the caller hands the
/// same plan to the mask/selection transport (`curve::local::Capture`) instead
/// of re-resolving it (and re-solving Upright on a grayscale weight raster).
/// `native` is the true native extent the buffer was sampled from, when known.
pub(crate) fn apply_scaled_resolved(
    image: &mut LinearImage,
    settings: &TransformSettings,
    scale: DetailScale,
    native: Option<(u32, u32)>,
) -> ResolvedTransform {
    if settings.flip_horizontal {
        orientation::apply(image, 2);
    }
    if settings.flip_vertical {
        orientation::apply(image, 4);
    }
    // Automatic Upright solves on the (flipped) frame onto the manual
    // sliders only while they sit at neutral: once values are written, the
    // manual params win and the solver does not re-fire.
    let resolved: TransformSettings;
    let settings =
        if upright::is_auto_mode(settings.upright_mode) && is_identity_homography(settings) {
            match upright::solve(image, settings.upright_mode) {
                Some(sol) => {
                    resolved = upright::apply_to_settings(settings, &sol);
                    &resolved
                }
                None => settings,
            }
        } else {
            settings
        };
    let plan = ResolvedTransform::resolve(image.width, image.height, settings, scale, native);
    plan.apply_warp_crop(image);
    plan
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)] // test fixtures build config structs field-by-field
#[path = "transform_tests.rs"]
mod tests;
