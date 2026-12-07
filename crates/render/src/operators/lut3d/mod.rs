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
// 3D LUT infrastructure — Scenario A, Layer 1 of the three-layer style
// representation contract.
//
// A `Lut3D` is an NxNxN cube of output RGB samples on a regular input
// lattice: the "bake" runs a chain of develop operators once on the lattice
// and replaces it with one tetrahedral lookup per pixel. Post-look cubes are
// also applied at the display seam.
//
// A 3D LUT captures only a pixel-wise RGB->RGB mapping. Operators that read
// neighbours or position (blur, sharpening, noise reduction, local contrast,
// vignette, grain, masks, geometry) do not bake; spatial style is Layer 3.

pub mod apply;
pub mod bake;
pub mod cube;
pub mod hald;

pub use apply::{apply_3d_lut, apply_3d_lut_weighted};
pub use bake::{bake_lut_from_chain, bake_lut_from_chain_domain, identity_lattice_image};
pub use cube::{from_cube_str, read_cube, to_cube_string, write_cube};
pub use hald::{load_hald_clut, load_hald_clut_resampled};

// Shared test fixture: a pure per-pixel `×2^ev` op the bake reproduces
// exactly.
#[cfg(test)]
pub(crate) fn test_exposure(image: &mut crate::pipeline::LinearImage, ev: f32) {
    let factor = 2.0_f32.powf(ev);
    for px in &mut image.pixels {
        px[0] *= factor;
        px[1] *= factor;
        px[2] *= factor;
    }
}

/// Conventional 3D-LUT side length. 33^3 = 35 937
/// samples — the standard accuracy/size trade-off for a colour-grade cube.
pub const DEFAULT_SIZE: usize = 33;

/// Cube of output RGB samples on a regular input lattice. `data` holds
/// `size^3` entries with the RED axis varying fastest, then green, then blue
/// (the `.cube` data order):
///
/// ```text
/// index(r, g, b) = r + g*size + b*size*size
/// ```
///
/// Inputs are normalised against `[domain_min, domain_max]` per channel
/// before lookup; outputs are unbounded `f32` (highlights may exceed 1.0).
/// Its producer and application seam must agree on the primaries; current
/// uses include a linear Rec.2020-to-display batch bake and display sRGB
/// post-look cubes. `encoding` says which transfer the cube indexes.
#[derive(Clone, Debug, PartialEq)]
pub struct Lut3D {
    pub size: usize,
    pub domain_min: [f32; 3],
    pub domain_max: [f32; 3],
    pub title: Option<String>,
    pub data: Vec<[f32; 3]>,
    pub encoding: LutEncoding,
}

/// The transfer a cube's input and output are written in.
///
/// `Linear` cubes index the seam's linear values directly. `Srgb` cubes were
/// authored on sRGB-encoded values, as grading `.cube` files are: the apply
/// encodes each pixel before the lookup and decodes the result, so the lattice
/// keeps its spacing where the author placed it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LutEncoding {
    #[default]
    Linear,
    Srgb,
}

impl Lut3D {
    /// Identity LUT over the unit domain: a (near-)passthrough under
    /// tetrahedral lookup for inputs inside `[0, 1]`.
    pub fn identity(size: usize) -> Self {
        let domain_min = [0.0; 3];
        let domain_max = [1.0; 3];
        Self {
            size,
            domain_min,
            domain_max,
            title: None,
            data: lattice_coords(size, domain_min, domain_max),
            encoding: LutEncoding::Linear,
        }
    }

    /// Build from raw samples, validating `size >= 2` and an exact `size^3`
    /// sample count.
    pub fn from_samples(
        size: usize,
        domain_min: [f32; 3],
        domain_max: [f32; 3],
        data: Vec<[f32; 3]>,
    ) -> Result<Self, LutError> {
        if size < 2 {
            return Err(LutError::Size(size));
        }
        let expected = size * size * size;
        if data.len() != expected {
            return Err(LutError::SampleCount {
                expected,
                got: data.len(),
            });
        }
        Ok(Self {
            size,
            domain_min,
            domain_max,
            title: None,
            data,
            encoding: LutEncoding::Linear,
        })
    }

    /// Flat index of lattice node `(r, g, b)` (red fastest).
    #[inline]
    pub fn index(&self, r: usize, g: usize, b: usize) -> usize {
        r + g * self.size + b * self.size * self.size
    }

    /// Output sample at integer lattice node `(r, g, b)` — no interpolation.
    #[inline]
    pub fn at(&self, r: usize, g: usize, b: usize) -> [f32; 3] {
        self.data[self.index(r, g, b)]
    }

    /// Number of stored samples (`size^3` for a well-formed cube).
    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }
}

/// Input-lattice coordinates in domain space, in `.cube` data order (red
/// fastest). Shared by the identity LUT and the bake's identity image.
pub(crate) fn lattice_coords(
    size: usize,
    domain_min: [f32; 3],
    domain_max: [f32; 3],
) -> Vec<[f32; 3]> {
    let denom = (size.max(2) - 1) as f32;
    let mut data = Vec::with_capacity(size * size * size);
    for b in 0..size {
        let bv = domain_min[2] + (b as f32 / denom) * (domain_max[2] - domain_min[2]);
        for g in 0..size {
            let gv = domain_min[1] + (g as f32 / denom) * (domain_max[1] - domain_min[1]);
            for r in 0..size {
                let rv = domain_min[0] + (r as f32 / denom) * (domain_max[0] - domain_min[0]);
                data.push([rv, gv, bv]);
            }
        }
    }
    data
}

/// Errors from constructing, parsing, or serialising a [`Lut3D`].
#[derive(Debug, thiserror::Error)]
pub enum LutError {
    #[error("invalid LUT size {0} (must be in 2..=256)")]
    Size(usize),
    #[error("sample count mismatch: expected {expected}, got {got}")]
    SampleCount { expected: usize, got: usize },
    #[error("malformed .cube: {0}")]
    Parse(String),
    #[error("malformed Hald CLUT: {0}")]
    Hald(String),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}
