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
// Demosaic method registry for the darktable kernels and the
// resolution-aware dispatch, a const policy with no GUI knob. A kernel is
// added as a variant here plus one match arm in `demosaic_to_camera_linear`.

use rawler::CFA;

/// Below these preview scales (target-long / native-long) the CFA-downsample
/// kernels replace full demosaic on the interactive pipe. The bounds equal the
/// fixed reduction factor (Bayer → native/2, X-Trans → native/3) so the
/// post-demosaic `resize_max_dim` only ever downscales the result. Bayer 0.5
/// matches darktable's gate exactly; X-Trans is 1/3 rather than darktable's
/// 0.667 because we produce a fixed native/3 buffer instead of the arbitrary
/// sub-pixel scale kernel. Above 1/3, selecting that buffer would upscale the
/// demosaiced image. Measured on an X-Trans RAF (6240px
/// long, Ryzen 3800X, four threads, release-fast, median of three): 75 ms at
/// target 2000 (native/3), 645 ms at target 3000 (full Markesteijn).
const BAYER_HALF_SCALE_MAX: f32 = 0.5;
const XTRANS_THIRD_SCALE_MAX: f32 = 1.0 / 3.0;
/// Frames below this on either axis stay on the full path (the reduced kernels
/// clamp to a `native-6` window; no real preview frame is this small).
const REDUCED_MIN_DIM: usize = 12;

/// Quality/performance policy selected by the caller independently from output
/// dimensions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DemosaicIntent {
    Reference,
    HighQuality,
    FastPreview,
}

impl DemosaicIntent {
    pub fn from_token(token: &str) -> Option<Self> {
        match token.trim().to_ascii_lowercase().as_str() {
            "reference" => Some(Self::Reference),
            "high-quality" | "highquality" | "hq" => Some(Self::HighQuality),
            "fast-preview" | "fastpreview" | "fast" => Some(Self::FastPreview),
            _ => None,
        }
    }
}

/// The demosaic kernel selected for a CFA-RGB frame. Non-default kernels are
/// reachable through their goldens; production selection has no environment
/// switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DemosaicMethod {
    /// Fuji X-Trans 6x6 → darktable 1-pass Markesteijn port (float, TS=122,
    /// cache-tiled, parallel). Default X-Trans kernel.
    XtransDt1,
    /// Fuji X-Trans 6x6 → darktable 3-pass Markesteijn port, the
    /// `HighQuality` X-Trans kernel.
    XtransDt3,
    /// Bayer 2x2 → darktable RCD (Ratio Corrected Demosaicing) port; cache-tiled
    /// 112², parallel. Default full Bayer kernel (`Reference`, `FastPreview`)
    /// and the dual's detail leg.
    BayerRcd,
    /// Bayer 2x2 → darktable dual demosaic port (RCD detail + VNG-linear
    /// smooth, blended on a Scharr detail mask), the `HighQuality` Bayer
    /// kernel; bit-identical to darktable's dual demosaic at wb=1.
    BayerDual,
    /// Bayer 2x2 → darktable VNG4 (Variable Number of Gradients, 4-colour) port;
    /// full-frame (dcraw lineage). Audit only; the dual uses only its linear
    /// pass.
    BayerVng,
    /// Bayer 2x2 3x3-bilinear net for a sub-margin (<10px) frame; no
    /// real sensor reaches it.
    BayerBilinear,
    /// Bayer 2x2 → native/2 CFA box downsample (darktable `half_size_f`);
    /// interactive preview only.
    BayerHalfSize,
    /// X-Trans → native/3 CFA box downsample (darktable `third_size_xtrans_f`);
    /// interactive preview only.
    XtransThirdSize,
}

/// Baked dispatch policy. When `scale` (target-long / native-long) is set and
/// below the reduction threshold, the interactive preview gets the reduced
/// CFA-downsample kernel; otherwise the full CFA-geometry dispatch —
/// X-Trans → Markesteijn (dt) 1-pass, 3-pass under `HighQuality`; Bayer ≥10px →
/// RCD, the darktable dual (RCD+VNG) under `HighQuality`; Bayer <10px →
/// bilinear. `cfa` is assumed `is_rgb()`.
pub(crate) fn default_method(
    cfa: &CFA,
    width: usize,
    height: usize,
    intent: DemosaicIntent,
    scale: Option<f32>,
) -> DemosaicMethod {
    let is_xtrans = cfa.width > 2 || cfa.height > 2;
    if intent == DemosaicIntent::FastPreview
        && let Some(s) = scale
        && width >= REDUCED_MIN_DIM
        && height >= REDUCED_MIN_DIM
    {
        if is_xtrans && s <= XTRANS_THIRD_SCALE_MAX {
            return DemosaicMethod::XtransThirdSize;
        }
        if !is_xtrans && s <= BAYER_HALF_SCALE_MAX {
            return DemosaicMethod::BayerHalfSize;
        }
    }
    if is_xtrans {
        match intent {
            DemosaicIntent::HighQuality => DemosaicMethod::XtransDt3,
            DemosaicIntent::Reference | DemosaicIntent::FastPreview => DemosaicMethod::XtransDt1,
        }
    } else if width >= 10 && height >= 10 {
        match intent {
            DemosaicIntent::HighQuality => DemosaicMethod::BayerDual,
            DemosaicIntent::Reference | DemosaicIntent::FastPreview => DemosaicMethod::BayerRcd,
        }
    } else {
        DemosaicMethod::BayerBilinear
    }
}

impl DemosaicMethod {
    pub fn from_token(token: &str) -> Option<Self> {
        match token.trim().to_ascii_lowercase().as_str() {
            "xtrans-dt-1" | "xtrans-dt1" => Some(Self::XtransDt1),
            "xtrans-dt-3" | "xtrans-dt3" => Some(Self::XtransDt3),
            "rcd" | "bayer-rcd" => Some(Self::BayerRcd),
            "dual" | "bayer-dual" => Some(Self::BayerDual),
            "vng" | "bayer-vng" => Some(Self::BayerVng),
            "bayer-half" => Some(Self::BayerHalfSize),
            "xtrans-third" => Some(Self::XtransThirdSize),
            _ => None,
        }
    }

    pub(crate) fn supports(self, is_xtrans: bool) -> bool {
        match self {
            Self::XtransDt1 | Self::XtransDt3 | Self::XtransThirdSize => is_xtrans,
            _ => !is_xtrans,
        }
    }
}
