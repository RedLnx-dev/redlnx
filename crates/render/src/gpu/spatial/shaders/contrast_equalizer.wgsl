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
// Streaming six-scale B3 a-trous transform for the resident contrast equalizer.
// Packed state holds the running coarse planes and reconstruction accumulators.
// Chroma is linear; luma carries the CPU reference's bilateral range weighting.
// Scene-linear RGB remains unclamped throughout reconstruction.

struct Params {
    dims: vec4<u32>,
    luma: vec4<f32>,
    gains: vec4<f32>,
};

@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read_write> rgba: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> state_in: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> state_out: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read_write> horizontal_out: array<vec2<f32>>;
@group(0) @binding(5) var<storage, read> horizontal_in: array<vec2<f32>>;

const B3: array<f32, 5> = array<f32, 5>(0.0625, 0.25, 0.375, 0.25, 0.0625);
const OFFSETS: array<i32, 5> = array<i32, 5>(-2, -1, 0, 1, 2);

fn in_bounds(gid: vec3<u32>) -> bool {
    return gid.x < P.dims.x && gid.y < P.dims.y;
}

fn index(x: u32, y: u32) -> u32 {
    return y * P.dims.x + x;
}

fn luma(rgb: vec3<f32>) -> f32 {
    return P.luma.x * rgb.x + P.luma.y * rgb.y + P.luma.z * rgb.z;
}

// noise_reduction::chroma_luma_scale: carries a level's chroma to the pixel's luma.
fn chroma_luma_scale(y: f32, y_smooth: f32) -> f32 {
    if (y_smooth > 1e-6) {
        return clamp(y / y_smooth, 0.0, 1.0);
    }
    return 1.0;
}

// Chroma runs once per channel, Cb then Cr (dims.w = 0 or 1), so the state holds
// (channel level, luma level, band accumulator, pixel luma).
fn chroma_channel(rgb: vec3<f32>, y: f32) -> f32 {
    if (P.dims.w == 0u) {
        return (rgb.z - y) / (2.0 * (1.0 - P.luma.z));
    }
    return (rgb.x - y) / (2.0 * (1.0 - P.luma.x));
}

@compute @workgroup_size(16, 16)
fn init_chroma(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!in_bounds(gid)) {
        return;
    }
    let i = index(gid.x, gid.y);
    let rgb = rgba[i].xyz;
    let y = luma(rgb);
    state_out[i] = vec4<f32>(chroma_channel(rgb, y), y, 0.0, y);
}

@compute @workgroup_size(16, 16)
fn chroma_horizontal(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!in_bounds(gid)) {
        return;
    }
    let x = i32(gid.x);
    let y = gid.y;
    let width = i32(P.dims.x);
    let step = i32(P.dims.z);
    var value = vec2<f32>(0.0);
    for (var tap = 0u; tap < 5u; tap++) {
        let sx = u32(clamp(x + OFFSETS[tap] * step, 0, width - 1));
        value += B3[tap] * state_in[index(sx, y)].xy;
    }
    horizontal_out[index(gid.x, y)] = value;
}

@compute @workgroup_size(16, 16)
fn chroma_vertical(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!in_bounds(gid)) {
        return;
    }
    let x = gid.x;
    let y = i32(gid.y);
    let height = i32(P.dims.y);
    let step = i32(P.dims.z);
    var low = vec2<f32>(0.0);
    for (var tap = 0u; tap < 5u; tap++) {
        let sy = u32(clamp(y + OFFSETS[tap] * step, 0, height - 1));
        low += B3[tap] * horizontal_in[index(x, sy)];
    }
    let i = index(x, gid.y);
    let current = state_in[i];
    let fine = current.x * chroma_luma_scale(current.w, current.y);
    let coarse = low.x * chroma_luma_scale(current.w, low.y);
    state_out[i] = vec4<f32>(low, current.z + P.gains.x * (fine - coarse), current.w);
}

@compute @workgroup_size(16, 16)
fn compose_chroma(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!in_bounds(gid)) {
        return;
    }
    let i = index(gid.x, gid.y);
    let original = rgba[i];
    let state = state_in[i];
    let y = luma(original.xyz);
    let chroma = state.x * chroma_luma_scale(state.w, state.y) + state.z;
    var r = original.x;
    var b = original.z;
    if (P.dims.w == 0u) {
        b = y + 2.0 * (1.0 - P.luma.z) * chroma;
    } else {
        r = y + 2.0 * (1.0 - P.luma.x) * chroma;
    }
    let g = (y - P.luma.x * r - P.luma.z * b) / P.luma.y;
    rgba[i] = vec4<f32>(bound_push_to_ap1(original.xyz, vec3<f32>(r, g, b)), original.w);
}

@compute @workgroup_size(16, 16)
fn init_luma(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!in_bounds(gid)) {
        return;
    }
    let i = index(gid.x, gid.y);
    state_out[i] = vec4<f32>(luma(rgba[i].xyz), 0.0, 0.0, 0.0);
}

@compute @workgroup_size(16, 16)
fn luma_horizontal(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!in_bounds(gid)) {
        return;
    }
    let x = i32(gid.x);
    let y = gid.y;
    let width = i32(P.dims.x);
    let step = i32(P.dims.z);
    let center = state_in[index(gid.x, y)].x;
    var value = 0.0;
    var weight_sum = 0.0;
    for (var tap = 0u; tap < 5u; tap++) {
        let sx = u32(clamp(x + OFFSETS[tap] * step, 0, width - 1));
        let sample = state_in[index(sx, y)].x;
        let delta = sample - center;
        let weight = B3[tap] * exp(-(delta * delta) * P.luma.w);
        value += weight * sample;
        weight_sum += weight;
    }
    horizontal_out[index(gid.x, y)] = vec2<f32>(value / weight_sum, 0.0);
}

@compute @workgroup_size(16, 16)
fn luma_vertical(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!in_bounds(gid)) {
        return;
    }
    let x = gid.x;
    let y = i32(gid.y);
    let height = i32(P.dims.y);
    let step = i32(P.dims.z);
    let center = horizontal_in[index(x, gid.y)].x;
    var value = 0.0;
    var weight_sum = 0.0;
    for (var tap = 0u; tap < 5u; tap++) {
        let sy = u32(clamp(y + OFFSETS[tap] * step, 0, height - 1));
        let sample = horizontal_in[index(x, sy)].x;
        let delta = sample - center;
        let weight = B3[tap] * exp(-(delta * delta) * P.luma.w);
        value += weight * sample;
        weight_sum += weight;
    }
    let i = index(x, gid.y);
    let low = value / weight_sum;
    let detail = state_in[i].x - low;
    let t = clamp(abs(detail) / P.gains.z, 0.0, 1.0);
    let edge_weight = t * t * (3.0 - 2.0 * t);
    let gain = P.gains.x + (P.gains.y - 1.0) * edge_weight;
    state_out[i] = vec4<f32>(low, 0.0, state_in[i].z + gain * detail, 0.0);
}

@compute @workgroup_size(16, 16)
fn compose_luma(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!in_bounds(gid)) {
        return;
    }
    let i = index(gid.x, gid.y);
    let original = rgba[i];
    let delta = state_in[i].x + state_in[i].z - luma(original.xyz);
    rgba[i] = vec4<f32>(add_luma_delta(original.xyz, delta), original.w);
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
