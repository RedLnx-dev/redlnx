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
// Separable 1-D passes: box means (filters::box_row — the box3 pipelines
// run the same clamped radius sequence, 3×H then 3×V, as the CPU) and
// tap convolution with an uploaded kernel (filters::gaussian_blur_exact).
// Clamp-to-edge addressing everywhere, matching the CPU border semantics.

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
@group(0) @binding(1) var<storage, read> src: array<f32>;
@group(0) @binding(2) var<storage, read_write> dst: array<f32>;
@group(0) @binding(3) var<storage, read> kern: array<f32>;

@compute @workgroup_size(16, 16)
fn box_h(@builtin(global_invocation_id) gid: vec3<u32>) {
    let count = select(P.h, P.y_count, P.y_count > 0u);
    let y = P.y_base + gid.y;
    if (gid.x >= P.w || gid.y >= count || y >= P.h) {
        return;
    }
    let r = i32(P.radius);
    let wm1 = i32(P.w) - 1;
    let offset = gid.z * P.w * P.h;
    let row = offset + y * P.w;
    var sum = 0.0;
    for (var k = -r; k <= r; k = k + 1) {
        let xi = u32(clamp(i32(gid.x) + k, 0, wm1));
        sum = sum + src[row + xi];
    }
    dst[row + gid.x] = sum / f32(2u * P.radius + 1u);
}

// First corr-pipeline pass: box mean of the squared source (the CPU maps
// i*i into a plane first; squaring per tap is the same arithmetic).
@compute @workgroup_size(16, 16)
fn box_h_sq(@builtin(global_invocation_id) gid: vec3<u32>) {
    let count = select(P.h, P.y_count, P.y_count > 0u);
    let y = P.y_base + gid.y;
    if (gid.x >= P.w || gid.y >= count || y >= P.h) {
        return;
    }
    let r = i32(P.radius);
    let wm1 = i32(P.w) - 1;
    let offset = gid.z * P.w * P.h;
    let row = offset + y * P.w;
    var sum = 0.0;
    for (var k = -r; k <= r; k = k + 1) {
        let xi = u32(clamp(i32(gid.x) + k, 0, wm1));
        let v = src[row + xi];
        sum = sum + v * v;
    }
    dst[row + gid.x] = sum / f32(2u * P.radius + 1u);
}

@compute @workgroup_size(16, 16)
fn box_v(@builtin(global_invocation_id) gid: vec3<u32>) {
    let count = select(P.h, P.y_count, P.y_count > 0u);
    let y = P.y_base + gid.y;
    if (gid.x >= P.w || gid.y >= count || y >= P.h) {
        return;
    }
    let r = i32(P.radius);
    let hm1 = i32(P.h) - 1;
    let offset = gid.z * P.w * P.h;
    var sum = 0.0;
    for (var k = -r; k <= r; k = k + 1) {
        let yi = u32(clamp(i32(y) + k, 0, hm1));
        sum = sum + src[offset + yi * P.w + gid.x];
    }
    dst[offset + y * P.w + gid.x] = sum / f32(2u * P.radius + 1u);
}

@compute @workgroup_size(64, 1)
fn box_v_running(
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>,
) {
    let count = select(P.h, P.y_count, P.y_count > 0u);
    let x = group.x * 64u + local.x;
    let y0 = P.y_base + group.y * 64u;
    let y_end = min(P.y_base + count, P.h);
    if (x >= P.w || y0 >= y_end) {
        return;
    }
    let r = i32(P.radius);
    let hm1 = i32(P.h) - 1;
    let offset = group.z * P.w * P.h;
    var sum = 0.0;
    for (var k = -r; k <= r; k = k + 1) {
        let yi = u32(clamp(i32(y0) + k, 0, hm1));
        sum = sum + src[offset + yi * P.w + x];
    }
    let rows = min(64u, y_end - y0);
    let denom = f32(2u * P.radius + 1u);
    dst[offset + y0 * P.w + x] = sum / denom;
    for (var t = 1u; t < rows; t = t + 1u) {
        let y = y0 + t - 1u;
        let drop_y = u32(clamp(i32(y) - r, 0, hm1));
        let add_y = u32(clamp(i32(y) + r + 1, 0, hm1));
        let delta = -src[offset + drop_y * P.w + x] + src[offset + add_y * P.w + x];
        sum = sum + delta;
        dst[offset + (y + 1u) * P.w + x] = sum / denom;
    }
}

@compute @workgroup_size(16, 16)
fn conv_h(@builtin(global_invocation_id) gid: vec3<u32>) {
    let count = select(P.h, P.y_count, P.y_count > 0u);
    let y = P.y_base + gid.y;
    if (gid.x >= P.w || gid.y >= count || y >= P.h) {
        return;
    }
    let r = i32(P.radius);
    let wm1 = i32(P.w) - 1;
    let offset = gid.z * P.w * P.h;
    let row = offset + y * P.w;
    var sum = 0.0;
    for (var k = -r; k <= r; k = k + 1) {
        let xi = u32(clamp(i32(gid.x) + k, 0, wm1));
        sum = sum + src[row + xi] * kern[u32(k + r)];
    }
    dst[row + gid.x] = sum;
}

@compute @workgroup_size(16, 16)
fn conv_v(@builtin(global_invocation_id) gid: vec3<u32>) {
    let count = select(P.h, P.y_count, P.y_count > 0u);
    let y = P.y_base + gid.y;
    if (gid.x >= P.w || gid.y >= count || y >= P.h) {
        return;
    }
    let r = i32(P.radius);
    let hm1 = i32(P.h) - 1;
    let offset = gid.z * P.w * P.h;
    var sum = 0.0;
    for (var k = -r; k <= r; k = k + 1) {
        let yi = u32(clamp(i32(y) + k, 0, hm1));
        sum = sum + src[offset + yi * P.w + gid.x] * kern[u32(k + r)];
    }
    dst[offset + y * P.w + gid.x] = sum;
}
