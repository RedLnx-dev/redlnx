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
// Hald CLUT (PNG-encoded 3D LUT) loader -> `Lut3D`, the common format of
// film-emulation LUT packs.
//
// Inspired by RawTherapee `rtengine/clutstore.cc` `HaldCLUT::getRGB()` (GPL-3):
// the format is open/published, this is an original implementation — only the
// format understanding is borrowed, not the code.
//
// Format: a square PNG. `level = round(cbrt(side))`; the cube resolution per
// channel is `res = level * level` (RawTherapee's `level *= level`). So:
//
//   side = level^3   (8/12/16 -> 512/1728/4096)   res = level^2   (-> 64/144/256)
//   total pixels = side^2 = level^6 = res^3        (one pixel per cube node)
//
// Cube nodes are laid out row-major with RED varying fastest, then green, then
// blue -- the `.cube` data order `Lut3D` uses, so the row-major pixel index is
// the `Lut3D` data index:
//
//   p = r + g*res + b*res*res     (r,g,b in [0, res))   ==   Lut3D::index(r,g,b)
//
// (`ri + gi*level + bi*level^2` would address only one PNG row.)
//
// Encoding: samples are normalised to `[0, 1]` in their stored encoding, not
// linearised, so an identity Hald loads as an exact identity. Placing the
// cube in the right working space is the caller's job.

use super::{Lut3D, LutError, apply::apply_3d_lut, bake::bake_lut_from_chain};

/// Decode a Hald CLUT PNG (`bytes`) into a native-resolution [`Lut3D`].
///
/// The PNG must be square with side `level^3`; the resulting cube has side
/// `level^2` (the Hald resolution). PNG samples are normalised to `[0, 1]`
/// over a `[0, 1]` domain — they are NOT linearised (see the module note).
///
/// Errors (never panics) on a non-square image, a side that is not a perfect
/// cube, or a resolution outside `2..=256`.
///
/// Apply the result with [`apply_3d_lut`](super::apply_3d_lut) (full strength)
/// or [`apply_3d_lut_weighted`](super::apply_3d_lut_weighted) (blend toward
/// identity).
pub fn load_hald_clut(bytes: &[u8]) -> Result<Lut3D, LutError> {
    let img = image::load_from_memory(bytes)
        .map_err(|e| LutError::Hald(format!("PNG decode failed: {e}")))?;

    // to_rgb16 upsamples 8-bit losslessly (b -> b*257), so dividing by 65535
    // reproduces b/255 exactly for 8-bit and keeps full precision for 16-bit.
    let rgb = img.to_rgb16();
    let (w, h) = (rgb.width() as usize, rgb.height() as usize);
    if w != h {
        return Err(LutError::Hald(format!(
            "Hald CLUT must be square, got {w}x{h}"
        )));
    }
    let side = w;

    // level = round(cbrt(side)); the cube resolution is level^2.
    let level = (side as f64).cbrt().round() as usize;
    if level == 0 || level * level * level != side {
        return Err(LutError::Hald(format!(
            "side {side} is not a perfect cube (level^3); cannot be a Hald CLUT"
        )));
    }
    let res = level * level;
    if !(2..=256).contains(&res) {
        return Err(LutError::Hald(format!(
            "Hald level {level} gives cube resolution {res}, outside the supported 2..=256 \
             (levels 2..=16 -> resolutions 4..=256)"
        )));
    }

    // Row-major RGB samples ARE the red-fastest cube data: pixel index
    // p = r + g*res + b*res*res == Lut3D::index(r, g, b). One pixel per node.
    let raw = rgb.into_raw(); // Vec<u16>, row-major, 3 per pixel
    let expected = res * res * res; // == side*side, by construction
    debug_assert_eq!(raw.len(), expected * 3);

    const INV_U16_MAX: f32 = 1.0 / 65535.0;
    let data: Vec<[f32; 3]> = raw
        .as_chunks::<3>()
        .0
        .iter()
        .map(|c| {
            [
                c[0] as f32 * INV_U16_MAX,
                c[1] as f32 * INV_U16_MAX,
                c[2] as f32 * INV_U16_MAX,
            ]
        })
        .collect();

    // from_samples re-validates size and the exact size^3 count for free.
    Lut3D::from_samples(res, [0.0; 3], [1.0; 3], data)
}

/// Decode a Hald CLUT and resample it onto a `target_size` cube.
///
/// A native level-16 Hald is a 256^3 cube (~200 MB of samples); callers that
/// want a uniform, memory-light cube (e.g. the [`DEFAULT_SIZE`](super::DEFAULT_SIZE)
/// 33^3 used elsewhere) resample here, through the tetrahedral apply over an
/// identity lattice. Returns the native cube unchanged when sizes match.
pub fn load_hald_clut_resampled(bytes: &[u8], target_size: usize) -> Result<Lut3D, LutError> {
    let native = load_hald_clut(bytes)?;
    if native.size == target_size {
        return Ok(native);
    }
    // Feed the target-size identity lattice through the native cube's own
    // tetrahedral apply and capture the result as the resampled cube.
    let mut lut = bake_lut_from_chain(|img| apply_3d_lut(img, &native), target_size);
    lut.title = native.title;
    Ok(lut)
}
