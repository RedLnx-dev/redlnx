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
// Pointwise Layer-4d preset math with all preset choices resolved on the CPU.

struct CameraProfileParams {
    header: vec4<u32>,
    global: vec4<f32>,
    pushes: vec4<f32>,
    bands: array<vec4<f32>, 8>,
    skin_primary: vec4<f32>,
    skin_effect: vec4<f32>,
    monochrome: vec4<f32>,
    calibration_axes: array<vec4<f32>, 3>,
    calibration_values: vec4<f32>,
    lightness_saturation: array<vec4<f32>, 2>,
};

@group(0) @binding(0) var<uniform> P: CameraProfileParams;
@group(0) @binding(1) var<storage, read_write> pixels: array<vec4<f32>>;

fn rgb_to_hsv(rgb: vec3<f32>) -> vec3<f32> {
    let maximum = max(rgb.r, max(rgb.g, rgb.b));
    let minimum = min(rgb.r, min(rgb.g, rgb.b));
    if (maximum <= 0.0) {
        return vec3<f32>(0.0);
    }
    let delta = maximum - minimum;
    let saturation = delta / maximum;
    if (delta <= 1e-6) {
        return vec3<f32>(0.0, 0.0, maximum);
    }
    var hue_unit: f32;
    if (abs(maximum - rgb.r) < 1e-6) {
        hue_unit = positive_mod((rgb.g - rgb.b) / delta, 6.0);
    } else if (abs(maximum - rgb.g) < 1e-6) {
        hue_unit = (rgb.b - rgb.r) / delta + 2.0;
    } else {
        hue_unit = (rgb.r - rgb.g) / delta + 4.0;
    }
    return vec3<f32>(positive_mod(hue_unit * 60.0, 360.0), saturation, maximum);
}

fn hsv_to_rgb(hsv: vec3<f32>) -> vec3<f32> {
    let hue = positive_mod(hsv.x, 360.0) / 60.0;
    let chroma = hsv.z * hsv.y;
    let x = chroma * (1.0 - abs(positive_mod(hue, 2.0) - 1.0));
    let offset = hsv.z - chroma;
    var base: vec3<f32>;
    let sector = i32(hue);
    if (sector == 0) {
        base = vec3<f32>(chroma, x, 0.0);
    } else if (sector == 1) {
        base = vec3<f32>(x, chroma, 0.0);
    } else if (sector == 2) {
        base = vec3<f32>(0.0, chroma, x);
    } else if (sector == 3) {
        base = vec3<f32>(0.0, x, chroma);
    } else if (sector == 4) {
        base = vec3<f32>(x, 0.0, chroma);
    } else {
        base = vec3<f32>(chroma, 0.0, x);
    }
    return base + vec3<f32>(offset);
}

fn hue_band_weight(hue: f32, center: f32, half_width: f32) -> f32 {
    let raw_distance = positive_mod(hue - center, 360.0);
    let distance = min(raw_distance, 360.0 - raw_distance);
    if (distance >= half_width) {
        return 0.0;
    }
    let cosine = cos(distance / half_width * 1.5707963267948966);
    return cosine * cosine;
}

// camera_profile_presets::apply_hue_band: `second.z` is the saturation past full
// over which the band fades out (HUE_BAND_EDGE); a channel below zero is a
// saturation above 1.
fn apply_hue_band(pixel: vec3<f32>, first: vec4<f32>, second: vec4<f32>) -> vec3<f32> {
    if (second.y < 0.5) {
        return pixel;
    }
    var hsv = rgb_to_hsv(pixel);
    if (hsv.z < 0.005 || hsv.y < 0.02) {
        return pixel;
    }
    let weight = hue_band_weight(hsv.x, first.x, first.y)
        * smoothstep_reference(-second.z, 0.0, 1.0 - hsv.y);
    if (weight < 1e-4) {
        return pixel;
    }
    hsv.x = positive_mod(hsv.x + first.w * weight, 360.0);
    hsv.y = clamp(hsv.y * (1.0 + (first.z - 1.0) * weight), 0.0, max(hsv.y, 1.0));
    hsv.z = max(hsv.z * (1.0 + (second.x - 1.0) * weight), 0.0);
    return hsv_to_rgb(hsv);
}

