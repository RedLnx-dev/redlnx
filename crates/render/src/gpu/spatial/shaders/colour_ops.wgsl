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
// Pure pointwise implementations for the contiguous MiddleTail colour stack.
// Dispatch wrappers own storage access; these functions own the shared math.

struct VibranceSaturationParams {
    values: vec4<f32>,
};

struct CalibrationParams {
    axes: array<vec4<f32>, 3>,
    values: vec4<f32>,
};

struct ColorGradingParams {
    pushes: array<vec4<f32>, 4>,
    chroma: array<vec4<f32>, COLOR_GRADING_KNOTS>,
    luma_add: array<vec4<f32>, COLOR_GRADING_KNOTS>,
    luma_scale: array<vec4<f32>, COLOR_GRADING_KNOTS>,
    // x: GradingPlan::after_exposure's Oklab gain, y: its inverse,
    // z: skin guard fraction in [-1, 1] (0 is off).
    exposure: vec4<f32>,
};

struct FilmSimulationParams {
    flags: vec4<u32>,
    base: vec4<f32>,
    bw: vec4<f32>,
    toning: vec4<f32>,
    shifts: array<vec4<f32>, 8>,
};

fn apply_vibrance_saturation(
    source: vec4<f32>,
    params: VibranceSaturationParams,
) -> vec4<f32> {
    var rgb = source.rgb;
    if (abs(params.values.x - 1.0) >= 1e-4 || abs(params.values.y) >= 1e-4) {
        let lab = linear_rgb_to_oklab(rgb);
        let chroma = length(lab.yz);
        if (chroma > 1e-6) {
            let chroma_factor = clamp(1.0 - chroma * 2.0, 0.0, 1.0);
            let cos_angle = dot(lab.yz, SKIN_AXIS) / chroma;
            var skin = 1.0;
            if (cos_angle >= SKIN_ACCEPT_COS && chroma >= SKIN_CHROMA_FLOOR) {
                let dip = clamp((cos_angle - SKIN_ACCEPT_COS) / (1.0 - SKIN_ACCEPT_COS), 0.0, 1.0);
                skin = 1.0 - 0.75 * dip;
            }
            let multiplier = max(params.values.x + params.values.y * chroma_factor * skin, 0.0);
            var pushed = max(chroma * multiplier, 0.0);
            if (multiplier > 1.0) {
                pushed = bound_to_ap1(lab.x, lab.yz / chroma, chroma, pushed);
            }
            let ratio = pushed / chroma;
            rgb = oklab_to_linear_rgb(vec3<f32>(lab.x, lab.yz * ratio));
        }
    }
    return vec4<f32>(rgb, source.a);
}

// calibration::apply_pixel: each `axes` row is a row of the primaries matrix
// with that channel's ShadowTint exponent in `w`; `values.x` is the tint's
// luminance knee.
fn apply_calibration(source: vec4<f32>, params: CalibrationParams) -> vec4<f32> {
    let mixed = vec3<f32>(
        dot(params.axes[0].xyz, source.rgb),
        dot(params.axes[1].xyz, source.rgb),
        dot(params.axes[2].xyz, source.rgb),
    );
    let luminance = max(dot(mixed, vec3<f32>(0.2627, 0.6780, 0.0593)), 0.0);
    let ratio = luminance / params.values.x;
    let weight = 1.0 / (1.0 + ratio * sqrt(ratio));
    let tint = vec3<f32>(params.axes[0].w, params.axes[1].w, params.axes[2].w);
    let tinted = mixed * exp(-tint * weight);
    return vec4<f32>(bound_push_to_ap1(source.rgb, tinted), source.a);
}

// The zone-table knot below Oklab `lightness` (x) and the fraction toward the
// next one (y).
fn color_grading_knot(lightness: f32) -> vec2<f32> {
    let t = clamp(lightness / COLOR_GRADING_KNOT_STEP, 0.0, f32(COLOR_GRADING_KNOTS - 1u));
    let knot = min(floor(t), f32(COLOR_GRADING_KNOTS - 2u));
    return vec2<f32>(knot, t - knot);
}

// Each wrapper interpolates the knot rows from its own uniform: an array held
// by value takes no runtime index. `lab` is the pixel at the exposure gain;
// `inverse_gain` takes the graded pixel back.
fn apply_color_grading_weights(
    source: vec4<f32>,
    lab: vec3<f32>,
    pushes: array<vec4<f32>, 4>,
    chroma: vec4<f32>,
    luma_add: vec4<f32>,
    luma_scale: vec4<f32>,
    inverse_gain: f32,
    skin_amount: f32,
) -> vec4<f32> {
    let luminance = vec4<f32>(pushes[0].z, pushes[1].z, pushes[2].z, pushes[3].z);
    let scale = 1.0 + dot(luminance, luma_scale);
    let push = vec3<f32>(
        dot(luminance, luma_add),
        dot(vec4<f32>(pushes[0].x, pushes[1].x, pushes[2].x, pushes[3].x), chroma),
        dot(vec4<f32>(pushes[0].y, pushes[1].y, pushes[2].y, pushes[3].y), chroma),
    );
    var graded = bound_ab_to_ap1(lab * scale + push, length(lab.yz));
    if (skin_amount != 0.0) {
        let skin = colorist_skin_likelihood_lab(
            lab,
            COLORIST_SKIN_HUE,
            COLORIST_SKIN_BAND,
            COLORIST_SKIN_CEILING,
        );
        let keep = colorist_skin_keep(skin_amount, skin);
        graded = mix(lab, graded, keep);
    }
    return vec4<f32>(oklab_to_linear_rgb(graded * inverse_gain), source.a);
}

