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
// Final kick of the detail::sharpening GPU port (usm_soft_threshold's
// per-pixel loop): the pixel-scale detail in stops, eased past the halo limit,
// weighted by the Masking edge mask, raises the pixel's three channels alike
// (chroma preserved). p0 = luma, p1 = blurred luma, p2 = edge mask;
// f0 = amount (stops per stop), f1 = halo limit (stops), f2 = masking.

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
@group(0) @binding(5) var<storage, read_write> p3: array<f32>;
@group(0) @binding(6) var<storage, read_write> p4: array<f32>;

// sharpening::detail_stops: the luma over its blur in stops, eased past the
// Detail halo limit; the floor keeps near-black noise from becoming a ratio.
fn detail_stops(y: f32, hp: f32, limit: f32) -> f32 {
    let stops = log2(max(y, 1e-4) / max(y - hp, 1e-4));
    return stops / (1.0 + abs(stops) / limit);
}

// sharpening::masking_weight: all of the sharpening at masking 0, then a
// threshold on the edge mask that rises with the slider (ramp 0.25).
fn masking_weight(masking: f32, mask: f32) -> f32 {
    return smoothstep(masking - 0.25, masking, mask);
}

@compute @workgroup_size(16, 16)
fn usm_kick(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) {
        return;
    }
    let i = gid.y * P.w + gid.x;
    let hp = p0[i] - p1[i];
    if (P.f3 > 0.5) {
        p3[i] = hp;
    }
    let kick = detail_stops(p0[i], hp, P.f1) * P.f0 * masking_weight(P.f2, p2[i]);
    let c = rgba[i];
    rgba[i] = vec4<f32>(c.xyz * exp2(kick), c.w);
}

@compute @workgroup_size(16, 16)
fn usm_material(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) {
        return;
    }
    let i = gid.y * P.w + gid.x;
    let detail = p0[i] * masking_weight(P.f1, p1[i]);
    let c = rgba[i];
    rgba[i] = vec4<f32>(c.xyz * exp2(detail * P.f0), c.w);
}

// Native-detail material (`sharpening_native::build_basis/build_material`),
// built where the capture left its planes. p3 = p0 - p1: the high-pass of the
// luma at a rebuilt radius (p0 = luma, p1 = its blur).
@compute @workgroup_size(16, 16)
fn native_detail_highpass(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) {
        return;
    }
    let i = gid.y * P.w + gid.x;
    p3[i] = p0[i] - p1[i];
}

// The detail in stops and the edge mask, packed into the frame layout the area
// resize reads: p0 = luma, p1 = high-pass, p2 = edge mask; f1 = the halo limit
// of the Detail slider. Masking is applied on the resized planes.
@compute @workgroup_size(16, 16)
fn native_detail_pack(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) {
        return;
    }
    let i = gid.y * P.w + gid.x;
    rgba[i] = vec4<f32>(detail_stops(p0[i], p1[i], P.f1), p2[i], 0.0, 1.0);
}

// The resized pack back into the two planes `usm_material` reads.
@compute @workgroup_size(16, 16)
fn native_detail_split(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) {
        return;
    }
    let i = gid.y * P.w + gid.x;
    let packed = rgba[i];
    p3[i] = packed.x;
    p4[i] = packed.y;
}
