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
@group(0) @binding(4) var<storage, read_write> q0: array<f32>;
@group(0) @binding(5) var<storage, read_write> q1: array<f32>;
// Per-channel peak of the frame, taken by `channel_min` on every pixel, as the
// bits of a non-negative f32 (which order like the u32), floored at 0 like
// `dehaze::frame_peak`.
@group(0) @binding(6) var<storage, read_write> peak: array<atomic<u32>, 3>;

// Mirrors `dehaze::RECOVERY_BOUND_EPS`.
const RECOVERY_BOUND_EPS: f32 = 1.0e-3;

@compute @workgroup_size(16, 16)
fn channel_min(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) { return; }
    let i = gid.y * P.w + gid.x;
    let c = rgba[i];
    q0[i] = max(min(c.x, min(c.y, c.z)), 0.0);
    atomicMax(&peak[0], bitcast<u32>(max(c.x, 0.0)));
    atomicMax(&peak[1], bitcast<u32>(max(c.y, 0.0)));
    atomicMax(&peak[2], bitcast<u32>(max(c.z, 0.0)));
}

@compute @workgroup_size(16, 16)
fn normalized_channel_min(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) { return; }
    let i = gid.y * P.w + gid.x;
    let c = rgba[i];
    q0[i] = max(min(c.x * P.f0, min(c.y * P.f1, c.z * P.f2)), 0.0);
}

@compute @workgroup_size(16, 16)
fn min_h(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) { return; }
    let row = gid.y * P.w;
    var v = p0[row + gid.x];
    for (var k = -i32(P.radius); k <= i32(P.radius); k = k + 1) {
        let x = u32(clamp(i32(gid.x) + k, 0, i32(P.w) - 1));
        v = min(v, p0[row + x]);
    }
    q0[row + gid.x] = v;
}

@compute @workgroup_size(16, 16)
fn min_v(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) { return; }
    var v = p0[gid.y * P.w + gid.x];
    for (var k = -i32(P.radius); k <= i32(P.radius); k = k + 1) {
        let y = u32(clamp(i32(gid.y) + k, 0, i32(P.h) - 1));
        v = min(v, p0[y * P.w + gid.x]);
    }
    q0[gid.y * P.w + gid.x] = v;
}

// One probe every `s` pixels of the flat lattice `dehaze::ambient_probe_stride`
// defines, `dw` of them: the pixel and the dark channel under it, the four
// lanes `dehaze::ambient_from_probes` reduces on the host.
@compute @workgroup_size(16, 16)
fn ambient_probe(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) { return; }
    let i = gid.y * P.w + gid.x;
    if (i % P.s != 0u) { return; }
    let j = i / P.s;
    if (j >= P.dw) { return; }
    let c = rgba[i];
    q0[4u * j] = c.x;
    q0[4u * j + 1u] = c.y;
    q0[4u * j + 2u] = c.z;
    q0[4u * j + 3u] = p0[i];
}

// `dehaze::mark_clipped_probes` on the lattice `ambient_probe` wrote: a probe
// with a channel at or above `f0` of that channel's peak gets dark `f1`. The
// probes are laid out `w` per row, `dw` of them.
@compute @workgroup_size(16, 16)
fn ambient_mark_clipped(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w) { return; }
    let j = gid.y * P.w + gid.x;
    if (j >= P.dw) { return; }
    let limit = vec3<f32>(
        bitcast<f32>(atomicLoad(&peak[0])),
        bitcast<f32>(atomicLoad(&peak[1])),
        bitcast<f32>(atomicLoad(&peak[2])),
    ) * P.f0;
    if (q0[4u * j] >= limit.x || q0[4u * j + 1u] >= limit.y || q0[4u * j + 2u] >= limit.z) {
        q0[4u * j + 3u] = P.f1;
    }
}

// The normalised dark channel is a haze fraction in [0, 1]; above 1 the pixel
// is brighter than the airlight and outside the model.
@compute @workgroup_size(16, 16)
fn transmission(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) { return; }
    let i = gid.y * P.w + gid.x;
    q0[i] = 1.0 - P.f0 * clamp(p0[i], 0.0, 1.0);
}

@compute @workgroup_size(16, 16)
fn product(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) { return; }
    let i = gid.y * P.w + gid.x;
    q0[i] = p0[i] * p1[i];
}

@compute @workgroup_size(16, 16)
fn guided_fit_cross(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) { return; }
    let i = gid.y * P.w + gid.x;
    let mean_i = p0[i];
    let corr_i = p1[i];
    let mean_p = q0[i];
    let corr_ip = q1[i];
    let variance = max(corr_i - mean_i * mean_i, 0.0);
    let a = (corr_ip - mean_i * mean_p) / (variance + P.f0);
    q0[i] = a;
    q1[i] = mean_p - a * mean_i;
}

@compute @workgroup_size(16, 16)
fn recover(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) { return; }
    let i = gid.y * P.w + gid.x;
    let c = rgba[i];
    // `dehaze::recovery_transmission`, on the `normalized_channel_min` plane.
    let bound = min(1.0 + RECOVERY_BOUND_EPS - p1[i], 1.0);
    let inv_t = 1.0 / max(clamp(p0[i], P.f3, 1.0), bound);
    rgba[i] = vec4<f32>(
        (c.x - P.f0) * inv_t + P.f0,
        (c.y - P.f1) * inv_t + P.f1,
        (c.z - P.f2) * inv_t + P.f2,
        1.0
    );
}

@compute @workgroup_size(16, 16)
fn negative_veil(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) { return; }
    let i = gid.y * P.w + gid.x;
    let c = rgba[i];
    rgba[i] = vec4<f32>(c.xyz * P.f0 + vec3<f32>(P.f1 + p0[i] * P.f2), 1.0);
}
