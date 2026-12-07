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
// Camera-RGB -> working space on the device: the tail of the resident CFA
// stage, mirroring operators::demosaic::apply_colour_matrix. The scene-grey
// gain multiplies after the matrix and is not folded into it — f32 is not
// associative and the CPU reference does it in that order.

struct CamParams {
    // xyz = a row of cam_to_working; r0.w carries the scene-grey gain.
    r0: vec4<f32>,
    r1: vec4<f32>,
    r2: vec4<f32>,
    w: u32,
    h: u32,
    pad0: u32,
    pad1: u32,
};

@group(0) @binding(0) var<uniform> P: CamParams;
@group(0) @binding(1) var<storage, read_write> rgba: array<vec4<f32>>;

@compute @workgroup_size(16, 16)
fn cam_to_working(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) {
        return;
    }
    let i = gid.y * P.w + gid.x;
    let p = rgba[i];
    let gain = P.r0.w;
    let r = (P.r0.x * p.x + P.r0.y * p.y + P.r0.z * p.z) * gain;
    let g = (P.r1.x * p.x + P.r1.y * p.y + P.r1.z * p.z) * gain;
    let b = (P.r2.x * p.x + P.r2.y * p.y + P.r2.z * p.z) * gain;
    var rgb = vec3<f32>(r, g, b);
    if (P.pad0 != 0u) {
        rgb = reference_gamut_compression(rgb);
    }
    rgba[i] = vec4<f32>(rgb, p.w);
}

// operators::demosaic::reference_gamut_compression: the ACES reference gamut
// compression in AP1 (Bradford D65 -> D60 and back), column-form matrices.
fn rgc_distance(distance: f32, limit: f32, threshold: f32) -> f32 {
    if (distance < threshold) {
        return distance;
    }
    let power = 1.2;
    let scale = (limit - threshold) / pow(pow((1.0 - threshold) / (limit - threshold), -power) - 1.0, 1.0 / power);
    let normalised = (distance - threshold) / scale;
    return threshold + scale * normalised / pow(1.0 + pow(normalised, power), 1.0 / power);
}

fn reference_gamut_compression(rgb: vec3<f32>) -> vec3<f32> {
    let to_ap1 = mat3x3<f32>(
        vec3<f32>(0.97489498, 0.0021795628, 0.0047972397),
        vec3<f32>(0.019599109, 0.99553547, 0.024532017),
        vec3<f32>(0.0055059134, 0.0022849683, 0.97067074),
    );
    let from_ap1 = mat3x3<f32>(
        vec3<f32>(1.0258247, -0.0022343695, -0.0050133515),
        vec3<f32>(-0.020053191, 1.0045865, -0.025290072),
        vec3<f32>(-0.0057715568, -0.0023521324, 1.0303034),
    );
    let ap1 = to_ap1 * rgb;
    let achromatic = max(ap1.x, max(ap1.y, ap1.z));
    if (achromatic == 0.0) {
        return rgb;
    }
    let distance = (vec3<f32>(achromatic) - ap1) / abs(achromatic);
    let threshold = vec3<f32>(0.95, 0.95, 0.95);
    if (all(distance < threshold)) {
        return rgb;
    }
    let compressed = vec3<f32>(
        rgc_distance(distance.x, 1.147, threshold.x),
        rgc_distance(distance.y, 1.264, threshold.y),
        rgc_distance(distance.z, 1.312, threshold.z),
    );
    return from_ap1 * (vec3<f32>(achromatic) - compressed * abs(achromatic));
}
