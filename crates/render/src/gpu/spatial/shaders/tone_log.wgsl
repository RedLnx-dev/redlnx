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
// Device stages of the tone-log EIGF arm. The CPU builds the gain LUT and
// owns the frame-top reduction; this shader preserves its spatial sampling,
// EIGF fit, EV domain, and chroma-safe multiplicative application.
// `MAX_EV` clamps the band coordinate only: the Highlights-minus headroom key
// is working-space and unclamped, matching `tone_log.rs` term for term.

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
@group(0) @binding(2) var<storage, read> p0: array<f32>;
@group(0) @binding(3) var<storage, read> p1: array<f32>;
@group(0) @binding(4) var<storage, read> p2: array<f32>;
@group(0) @binding(5) var<storage, read_write> q0: array<f32>;
@group(0) @binding(6) var<storage, read> lut: array<f32>;

@compute @workgroup_size(16, 16)
fn tone_luma(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) {
        return;
    }
    let i = gid.y * P.w + gid.x;
    let color = rgba[i];
    q0[i] = max(P.f0 * color.x + P.f1 * color.y + P.f2 * color.z, 0.0);
}

// Sample position of pixel (x, y) on the subsampled grid of its own frame.
fn native_cell(x: u32, y: u32) -> vec2<f32> {
    let sf = f32(P.s);
    let sy = clamp((f32(y) + 0.5) / sf - 0.5, 0.0, f32(P.dh - 1u));
    let sx = clamp((f32(x) + 0.5) / sf - 0.5, 0.0, f32(P.dw - 1u));
    return vec2<f32>(sx, sy);
}

// Sample position of pixel (x, y) of a region placed at (pad0, pad1) of a
// canvas whose EIGF grid was measured on a lower-resolution reference of the
// same edit: f2/f3 = reference extent / (canvas extent * reference factor).
fn mapped_cell(x: u32, y: u32) -> vec2<f32> {
    let sy = clamp((f32(y + P.pad1) + 0.5) * P.f3 - 0.5, 0.0, f32(P.dh - 1u));
    let sx = clamp((f32(x + P.pad0) + 0.5) * P.f2 - 0.5, 0.0, f32(P.dw - 1u));
    return vec2<f32>(sx, sy);
}

fn bilinear_p1(cell: vec2<f32>) -> f32 {
    let y0 = u32(floor(cell.y));
    let y1 = min(y0 + 1u, P.dh - 1u);
    let fy = cell.y - f32(y0);
    let x0 = u32(floor(cell.x));
    let x1 = min(x0 + 1u, P.dw - 1u);
    let fx = cell.x - f32(x0);
    let top = p1[y0 * P.dw + x0] + fx * (p1[y0 * P.dw + x1] - p1[y0 * P.dw + x0]);
    let bottom = p1[y1 * P.dw + x0] + fx * (p1[y1 * P.dw + x1] - p1[y1 * P.dw + x0]);
    return top + fy * (bottom - top);
}

fn bilinear_p2(cell: vec2<f32>) -> f32 {
    let y0 = u32(floor(cell.y));
    let y1 = min(y0 + 1u, P.dh - 1u);
    let fy = cell.y - f32(y0);
    let x0 = u32(floor(cell.x));
    let x1 = min(x0 + 1u, P.dw - 1u);
    let fx = cell.x - f32(x0);
    let top = p2[y0 * P.dw + x0] + fx * (p2[y0 * P.dw + x1] - p2[y0 * P.dw + x0]);
    let bottom = p2[y1 * P.dw + x0] + fx * (p2[y1 * P.dw + x1] - p2[y1 * P.dw + x0]);
    return top + fy * (bottom - top);
}

// The EIGF fit of one pixel against the local mean and mean of squares.
fn eigf_filtered(pixel: f32, average: f32, correlation: f32, feathering: f32) -> f32 {
    let variance = max(correlation - average * average, 0.0);
    let normalized_guide = max(average * pixel, 1e-6);
    let normalized_variance = variance / normalized_guide;
    let a = normalized_variance / (normalized_variance + feathering);
    return max(pixel * a + average - a * average, 1.5258789e-5);
}

@compute @workgroup_size(16, 16)
fn eigf_to_ev(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) {
        return;
    }
    let i = gid.y * P.w + gid.x;
    let cell = native_cell(gid.x, gid.y);
    let filtered = eigf_filtered(p0[i], bilinear_p1(cell), bilinear_p2(cell), P.f1);
    q0[i] = clamp(log2(filtered) + P.f0, P.f2, P.f3);
}

