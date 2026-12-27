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

//! Geometric provenance of the un-oriented, pre-crop mask producer frame.

use redlnx_common::{ChromaticAberrationSettings, FilmNegativeSettings, LensCorrections};
use redlnx_render::operators::basic::film_negative;
use redlnx_render::operators::geometry::lens::ResolvedLensCorrection;

/// Tier-independent provenance: color edits preserve the chosen selection. The
/// inversion of a film negative does not, on or off: the models read another
/// picture. `source_tag` is the full tagged content fingerprint, never a
/// thumbnail key.
pub fn geometry_key(
    source_tag: &str,
    lens: &LensCorrections,
    negative: &FilmNegativeSettings,
    resolved: Option<&ResolvedLensCorrection>,
) -> String {
    // Lateral CA moves no scene content: every CA control is read at a fixed
    // value, so tuning it keeps the masks. The switch stays pinned on, the
    // value saved keys were hashed with (no manual shift, full profile scale).
    let defaults = LensCorrections::default();
    let lens = &LensCorrections {
        profile_ca_scale: defaults.profile_ca_scale,
        chromatic_aberration: ChromaticAberrationSettings {
            remove_chromatic_aberration: true,
            ..defaults.chromatic_aberration
        },
        ..lens.clone()
    };
    let mut hash = blake3::Hasher::new();
    hash.update(b"redlnx-mask-geometry-v1\0");
    hash.update(&(source_tag.len() as u64).to_le_bytes());
    hash.update(source_tag.as_bytes());
    hash.update(&[
        u8::from(lens.enable_profile_corrections),
        u8::from(lens.enable_profile_corrections && lens.auto_scale),
        u8::from(lens.chromatic_aberration.remove_chromatic_aberration),
    ]);
    for value in [
        lens.manual.distortion.clamp(-100.0, 100.0),
        lens.manual.distortion_midpoint.clamp(5.0, 100.0),
        lens.manual.center_x.clamp(-1.0, 1.0),
        lens.manual.center_y.clamp(-1.0, 1.0),
        lens.chromatic_aberration.red_cyan.clamp(-100.0, 100.0),
        lens.chromatic_aberration.blue_yellow.clamp(-100.0, 100.0),
    ] {
        hash.update(&value.to_bits().to_le_bytes());
    }
    hash.update(
        resolved
            .unwrap_or(&ResolvedLensCorrection::default())
            .geometry_fingerprint(lens)
            .as_bytes(),
    );
    // Hashed only when on: the keys saved without an inversion stand.
    if !film_negative::is_identity(negative) {
        hash.update(b"film-negative-positive\0");
    }
    format!("blake3:{}", hash.finalize().to_hex())
}

#[cfg(test)]
#[path = "mask_geometry_tests.rs"]
mod tests;
