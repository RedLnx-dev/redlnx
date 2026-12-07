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
// The exact max-dimension resize (area average on a reducing axis), the
// bilinear gather of crop windows and the Lanczos3 one of the Transform
// homography. CPU code
// resolves dimensions, crop windows and inverse matrices; the shader owns only
// pixel mapping and interpolation.

struct ResampleParams {
    // xy = the source buffer; zw = the source canvas it is cut from.
    src_dims: vec4<u32>,
    // xy = the destination buffer; zw = the destination canvas.
    dst_dims: vec4<u32>,
    window: vec4<f32>,
    matrix0: vec4<f32>,
    matrix1: vec4<f32>,
    matrix2: vec4<f32>,
    geometry: vec4<f32>,
    flags: vec4<u32>,
    // Canvas coordinates of the source buffer's (xy) and the destination
    // buffer's (zw) first pixel: 0 for a full frame, which is its own canvas.
    origin: vec4<u32>,
};

@group(0) @binding(0) var<uniform> P: ResampleParams;
@group(0) @binding(1) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> dst: array<vec4<f32>>;

fn sample_bilinear(fx_in: f32, fy_in: f32) -> vec4<f32> {
    let sw = P.src_dims.x;
    let sh = P.src_dims.y;
    let fx = clamp(fx_in, 0.0, f32(sw) - 1.0);
    let fy = clamp(fy_in, 0.0, f32(sh) - 1.0);
    let x0 = u32(floor(fx));
    let y0 = u32(floor(fy));
    let x1 = min(x0 + 1u, sw - 1u);
    let y1 = min(y0 + 1u, sh - 1u);
    let tx = fx - f32(x0);
    let ty = fy - f32(y0);
    let p00 = src[y0 * sw + x0];
    let p10 = src[y0 * sw + x1];
    let p01 = src[y1 * sw + x0];
    let p11 = src[y1 * sw + x1];
    let top = p00 * (1.0 - tx) + p10 * tx;
    let bot = p01 * (1.0 - tx) + p11 * tx;
    return vec4<f32>((top * (1.0 - ty) + bot * ty).xyz, 1.0);
}