@compute @workgroup_size(16, 16)
fn eigf_to_ev_mapped(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) {
        return;
    }
    let i = gid.y * P.w + gid.x;
    let cell = mapped_cell(gid.x, gid.y);
    let filtered = eigf_filtered(p0[i], bilinear_p1(cell), bilinear_p2(cell), P.f1);
    q0[i] = clamp(log2(filtered) + P.f0, MIN_EV, MAX_EV);
}

// The working-space luma weights (crate::color::LUMA_*).
const TAIL_LUMA: vec3<f32> = vec3<f32>(0.2627, 0.6780, 0.0593);

// The frame statistics' plane: q0 = log2 luma, floored at 1e-6.
@compute @workgroup_size(16, 16)
fn log_luma(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) {
        return;
    }
    let i = gid.y * P.w + gid.x;
    q0[i] = log2(max(dot(TAIL_LUMA, rgba[i].xyz), 1e-6));
}

// The gain at EV v of the table of `len` entries at `base` in the LUT.
fn table_gain(base: u32, len: u32, v: f32) -> f32 {
    let n = len - 1u;
    let f = (clamp(v, MIN_EV, MAX_EV) - MIN_EV) / (MAX_EV - MIN_EV) * f32(n);
    let index = min(u32(f), n - 1u);
    let fraction = f - f32(index);
    return lut[base + index] + fraction * (lut[base + index + 1u] - lut[base + index]);
}

// The per-pixel gain of pixel i: the LUT's first table on its EIGF EV (p0);
// dw = the length of the LUT's two tables.
fn band_gain(i: u32) -> f32 {
    return table_gain(0u, P.dw / 2u, p0[i]);
}

// The Blacks-plus gain of a pixel of luma y once every other tone gain is in:
// the LUT's second table on that luma's EV (f1 = the exposure).
fn blacks_gain(y: f32) -> f32 {
    let len = P.dw / 2u;
    return table_gain(len, len, log2(max(y, 1e-6)) + P.f1);
}

// The colour excess of pixel i: log2 of its top channel over its luma.
fn tail_excess(c: vec3<f32>, y: f32) -> f32 {
    let top = max(max(c.x, c.y), c.z);
    if (y > 0.0 && top > y) {
        return log2(top / y);
    }
    return 0.0;
}

// The frame statistics' colour plane: q0 = the colour excess of each pixel.
@compute @workgroup_size(16, 16)
fn colour_excess(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) {
        return;
    }
    let i = gid.y * P.w + gid.x;
    let c = rgba[i].xyz;
    q0[i] = tail_excess(c, dot(TAIL_LUMA, c));
}

// The tone pyramid's input: log2 luma after the per-pixel gain, plus the
// colour excess over the frame's median excess (f0), so a saturated light is
// pulled by its top channel while a coloured light over the whole scene is
// not (an absolute excess would pull every lit pixel of a purple stage and
// leave a dark rim round the subject). q0 = the plane.
@compute @workgroup_size(16, 16)
fn tail_input(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) {
        return;
    }
    let i = gid.y * P.w + gid.x;
    let c = rgba[i].xyz;
    let y = dot(TAIL_LUMA, c);
    let excess = max(tail_excess(c, y) - P.f0, 0.0);
    q0[i] = log2(max(y, 1e-6)) + log2(max(band_gain(i), 1e-9)) + excess;
}

// dh > 0: the tone pyramid, p1 = its input, p2 = its output on a padded
// plane of `radius` values a row, the frame's first pixel at index s. dh = 2:
// its bands only pull, so it never lifts a pixel; dh = 3: they only lift, so
// it never pulls one. Past the bands' reach the pyramid would otherwise move
// a large light by the contrast it keeps against a moved neighbour.
@compute @workgroup_size(16, 16)
fn apply_gain(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) {
        return;
    }
    let i = gid.y * P.w + gid.x;
    var gain = band_gain(i);
    if (P.dh > 0u) {
        var delta = p2[gid.y * P.radius + gid.x + P.s] - p1[i];
        if (P.dh == 2u) {
            delta = min(delta, 0.0);
        } else if (P.dh == 3u) {
            delta = max(delta, 0.0);
        }
        gain *= exp2(delta);
    }
    gain *= blacks_gain(dot(TAIL_LUMA, rgba[i].xyz) * gain);
    // The Blacks-minus black point: luma y goes to y²/(y + L), L the black level
    // (bitcast(pad1), linear, `tone_log::black_level`) the host resolved from
    // the frame's low quantile. 0 stays 0, the map is monotone in y and in L,
    // and well above L it is the subtraction y - L.
    let blacks = bitcast<f32>(P.pad0);
    if (blacks < -LEVER_EPS) {
        let y = max(dot(TAIL_LUMA, rgba[i].xyz) * gain, 0.0);
        gain *= y / (y + bitcast<f32>(P.pad1));
    }
    rgba[i] = vec4<f32>(rgba[i].xyz * gain, 1.0);
}
