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
// Kernels of the geometry::lens GPU port: the radial distortion + lateral-CA
// scattered-gather resample (lens_pixel / sample_channel, clamp-to-edge
// Lanczos3 per channel) and the lensfun-PA corrective de-vignetting gain
// (apply_devignetting_pa). The distortion/CA models and every coefficient
// are resolved on the CPU by the SAME code the CPU remap uses
// (manual_remap_terms / resolved_remap_terms / fill_scale); the shader only
// evaluates the applicative polynomials per pixel.

struct LensParams {
    w: u32,
    h: u32,
    dist_kind: u32, // 0 = poly3, 1 = poly5, 2 = ptlens
    ca_kind: u32,   // 0 = linear, 1 = poly3, 2 = spline
    cx: f32,
    cy: f32,
    inv_half2: f32,
    zoom: f32,
    d0: f32, // poly3: k1 | poly5: k1 | ptlens: a
    d1: f32, // poly5: k2 | ptlens: b
    d2: f32, // ptlens: c
    vignette_kind: u32,
    ca0: f32, // linear: kr | poly3: br
    ca1: f32, // linear: kb | poly3: cr
    ca2: f32, // poly3: vr
    ca3: f32, // poly3: bb
    ca4: f32, // poly3: cb
    ca5: f32, // poly3: vb
    // Canvas coordinate of the buffer's first pixel (0,0 on a full frame):
    // the geometry is the canvas's, the gather reads the buffer.
    ox: f32,
    oy: f32,
    dist_curve: array<vec4<f32>, 16>,
    red_curve: array<vec4<f32>, 16>,
    blue_curve: array<vec4<f32>, 16>,
};

@group(0) @binding(0) var<uniform> L: LensParams;
@group(0) @binding(1) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> dst: array<vec4<f32>>;

fn spline(kind: u32, radius: f32) -> f32 {
    var previous = L.dist_curve[0];
    if (kind == 1u) { previous = L.red_curve[0]; }
    if (kind == 2u) { previous = L.blue_curve[0]; }
    let n = u32(previous.z);
    if (radius <= previous.x) { return previous.y; }
    for (var i = 1u; i < n; i = i + 1u) {
        var current = L.dist_curve[i];
        if (kind == 1u) { current = L.red_curve[i]; }
        if (kind == 2u) { current = L.blue_curve[i]; }
        if (radius <= current.x) {
            return previous.y + (radius - previous.x) * (current.y - previous.y) / (current.x - previous.x);
        }
        previous = current;
    }
    return previous.y;
}

// RadialDistortion::factor — the source-radius scale for a destination
// squared radius (same expression order per model as the Rust enum).
fn dist_factor(rn2: f32) -> f32 {
    if (L.dist_kind == 0u) {
        return 1.0 + L.d0 * rn2;
    }
    if (L.dist_kind == 1u) {
        return 1.0 + L.d0 * rn2 + L.d1 * rn2 * rn2;
    }
    if (L.dist_kind == 3u) { return spline(0u, sqrt(rn2)); }
    let rn = sqrt(rn2);
    return L.d0 * rn2 * rn + L.d1 * rn2 + L.d2 * rn + 1.0;
}

// LateralCa::scale — per-channel radial scale [R, G, B], green = 1 reference.
fn ca_scale(rn2: f32) -> vec3<f32> {
    // One exit: FXC (DX12) miscompiles early returns in the linear and
    // poly3 arms (frames come out magenta through this remap).
    let rn = sqrt(rn2);
    var red = L.ca0 * rn2 + L.ca1 * rn + L.ca2;
    var blue = L.ca3 * rn2 + L.ca4 * rn + L.ca5;
    if (L.ca_kind == 0u) {
        red = L.ca0;
        blue = L.ca1;
    } else if (L.ca_kind == 2u) {
        red = spline(1u, rn);
        blue = spline(2u, rn);
    }
    return vec3<f32>(red, 1.0, blue);
}

// lanczos3_weights: the six normalised taps at offsets -2..3 from floor for a
// fraction t in [0, 1). sin(pi (t - i)) = (-1)^i sin(pi t) and
// sin(pi (t - i) / 3) by angle subtraction, so a row costs three trig calls.
fn lanczos3_weights(t: f32) -> array<f32, 6> {
    let pi = 3.141592653589793;
    let s = sin(pi * t);
    let s3 = sin(pi * t / 3.0);
    let c3 = cos(pi * t / 3.0);
    // cos and sin of pi i / 3 for i = -2..3.
    var cos_i = array<f32, 6>(-0.5, 0.5, 1.0, 0.5, -0.5, -1.0);
    var sin_i = array<f32, 6>(-0.8660254037844386, -0.8660254037844386, 0.0,
        0.8660254037844386, 0.8660254037844386, 0.0);
    var weights: array<f32, 6>;
    var total = 0.0;
    for (var k = 0u; k < 6u; k = k + 1u) {
        let d = t - (f32(k) - 2.0);
        var weight = 1.0;
        if (abs(d) > 1e-6) {
            let parity = select(-1.0, 1.0, (k & 1u) == 0u);
            weight = 3.0 * parity * s * (s3 * cos_i[k] - c3 * sin_i[k]) / (pi * pi * d * d);
        }
        weights[k] = weight;
        total = total + weight;
    }
    for (var k = 0u; k < 6u; k = k + 1u) {
        weights[k] = weights[k] / total;
    }
    return weights;
}

