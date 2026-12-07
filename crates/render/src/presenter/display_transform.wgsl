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
// The display transform, single-sourced.
//
// The surface draw and the scopes read-out must agree, or the histogram
// describes a frame the screen never showed. WGSL has no include: the Rust side
// prepends this file to each shader that needs it.
//
// No dither: it breaks banding on a surface but would falsify a measurement.

fn cm_apply(rgb: vec3<f32>, m0: vec3<f32>, m1: vec3<f32>, m2: vec3<f32>) -> vec3<f32> {
    return clamp(
        vec3(dot(m0, rgb), dot(m1, rgb), dot(m2, rgb)),
        vec3(0.0),
        vec3(1.0),
    );
}

fn srgb_oetf(c: f32) -> f32 {
    let cc = clamp(c, 0.0, 1.0);
    return select(12.92 * cc, 1.055 * pow(cc, 1.0 / 2.4) - 0.055, cc > 0.0031308);
}

fn srgb_oetf3(rgb: vec3<f32>) -> vec3<f32> {
    return vec3(srgb_oetf(rgb.r), srgb_oetf(rgb.g), srgb_oetf(rgb.b));
}

/// Undithered 8-bit code for measurements. `floor(x + 0.5)`, not `round(x)`:
/// WGSL rounds halves to even, Rust away from zero, and the CPU is the
/// reference.
fn display_code(rgb: vec3<f32>) -> vec3<u32> {
    let scaled = srgb_oetf3(rgb) * 255.0;
    return vec3<u32>(floor(clamp(scaled, vec3(0.0), vec3(255.0)) + 0.5));
}