// LightnessSaturation::gain: [0] = from, to, dark, bright; [1].xy = hue band;
// `knots` = from, to ([0].xy, or the Exposure 0 knots [1].zw of the ratio).
// A grey pixel returns before atan2(0, 0), which WGSL leaves undefined.
fn lightness_saturation_gain(pixel: vec3<f32>, knots: vec2<f32>) -> f32 {
    let lab = linear_rgb_to_oklab(pixel);
    if (sqrt(lab.y * lab.y + lab.z * lab.z) <= 1e-6) {
        return 1.0;
    }
    let shape = P.lightness_saturation[0];
    let band = P.lightness_saturation[1];
    let hue = positive_mod(degrees(atan2(lab.z, lab.y)), 360.0);
    let weight = hue_band_weight(hue, band.x, band.y);
    let along = shape.z + (shape.w - shape.z) * smoothstep_reference(knots.x, knots.y, lab.x);
    return 1.0 + weight * (along - 1.0);
}

// global.yzw: foliage hue band and full-spare chroma of the shadow push.
// A grey pixel returns before atan2(0, 0), which WGSL leaves undefined.
fn shadow_push_share(a: f32, b: f32) -> f32 {
    let spared = smoothstep_reference(0.0, P.global.w, sqrt(a * a + b * b));
    if (spared <= 0.0) {
        return 1.0;
    }
    let hue = positive_mod(degrees(atan2(b, a)), 360.0);
    return 1.0 - hue_band_weight(hue, P.global.y, P.global.z) * spared;
}

fn apply_chroma_push(pixel: vec3<f32>, direction: f32, magnitude: f32, gate: f32) -> vec3<f32> {
    if (gate < 1e-6 || magnitude < 1e-6) {
        return pixel;
    }
    var lab = linear_rgb_to_oklab(pixel);
    lab.y = lab.y + cos(direction) * magnitude * gate;
    lab.z = lab.z + sin(direction) * magnitude * gate;
    return oklab_to_linear_rgb(lab);
}

fn apply_skin_wedge(pixel: vec3<f32>) -> vec3<f32> {
    var hsv = rgb_to_hsv(pixel);
    if (hsv.z < 0.005 || hsv.y < 0.01) {
        return pixel;
    }
    let first = hue_band_weight(hsv.x, P.skin_primary.x, P.skin_primary.y);
    let second = hue_band_weight(hsv.x, P.skin_primary.z, P.skin_primary.w);
    let weight = min(first + second, 1.0);
    if (weight < 1e-4) {
        return pixel;
    }
    hsv.y = clamp(hsv.y * (1.0 - weight * (1.0 - P.skin_effect.x)), 0.0, 1.0);
    var result = hsv_to_rgb(hsv);
    if (P.skin_effect.y > 1e-6) {
        let lightness = linear_rgb_to_oklab(result).x;
        let shadow_gate = max(smoothstep_reference(0.0, 0.45, 1.0 - lightness), 0.0);
        let warm_gate = weight * shadow_gate;
        if (warm_gate > 1e-4) {
            result = apply_chroma_push(result, 0.5235987755982988, P.skin_effect.y, warm_gate);
        }
    }
    return result;
}

