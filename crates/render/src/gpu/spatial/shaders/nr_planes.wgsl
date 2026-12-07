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
// Kernels of the detail::noise_reduction GPU port, each mirroring its CPU
// primitive: the edge-avoiding a-trous smoothing (`smooth_pass`), the
// shrinkage of a level's detail off the frame or onto the quarter grid's cut
// (`shrink_pass`), the frame reduced onto the quarter grid (`reduce`) and that
// cut's bilinear return to the frame (`add_quarter`). The level planes hold
// RGB, three floats a pixel. The Rec.2020 YCbCr split serves the
// starved-chroma pass. The f0..f3 meanings per entry are set at the Rust
// dispatch site.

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
@group(0) @binding(2) var<storage, read> fine: array<f32>;
@group(0) @binding(3) var<storage, read> coarse: array<f32>;
@group(0) @binding(4) var<storage, read_write> level_out: array<f32>;
@group(0) @binding(5) var<storage, read> local_colour: array<f32>;
@group(0) @binding(6) var<storage, read_write> q0: array<f32>;
@group(0) @binding(7) var<storage, read_write> q1: array<f32>;
// noise_reduction::SensorNoise::rows: 0..2 = to_sensor, 3..6 = variance_gain.
@group(0) @binding(8) var<storage, read> noise_rows: array<vec4<f32>, 7>;
// The frame the quarter grid is reduced from: the run's own, or its canvas.
@group(0) @binding(9) var<storage, read> source: array<vec4<f32>>;

// noise_reduction consts of the same names; LUMA_WEIGHTS = crate::color::LUMA_*.
const LUMA_WEIGHTS: vec3<f32> = vec3<f32>(0.2627, 0.6780, 0.0593);
const LUMA_RANGE_RELATIVE: f32 = 0.25;
const POINT_EXCESS: f32 = 2.5;
const OWN_LIGHT: f32 = 2.8;
const LOCAL_COLOUR_BOUND: f32 = 2.0;
const QUARTER: u32 = 4u;
const REDUCE_RADIUS: i32 = 6;

// Row index of this invocation, or none past the band / frame.
fn nr_row_index(gid: vec3<u32>) -> i32 {
    let count = select(P.h, P.y_count, P.y_count > 0u);
    let row_y = P.y_base + gid.y;
    if (gid.x >= P.w || gid.y >= count || row_y >= P.h) {
        return -1;
    }
    return i32(row_y * P.w + gid.x);
}

// The RGB of pixel q in a level plane.
fn fine_at(q: u32) -> vec3<f32> {
    let b = 3u * q;
    return vec3<f32>(fine[b], fine[b + 1u], fine[b + 2u]);
}

fn coarse_at(q: u32) -> vec3<f32> {
    let b = 3u * q;
    return vec3<f32>(coarse[b], coarse[b + 1u], coarse[b + 2u]);
}

fn local_at(q: u32) -> vec3<f32> {
    let b = 3u * q;
    return vec3<f32>(local_colour[b], local_colour[b + 1u], local_colour[b + 2u]);
}

fn level_out_at(q: u32) -> vec3<f32> {
    let b = 3u * q;
    return vec3<f32>(level_out[b], level_out[b + 1u], level_out[b + 2u]);
}

fn store_level(q: u32, value: vec3<f32>) {
    let b = 3u * q;
    level_out[b] = value.x;
    level_out[b + 1u] = value.y;
    level_out[b + 2u] = value.z;
}

// Rec.2020 YCbCr split (noise_reduction::rgb_to_ycbcr): f0/f1/f2 = the
// working-space luma weights (crate::color::LUMA_*); the Cb/Cr scales are
// the same 2*(1-Kb) / 2*(1-Kr) expressions the CPU consts evaluate.
// q0 = Cb, q1 = Cr.
@compute @workgroup_size(16, 16)
fn nr_chroma_split(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = nr_row_index(gid);
    if (i < 0) {
        return;
    }
    let c = rgba[i];
    let y = P.f0 * c.x + P.f1 * c.y + P.f2 * c.z;
    let cb_scale = 2.0 * (1.0 - P.f2);
    let cr_scale = 2.0 * (1.0 - P.f0);
    q0[i] = (c.z - y) / cb_scale;
    q1[i] = (c.x - y) / cr_scale;
}

// The frame as the first level's input.
@compute @workgroup_size(16, 16)
fn nr_level_seed(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = nr_row_index(gid);
    if (i < 0) {
        return;
    }
    store_level(u32(i), rgba[i].xyz);
}

// noise_reduction::NoiseFrame: the reciprocal noise sigma of each channel and
// of the luma at the local colour, bounded by the level's own colour at the
// pixel (f0 + f1·s = the variance of a raw channel of signal s).
struct NoiseFrame {
    inv_sigma: vec3<f32>,
    inv_luma_sigma: f32,
    intensity: f32,
};

