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
// Automatic fringe removal: the formulas of operators/detail/defringe_auto.rs.
// Luminance extremes run as two separable passes; the reference planes
// ([R-Y, B-Y, Y], flat-weighted) are averaged per grid cell, blurred by the
// shared Gaussian on that grid and read back bilinearly by the correction.

struct AutoParams {
    w: u32,
    h: u32,
    radius: u32,
    cell: u32,
    gw: u32,
    gh: u32,
    // Canvas origin of the buffer and the canvas cell its grid starts at.
    ox: u32,
    oy: u32,
    gx0: u32,
    gy0: u32,
    automatic: u32,
    pad1: u32,
    floor: f32,
    low: f32,
    high: f32,
    prior: f32,
    min_sat: f32,
    band_core: f32,
    hue_confidence: f32,
    pad2: f32,
    p_center: f32,
    p_hw: f32,
    g_center: f32,
    g_hw: f32,
    // Manual Purple / Green bands: amount (0 = off), centre, half width.
    mp: vec4<f32>,
    mg: vec4<f32>,
    luma: vec4<f32>,
    selection_r: vec4<f32>,
    selection_g: vec4<f32>,
    selection_b: vec4<f32>,
};

@group(0) @binding(0) var<uniform> A: AutoParams;
@group(0) @binding(1) var<storage, read_write> rgba: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> p0: array<f32>;
// Luminance extremes [high | low] after the vertical pass.
@group(0) @binding(3) var<storage, read_write> extremes: array<f32>;
@group(0) @binding(4) var<storage, read_write> q0: array<f32>;

const PLANES: u32 = 3u;

fn luma_of(c: vec3<f32>) -> f32 {
    return dot(c, A.luma.xyz);
}

fn smooth_step(low: f32, high: f32, x: f32) -> f32 {
    let t = clamp((x - low) / (high - low), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn edge_weight(high: f32, low: f32) -> f32 {
    let contrast = log2((max(high, 0.0) + A.floor) / (max(low, 0.0) + A.floor));
    return smooth_step(A.low, A.high, contrast);
}

// Horizontal max and min of luminance: q0 = [max | min].
@compute @workgroup_size(16, 16)
fn auto_extreme_h(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= A.w || gid.y >= A.h) {
        return;
    }
    let row = gid.y * A.w;
    let r = i32(A.radius);
    var hi = -3.4e38;
    var lo = 3.4e38;
    for (var dx = -r; dx <= r; dx++) {
        let x = u32(clamp(i32(gid.x) + dx, 0, i32(A.w) - 1));
        let y = luma_of(rgba[row + x].xyz);
        hi = max(hi, y);
        lo = min(lo, y);
    }
    let i = row + gid.x;
    q0[i] = hi;
    q0[A.w * A.h + i] = lo;
}

// Vertical extremes over p0 (the horizontal pass) into `extremes`.
@compute @workgroup_size(16, 16)
fn auto_extreme_v(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= A.w || gid.y >= A.h) {
        return;
    }
    let n = A.w * A.h;
    let r = i32(A.radius);
    var hi = -3.4e38;
    var lo = 3.4e38;
    for (var dy = -r; dy <= r; dy++) {
        let y = u32(clamp(i32(gid.y) + dy, 0, i32(A.h) - 1));
        hi = max(hi, p0[y * A.w + gid.x]);
        lo = min(lo, p0[n + y * A.w + gid.x]);
    }
    let i = gid.y * A.w + gid.x;
    extremes[i] = hi;
    extremes[n + i] = lo;
}

// Cell means of the reference planes into q0 (plane-major on the grid).
@compute @workgroup_size(16, 16)
fn auto_cells(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= A.gw || gid.y >= A.gh) {
        return;
    }
    let n = A.w * A.h;
    var sum = array<f32, 3>(0.0, 0.0, 0.0);
    var count = 0.0;
    // Canvas-anchored cell, clipped to the buffer (buffer coordinates).
    let cx0 = (A.gx0 + gid.x) * A.cell;
    let cy0 = (A.gy0 + gid.y) * A.cell;
    let x0 = max(cx0, A.ox) - A.ox;
    let y0 = max(cy0, A.oy) - A.oy;
    let x1 = min(cx0 + A.cell - A.ox, A.w);
    let y1 = min(cy0 + A.cell - A.oy, A.h);
    for (var y = y0; y < y1; y++) {
        for (var x = x0; x < x1; x++) {
            let i = y * A.w + x;
            let c = rgba[i].xyz;
            let lum = luma_of(c);
            let flat = (1.0 - edge_weight(extremes[i], extremes[n + i])) / (max(lum, 0.0) + A.floor);
            sum[0] += flat * (c.x - lum);
            sum[1] += flat * (c.z - lum);
            sum[2] += flat * max(lum, 0.0);
            count += 1.0;
        }
    }
    let gn = A.gw * A.gh;
    let cell = gid.y * A.gw + gid.x;
    for (var k = 0u; k < PLANES; k++) {
        q0[k * gn + cell] = sum[k] / max(count, 1.0);
    }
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

