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
// Pixel-wise pipeline pass running on the GPU. Five operators in one
// dispatch (exposure -> WB -> contrast -> whites/blacks -> ACES tone
// map). Per-pixel state only, no neighborhood reads, so workgroup_size
// can be flat 64 over the pixel array.

struct Params {
    ev_factor:       f32,
    wb_r:            f32,
    wb_g:            f32,
    wb_b:            f32,
    contrast:        f32,   // strength in [-1, 1]
    whites:          f32,   // strength in [-1, 1]
    blacks:          f32,   // strength in [-1, 1]
    tone_map_scale:  f32,   // ACES pre-scale (0 disables the tone map)
};

@group(0) @binding(0) var<storage, read_write> pixels: array<vec4<f32>>;
@group(0) @binding(1) var<uniform> params: Params;

fn srgb_encode(c: f32) -> f32 {
    let cc = clamp(c, 0.0, 1.0);
    if (cc <= 0.0031308) {
        return 12.92 * cc;
    }
    return 1.055 * pow(cc, 1.0 / 2.4) - 0.055;
}

fn srgb_decode(c: f32) -> f32 {
    if (c <= 0.04045) {
        return c / 12.92;
    }
    return pow((c + 0.055) / 1.055, 2.4);
}

fn smoothstep3(t: f32) -> f32 {
    let tc = clamp(t, 0.0, 1.0);
    return tc * tc * (3.0 - 2.0 * tc);
}

// Centered S-curve in display-referred space.
fn s_curve_remap(x: f32, strength: f32) -> f32 {
    let k = strength * 4.0;
    if (abs(k) < 1e-4) {
        return x;
    }
    let t = clamp(x, 0.0, 1.0);
    let bend = smoothstep3(t);
    let blend = min(abs(k) / 4.0, 1.0);
    var shaped: f32;
    if (k >= 0.0) {
        shaped = bend;
    } else {
        shaped = clamp(t + 0.5 * (t - bend), 0.0, 1.0);
    }
    return t * (1.0 - blend) + shaped * blend;
}

fn apply_contrast(p: vec3<f32>, strength: f32) -> vec3<f32> {
    if (abs(strength) < 1e-4) {
        return p;
    }
    var out = p;
    var i: u32 = 0u;
    loop {
        if (i >= 3u) { break; }
        let v = max(out[i], 0.0);
        let g = srgb_encode(min(v, 1.0));
        let shaped = s_curve_remap(g, strength);
        out[i] = srgb_decode(clamp(shaped, 0.0, 1.0));
        i = i + 1u;
    }
    return out;
}

fn apply_whites_blacks(p: vec3<f32>, whites: f32, blacks: f32) -> vec3<f32> {
    if (abs(whites) < 1e-4 && abs(blacks) < 1e-4) {
        return p;
    }
    var out = p;
    var i: u32 = 0u;
    loop {
        if (i >= 3u) { break; }
        let v = clamp(out[i], 0.0, 1.0);
        let g = srgb_encode(v);
        var o = g;
        if (abs(whites) > 1e-4) {
            let w = clamp((g - 0.5) * 2.0, 0.0, 1.0);
            o = o + w * w * whites * 0.25;
        }
        if (abs(blacks) > 1e-4) {
            let w = clamp((0.4 - g) * 2.5, 0.0, 1.0);
            o = o + w * w * blacks * 0.20;
        }
        out[i] = srgb_decode(clamp(o, 0.0, 1.0));
        i = i + 1u;
    }
    return out;
}

fn aces_film(v: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    let vc = max(v, vec3<f32>(0.0));
    let num = vc * (a * vc + b);
    let den = vc * (c * vc + d) + e;
    return clamp(num / den, vec3<f32>(0.0), vec3<f32>(1.0));
}

@compute @workgroup_size(64)
fn main(@builtin(workgroup_id) wid: vec3<u32>,
        @builtin(local_invocation_id) lid: vec3<u32>,
        @builtin(num_workgroups) nwg: vec3<u32>) {
    // 2D workgroup dispatch keeps us under the 65535-per-dimension
    // ceiling for 24 MP+ images. Linearize back to a flat pixel index.
    let workgroup_linear = wid.y * nwg.x + wid.x;
    let idx = workgroup_linear * 64u + lid.x;
    if (idx >= arrayLength(&pixels)) {
        return;
    }
    var p = pixels[idx].rgb;

    p = p * params.ev_factor;
    p = vec3<f32>(p.x * params.wb_r, p.y * params.wb_g, p.z * params.wb_b);
    p = apply_contrast(p, params.contrast);
    p = apply_whites_blacks(p, params.whites, params.blacks);
    if (params.tone_map_scale > 0.0) {
        p = aces_film(p * params.tone_map_scale);
    }

    pixels[idx] = vec4<f32>(p, 1.0);
}
