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
// Output-sharpen threshold-ramp kick; the gaussian USM band is shared plumbing.

struct Params {
    w: u32,
    h: u32,
    dw: u32,
    dh: u32,
    s: u32,
    radius: u32,
    pad0: u32,
    pad1: u32,
    f0: f32,
    f1: f32,
    f2: f32,
    f3: f32,
};

@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read_write> rgba: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> luma: array<f32>;
@group(0) @binding(3) var<storage, read> blurred: array<f32>;

@compute @workgroup_size(16, 16)
fn output_sharpen_kick(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) {
        return;
    }
    let i = gid.y * P.w + gid.x;
    let detail = luma[i] - blurred[i];
    var weight = 1.0;
    if (P.f1 > 0.0) {
        weight = clamp((abs(detail) - P.f1) / max(P.f1, 1.0e-3), 0.0, 1.0);
    }
    let kick = detail * P.f0 * weight;
    let color = rgba[i];
    rgba[i] = vec4<f32>(add_luma_delta(color.xyz, kick), color.w);
}

// Change the working luma by `delta` along the pixel's chromaticity
// (color::add_luma_delta): a negative delta decays it by exp(delta / luma).
fn add_luma_delta(c: vec3<f32>, delta: f32) -> vec3<f32> {
    let luma = dot(c, vec3<f32>(0.2627, 0.6780, 0.0593));
    if (luma <= 0.0) {
        return c + vec3<f32>(delta);
    }
    var goal = luma + delta;
    if (delta < 0.0) {
        goal = luma * exp(delta / luma);
    }
    return c * (goal / luma);
}
