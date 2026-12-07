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
//! Parameters, errors, and the Rec.2020 luma helper for the local-laplacian path.

use core::fmt;

use super::MAX_LEVELS;
use super::domain::WorkingDomain;
use super::util::{finite_or, sane_positive};

/// D65 / Rec.2020 scene-linear luma coefficients.
///
/// The processor expects luma as input; use these weights upstream to derive
/// it from linear Rec.2020 RGB:
///
/// Y = 0.2627 * R + 0.6780 * G + 0.0593 * B
pub const REC2020_D65_LUMA: [f32; 3] = [0.2627, 0.6780, 0.0593];

/// Compute D65 / Rec.2020 scene-linear luma from one RGB sample.
#[inline(always)]
pub fn rec2020_luma(rgb: [f32; 3]) -> f32 {
    REC2020_D65_LUMA[0].mul_add(
        rgb[0],
        REC2020_D65_LUMA[1].mul_add(rgb[1], REC2020_D65_LUMA[2] * rgb[2]),
    )
}

/// Parameter set matching the local-laplacian path exposed by bilat.c.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LocalContrastParams {
    /// Midtone width / sigma in the normalized working domain.
    ///
    /// darktable's default is 0.5; lower values narrow the midtone band, for
    /// stronger HDR compression.
    pub midtone: f32,

    /// Contrast slope for shadows, equivalent to darktable's local-laplacian
    /// sigma_s parameter.
    pub shadows: f32,

    /// Contrast slope for highlights, equivalent to darktable's local-laplacian
    /// sigma_r parameter.
    pub highlights: f32,

    /// Local detail/clarity amount, equivalent to darktable's detail.
    pub clarity: f32,

    /// Largest pyramid support radius in pixels.
    ///
    /// The full-frame darktable algorithm grows this with image size, which is
    /// costly on RAW-sized frames; 256 keeps the effect local and bounded.
    pub max_radius: usize,

    /// Maximum number of Gaussian/Laplacian pyramid levels.
    pub max_levels: usize,

    /// Internal luma transfer. LogScene { scene_white: 1.0 } is the default
    /// for D65 / Rec.2020 scene-linear luma.
    pub domain: WorkingDomain,
}

impl Default for LocalContrastParams {
    fn default() -> Self {
        Self {
            midtone: 0.5,
            shadows: 0.0,
            highlights: 0.0,
            clarity: 0.33,
            max_radius: 256,
            max_levels: MAX_LEVELS,
            domain: WorkingDomain::default(),
        }
    }
}

impl LocalContrastParams {
    /// Preset close to darktable's "clarity" preset.
    ///
    /// `shadows`/`highlights` are the contrast slopes of the tone curve. At
    /// `1.0` all four branches of `curve_scalar` collapse to `gamma + c = x`,
    /// i.e. an identity base curve: the local-laplacian then applies only the
    /// gaussian-tapered detail term and is halo-free by construction. `Default`
    /// (slopes `0.0`) is a tone-compression base for HDR tone-mapping that
    /// bands/burns highlights as a clarity preset, so this must not delegate to
    /// `Self::default()`.
    pub fn clarity() -> Self {
        Self {
            shadows: 1.0,
            highlights: 1.0,
            ..Self::default()
        }
    }

    #[inline]
    pub(super) fn sanitized(self) -> Self {
        Self {
            midtone: finite_or(self.midtone, 0.5).max(1.0e-4),
            shadows: finite_or(self.shadows, 0.0),
            highlights: finite_or(self.highlights, 0.0),
            clarity: finite_or(self.clarity, 0.0),
            max_radius: self.max_radius.max(1),
            max_levels: self.max_levels.clamp(1, MAX_LEVELS),
            domain: match self.domain {
                WorkingDomain::Linear { scene_white } => WorkingDomain::Linear {
                    scene_white: sane_positive(scene_white),
                },
                WorkingDomain::LogScene { scene_white } => WorkingDomain::LogScene {
                    scene_white: sane_positive(scene_white),
                },
                WorkingDomain::CubeRoot => WorkingDomain::CubeRoot,
            },
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LocalContrastError {
    InvalidDimensions,
    InputTooSmall { expected: usize, actual: usize },
    OutputTooSmall { expected: usize, actual: usize },
    DimensionsOverflow,
}

impl fmt::Display for LocalContrastError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::InvalidDimensions => write!(f, "width and height must be non-zero"),
            Self::InputTooSmall { expected, actual } => {
                write!(
                    f,
                    "input slice too small: expected {expected}, got {actual}"
                )
            }
            Self::OutputTooSmall { expected, actual } => {
                write!(
                    f,
                    "output slice too small: expected {expected}, got {actual}"
                )
            }
            Self::DimensionsOverflow => write!(f, "image dimensions overflow usize"),
        }
    }
}

impl std::error::Error for LocalContrastError {}