fn band_weight(hue: f32, center: f32, half_width: f32) -> f32 {
    let d = min(fract(hue - center), fract(center - hue));
    if (d >= half_width) {
        return 0.0;
    }
    let t = max((d / half_width - A.band_core) / (1.0 - A.band_core), 0.0);
    let c = cos(t * 1.5707963267948966);
    return c * c;
}

// Plane k of the blurred grid (p0) at pixel (x, y): bilinear between cell centres.
fn reference_at(k: u32, x: u32, y: u32) -> f32 {
    let cell = f32(A.cell);
    let u = clamp((f32(x + A.ox) + 0.5) / cell - 0.5 - f32(A.gx0), 0.0, f32(A.gw - 1u));
    let v = clamp((f32(y + A.oy) + 0.5) / cell - 0.5 - f32(A.gy0), 0.0, f32(A.gh - 1u));
    let u0 = u32(u);
    let v0 = u32(v);
    let u1 = min(u0 + 1u, A.gw - 1u);
    let v1 = min(v0 + 1u, A.gh - 1u);
    let fu = u - f32(u0);
    let fv = v - f32(v0);
    let base = k * A.gw * A.gh;
    let top = p0[base + v0 * A.gw + u0] * (1.0 - fu) + p0[base + v0 * A.gw + u1] * fu;
    let bottom = p0[base + v1 * A.gw + u0] * (1.0 - fu) + p0[base + v1 * A.gw + u1] * fu;
    return top * (1.0 - fv) + bottom * fv;
}

@compute @workgroup_size(16, 16)
fn auto_apply(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= A.w || gid.y >= A.h) {
        return;
    }
    let n = A.w * A.h;
    let i = gid.y * A.w + gid.x;
    let high = extremes[i];
    let low = extremes[n + i];
    let e = edge_weight(high, low);
    let px = rgba[i];
    let c = px.xyz;
    let y = luma_of(c);
    if (e <= 0.0 || y <= 0.0) {
        return;
    }
    let hs = rgb_to_hs(dot(c, A.selection_r.xyz), dot(c, A.selection_g.xyz), dot(c, A.selection_b.xyz));
    if (hs.y < A.min_sat) {
        return;
    }
    var purple = 0.0;
    var green = 0.0;
    if (A.automatic == 1u) {
        purple = band_weight(hs.x, A.p_center, A.p_hw);
        green = band_weight(hs.x, A.g_center, A.g_hw);
    }
    let band = max(purple, green);
    var manual = 0.0;
    if (A.mp.x > 0.0) {
        manual = max(manual, band_weight(hs.x, A.mp.y, A.mp.z) * A.mp.x);
    }
    if (A.mg.x > 0.0) {
        manual = max(manual, band_weight(hs.x, A.mg.y, A.mg.z) * A.mg.x);
    }
    if (band <= 0.0 && manual <= 0.0) {
        return;
    }
    let den = reference_at(2u, gid.x, gid.y) + A.prior * y / (y + A.floor);
    let red = reference_at(0u, gid.x, gid.y) / den;
    let blue = reference_at(1u, gid.x, gid.y) / den;
    let reference = vec3<f32>(red, -(A.luma.x * red + A.luma.z * blue) / A.luma.y, blue);
    let own = (c - vec3<f32>(y)) / y;
    let own_chroma = length(own);
    if (own_chroma <= 1e-6) {
        return;
    }
    let ref_chroma = length(reference);
    var excess: f32;
    if (green > purple) {
        let u = reference / max(ref_chroma, 1e-6);
        let along = max(dot(own, u), 0.0) * smooth_step(0.0, A.hue_confidence, ref_chroma);
        excess = min(length(own - along * u) / own_chroma, 1.0);
    } else {
        excess = clamp(1.0 - ref_chroma / own_chroma, 0.0, 1.0);
    }
    let weight = e * max(band * excess, manual);
    let target_rgb = y * (vec3<f32>(1.0) + reference);
    rgba[i] = vec4<f32>(c + weight * (target_rgb - c), px.w);
}