fn apply_calibration(pixel: vec3<f32>) -> vec3<f32> {
    var lab = linear_rgb_to_oklab(pixel);
    let chroma = sqrt(lab.y * lab.y + lab.z * lab.z);
    let achromatic = chroma <= 1e-6;
    let inverse_chroma = 1.0 / select(chroma, 1.0, achromatic);
    var m00 = 1.0;
    var m01 = 0.0;
    var m10 = 0.0;
    var m11 = 1.0;
    var saturation = 0.0;
    for (var index = 0u; index < 3u; index = index + 1u) {
        let axis = P.calibration_axes[index];
        let cosine = (lab.y * axis.x + lab.z * axis.y) * inverse_chroma;
        var weight = 0.0;
        if (cosine >= 0.766) {
            weight = clamp((cosine - 0.766) / (1.0 - 0.766), 0.0, 1.0);
        }
        m00 = m00 + weight * axis.z;
        m11 = m11 + weight * axis.z;
        m01 = m01 - weight * axis.w;
        m10 = m10 + weight * axis.w;
        saturation = saturation + weight * P.calibration_values[index];
    }
    let sat_mult = 1.0 + saturation;
    let moved_a = (m00 * lab.y + m01 * lab.z) * sat_mult;
    let moved_b = (m10 * lab.y + m11 * lab.z) * sat_mult;
    let gate = select(
        smoothstep_reference(0.012, 0.045, chroma),
        0.0,
        achromatic,
    );
    lab.y = lab.y * (1.0 - gate) + moved_a * gate;
    lab.z = lab.z * (1.0 - gate) + moved_b * gate;
    let shadow_weight = clamp(1.0 - lab.x / 0.50, 0.0, 1.0);
    lab.y = lab.y + shadow_weight * P.calibration_values.w;
    return oklab_to_linear_rgb(bound_ab_to_ap1(lab, chroma));
}

fn srgb_encode(value: f32) -> f32 {
    let clamped = clamp(value, 0.0, 1.0);
    if (clamped <= 0.0031308) {
        return 12.92 * clamped;
    }
    return 1.055 * pow(clamped, 1.0 / 2.4) - 0.055;
}

fn srgb_decode(value: f32) -> f32 {
    if (value <= 0.04045) {
        return value / 12.92;
    }
    return pow((value + 0.055) / 1.055, 2.4);
}

@compute @workgroup_size(16, 16)
fn camera_profile(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.header.x || gid.y >= P.header.y) {
        return;
    }
    let index = gid.y * P.header.x + gid.x;
    var pixel = pixels[index].rgb;
    if (P.header.z == 1u) {
        let luma = dot(P.monochrome.xyz, pixel);
        let mapped = srgb_decode(srgb_encode(clamp(luma, 0.0, 1.0)));
        pixel = vec3<f32>(mapped);
    } else {
        let by_lightness = (P.header.w & 4u) != 0u;
        if (abs(P.global.x - 1.0) > 1e-4 || by_lightness) {
            var saturation = P.global.x;
            if (by_lightness) {
                saturation = saturation * lightness_saturation_gain(pixel, P.lightness_saturation[0].xy);
            }
            // The Exposure row: the gain after Exposure over the gain at 0.
            if ((P.header.w & 8u) != 0u) {
                saturation = saturation / lightness_saturation_gain(pixel, P.lightness_saturation[1].zw);
            }
            let mean = (pixel.r + pixel.g + pixel.b) / 3.0;
            pixel = vec3<f32>(mean) + (pixel - vec3<f32>(mean)) * saturation;
        }
        for (var band = 0u; band < 4u; band = band + 1u) {
            pixel = apply_hue_band(pixel, P.bands[band * 2u], P.bands[band * 2u + 1u]);
        }
        if (P.pushes.y > 1e-6 || P.pushes.w > 1e-6) {
            let lab = linear_rgb_to_oklab(pixel);
            let lightness = lab.x;
            if (P.pushes.y > 1e-6) {
                // Shadows only, as apply_preset: full below Oklab L 0.35.
                let gate = max(smoothstep_reference(0.4, 0.65, 1.0 - lightness), 0.0)
                    * shadow_push_share(lab.y, lab.z);
                if (gate > 1e-4) {
                    pixel = apply_chroma_push(pixel, P.pushes.x, P.pushes.y, gate);
                }
            }
            if (P.pushes.w > 1e-6) {
                let gate = max(smoothstep_reference(0.0, 0.35, lightness - 0.65), 0.0);
                if (gate > 1e-4) {
                    pixel = apply_chroma_push(pixel, P.pushes.z, P.pushes.w, gate);
                }
            }
        }
        if ((P.header.w & 1u) != 0u) {
            pixel = apply_skin_wedge(pixel);
        }
        if ((P.header.w & 2u) != 0u) {
            pixel = apply_calibration(pixel);
        }
    }
    pixels[index] = vec4<f32>(pixel, 1.0);
}
