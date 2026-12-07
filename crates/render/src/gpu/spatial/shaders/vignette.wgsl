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
// Post-crop vignette: radial weight on post-crop geometry, three styles.
// Slider resolution and the frame centre come from the CPU uniform.

struct VignetteParams {
    dims: vec4<u32>,
    geom: vec4<f32>,
    curve: vec4<f32>,
    look: vec4<f32>,
    luma: vec4<f32>,
    // Canvas coordinate of the buffer's first pixel (0,0 on a full frame).
    origin: vec4<u32>,
};

@group(0) @binding(0) var<uniform> P: VignetteParams;
@group(0) @binding(1) var<storage, read_write> pixels: array<vec4<f32>>;

const MODE_COLOR_PRIORITY: u32 = 1u;
const MODE_PAINT_OVERLAY: u32 = 2u;

@compute @workgroup_size(16, 16)
fn vignette(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.dims.x || gid.y >= P.dims.y) {
        return;
    }
    let dy = abs(f32(gid.y + P.origin.y) - P.geom.y) / P.geom.w;
    let dx = abs(f32(gid.x + P.origin.x) - P.geom.x) / P.geom.z;
    // Superellipse radius: no crease on the diagonals.
    let exponent = P.curve.z;
    let radius = pow(pow(dx, exponent) + pow(dy, exponent), 1.0 / exponent);
    let t = smoothstep_reference(P.curve.x, P.curve.y, radius);
    if (t <= 0.0) {
        return;
    }

    let index = gid.y * P.dims.x + gid.x;
    let pixel = pixels[index];
    let rgb = pixel.rgb;
    let strength = P.curve.w;
    var shaded = rgb;

    if (P.dims.z == MODE_COLOR_PRIORITY) {
        let factor = exp2(strength * t * P.look.w);
        let mean = (rgb.r + rgb.g + rgb.b) * (1.0 / 3.0);
        var sat_gain = 1.0;
        if (strength < 0.0) {
            sat_gain = 1.0 + (-strength) * t * P.look.z;
        }
        let dmean = mean * factor;
        shaded = vec3<f32>(dmean) + (rgb * factor - vec3<f32>(dmean)) * sat_gain;
    } else if (P.dims.z == MODE_PAINT_OVERLAY) {
        let alpha = clamp(abs(strength) * t, 0.0, 1.0);
        shaded = rgb * (1.0 - alpha) + vec3<f32>(P.look.y) * alpha;
    } else {
        var factor = exp2(strength * t * P.look.w);
        if (strength < 0.0 && P.look.x > 0.0) {
            let luminance = (P.luma.x * rgb.r + P.luma.y * rgb.g + P.luma.z * rgb.b) * P.luma.w;
            var protect = clamp(luminance, 0.0, 1.0);
            protect = protect * protect * P.look.x;
            factor = factor * (1.0 - protect) + protect;
        }
        shaded = rgb * factor;
    }

    pixels[index] = vec4<f32>(shaded, pixel.a);
}