fn film_srgb_encode(value: f32) -> f32 {
    if (value <= 0.0031308) {
        return 12.92 * value;
    }
    return 1.055 * pow(value, 1.0 / 2.4) - 0.055;
}

fn film_srgb_decode(value: f32) -> f32 {
    if (value <= 0.04045) {
        return value / 12.92;
    }
    return pow((value + 0.055) / 1.055, 2.4);
}

fn film_gamma_contrast(value: f32, strength: f32) -> f32 {
    if (value < 0.0 || value > 1.0) {
        return value;
    }
    let encoded = film_srgb_encode(value);
    let centered = encoded - 0.5;
    let shaped = 0.5 + centered + centered * (1.0 - abs(centered)) * strength;
    return film_srgb_decode(clamp(shaped, 0.0, 1.0));
}

// Exact tied-channel ratios prevent a one-ulp hue error from crossing a band edge.
fn film_exact_ratio(numerator: f32, denominator: f32) -> f32 {
    if (numerator == denominator) {
        return 1.0;
    }
    if (numerator == -denominator) {
        return -1.0;
    }
    return numerator / denominator;
}

fn film_rgb_to_hsv(rgb: vec3<f32>) -> vec3<f32> {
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
        hue_unit = positive_mod(film_exact_ratio(rgb.g - rgb.b, delta), 6.0);
    } else if (abs(maximum - rgb.g) < 1e-6) {
        hue_unit = film_exact_ratio(rgb.b - rgb.r, delta) + 2.0;
    } else {
        hue_unit = film_exact_ratio(rgb.r - rgb.g, delta) + 4.0;
    }
    return vec3<f32>(positive_mod(hue_unit * 60.0, 360.0), saturation, maximum);
}

fn film_hsv_to_rgb(hsv: vec3<f32>) -> vec3<f32> {
    let hue = positive_mod(hsv.x, 360.0) / 60.0;
    let chroma = hsv.z * hsv.y;
    let x = chroma * (1.0 - abs(positive_mod(hue, 2.0) - 1.0));
    let offset = hsv.z - chroma;
    let sector = i32(hue);
    var base: vec3<f32>;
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

// Band weight is one at the centre and zero at the half-width edge.
fn film_hue_band_weight(hue: f32, center: f32, half_width: f32) -> f32 {
    let raw_distance = positive_mod(hue - center, 360.0);
    let distance = min(raw_distance, 360.0 - raw_distance);
    if (distance >= half_width) {
        return 0.0;
    }
    let t = distance / half_width;
    let cosine = cos(t * 1.5707963267948966);
    return cosine * cosine;
}

fn film_shift(params: FilmSimulationParams, index: u32) -> vec4<f32> {
    switch index {
        case 0u: { return params.shifts[0]; }
        case 1u: { return params.shifts[1]; }
        case 2u: { return params.shifts[2]; }
        case 3u: { return params.shifts[3]; }
        case 4u: { return params.shifts[4]; }
        case 5u: { return params.shifts[5]; }
        case 6u: { return params.shifts[6]; }
        default: { return params.shifts[7]; }
    }
}

fn apply_film_simulation(source: vec4<f32>, params: FilmSimulationParams) -> vec4<f32> {
    var working = source.rgb;

    if ((params.flags.x & 1u) != 0u) {
        let luminance = dot(params.bw.xyz, working);
        working = vec3<f32>(luminance);
    }
    if (abs(params.base.x - 1.0) > 1e-4) {
        let mean = (working.r + working.g + working.b) / 3.0;
        working = vec3<f32>(mean) + (working - vec3<f32>(mean)) * params.base.x;
    }
    if (abs(params.base.y) > 1e-4) {
        working = vec3<f32>(
            film_gamma_contrast(working.r, params.base.y),
            film_gamma_contrast(working.g, params.base.y),
            film_gamma_contrast(working.b, params.base.y),
        );
    }
    if (params.base.w > 1e-4) {
        working += params.base.w * (vec3<f32>(1.0) - clamp(working, vec3<f32>(0.0), vec3<f32>(1.0)));
    }

    if ((params.flags.x & 1u) == 0u && (params.flags.x & 4u) != 0u && all(working >= vec3<f32>(0.0))) {
        var hsv = film_rgb_to_hsv(working);
        if (hsv.z > 0.005 && hsv.y > 0.02) {
            for (var shift_index = 0u; shift_index < 4u; shift_index += 1u) {
                let band = film_shift(params, shift_index * 2u);
                let extra = film_shift(params, shift_index * 2u + 1u);
                if (extra.y == 0.0) {
                    continue;
                }
                let weight = film_hue_band_weight(hsv.x, band.x, band.y) * params.toning.w;
                if (weight < 1e-4) {
                    continue;
                }
                hsv.x = positive_mod(hsv.x + band.w * weight, 360.0);
                hsv.y = clamp(hsv.y * (1.0 + (band.z - 1.0) * weight), 0.0, 1.0);
                hsv.z = max(hsv.z * (1.0 + (extra.x - 1.0) * weight), 0.0);
            }
            working = film_hsv_to_rgb(hsv);
        }
    }

    if (abs(params.base.z) > 1e-4) {
        working.r *= 1.0 + params.base.z;
        working.b *= 1.0 - params.base.z;
    }
    if ((params.flags.x & 2u) != 0u) {
        // Film-simulation toning collapses to luma with the calibrated Rec.709
        // weights (`color::REC709_LUMA` on the CPU arm), not the working-space
        // Rec.2020 weights. Bit-identical to operators/film_simulation.rs.
        working = dot(vec3<f32>(0.2126, 0.7152, 0.0722), working) * params.toning.xyz;
    }
    return vec4<f32>(bound_push_to_ap1(source.rgb, working), source.a);
}
