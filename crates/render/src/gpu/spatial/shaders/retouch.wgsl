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
// Resident Clone/Heal/Red eye. Heal mirrors the CPU multigrid Poisson
// solve; red eye mirrors `operators/retouch/red_eye.rs`, after GEGL
// red-eye-removal.c (GPL-3.0-or-later; Merkel, Røsdal, Sasu).

struct Params {
    // xy = the frame buffer; zw = the canvas it is cut from (the buffer for a
    // full frame). Spot positions, the patch and the gather clamp are the
    // canvas's.
    dims: vec4<u32>,
    roi: vec4<u32>,
    geometry: vec4<f32>, // target x/y, red eye (1) or source gather (0), feather
    controls: vec4<f32>, // opacity, heal, the gain on a dab's edge, unused
    h0: vec4<f32>,
    h1: vec4<f32>,
    h2: vec4<f32>,
    translation: vec4<f32>,
    info: vec4<u32>, // dab count, tile columns, tile rows, unused
    origin: vec4<u32>, // canvas coordinates of the buffer's first pixel
};

struct Dab {
    geometry: vec4<f32>, // center x/y, alpha, unused
    inverse0: vec4<f32>,
    inverse1: vec4<f32>,
    inverse2: vec4<f32>,
};

@group(0) @binding(0) var<uniform> P: Params;

// The buffer index of canvas pixel (x, y). A regional run only writes patches
// its buffer holds; the clamp keeps a gather of a spot it never needs inside
// the buffer, and is the identity for a full frame.
fn frame_index(x: u32, y: u32) -> u32 {
    let bx = clamp(i32(x) - i32(P.origin.x), 0, i32(P.dims.x) - 1);
    let by = clamp(i32(y) - i32(P.origin.y), 0, i32(P.dims.y) - 1);
    return u32(by) * P.dims.x + u32(bx);
}

fn patch_index(x: u32, y: u32) -> u32 {
    return y * P.roi.z + x;
}

