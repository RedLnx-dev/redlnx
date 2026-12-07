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
// The CAM16 forward, Rec.2020 linear to JMh, shared by every kernel that needs
// to classify a pixel by appearance. Prepended as a source module (the
// `colour_common.wgsl` convention) rather than copied: two transcriptions of
// these constants would drift, and the ODT tail and the chroma-contrast axis
// must agree on M to the last bit or the two arms disagree about which side of
// the pivot a pixel is on.
//
// Twin of `operators::colour::cam_jmh::linear_rec2020_to_jmh`, which owns the
// provenance note and the golden vectors. Do not re-derive the numbers here.

const RAD_TO_DEG: f32 = 57.29577951308232;
const J_SCALE: f32 = 100.0;
const MODEL_GAMMA: f32 = 1.137056021344975;
const CAM_NL_OFFSET: f32 = 27.13;
const POST_ADAPT_EXP: f32 = 0.42;

fn post_adapt_fwd(v: f32) -> f32 {
    let t = pow(abs(v), POST_ADAPT_EXP);
    return sign(v) * t / (CAM_NL_OFFSET + t);
}

fn linear_rec2020_to_jmh(rgb: vec3<f32>) -> vec3<f32> {
    let cone = vec3<f32>(
        rgb.x * 0.3125903613 + rgb.y * 0.3680672538 + rgb.z * 0.1130429125,
        rgb.x * 0.1089606908 + rgb.y * 0.5427710068 + rgb.z * 0.14196883,
        rgb.x * 0.008443755578 + rgb.y * 0.04363963497 + rgb.z * 0.741617137
    );
    let adapted = vec3<f32>(
        post_adapt_fwd(cone.x),
        post_adapt_fwd(cone.y),
        post_adapt_fwd(cone.z)
    );
    let aab = vec3<f32>(
        adapted.x * 20.25881034 + adapted.y * 10.12940517 + adapted.z * 0.5064702585,
        adapted.x * 15480.0 - adapted.y * 16887.27273 + adapted.z * 1407.272727,
        adapted.x * 1720.0 + adapted.y * 1720.0 - adapted.z * 3440.0
    );
    if (aab.x <= 0.0) {
        return vec3<f32>(0.0);
    }
    var hue = atan2_f32(aab.z, aab.y) * RAD_TO_DEG;
    if (hue < 0.0) {
        hue += 360.0;
    }
    return vec3<f32>(
        J_SCALE * pow(aab.x, MODEL_GAMMA),
        length(aab.yz),
        hue
    );
}

// atan2 to f32 precision (Cephes atanf): FXC (DX12) lowers the atan2
// intrinsic to an approximation about 1e-4 rad off, which moved hues across
// thresholds the CPU and Vulkan agree on.
fn atan_f32(t: f32) -> f32 {
    let a = abs(t);
    var x = a;
    var base = 0.0;
    if (a > 2.414213562) {
        base = 1.570796327;
        x = -1.0 / a;
    } else if (a > 0.414213562) {
        base = 0.785398163;
        x = (a - 1.0) / (a + 1.0);
    }
    let z = x * x;
    let r = (((8.05374449538e-2 * z - 1.38776856032e-1) * z + 1.99777106478e-1) * z
        - 3.33329491539e-1) * z * x + x;
    return sign(t) * (base + r);
}

fn atan2_f32(y: f32, x: f32) -> f32 {
    if (x == 0.0) {
        return sign(y) * 1.570796327;
    }
    let r = atan_f32(y / x);
    if (x > 0.0) {
        return r;
    }
    if (y >= 0.0) {
        return r + 3.141592654;
    }
    return r - 3.141592654;
}
