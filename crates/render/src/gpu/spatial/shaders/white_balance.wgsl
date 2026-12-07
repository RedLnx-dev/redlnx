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
// Pointwise CAT16 adaptation resolved on the CPU by the white-balance seam.

struct WhiteBalanceParams {
    r0: vec4<f32>,
    r1: vec4<f32>,
    r2: vec4<f32>,
    dims: vec4<u32>,
};

@group(0) @binding(0) var<uniform> P: WhiteBalanceParams;
@group(0) @binding(1) var<storage, read_write> pixels: array<vec4<f32>>;

@compute @workgroup_size(16, 16)
fn white_balance(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.dims.x || gid.y >= P.dims.y) {
        return;
    }
    let index = gid.y * P.dims.x + gid.x;
    let under_compression = P.dims.z != 0u;
    var rgb = pixels[index].rgb;
    if (under_compression) {
        rgb = reference_gamut(rgb, true);
    }
    var balanced = vec3<f32>(dot(P.r0.xyz, rgb), dot(P.r1.xyz, rgb), dot(P.r2.xyz, rgb));
    if (under_compression) {
        balanced = reference_gamut(balanced, false);
    }
    pixels[index] = vec4<f32>(balanced, 1.0);
}

// operators::demosaic::reference_gamut: the ACES reference gamut compression in AP1
// (Bradford D65 -> D60 and back), forward or its aces-look inverse.
fn rgc_distance(distance: f32, limit: f32, threshold: f32, inverse: bool) -> f32 {
    if (distance < threshold) {
        return distance;
    }
    let power = 1.2;
    let scale = (limit - threshold) / pow(pow((1.0 - threshold) / (limit - threshold), -power) - 1.0, 1.0 / power);
    let normalised = (distance - threshold) / scale;
    let p = pow(normalised, power);
    if (!inverse) {
        return threshold + scale * normalised / pow(1.0 + p, 1.0 / power);
    }
    if (distance >= threshold + scale) {
        return distance;
    }
    return threshold + scale * pow(-(p / (p - 1.0)), 1.0 / power);
}

fn reference_gamut(rgb: vec3<f32>, inverse: bool) -> vec3<f32> {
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
    let mapped = vec3<f32>(
        rgc_distance(distance.x, 1.147, threshold.x, inverse),
        rgc_distance(distance.y, 1.264, threshold.y, inverse),
        rgc_distance(distance.z, 1.312, threshold.z, inverse),
    );
    return from_ap1 * (vec3<f32>(achromatic) - mapped * abs(achromatic));
}
