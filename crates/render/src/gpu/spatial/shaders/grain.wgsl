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
// Deterministic film grain: fixed-seed simplex perturbs Oklab L through the
// plan-time photographic-paper response LUT. RGB remains scene-linear.

struct GrainParams {
    dims: vec4<u32>,
    noise: vec4<f32>,
    exposure: vec4<f32>,
};

@group(0) @binding(0) var<uniform> params: GrainParams;
@group(0) @binding(1) var<storage, read_write> pixels: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> response_lut: array<f32>;

fn grain_lut_lookup(grain: f32, lightness: f32) -> f32 {
    let edge = 127.0;
    let xf = clamp((grain + 0.5) * edge, 0.0, edge);
    let yf = clamp(lightness * edge, 0.0, edge);
    let x0 = min(u32(xf), 126u);
    let y0 = min(u32(yf), 126u);
    let x1 = x0 + 1u;
    let y1 = y0 + 1u;
    let dx = xf - f32(x0);
    let dy = yf - f32(y0);
    let l00 = response_lut[y0 * 128u + x0];
    let l01 = response_lut[y0 * 128u + x1];
    let l10 = response_lut[y1 * 128u + x0];
    let l11 = response_lut[y1 * 128u + x1];
    let xy0 = (1.0 - dy) * l00 + dy * l10;
    let xy1 = (1.0 - dy) * l01 + dy * l11;
    return xy0 * (1.0 - dx) + xy1 * dx;
}

@compute @workgroup_size(16, 16)
fn grain(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.dims.x || gid.y >= params.dims.y) {
        return;
    }
    let index = gid.y * params.dims.x + gid.x;
    let original = pixels[index];
    var lab = linear_rgb_to_oklab(original.rgb);
    // dims.zw = the canvas coordinate of the buffer's first pixel.
    let x = f32(gid.x + params.dims.z) * params.noise.x;
    let y = f32(gid.y + params.dims.w) * params.noise.x;
    let noise = simplex_noise_2d(x + 17.0, y, params.noise.z, params.noise.w);
    let l_exp = clamp(lab.x * params.exposure.x, 0.0, 1.0);
    let delta = grain_lut_lookup(noise * params.noise.y, l_exp) * params.exposure.y;
    lab.x = lab.x + delta;
    pixels[index] = vec4<f32>(oklab_to_linear_rgb(lab), original.a);
}