fn mask_at(point: vec2<f32>, dab: Dab) -> f32 {
    let w = dot(dab.inverse2.xyz, vec3<f32>(point, 1.0));
    if (!(w == w) || abs(w) < 1.0e-8) { return 0.0; }
    let uv = vec2<f32>(
        dot(dab.inverse0.xyz, vec3<f32>(point, 1.0)) / w,
        dot(dab.inverse1.xyz, vec3<f32>(point, 1.0)) / w,
    );
    let d = length(uv);
    if (d >= 1.0) { return 0.0; }
    let feather_start = clamp(1.0 - P.geometry.w, 0.0, 1.0);
    if (d <= feather_start) { return 1.0; }
    let t = clamp((1.0 - d) / max(1.0 - feather_start, 1.0e-4), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn source_coordinate(x: f32, y: f32) -> vec2<f32> {
    let w = P.h2.x * x + P.h2.y * y + P.h2.z;
    if (!(w == w) || abs(w) < 1.0e-8) {
        return vec2<f32>(x, y) + P.translation.xy;
    }
    let mapped = vec2<f32>(
        (P.h0.x * x + P.h0.y * y + P.h0.z) / w,
        (P.h1.x * x + P.h1.y * y + P.h1.z) / w,
    );
    if (!(mapped.x == mapped.x) || !(mapped.y == mapped.y)) {
        return vec2<f32>(x, y) + P.translation.xy;
    }
    return mapped;
}

fn red_eye_encode(c: f32) -> f32 {
    let v = max(c, 0.0);
    if (v <= 0.0031308) { return 12.92 * v; }
    return 1.055 * pow(v, 1.0 / 2.4) - 0.055;
}

fn red_eye_decode(v: f32) -> f32 {
    if (v <= 0.04045) { return v / 12.92; }
    return pow((v + 0.055) / 1.055, 2.4);
}

// Only the sRGB red channel of a red pupil changes; see red_eye.rs::correct.
fn red_eye_correct(pixel: vec4<f32>) -> vec4<f32> {
    let rgb = pixel.xyz;
    let srgb = vec3<f32>(
        dot(vec3<f32>(1.6604910021, -0.5876411388, -0.0728498633), rgb),
        dot(vec3<f32>(-0.1245504745, 1.1328998971, -0.0083494226), rgb),
        dot(vec3<f32>(-0.0181507634, -0.1005788980, 1.1187296614), rgb),
    );
    let e = vec3<f32>(red_eye_encode(srgb.x), red_eye_encode(srgb.y), red_eye_encode(srgb.z));
    let margin = 0.5133333 * e.x - max(e.y, 0.1933333 * e.z);
    let t = clamp((margin + 0.02) / 0.04, 0.0, 1.0);
    let weight = t * t * (3.0 - 2.0 * t);
    if (weight <= 0.0) { return pixel; }
    let replacement = min((e.y + 0.1933333 * e.z) / (2.0 * 0.5133333), e.x);
    let delta = red_eye_decode(e.x + (replacement - e.x) * weight) - red_eye_decode(e.x);
    return vec4<f32>(rgb + vec3<f32>(0.6274039, 0.06909729, 0.01639144) * delta, pixel.w);
}

@group(0) @binding(1) var<storage, read> gather_frame: array<vec4<f32>>;

fn sample_gather_frame(point: vec2<f32>) -> vec4<f32> {
    let limit = vec2<f32>(f32(P.dims.z - 1u), f32(P.dims.w - 1u));
    let p = clamp(point, vec2<f32>(0.0), limit);
    let lo = vec2<u32>(floor(p));
    let hi = min(lo + vec2<u32>(1u), P.dims.zw - vec2<u32>(1u));
    let f = fract(p);
    let top = mix(gather_frame[frame_index(lo.x, lo.y)], gather_frame[frame_index(hi.x, lo.y)], f.x);
    let bottom = mix(gather_frame[frame_index(lo.x, hi.y)], gather_frame[frame_index(hi.x, hi.y)], f.x);
    return mix(top, bottom, f.y);
}

@group(0) @binding(2) var<storage, read_write> gather_source: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> gather_field: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read_write> gather_mask: array<f32>;
@group(0) @binding(5) var<storage, read> gather_dabs: array<Dab>;
@group(0) @binding(6) var<storage, read> gather_ranges: array<vec2<u32>>;
@group(0) @binding(7) var<storage, read> gather_indices: array<u32>;

@compute @workgroup_size(16, 16)
fn gather(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.roi.z || gid.y >= P.roi.w) { return; }
    let dst = vec2<u32>(P.roi.xy + gid.xy);
    let index = patch_index(gid.x, gid.y);
    let current = gather_frame[frame_index(dst.x, dst.y)];
    var source: vec4<f32>;
    if (P.geometry.z > 0.5) {
        source = red_eye_correct(current);
    } else {
        source = sample_gather_frame(source_coordinate(f32(dst.x), f32(dst.y)));
    }
    gather_source[index] = source;
    gather_field[index] = current - source;
    let tile = (gid.y / 16u) * P.info.y + gid.x / 16u;
    let range = gather_ranges[tile];
    var coverage = 0.0;
    for (var cursor = range.x; cursor < range.x + range.y; cursor += 1u) {
        let dab = gather_dabs[gather_indices[cursor]];
        let profile = min(mask_at(vec2<f32>(f32(dst.x), f32(dst.y)), dab) * P.controls.z, 1.0);
        let alpha = profile * dab.geometry.z;
        coverage = coverage + alpha * (1.0 - coverage);
    }
    gather_mask[index] = coverage;
}

// The heal's membrane, by cascadic multigrid as `operators/retouch/membrane.rs`
// solves it: levels halve the patch, the coarsest is swept until it settles,
// each finer one starts from the coarser solution. A mask above zero is an
// unknown pixel; level 0's mask is the coverage, the coarser ones 1 or 0.
struct Level {
    fine: vec4<u32>,   // the level's width, height, red/black parity, unused
    coarse: vec4<u32>, // the coarser level's width, height, unused, unused
    relax: vec4<f32>,  // SOR relaxation, unused x3
};

@group(0) @binding(16) var<uniform> L: Level;
@group(0) @binding(17) var<storage, read_write> level_field: array<vec4<f32>>;
@group(0) @binding(18) var<storage, read> level_mask: array<f32>;

@compute @workgroup_size(16, 16)
fn level_sor(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = L.fine.x;
    let h = L.fine.y;
    if (gid.x >= w || gid.y >= h || ((gid.x + gid.y) & 1u) != L.fine.z) { return; }
    let index = gid.y * w + gid.x;
    if (level_mask[index] <= 0.0) { return; }
    var sum = vec4<f32>(0.0);
    var degree = 0.0;
    if (gid.x > 0u) { sum += level_field[index - 1u]; degree += 1.0; }
    if (gid.x + 1u < w) { sum += level_field[index + 1u]; degree += 1.0; }
    if (gid.y > 0u) { sum += level_field[index - w]; degree += 1.0; }
    if (gid.y + 1u < h) { sum += level_field[index + w]; degree += 1.0; }
    if (degree == 0.0) { return; }
    let current = level_field[index];
    level_field[index] = current + L.relax.x * (sum / degree - current);
}

@group(0) @binding(19) var<storage, read> fine_field: array<vec4<f32>>;
@group(0) @binding(20) var<storage, read> fine_mask: array<f32>;
@group(0) @binding(21) var<storage, read_write> coarse_field: array<vec4<f32>>;
@group(0) @binding(22) var<storage, read_write> coarse_mask: array<f32>;

// A coarse cell is the mean of its known children, unknown when none is known.
@compute @workgroup_size(16, 16)
fn restrict_level(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= L.coarse.x || gid.y >= L.coarse.y) { return; }
    var sum = vec4<f32>(0.0);
    var known = 0.0;
    for (var dy = 0u; dy < 2u; dy += 1u) {
        for (var dx = 0u; dx < 2u; dx += 1u) {
            let x = gid.x * 2u + dx;
            let y = gid.y * 2u + dy;
            if (x < L.fine.x && y < L.fine.y && fine_mask[y * L.fine.x + x] <= 0.0) {
                sum += fine_field[y * L.fine.x + x];
                known += 1.0;
            }
        }
    }
    let index = gid.y * L.coarse.x + gid.x;
    if (known > 0.0) {
        coarse_field[index] = sum / known;
        coarse_mask[index] = 0.0;
    } else {
        coarse_field[index] = vec4<f32>(0.0);
        coarse_mask[index] = 1.0;
    }
}

