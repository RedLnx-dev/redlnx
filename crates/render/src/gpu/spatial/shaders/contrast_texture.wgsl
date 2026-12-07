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
// Device stages of the contrast & texture pyramid
// (`operators::basic::contrast_texture`, the reference): norm-2 luminance, one
// EIGF level that accumulates its EV detail and steps the noise bias, and the
// final RGB multiplier. The EIGF fit upsamples the low-res mean and variance,
// as `filters::eigf_filter_self` does, so variance is taken at every tap.
// Bounded dispatches use y_base/y_count and preserve global addressing.

struct Params {
    w: u32,
    h: u32,
    dw: u32,
    dh: u32,
    s: u32,
    radius: u32,
    y_base: u32,
    y_count: u32,
    f0: f32,
    f1: f32,
    f2: f32,
    f3: f32,
};

@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read_write> rgba: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> mean: array<f32>;
@group(0) @binding(4) var<storage, read> correlation: array<f32>;
@group(0) @binding(5) var<storage, read_write> lowpass: array<f32>;
@group(0) @binding(6) var<storage, read_write> corrections: array<f32>;

const NORM_MIN: f32 = 1.5258789e-5;
const MAX_DETAIL_EV: f32 = 5.0;

@compute @workgroup_size(16, 16)
fn ct_luma(@builtin(global_invocation_id) gid: vec3<u32>) {
    let count = select(P.h, P.y_count, P.y_count > 0u);
    let y = P.y_base + gid.y;
    if (gid.x >= P.w || gid.y >= count || y >= P.h) {
        return;
    }
    let i = y * P.w + gid.x;
    let color = rgba[i].xyz;
    lowpass[i] = sqrt(dot(color, color)) * 0.57735026 + P.f0;
}

// Low-res variance at one tap; `flat` marks a level whose box passes were all
// zero-radius (the plane is its own mean, variance 0).
fn tap_variance(index: u32, flat: bool) -> f32 {
    if (flat) {
        return 0.0;
    }
    let m = mean[index];
    return max(correlation[index] - m * m, 0.0);
}

struct Tap {
    i0: u32,
    i1: u32,
    f: f32,
};

// The bilinear taps of coordinate `p` on a low-res axis of `n` samples, at
// (p + 0.5) / s - 0.5 border-clamped as the CPU upsample. The position is taken
// inside p's own block, so the weights depend on p mod s alone: a region that
// starts on a multiple of s interpolates with the canvas's weights.
fn axis_tap(p: u32, n: u32) -> Tap {
    let block = p / P.s;
    let t = (f32(p % P.s) + 0.5) / f32(P.s) - 0.5;
    var i0 = block;
    var f = t;
    if (t < 0.0) {
        if (block == 0u) {
            return Tap(0u, min(1u, n - 1u), 0.0);
        }
        i0 = block - 1u;
        f = t + 1.0;
    }
    if (i0 >= n - 1u) {
        return Tap(n - 1u, n - 1u, 0.0);
    }
    return Tap(i0, i0 + 1u, f);
}

struct Level {
    wiener: f32,
    detail: f32,
    average: f32,
    variance: f32,
};

// One EIGF level at pixel (x, y): steps the lowpass and returns the level's
// Wiener gain, EV detail and the local mean and variance of its fit.
fn level_terms(i: u32, x: u32, y: u32, flat: bool) -> Level {
    let ty = axis_tap(y, P.dh);
    let tx = axis_tap(x, P.dw);
    let fx = tx.f;
    let fy = ty.f;
    let a00 = ty.i0 * P.dw + tx.i0;
    let a01 = ty.i0 * P.dw + tx.i1;
    let a10 = ty.i1 * P.dw + tx.i0;
    let a11 = ty.i1 * P.dw + tx.i1;
    let mean_top = mean[a00] + fx * (mean[a01] - mean[a00]);
    let mean_bottom = mean[a10] + fx * (mean[a11] - mean[a10]);
    let average = mean_top + fy * (mean_bottom - mean_top);
    let v00 = tap_variance(a00, flat);
    let v01 = tap_variance(a01, flat);
    let v10 = tap_variance(a10, flat);
    let v11 = tap_variance(a11, flat);
    let var_top = v00 + fx * (v01 - v00);
    let var_bottom = v10 + fx * (v11 - v10);
    let variance = var_top + fy * (var_bottom - var_top);

    let pixel = lowpass[i];
    let normalized = variance / max(average * pixel, 1e-6);
    let a = normalized / (normalized + P.f1);
    let smoothed = max(pixel * a + average - a * average, NORM_MIN);

    let noise_bias = P.f2;
    let power = smoothed * smoothed;
    let wiener = max(power - noise_bias * noise_bias, 0.0) / max(power, NORM_MIN);
    let detail = clamp(log2(max(pixel, NORM_MIN)) - log2(max(smoothed, NORM_MIN)), -MAX_DETAIL_EV, MAX_DETAIL_EV);
    lowpass[i] = smoothed - P.f3;
    return Level(wiener, detail, average, variance);
}

// P.radius = 1 marks a flat level (`tap_variance`).
@compute @workgroup_size(16, 16)
fn ct_level(@builtin(global_invocation_id) gid: vec3<u32>) {
    let count = select(P.h, P.y_count, P.y_count > 0u);
    let y = P.y_base + gid.y;
    if (gid.x >= P.w || gid.y >= count || y >= P.h) {
        return;
    }
    let i = y * P.w + gid.x;
    let terms = level_terms(i, gid.x, y, P.radius == 1u);
    corrections[i] = corrections[i] + P.f0 * terms.wiener * terms.detail;
}

// `ct_level` weighted by the level's edge gate
// (`contrast_texture::edge_gate`) on the fit's own mean and variance; P.radius
// holds the bits of nu. Flat levels (gate 1) take `ct_level`.
@compute @workgroup_size(16, 16)
fn ct_level_gated(@builtin(global_invocation_id) gid: vec3<u32>) {
    let count = select(P.h, P.y_count, P.y_count > 0u);
    let y = P.y_base + gid.y;
    if (gid.x >= P.w || gid.y >= count || y >= P.h) {
        return;
    }
    let i = y * P.w + gid.x;
    let terms = level_terms(i, gid.x, y, false);
    let x = terms.variance / max(terms.average * terms.average, NORM_MIN) / bitcast<f32>(P.radius);
    let gate = 1.0 / (1.0 + x * x);
    corrections[i] = corrections[i] + P.f0 * gate * terms.wiener * terms.detail;
}

@compute @workgroup_size(16, 16)
fn ct_apply(@builtin(global_invocation_id) gid: vec3<u32>) {
    let count = select(P.h, P.y_count, P.y_count > 0u);
    let y = P.y_base + gid.y;
    if (gid.x >= P.w || gid.y >= count || y >= P.h) {
        return;
    }
    let i = y * P.w + gid.x;
    let pixel = rgba[i];
    rgba[i] = vec4<f32>(pixel.xyz * exp2(corrections[i]), pixel.w);
}
