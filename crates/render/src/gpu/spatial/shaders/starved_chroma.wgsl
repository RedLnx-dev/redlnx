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
// Kernels of the detail::starved_chroma GPU port. The chroma split and the
// sigma-3 blur are the shared plumbing (nr_chroma_split + push_gaussian_blur);
// what lives here is the probe the threshold's median is taken on
// (starved_chroma_stats.wgsl) and the shrink that writes the frame. Both
// mirror the CPU operator primitive by primitive.

struct Params {
    w: u32,
    h: u32,
    stride: u32,
    samples: u32,
    ramp_lo: f32,
    ramp_hi: f32,
    pad1: f32,
    pad2: f32,
    luma_r: f32,
    luma_g: f32,
    luma_b: f32,
    pad0: f32,
};

@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read_write> rgba: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> cb: array<f32>;
@group(0) @binding(3) var<storage, read> cr: array<f32>;
@group(0) @binding(4) var<storage, read> cb_blur: array<f32>;
@group(0) @binding(5) var<storage, read> cr_blur: array<f32>;
@group(0) @binding(6) var<storage, read_write> probe: array<f32>;
@group(0) @binding(7) var<storage, read> luma_blur: array<f32>;
// The admission and the threshold the stats passes left on the device.
@group(0) @binding(8) var<storage, read> admission: array<u32>;
@group(0) @binding(9) var<storage, read> mad: array<u32>;

// Words of those buffers (starved_chroma_stats.wgsl).
const STRENGTH: u32 = 10u;
const THRESHOLD: u32 = 4u;

// `1 - min/max` through the smoothstep, exactly starved_chroma::starvation_ramp.
// The `!(mx > 0.0)` form also catches a NaN max, which no comparison would.
fn starvation_ramp(px: vec3<f32>) -> f32 {
    let mx = max(px.x, max(px.y, px.z));
    if (!(mx > 0.0) || !(mx < 3.40282347e+38)) {
        return 0.0;
    }
    let mn = max(min(px.x, min(px.y, px.z)), 0.0);
    let starvation = 1.0 - mn / mx;
    let u = clamp((starvation - P.ramp_lo) / (P.ramp_hi - P.ramp_lo), 0.0, 1.0);
    return u * u * (3.0 - 2.0 * u);
}

// One probed sample per PROBE_STRIDE pixels of the flat lattice, the same
// lattice starved_chroma::residual_scale walks. A pixel outside the starved
// population writes a negative sentinel, which the median leaves out as the
// CPU's filter does.
@compute @workgroup_size(16, 16)
fn starved_probe(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) {
        return;
    }
    let i = gid.y * P.w + gid.x;
    if (i % P.stride != 0u) {
        return;
    }
    let j = i / P.stride;
    if (j >= P.samples) {
        return;
    }
    if (starvation_ramp(rgba[i].xyz) >= 1.0) {
        probe[j] = max(abs(cb[i] - cb_blur[i]), abs(cr[i] - cr_blur[i]));
    } else {
        probe[j] = -1.0;
    }
}

// Soft-threshold toward the local mean, weighted by the starvation ramp, luma
// recomposed from the untouched Y. A pixel the ramp leaves at zero is not
// written: that is the bit-exact neutral contract, and it is why the early
// return is a return and not a weight of 0. A refused frame has a strength of
// 0, so no pixel is written.
@compute @workgroup_size(16, 16)
fn starved_shrink(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) {
        return;
    }
    let i = gid.y * P.w + gid.x;
    let c = rgba[i];
    let weight = bitcast<f32>(admission[STRENGTH]) * starvation_ramp(c.xyz);
    if (weight <= 0.0) {
        return;
    }
    let threshold = bitcast<f32>(mad[THRESHOLD]);
    let y = P.luma_r * c.x + P.luma_g * c.y + P.luma_b * c.z;
    // noise_reduction::chroma_luma_scale: the local mean's chromaticity at this luma.
    var to_pixel = 1.0;
    if (luma_blur[i] > 1e-6) {
        to_pixel = clamp(y / luma_blur[i], 0.0, 1.0);
    }
    let new_cb = cb[i] + weight * (shrink(cb[i], cb_blur[i] * to_pixel, threshold) - cb[i]);
    let new_cr = cr[i] + weight * (shrink(cr[i], cr_blur[i] * to_pixel, threshold) - cr[i]);
    let cb_scale = 2.0 * (1.0 - P.luma_b);
    let cr_scale = 2.0 * (1.0 - P.luma_r);
    let r = y + cr_scale * new_cr;
    let b = y + cb_scale * new_cb;
    let g = (y - P.luma_r * r - P.luma_b * b) / P.luma_g;
    rgba[i] = vec4<f32>(r, g, b, c.w);
}

// WGSL `sign` returns 0 at ±0 where Rust's `signum` returns ±1; the max() term
// is 0 there in both, so the two agree on every input.
fn shrink(value: f32, mean: f32, threshold: f32) -> f32 {
    let deviation = value - mean;
    return mean + sign(deviation) * max(abs(deviation) - threshold, 0.0);
}