fn noise_frame(local: vec3<f32>, own: vec3<f32>) -> NoiseFrame {
    let signal = max(min(local, LOCAL_COLOUR_BOUND * own), vec3<f32>(0.0));
    let raw = vec3<f32>(dot(noise_rows[0].xyz, signal), dot(noise_rows[1].xyz, signal), dot(noise_rows[2].xyz, signal));
    let sensor = P.f0 + P.f1 * max(raw, vec3<f32>(0.0));
    let variance = vec3<f32>(dot(noise_rows[3].xyz, sensor), dot(noise_rows[4].xyz, sensor), dot(noise_rows[5].xyz, sensor));
    let inv_luma_sigma = inverseSqrt(dot(noise_rows[6].xyz, sensor));
    return NoiseFrame(inverseSqrt(variance), inv_luma_sigma, dot(LUMA_WEIGHTS, signal) * inv_luma_sigma);
}

// noise_reduction::NoiseFrame::split: xyz = what is left of each channel past
// the luma, w = the luma, each in its noise sigmas.
fn noise_split(frame: NoiseFrame, delta: vec3<f32>) -> vec4<f32> {
    let luma = dot(LUMA_WEIGHTS, delta);
    return vec4<f32>((delta - luma) * frame.inv_sigma, luma * frame.inv_luma_sigma);
}

// One separable edge-avoiding a-trous pass (noise_reduction::smooth_pass):
// fine -> level_out, the centre in full and each neighbour weighed against the
// taps' plain mean in the noise frame of local_colour; s = step px, dw = 0 across a row / 1 down a column,
// f2/f3 = 1 / range² in colour / in luma. Edges clamp.
@compute @workgroup_size(16, 16)
fn nr_smooth(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = nr_row_index(gid);
    if (i < 0) {
        return;
    }
    let row_y = P.y_base + gid.y;
    var b3 = array<f32, 5>(1.0 / 16.0, 4.0 / 16.0, 6.0 / 16.0, 4.0 / 16.0, 1.0 / 16.0);
    var taps: array<vec3<f32>, 5>;
    var mean = vec3<f32>(0.0);
    for (var k = 0; k < 5; k++) {
        let offset = (k - 2) * i32(P.s);
        var q = 0u;
        if (P.dw == 0u) {
            q = row_y * P.w + u32(clamp(i32(gid.x) + offset, 0, i32(P.w) - 1));
        } else {
            q = u32(clamp(i32(row_y) + offset, 0, i32(P.h) - 1)) * P.w + gid.x;
        }
        taps[k] = fine_at(q);
        mean += b3[k] * taps[k];
    }
    let frame = noise_frame(local_at(u32(i)), mean);
    let relative = LUMA_RANGE_RELATIVE * frame.intensity;
    let inv_luma = P.f3 / (1.0 + P.f3 * relative * relative);
    // The centre counts in full: on a hard edge every neighbour is far from the
    // mean and the pixel stays itself.
    var sum = b3[2] * taps[2];
    var total = b3[2];
    for (var k = 0; k < 5; k++) {
        if (k == 2) {
            continue;
        }
        let part = noise_split(frame, taps[k] - mean);
        let weight = b3[k] * exp(-dot(part.xyz, part.xyz) * P.f2 - part.w * part.w * inv_luma);
        sum += weight * taps[k];
        total += weight;
    }
    store_level(u32(i), sum / total);
}

// noise_reduction::kept.
fn kept(ratio: f32, exponent: f32) -> f32 {
    if (ratio > 1.0) {
        return 1.0 - pow(ratio, -exponent);
    }
    return 0.0;
}

// The share of a level's detail the shrinkage takes off pixel i at (x, y)
// (noise_reduction::shrink_pass): fine / coarse = the level's input / output,
// read in the noise frame of local_colour; s = the 3x3 pool spacing,
// f2/f3 = 1 / threshold² of the luminance / colour detail, dw = the luminance
// and colour mixes as 16-bit fractions (high, low), bitcast(dh) = the
// luminance shrinkage exponent, bitcast(radius) = the light colour kept.
fn shrink_cut(i: u32, x: i32, y: i32) -> vec3<f32> {
    let spacing = i32(P.s);
    let frame = noise_frame(local_at(i), coarse_at(i));
    var pool = array<f32, 3>(0.25, 0.5, 0.25);
    var luma_energy = 0.0;
    var colour_energy = 0.0;
    for (var dy = 0; dy < 3; dy++) {
        let row_at = u32(clamp(y + (dy - 1) * spacing, 0, i32(P.h) - 1));
        for (var dx = 0; dx < 3; dx++) {
            let column = u32(clamp(x + (dx - 1) * spacing, 0, i32(P.w) - 1));
            let q = row_at * P.w + column;
            let part = noise_split(frame, fine_at(q) - coarse_at(q));
            luma_energy += pool[dy] * pool[dx] * part.w * part.w;
            // Three channels hold two colour components.
            colour_energy += pool[dy] * pool[dx] * 0.5 * dot(part.xyz, part.xyz);
        }
    }
    let part = noise_split(frame, fine_at(i) - coarse_at(i));
    let luma_ratio = max(luma_energy, part.w * part.w / POINT_EXCESS) * P.f2;
    let chroma_ratio = colour_energy * P.f3;
    let rise_luma = max(part.w, 0.0);
    let rise = rise_luma * rise_luma * P.f3;
    let own_light = bitcast<f32>(P.radius) * rise * rise / (rise * rise + OWN_LIGHT * OWN_LIGHT);
    let luma_mix = f32(P.dw >> 16u) / 65535.0;
    let chroma_mix = f32(P.dw & 0xffffu) / 65535.0;
    let luma_cut = luma_mix * (1.0 - kept(luma_ratio, bitcast<f32>(P.dh)));
    let chroma_cut = chroma_mix * (1.0 - max(kept(chroma_ratio, 1.0), own_light));
    return luma_cut * part.w / frame.inv_luma_sigma + chroma_cut * part.xyz / frame.inv_sigma;
}

