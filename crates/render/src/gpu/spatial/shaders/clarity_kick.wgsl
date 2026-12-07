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
// Final resident write for both Texture + Clarity modes.
// Guided bands apply their fused taper kick; LocalLaplacian decodes its
// reconstructed luma. Both add one equal-channel delta to RGB.
// f0 = tex_strength, f1 = clar_strength, f2/f3 = 1.5/tau² per band
// (0-strength disables a band; its base is then bound to the luma plane).
// radius = clarity highlight-floor weight, bitcast f32 (clarity_hl_floor()).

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
@group(0) @binding(2) var<storage, read> luma: array<f32>;
@group(0) @binding(3) var<storage, read> mask: array<f32>;
@group(0) @binding(4) var<storage, read> tex_base: array<f32>;
@group(0) @binding(5) var<storage, read> clar_base: array<f32>;

// enhance(c) = c * exp(-c^2 * 3 / (2 * tau^2)); inv = 1.5 / tau^2.
fn detail_taper(c: f32, inv: f32) -> f32 {
    return c * exp(-(c * c) * inv);
}

// Clarity luma weighting — mirrors clarity_luma_mask (local_contrast_bands.rs):
// midtone sin floored in the highlights, fading out below the hard clip.
// Envelope knots must match HL_FLOOR_ON/FLAT + HL_CLIP_FADE_ON/OUT there.
fn clarity_luma_mask(p: f32, hl_floor: f32) -> f32 {
    let l = p * p * p;
    let midtone = sin(clamp(p, 0.0, 1.0) * 3.14159265358979);
    let floor = hl_floor
        * smoothstep(0.75, 0.90, l)
        * (1.0 - smoothstep(1.05, 1.20, l));
    return max(midtone, floor);
}

@compute @workgroup_size(16, 16)
fn kick(@builtin(global_invocation_id) gid: vec3<u32>) {
    let count = select(P.h, P.pad1, P.pad1 > 0u);
    let y = P.pad0 + gid.y;
    if (gid.x >= P.w || gid.y >= count || y >= P.h) {
        return;
    }
    let i = y * P.w + gid.x;
    if (P.s > 0u) {
        // Structure: the pyramid ran on cube-root luma (WorkingDomain::CubeRoot).
        let c = rgba[i];
        let p = pow(max(P.f0 * c.x + P.f1 * c.y + P.f2 * c.z, 0.0), 1.0 / 3.0);
        let encoded = luma[(y + P.s) * P.dw + gid.x + P.s];
        rgba[i] = vec4<f32>(add_perceptual_delta(c.xyz, p, encoded - p), c.w);
        return;
    }
    let l = luma[i];
    let m = mask[i];
    var k = P.f0 * detail_taper(l - tex_base[i], P.f2) * m;
    let cw = clarity_luma_mask(l, bitcast<f32>(P.radius));
    k = k + P.f1 * detail_taper(l - clar_base[i], P.f3) * cw * m;
    let c = rgba[i];
    rgba[i] = vec4<f32>(add_perceptual_delta(c.xyz, l, k), c.w);
}

// Change the cube-root luma `p` by `delta` along the pixel's chromaticity
// (color::add_perceptual_delta): a negative delta decays it by exp(delta / p).
fn add_perceptual_delta(c: vec3<f32>, p: f32, delta: f32) -> vec3<f32> {
    if (p <= 0.0) {
        return c;
    }
    var q = p + delta;
    if (delta < 0.0) {
        q = p * exp(delta / p);
    }
    let r = q / p;
    return c * (r * r * r);
}

// Change the working luma by `delta` along the pixel's chromaticity
// (color::add_luma_delta): a negative delta decays it by exp(delta / luma).
fn add_luma_delta(c: vec3<f32>, delta: f32) -> vec3<f32> {
    let luma = dot(c, vec3<f32>(0.2627, 0.6780, 0.0593));
    if (luma <= 0.0) {
        return c + vec3<f32>(delta);
    }
    var goal = luma + delta;
    if (delta < 0.0) {
        goal = luma * exp(delta / luma);
    }
    return c * (goal / luma);
}
