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
// Chroma and desaturation share one device reduction for the edge normalizer.
// Hue bands use the CPU formulas unchanged.

struct DefringeParams {
    w: u32,
    h: u32,
    inv_scale: f32,
    min_sat: f32,
    p_amount: f32, // 0 = purple band inactive
    p_center: f32,
    p_hw: f32,
    g_amount: f32, // 0 = green band inactive
    g_center: f32,
    g_hw: f32,
    band_core: f32,
    pad1: f32,
    selection_r: vec4<f32>,
    selection_g: vec4<f32>,
    selection_b: vec4<f32>,
    lab_x: vec4<f32>,
    lab_y: vec4<f32>,
    lab_z: vec4<f32>,
};

@group(0) @binding(0) var<uniform> D: DefringeParams;
@group(0) @binding(1) var<storage, read_write> rgba: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> p0: array<f32>;
@group(0) @binding(4) var<storage, read_write> q0: array<f32>;

// CIELAB D50, with the shared matrix normalized by the adapted reference white.
fn chroma_axes(c: vec3<f32>) -> vec2<f32> {
    let xyz = vec3<f32>(dot(c, D.lab_x.xyz), dot(c, D.lab_y.xyz), dot(c, D.lab_z.xyz));
    let f = select((xyz * (24389.0 / 27.0) + vec3<f32>(16.0)) / 116.0,
        pow(max(xyz, vec3<f32>(0.0)), vec3<f32>(1.0 / 3.0)), xyz > vec3<f32>(216.0 / 24389.0));
    return vec2<f32>(500.0 * (f.x - f.y), 200.0 * (f.y - f.z));
}

@compute @workgroup_size(16, 16)
fn defringe_chroma(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= D.w || gid.y >= D.h) {
        return;
    }
    let i = gid.y * D.w + gid.x;
    let c = chroma_axes(rgba[i].xyz);
    q0[i] = c.x;
    q0[D.w * D.h + i] = c.y;
}

@compute @workgroup_size(16, 16)
fn defringe_edge(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= D.w || gid.y >= D.h) {
        return;
    }
    let i = gid.y * D.w + gid.x;
    let blurred = vec2<f32>(p0[i], p0[D.w * D.h + i]);
    let delta = chroma_axes(rgba[i].xyz) - blurred;
    q0[i] = dot(delta, delta);
    q0[D.w * D.h + i] = selected_band(rgba[i].xyz);
}

// Hue matches color::rgb_to_hsl; HSV saturation matches detail::defringe.
fn rgb_to_hs(r: f32, g: f32, b: f32) -> vec2<f32> {
    let mx = max(r, max(g, b));
    let mn = min(r, min(g, b));
    let d = mx - mn;
    if (mx <= 1e-6 || abs(d) < 1e-6) {
        return vec2<f32>(0.0, 0.0);
    }
    let s = d / mx;
    var h: f32;
    if (abs(mx - r) < 1e-6) {
        h = ((g - b) / d + select(0.0, 6.0, g < b)) / 6.0;
    } else if (abs(mx - g) < 1e-6) {
        h = ((b - r) / d + 2.0) / 6.0;
    } else {
        h = ((r - g) / d + 4.0) / 6.0;
    }
    return vec2<f32>(h, s);
}

// The shared band core receives full Amount; only the boundary feathers.
fn band_weight(hue: f32, center: f32, half_width: f32) -> f32 {
    let d = min(fract(hue - center), fract(center - hue));
    if (d >= half_width) {
        return 0.0;
    }
    let t = max((d / half_width - D.band_core) / (1.0 - D.band_core), 0.0);
    let c = cos(t * 1.5707963267948966);
    return c * c;
}

// Grow the selected fringe, including mixed boundary hues (darktable defringe.c, GPL-3.0+).
fn neighborhood_weight(x: u32, y: u32) -> f32 {
    var edge = 0.0;
    var band = 0.0;
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            let xx = u32(clamp(i32(x) + dx, 0, i32(D.w) - 1));
            let yy = u32(clamp(i32(y) + dy, 0, i32(D.h) - 1));
            let i = yy * D.w + xx;
            edge = max(edge, p0[i]);
            band = max(band, p0[D.w * D.h + i]);
        }
    }
    let t = clamp(edge * q0[0], 0.0, 1.0);
    return band * t * t * (3.0 - 2.0 * t);
}

fn selected_band(c: vec3<f32>) -> f32 {
    let hs = rgb_to_hs(dot(c, D.selection_r.xyz), dot(c, D.selection_g.xyz), dot(c, D.selection_b.xyz));
    if (hs.y < D.min_sat) {
        return 0.0;
    }
    var band = 0.0;
    if (D.p_amount > 0.0) {
        band = max(band, band_weight(hs.x, D.p_center, D.p_hw) * D.p_amount);
    }
    if (D.g_amount > 0.0) {
        band = max(band, band_weight(hs.x, D.g_center, D.g_hw) * D.g_amount);
    }
    return band;
}

@compute @workgroup_size(16, 16)
fn defringe_desat(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= D.w || gid.y >= D.h) {
        return;
    }
    let i = gid.y * D.w + gid.x;
    let c = rgba[i];
    let hs = rgb_to_hs(dot(c.xyz, D.selection_r.xyz), dot(c.xyz, D.selection_g.xyz), dot(c.xyz, D.selection_b.xyz));
    if (hs.y < D.min_sat) {
        return;
    }
    let desat = neighborhood_weight(gid.x, gid.y);
    if (desat > 0.0) {
        let mean = dot(c.xyz, vec3<f32>(0.2627, 0.6780, 0.0593));
        rgba[i] = vec4<f32>(
            c.x * (1.0 - desat) + mean * desat,
            c.y * (1.0 - desat) + mean * desat,
            c.z * (1.0 - desat) + mean * desat,
            c.w,
        );
    }
}
