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
// Bake an operator chain into a 3D LUT. A chain is any `Fn(&mut LinearImage)`
// applying a subset of the develop operators (the render is a fixed call
// sequence with no first-class Chain type). The bake feeds the identity input
// lattice through the chain once and captures the output as the cube.
//
// Faithful only for pixel-wise operators (exposure, white balance, contrast,
// tone curve, colour grading in linear space...). Operators that read
// neighbours or absolute position see a synthetic NxNxN lattice image, not a
// photo, so their output is meaningless; the same limit is stated in mod.rs.

use super::{Lut3D, lattice_coords};
use crate::pipeline::LinearImage;

/// Identity input lattice as a `LinearImage`: `size^3` pixels in `.cube` data
/// order (red fastest), each pixel set to its input-domain coordinate. The
/// shape is `size x size^2` — arbitrary, since only the per-pixel order
/// matters for a pixel-wise chain.
pub fn identity_lattice_image(
    size: usize,
    domain_min: [f32; 3],
    domain_max: [f32; 3],
) -> LinearImage {
    LinearImage {
        width: size as u32,
        height: (size * size) as u32,
        pixels: lattice_coords(size, domain_min, domain_max),
    }
}

/// Bake `chain` into a unit-domain (`[0, 1]`) cube of side `size` (N). The
/// common case; use [`bake_lut_from_chain_domain`] for HDR headroom.
pub fn bake_lut_from_chain<F>(chain: F, size: usize) -> Lut3D
where
    F: Fn(&mut LinearImage),
{
    bake_lut_from_chain_domain(chain, size, [0.0; 3], [1.0; 3])
}

/// Bake `chain` into a cube of side `size` over an explicit input domain. A
/// wider `domain_max` (e.g. `4.0` ~ +2 EV) lets the cube capture linear
/// highlights above 1.0 instead of clamping them at lookup time.
pub fn bake_lut_from_chain_domain<F>(
    chain: F,
    size: usize,
    domain_min: [f32; 3],
    domain_max: [f32; 3],
) -> Lut3D
where
    F: Fn(&mut LinearImage),
{
    bake_lut_from_chain_encoded(
        chain,
        size,
        domain_min,
        domain_max,
        super::LutEncoding::Linear,
    )
}

/// The chain receives linear pixels; the cube retains the chosen sampling transfer.
pub fn bake_lut_from_chain_encoded<F>(
    chain: F,
    size: usize,
    domain_min: [f32; 3],
    domain_max: [f32; 3],
    encoding: super::LutEncoding,
) -> Lut3D
where
    F: Fn(&mut LinearImage),
{
    let mut img = identity_lattice_image(size, domain_min, domain_max);
    if encoding == super::LutEncoding::Srgb {
        for pixel in &mut img.pixels {
            *pixel = pixel.map(crate::color::srgb_decode);
        }
    }
    chain(&mut img);
    if encoding == super::LutEncoding::Srgb {
        // Unlike the display encoder, retain negative/HDR output nodes.
        for pixel in &mut img.pixels {
            *pixel = pixel.map(|v| {
                if v <= 0.0031308 {
                    12.92 * v
                } else {
                    1.055 * v.powf(1.0 / 2.4) - 0.055
                }
            });
        }
    }
    // A pixel-wise chain preserves dimensions; a geometric one (crop/resize)
    // is outside the bake domain. Debug-only assert: in release apply_3d_lut
    // no-ops a malformed cube.
    debug_assert_eq!(
        img.pixels.len(),
        size * size * size,
        "bake chain changed pixel count: not a pixel-wise operator set"
    );
    Lut3D {
        size,
        domain_min,
        domain_max,
        title: None,
        data: img.pixels,
        encoding,
    }
}