// The share of a cut a pixel takes so that no channel at or above zero ends
// below it (noise_reduction::cut_share).
fn channel_share(p: f32, cut: f32) -> f32 {
    return select(1.0, p / cut, cut > p && p >= 0.0);
}

fn cut_share(p: vec3<f32>, cut: vec3<f32>) -> f32 {
    return min(channel_share(p.x, cut.x), min(channel_share(p.y, cut.y), channel_share(p.z, cut.z)));
}

// Shrink a level's detail off the frame (see shrink_cut).
@compute @workgroup_size(16, 16)
fn nr_shrink(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = nr_row_index(gid);
    if (i < 0) {
        return;
    }
    let cut = shrink_cut(u32(i), i32(gid.x), i32(P.y_base + gid.y));
    let c = rgba[i];
    rgba[i] = vec4<f32>(c.xyz - cut_share(c.xyz, cut) * cut, c.w);
}

// Shrink a quarter level's detail onto the grid's cut, level_out, which
// accumulates it negative from zero (see shrink_cut).
@compute @workgroup_size(16, 16)
fn nr_shrink_quarter(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = nr_row_index(gid);
    if (i < 0) {
        return;
    }
    let q = u32(i);
    store_level(q, level_out_at(q) - shrink_cut(q, i32(gid.x), i32(P.y_base + gid.y)));
}

// The frame reduced onto the quarter grid (noise_reduction::reduce): the
// REDUCE_TAPS across and down around every QUARTER-th pixel and row of a
// window of source, reads clamped to the window. w/h = the grid, dw = the
// source's row length, dh/s = the window's width/height, radius/f0 = its
// origin column/row (f0 an integer exact in f32). Writes level_out.
@compute @workgroup_size(16, 16)
fn nr_reduce(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = nr_row_index(gid);
    if (i < 0) {
        return;
    }
    let row_y = i32(P.y_base + gid.y);
    var taps = array<f32, 13>(
        1.0 / 256.0, 4.0 / 256.0, 10.0 / 256.0, 20.0 / 256.0, 31.0 / 256.0, 40.0 / 256.0,
        44.0 / 256.0,
        40.0 / 256.0, 31.0 / 256.0, 20.0 / 256.0, 10.0 / 256.0, 4.0 / 256.0, 1.0 / 256.0
    );
    let origin_y = u32(P.f0);
    var sum = vec3<f32>(0.0);
    for (var b = 0; b < 13; b++) {
        let y = origin_y + u32(clamp(i32(QUARTER) * row_y + b - REDUCE_RADIUS, 0, i32(P.s) - 1));
        var line = vec3<f32>(0.0);
        for (var a = 0; a < 13; a++) {
            let x = P.radius + u32(clamp(i32(QUARTER) * i32(gid.x) + a - REDUCE_RADIUS, 0, i32(P.dh) - 1));
            line += taps[a] * source[y * P.dw + x].xyz;
        }
        sum += taps[b] * line;
    }
    store_level(u32(i), sum);
}

// Add the quarter grid's cut, accumulated negative, to the frame
// (noise_reduction::add_quarter): bilinear between the grid samples around
// each pixel, a sample on every QUARTER-th pixel and row of the window.
// dw/dh = the grid, s/radius = the frame's origin in the window. Reads coarse.
@compute @workgroup_size(16, 16)
fn nr_add_quarter(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = nr_row_index(gid);
    if (i < 0) {
        return;
    }
    let x = gid.x + P.s;
    let y = P.y_base + gid.y + P.radius;
    let j0 = min(x / QUARTER, P.dw - 1u);
    let j1 = min(j0 + 1u, P.dw - 1u);
    let i0 = min(y / QUARTER, P.dh - 1u);
    let i1 = min(i0 + 1u, P.dh - 1u);
    let tx = f32(x % QUARTER) / f32(QUARTER);
    let ty = f32(y % QUARTER) / f32(QUARTER);
    let top = coarse_at(i0 * P.dw + j0) * (1.0 - tx) + coarse_at(i0 * P.dw + j1) * tx;
    let bottom = coarse_at(i1 * P.dw + j0) * (1.0 - tx) + coarse_at(i1 * P.dw + j1) * tx;
    let c = rgba[i];
    let taken = -(top * (1.0 - ty) + bottom * ty);
    rgba[i] = vec4<f32>(c.xyz - cut_share(c.xyz, taken) * taken, c.w);
}