// sample_rgb: clamp-to-edge Lanczos3 gather of the whole pixel, each channel
// held inside the range of its four nearest samples so a hard edge does not
// ring (a scene-linear highlight would otherwise throw dark and bright halos).
fn sample_rgb(fx_in: f32, fy_in: f32) -> vec3<f32> {
    let fx = clamp(fx_in, 0.0, f32(L.w) - 1.0);
    let fy = clamp(fy_in, 0.0, f32(L.h) - 1.0);
    let x0 = i32(floor(fx));
    let y0 = i32(floor(fy));
    var wx = lanczos3_weights(fx - f32(x0));
    var wy = lanczos3_weights(fy - f32(y0));
    let last_x = i32(L.w) - 1;
    let last_y = i32(L.h) - 1;
    var sum = vec3<f32>(0.0);
    var lo = vec3<f32>(3.4e38);
    var hi = vec3<f32>(-3.4e38);
    for (var j = 0u; j < 6u; j = j + 1u) {
        let row = u32(clamp(y0 + i32(j) - 2, 0, last_y)) * L.w;
        var line = vec3<f32>(0.0);
        for (var i = 0u; i < 6u; i = i + 1u) {
            let value = src[row + u32(clamp(x0 + i32(i) - 2, 0, last_x))].xyz;
            line = line + value * wx[i];
            if ((i == 2u || i == 3u) && (j == 2u || j == 3u)) {
                lo = min(lo, value);
                hi = max(hi, value);
            }
        }
        sum = sum + line * wy[j];
    }
    return clamp(sum, lo, hi);
}

fn sample_channel(fx: f32, fy: f32, c: u32) -> f32 {
    return sample_rgb(fx, fy)[c];
}

// lens_pixel: crop-to-fill zoom about the distortion centre, then the radial
// distortion + per-channel CA gather. zoom == 1.0 is bit-exact identity.
@compute @workgroup_size(16, 16)
fn lens_remap(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= L.w || gid.y >= L.h) {
        return;
    }
    let dvy = (f32(gid.y) + L.oy - L.cy) * L.zoom;
    let dvx = (f32(gid.x) + L.ox - L.cx) * L.zoom;
    let rn2 = (dvx * dvx + dvy * dvy) * L.inv_half2;
    let dfac = dist_factor(rn2);
    let chan = ca_scale(rn2);
    if (chan.x == 1.0 && chan.z == 1.0) {
        // No lateral CA here: the three channels sit at one position, and one
        // gather gives each exactly what its own gather would.
        let fx = L.cx + dvx * dfac;
        let fy = L.cy + dvy * dfac;
        dst[gid.y * L.w + gid.x] = vec4<f32>(sample_rgb(fx - L.ox, fy - L.oy), 1.0);
        return;
    }
    var o = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    for (var c = 0u; c < 3u; c = c + 1u) {
        let f = dfac * chan[c];
        o[c] = sample_channel(L.cx + dvx * f - L.ox, L.cy + dvy * f - L.oy, c);
    }
    dst[gid.y * L.w + gid.x] = o;
}

// apply_devignetting_pa: frame-centred radial gain
// 1/(1 + k1·r² + k2·r⁴ + k3·r⁶) on all three channels, in place.
// d0/d1/d2 = k1/k2/k3; cx/cy/inv_half2 carry the CPU-computed centre terms.
@compute @workgroup_size(16, 16)
fn devignette_pa(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= L.w || gid.y >= L.h) {
        return;
    }
    let i = gid.y * L.w + gid.x;
    let dvx = f32(gid.x) + L.ox - L.cx;
    let dvy = f32(gid.y) + L.oy - L.cy;
    let rn2 = (dvx * dvx + dvy * dvy) * L.inv_half2;
    let r4 = rn2 * rn2;
    let r6 = r4 * rn2;
    var g = 1.0 / (1.0 + L.d0 * rn2 + L.d1 * r4 + L.d2 * r6);
    if (L.vignette_kind == 1u) { g = spline(0u, sqrt(rn2)); }
    let c = dst[i];
    dst[i] = vec4<f32>(c.x * g, c.y * g, c.z * g, c.w);
}
