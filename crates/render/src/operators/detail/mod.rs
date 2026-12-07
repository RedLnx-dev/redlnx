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
// Detail panel operators, ported from darktable as a baseline and tuned by eye.
//
// Every px-domain parameter (blur sigmas, radii, edge-mask sigmas) is multiplied
// by the pipe scale (`DetailScale`), as darktable does, so a slider has the same
// effect at every preview tier and at export. The rule holds for any row with a
// px radius, also outside this panel (`basic::local_contrast_bands`,
// `basic::dehaze`, `effect::halation`).

pub mod capture_sharpen;
pub mod defringe;
pub mod demosaic_sharpen;
pub mod moire;
pub mod noise_reduction;
pub mod sharpening;
pub mod sharpening_native;
pub mod starved_chroma;

/// Pixel scale of the current pipe relative to the native buffer:
/// `render_long_side / native_long_side` in `(0, 1]` (`1.0` = native, export,
/// 1:1 ROI). Px-domain parameters (blur sigmas, radii) are multiplied by it;
/// amplitude controls (thresholds, NR Contrast, defringe hue bands,
/// Richardson-Lucy iterations) are not.
///
/// **Ported from darktable** (GPL-3.0+, https://github.com/darktable-org/darktable),
/// verified on the real source: every IOP with a px parameter multiplies it by
/// `roi_in->scale / piece->iscale`:
///   - `src/iop/sharpen.c`:        `rad/sigma = radius * roi_in->scale / piece->iscale`
///   - `src/iop/denoiseprofile.c`: `scale   = fminf(roi_in->scale / piece->iscale, 1.0)`
///   - `src/iop/defringe.c`:       `sigma   = radius * roi_in->scale / piece->iscale`
///
/// RedLnx processes the full demosaiced buffer with a single post-demosaic
/// downscale, so `piece->iscale == 1.0` and the factor reduces to `roi_in->scale`
/// = `render_long_side / native_long_side`. The `(0, 1]` clamp mirrors
/// denoiseprofile.c's `fminf(…, 1.0)` (RedLnx only ever downscales; a native ROI
/// is exactly 1.0). Algorithm credit: darktable developers. RedLnx code: AGPL-3.0.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DetailScale(f32);

/// Lower clamp on the scale factor: keeps a blur sigma from reaching 0 (the
/// gaussian stays well-posed); at this scale every sigma is sub-pixel anyway.
const MIN_SCALE: f32 = 1.0e-4;

/// Identity threshold on an already-scaled px parameter, in px of the current
/// buffer: below it the operator is an exact identity, so its work is skipped.
///
/// 0.5 because `filters::compute_box_radii_for_sigma` (Wells 1986, 3 passes)
/// returns all-zero radii up to sigma ~= 0.577: a guided base built there equals
/// its guide and every detail layer is exactly 0. The exact-gaussian path
/// degenerates one octave lower (`gaussian_kernel_for_sigma`: r = 1, lateral
/// weights ~ e^-89).
pub const MIN_EFFECTIVE_PX: f32 = 0.5;

impl DetailScale {
    /// Native / export resolution, `scale = 1.0`.
    pub const NATIVE: DetailScale = DetailScale(1.0);

    /// Build from the native (full-res) and the current render long sides,
    /// clamped to `(0, 1]` (darktable's `fminf(…, 1.0)`).
    pub fn from_dims(native_long: u32, render_long: u32) -> Self {
        if native_long == 0 || render_long == 0 {
            return Self::NATIVE;
        }
        Self::from_factor(render_long as f32 / native_long as f32)
    }

    /// Wrap a precomputed `render_long / native_long` ratio (the value cached on
    /// `PreviewBase`), clamped to `(0, 1]`.
    pub fn from_factor(factor: f32) -> Self {
        if !factor.is_finite() {
            return Self::NATIVE;
        }
        DetailScale(factor.clamp(MIN_SCALE, 1.0))
    }

    /// The raw multiplier in `(0, 1]`.
    #[inline]
    pub fn factor(self) -> f32 {
        self.0
    }

    /// Scale a px-domain parameter (a blur sigma or radius) by the pipe scale.
    #[inline]
    pub fn px(self, param: f32) -> f32 {
        param * self.0
    }

    /// Scale a px parameter that is a row's (or a band's) whole spatial
    /// extent. `None` below [`MIN_EFFECTIVE_PX`]: the caller skips the work,
    /// which would be an identity at full price.
    #[inline]
    pub fn px_or_skip(self, param: f32) -> Option<f32> {
        let scaled = self.px(param);
        (scaled >= MIN_EFFECTIVE_PX).then_some(scaled)
    }

    /// Scale an auxiliary px sigma the row cannot run without (an edge mask, a
    /// guided-transmission refine), floored at [`MIN_EFFECTIVE_PX`] so the
    /// kernel stays well-posed. `filters::fast_guided` and the GPU clarity port
    /// apply the same floor.
    #[inline]
    pub fn px_floored(self, param: f32) -> f32 {
        self.px(param).max(MIN_EFFECTIVE_PX)
    }
}