// lanczos3_weights / sample_lanczos3: the lens remap's kernel (lens_warp.wgsl,
// where the derivation is): six taps per axis, normalised, the result held
// inside the range of the four nearest samples so a hard edge does not ring.
fn lanczos3_weights(t: f32) -> array<f32, 6> {
    let pi = 3.141592653589793;
    let s = sin(pi * t);
    let s3 = sin(pi * t / 3.0);
    let c3 = cos(pi * t / 3.0);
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

fn sample_lanczos3(fx_in: f32, fy_in: f32) -> vec4<f32> {
    let fx = clamp(fx_in, 0.0, f32(P.src_dims.x) - 1.0);
    let fy = clamp(fy_in, 0.0, f32(P.src_dims.y) - 1.0);
    let x0 = i32(floor(fx));
    let y0 = i32(floor(fy));
    var wx = lanczos3_weights(fx - f32(x0));
    var wy = lanczos3_weights(fy - f32(y0));
    let last_x = i32(P.src_dims.x) - 1;
    let last_y = i32(P.src_dims.y) - 1;
    var sum = vec3<f32>(0.0);
    var lo = vec3<f32>(3.4e38);
    var hi = vec3<f32>(-3.4e38);
    for (var j = 0u; j < 6u; j = j + 1u) {
        let row = u32(clamp(y0 + i32(j) - 2, 0, last_y)) * P.src_dims.x;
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
    return vec4<f32>(clamp(sum, lo, hi), 1.0);
}

@compute @workgroup_size(16, 16)
fn resample_bilinear(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dw = P.dst_dims.x;
    let dh = P.dst_dims.y;
    if (gid.x >= dw || gid.y >= dh) {
        return;
    }
    var fx: f32;
    var fy: f32;
    if (P.flags.w != 0u) {
        // Keep the CPU reference's operation order: multiplying the numerator
        // before division is observably different from a precomputed step.
        fx = (f32(gid.x) + 0.5) * f32(P.src_dims.x) / f32(dw) - 0.5;
        fy = (f32(gid.y) + 0.5) * f32(P.src_dims.y) / f32(dh) - 0.5;
    } else {
        // The window's step is the destination canvas's; a region takes its
        // canvas positions and reads the source buffer shifted by its origin.
        let step_x = (P.window.z - P.window.x) / f32(P.dst_dims.z);
        let step_y = (P.window.w - P.window.y) / f32(P.dst_dims.w);
        fx = P.window.x + (f32(gid.x + P.origin.z) + 0.5) * step_x - 0.5 - f32(P.origin.x);
        fy = P.window.y + (f32(gid.y + P.origin.w) + 0.5) * step_y - 0.5 - f32(P.origin.y);
    }
    dst[gid.y * dw + gid.x] = sample_bilinear(fx, fy);
}

// The exact max-dimension resize: `pipeline::axis_taps` per axis — the mean of
// the covered source area on a reducing axis, the pixel-centre bilinear on an
// enlarging one — accumulated row tap by row tap as the CPU reference does.
struct Axis {
    area: u32,
    first: u32,
    past: u32,
    start: f32,
    end: f32,
    total: f32,
    frac: f32,
    last: u32,
};

fn overlap(axis: Axis, pixel: u32) -> f32 {
    return min(axis.end, f32(pixel + 1u)) - max(axis.start, f32(pixel));
}

fn resolve_axis(src: u32, dst: u32, index: u32) -> Axis {
    var axis: Axis;
    axis.last = src - 1u;
    if (src <= dst) {
        let centre = (f32(index) + 0.5) * f32(src) / f32(dst) - 0.5;
        let fl = i32(floor(centre));
        axis.area = 0u;
        axis.first = u32(clamp(fl, 0, i32(src) - 1));
        axis.past = u32(clamp(fl + 1, 0, i32(src) - 1));
        axis.frac = centre - f32(fl);
        return axis;
    }
    axis.area = 1u;
    axis.start = f32(index) * f32(src) / f32(dst);
    axis.end = f32(index + 1u) * f32(src) / f32(dst);
    axis.first = u32(floor(axis.start));
    axis.past = max(min(u32(ceil(axis.end)), src), axis.first + 1u);
    var total = 0.0;
    for (var pixel = axis.first; pixel < axis.past; pixel = pixel + 1u) {
        total = total + overlap(axis, pixel);
    }
    axis.total = total;
    return axis;
}

fn row_sum(columns: Axis, y: u32) -> vec3<f32> {
    let sw = P.src_dims.x;
    var across = vec3<f32>(0.0);
    if (columns.area == 0u) {
        across = across + src[y * sw + columns.first].xyz * (1.0 - columns.frac);
        across = across + src[y * sw + columns.past].xyz * columns.frac;
        return across;
    }
    for (var x = columns.first; x < columns.past; x = x + 1u) {
        let weight = overlap(columns, x) / columns.total;
        across = across + src[y * sw + min(x, columns.last)].xyz * weight;
    }
    return across;
}

@compute @workgroup_size(16, 16)
fn resample_area(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dw = P.dst_dims.x;
    let dh = P.dst_dims.y;
    if (gid.x >= dw || gid.y >= dh) {
        return;
    }
    let columns = resolve_axis(P.src_dims.x, dw, gid.x);
    let rows = resolve_axis(P.src_dims.y, dh, gid.y);
    var out = vec3<f32>(0.0);
    if (rows.area == 0u) {
        out = out + row_sum(columns, rows.first) * (1.0 - rows.frac);
        out = out + row_sum(columns, rows.past) * rows.frac;
    } else {
        for (var y = rows.first; y < rows.past; y = y + 1u) {
            let weight = overlap(rows, y) / rows.total;
            out = out + row_sum(columns, min(y, rows.last)) * weight;
        }
    }
    dst[gid.y * dw + gid.x] = vec4<f32>(out, 1.0);
}

// `resample_area` in two passes, for a target so small that one invocation
// would walk most of the frame. The first stores each destination column's
// `row_sum` for every source row (destination `dw` x source height); the second
// combines those rows exactly as `resample_area` does, so every output pixel is
// the same arithmetic in the same order.
@compute @workgroup_size(16, 16)
fn resample_area_rows(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dw = P.dst_dims.x;
    if (gid.x >= dw || gid.y >= P.dst_dims.y) {
        return;
    }
    let columns = resolve_axis(P.src_dims.x, dw, gid.x);
    dst[gid.y * dw + gid.x] = vec4<f32>(row_sum(columns, gid.y), 1.0);
}

@compute @workgroup_size(16, 16)
fn resample_area_columns(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dw = P.dst_dims.x;
    let dh = P.dst_dims.y;
    if (gid.x >= dw || gid.y >= dh) {
        return;
    }
    let rows = resolve_axis(P.src_dims.y, dh, gid.y);
    var out = vec3<f32>(0.0);
    if (rows.area == 0u) {
        out = out + src[rows.first * dw + gid.x].xyz * (1.0 - rows.frac);
        out = out + src[rows.past * dw + gid.x].xyz * rows.frac;
    } else {
        for (var y = rows.first; y < rows.past; y = y + 1u) {
            let weight = overlap(rows, y) / rows.total;
            out = out + src[min(y, rows.last) * dw + gid.x].xyz * weight;
        }
    }
    dst[gid.y * dw + gid.x] = vec4<f32>(out, 1.0);
}

@compute @workgroup_size(16, 16)
fn transform_lanczos3(@builtin(global_invocation_id) gid: vec3<u32>) {
    // Bounds and flips are the source canvas's; the gather reads the buffer.
    let sw = P.src_dims.z;
    let sh = P.src_dims.w;
    let dw = P.dst_dims.x;
    let dh = P.dst_dims.y;
    if (gid.x >= dw || gid.y >= dh) {
        return;
    }

    let dx = f32(gid.x + P.origin.z) + P.window.x;
    let dy = f32(gid.y + P.origin.w) + P.window.y;
    let ux = (dx - P.geometry.x) / P.geometry.z;
    let uy = (dy - P.geometry.y) / P.geometry.z;
    var su: f32;
    var sv: f32;
    if (P.flags.x != 0u) {
        su = P.matrix0.x * ux + P.matrix0.y * uy + P.matrix0.z;
        sv = P.matrix1.x * ux + P.matrix1.y * uy + P.matrix1.z;
    } else {
        let den = P.matrix2.x * ux + P.matrix2.y * uy + P.matrix2.z;
        if (abs(den) < 1.0e-12) {
            dst[gid.y * dw + gid.x] = vec4<f32>(0.0, 0.0, 0.0, 1.0);
            return;
        }
        let inv = 1.0 / den;
        su = (P.matrix0.x * ux + P.matrix0.y * uy + P.matrix0.z) * inv;
        sv = (P.matrix1.x * ux + P.matrix1.y * uy + P.matrix1.z) * inv;
    }
    var fx = su * P.geometry.z + P.geometry.x;
    var fy = sv * P.geometry.z + P.geometry.y;
    if (P.flags.w != 0u) {
        fx = clamp(fx, 0.0, f32(sw) - 1.0);
        fy = clamp(fy, 0.0, f32(sh) - 1.0);
    }
    if (fx < 0.0 || fy < 0.0 || fx > f32(sw) - 1.0 || fy > f32(sh) - 1.0) {
        dst[gid.y * dw + gid.x] = vec4<f32>(0.0, 0.0, 0.0, 1.0);
        return;
    }
    if (P.flags.y != 0u) {
        fx = f32(sw) - 1.0 - fx;
    }
    if (P.flags.z != 0u) {
        fy = f32(sh) - 1.0 - fy;
    }
    dst[gid.y * dw + gid.x] = sample_lanczos3(fx - f32(P.origin.x), fy - f32(P.origin.y));
}
