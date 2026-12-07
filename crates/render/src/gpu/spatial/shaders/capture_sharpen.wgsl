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
// Richardson-Lucy update from Richardson (1972) and Lucy (1974).
// RawTherapee CaptureDeconvSharpening (GPL-3.0+) established this capture use.
// Constants and damping mirror operators/detail/capture_sharpen.rs verbatim.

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
@group(0) @binding(1) var<storage, read> p0: array<f32>;
@group(0) @binding(2) var<storage, read> p1: array<f32>;
@group(0) @binding(3) var<storage, read> p2: array<f32>;
@group(0) @binding(4) var<storage, read_write> p3: array<f32>;
@group(0) @binding(5) var<storage, read> p4: array<f32>;
@group(0) @binding(6) var<storage, read_write> rgba: array<vec4<f32>>;

@compute @workgroup_size(16, 16)
fn rl_ratio(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) {
        return;
    }
    let i = gid.y * P.w + gid.x;
    p3[i] = clamp(p0[i] / (p1[i] + P.f0), 0.0, P.f1);
}

@compute @workgroup_size(16, 16)
fn rl_update(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) {
        return;
    }
    let i = gid.y * P.w + gid.x;
    p3[i] = max(p0[i] * p1[i], 0.0);
}

@compute @workgroup_size(16, 16)
fn capture_kick(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) {
        return;
    }
    let i = gid.y * P.w + gid.x;
    let weight = P.f0 * p4[i];
    if (weight <= 0.0) {
        return;
    }
    let cap = P.f1 * abs(p0[i] - p2[i]);
    let delta = clamp(p1[i] - p0[i], -cap, cap);
    let kick = delta * weight;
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