@group(0) @binding(23) var<storage, read_write> prolong_field: array<vec4<f32>>;

// The coarser solution, sampled bilinearly, starts the unknown pixels.
@compute @workgroup_size(16, 16)
fn prolong_level(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= L.fine.x || gid.y >= L.fine.y) { return; }
    let index = gid.y * L.fine.x + gid.x;
    if (fine_mask[index] <= 0.0) { return; }
    let limit = vec2<f32>(f32(L.coarse.x - 1u), f32(L.coarse.y - 1u));
    let p = clamp((vec2<f32>(gid.xy) + vec2<f32>(0.5)) / 2.0 - vec2<f32>(0.5), vec2<f32>(0.0), limit);
    let lo = vec2<u32>(floor(p));
    let hi = min(lo + vec2<u32>(1u), L.coarse.xy - vec2<u32>(1u));
    let f = fract(p);
    let cw = L.coarse.x;
    let a = coarse_field[lo.y * cw + lo.x];
    let b = coarse_field[lo.y * cw + hi.x];
    let c = coarse_field[hi.y * cw + lo.x];
    let d = coarse_field[hi.y * cw + hi.x];
    let top = a + (b - a) * f.x;
    let bottom = c + (d - c) * f.x;
    prolong_field[index] = top + (bottom - top) * f.y;
}

@group(0) @binding(12) var<storage, read_write> blend_frame: array<vec4<f32>>;
@group(0) @binding(13) var<storage, read> blend_source: array<vec4<f32>>;
@group(0) @binding(14) var<storage, read> blend_field: array<vec4<f32>>;
@group(0) @binding(15) var<storage, read> blend_mask: array<f32>;

@compute @workgroup_size(16, 16)
fn blend(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.roi.z || gid.y >= P.roi.w) { return; }
    let dst = P.roi.xy + gid.xy;
    let patch_id = patch_index(gid.x, gid.y);
    let alpha = blend_mask[patch_id] * P.controls.x;
    if (alpha <= 0.0) { return; }
    let index = frame_index(dst.x, dst.y);
    let healed = blend_source[patch_id] + select(vec4<f32>(0.0), blend_field[patch_id], P.controls.y > 0.5);
    blend_frame[index] = mix(blend_frame[index], healed, alpha);
}
