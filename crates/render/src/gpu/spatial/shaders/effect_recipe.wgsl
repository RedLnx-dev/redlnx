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
// Layer-recipe primitives; the contract lives in
// `operators/effect/recipe.rs`.

const RECIPE_GAMMA: f32 = 2.19921875;

fn recipe_encode1(v: f32) -> f32 {
    return sign(v) * pow(abs(v), 1.0 / RECIPE_GAMMA);
}

fn recipe_encode(v: vec3<f32>) -> vec3<f32> {
    return sign(v) * pow(abs(v), vec3<f32>(1.0 / RECIPE_GAMMA));
}

fn recipe_decode(v: vec3<f32>) -> vec3<f32> {
    return sign(v) * pow(abs(v), vec3<f32>(RECIPE_GAMMA));
}

fn recipe_screen(base: vec3<f32>, layer: vec3<f32>) -> vec3<f32> {
    return base + layer * max(vec3<f32>(1.0) - base, vec3<f32>(0.0));
}

fn recipe_light_layer(v: f32) -> f32 {
    return v / sqrt(1.0 + v * v);
}

fn recipe_multiply(base: vec3<f32>, layer: vec3<f32>) -> vec3<f32> {
    return base * min(layer, vec3<f32>(1.0));
}

fn recipe_levels_black(v: f32, black: f32) -> f32 {
    return max((v - black) / max(1.0 - black, 0.05), 0.0);
}
