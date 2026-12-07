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
// Bake the look transform (transfer.rs) into a 3D LUT and emit the Layer-2
// `LookLayer { lut_ref, weight }` vehicle. Pure reuse of the render infra: the
// transform is fed through `bake_lut_from_chain` (the same lattice bake the
// operator chain uses) and serialised with `write_cube` (`.cube`, lossless
// round-trip).
//
// The LUT is a pixel-wise RGB->RGB map, so it carries the colour/tone look
// only; spatial style stays a separate layer (the LUT limit declared in
// render's lut3d/mod.rs).

use std::io::BufWriter;
use std::path::Path;

use rayon::prelude::*;
use redlnx_common::LookLayer;
use redlnx_render::{LinearImage, Lut3D, bake_lut_from_chain, write_cube};

use super::neutral::NeutralReference;
use super::signature::LookSignature;
use super::transfer::look_transform;

/// Conventional cube side. 33^3 is the common `.cube` default — the standard
/// accuracy/size trade-off; trilinear interpolation over it reproduces the
/// smooth OkLab transform to well within the gate tolerance.
pub const DEFAULT_LUT_SIZE: usize = 33;

/// Bake the look for `sig` (relative to `neutral`) into a unit-domain cube.
pub fn bake_look_lut(neutral: &NeutralReference, sig: &LookSignature, size: usize) -> Lut3D {
    let t = look_transform(neutral, sig);
    bake_lut_from_chain(
        move |img: &mut LinearImage| {
            img.pixels.par_iter_mut().for_each(|px| *px = t(*px));
        },
        size,
    )
}

/// Build the Layer-2 `LookLayer` reference: the `lut_ref` id the render layer
/// resolves to the cube, plus the cluster's blend `weight` (confidence).
pub fn look_layer(lut_ref: impl Into<String>, weight: f32) -> LookLayer {
    LookLayer {
        lut_ref: lut_ref.into(),
        weight: weight.clamp(0.0, 1.0),
    }
}

/// Write `lut` as a `.cube` file at `path`.
pub fn write_lut_file(lut: &Lut3D, path: &Path) -> Result<(), String> {
    let file =
        std::fs::File::create(path).map_err(|e| format!("create {}: {e}", path.display()))?;
    let mut w = BufWriter::new(file);
    write_cube(lut, &mut w).map_err(|e| format!("write {}: {e}", path.display()))
}
