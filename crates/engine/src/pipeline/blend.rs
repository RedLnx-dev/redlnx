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

//! Low-level interpolation primitives shared by the pipeline's style-strength
//! attenuation. Pure functions that blend individual adjustment fields,
//! tone-curve points, grain/vignette/calibration/lens-blur settings, and mask
//! adjustments toward a baseline. The interpolation-only helpers stay private
//! to this module; the entry points consumed by `style_strength` are
//! `pub(super)`.

fn blend_f32_value(from: f32, to: f32, weight: f32) -> f32 {
    from * (1.0 - weight) + to * weight
}

pub(super) fn blend_hue_i32(from: i32, to: i32, weight: f32) -> i32 {
    blend_hue_f32(from as f32, to as f32, weight).round() as i32
}

fn blend_hue_f32(from: f32, to: f32, weight: f32) -> f32 {
    let delta = (to - from + 540.0).rem_euclid(360.0) - 180.0;
    (from + delta * weight).rem_euclid(360.0)
}

pub(super) fn blend_tone_curve_settings(
    from: &redlnx_common::ToneCurveSettings,
    to: &redlnx_common::ToneCurveSettings,
    weight: f32,
) -> redlnx_common::ToneCurveSettings {
    let mut out = to.clone();

    out.parametric.highlights =
        blend_f32_value(from.parametric.highlights, to.parametric.highlights, weight);
    out.parametric.lights = blend_f32_value(from.parametric.lights, to.parametric.lights, weight);
    out.parametric.darks = blend_f32_value(from.parametric.darks, to.parametric.darks, weight);
    out.parametric.shadows =
        blend_f32_value(from.parametric.shadows, to.parametric.shadows, weight);
    if weight < 0.5 {
        out.parametric.shadow_split = from.parametric.shadow_split;
        out.parametric.midtone_split = from.parametric.midtone_split;
        out.parametric.highlight_split = from.parametric.highlight_split;
        out.use_point_curve = from.use_point_curve;
        out.point_curve.interpolation = from.point_curve.interpolation;
        out.rgb_curves.link_channels = from.rgb_curves.link_channels;
    }

    out.point_curve.points =
        blend_tone_curve_points(&from.point_curve.points, &to.point_curve.points, weight);
    out.rgb_curves.red = blend_tone_curve_points(&from.rgb_curves.red, &to.rgb_curves.red, weight);
    out.rgb_curves.green =
        blend_tone_curve_points(&from.rgb_curves.green, &to.rgb_curves.green, weight);
    out.rgb_curves.blue =
        blend_tone_curve_points(&from.rgb_curves.blue, &to.rgb_curves.blue, weight);

    out
}

fn blend_tone_curve_points(
    from: &[redlnx_common::ToneCurvePoint],
    to: &[redlnx_common::ToneCurvePoint],
    weight: f32,
) -> Vec<redlnx_common::ToneCurvePoint> {
    if from.len() != to.len() {
        return if weight < 0.5 {
            from.to_vec()
        } else {
            to.to_vec()
        };
    }

    from.iter()
        .zip(to.iter())
        .map(|(a, b)| {
            redlnx_common::ToneCurvePoint::new(
                blend_f32_value(a.input, b.input, weight),
                blend_f32_value(a.output, b.output, weight),
            )
        })
        .collect()
}

pub(super) fn blend_grain_settings(
    from: &redlnx_common::GrainSettings,
    to: &mut redlnx_common::GrainSettings,
    weight: f32,
) {
    let from_amount = if from.enabled { from.amount } else { 0.0 };
    let to_amount = if to.enabled { to.amount } else { 0.0 };
    to.amount = blend_f32_value(from_amount, to_amount, weight);
    to.size = blend_f32_value(from.size, to.size, weight);
    to.roughness = blend_f32_value(from.roughness, to.roughness, weight);
    to.enabled = from.enabled || (to.enabled && weight > 0.001 && to.amount > 0.01);
    if weight < 0.5 {
        to.color_grain = from.color_grain;
        to.film_type = from.film_type;
    }
}

pub(super) fn blend_vignette_settings(
    from: &redlnx_common::VignetteSettings,
    to: &mut redlnx_common::VignetteSettings,
    weight: f32,
) {
    let from_amount = if from.enabled { from.amount } else { 0.0 };
    let to_amount = if to.enabled { to.amount } else { 0.0 };
    to.amount = blend_f32_value(from_amount, to_amount, weight);
    to.midpoint = blend_f32_value(from.midpoint, to.midpoint, weight);
    to.roundness = blend_f32_value(from.roundness, to.roundness, weight);
    to.feather = blend_f32_value(from.feather, to.feather, weight);
    to.highlight_contrast = blend_f32_value(from.highlight_contrast, to.highlight_contrast, weight);
    to.enabled = from.enabled || (to.enabled && weight > 0.001 && to.amount.abs() > 0.01);
    if weight < 0.5 {
        to.style = from.style;
        to.highlight_priority = from.highlight_priority;
    }
}

pub(super) fn blend_soften_settings(
    from: &redlnx_common::SoftenSettings,
    to: &mut redlnx_common::SoftenSettings,
    weight: f32,
) {
    let from_mix = if from.enabled { from.mix } else { 0.0 };
    let to_mix = if to.enabled { to.mix } else { 0.0 };
    to.mix = blend_f32_value(from_mix, to_mix, weight);
    to.enabled = from.enabled || (to.enabled && weight > 0.001 && to.mix > 0.01);
}

pub(super) fn blend_bloom_settings(
    from: &redlnx_common::BloomSettings,
    to: &mut redlnx_common::BloomSettings,
    weight: f32,
) {
    let from_strength = if from.enabled { from.strength } else { 0.0 };
    let to_strength = if to.enabled { to.strength } else { 0.0 };
    to.strength = blend_f32_value(from_strength, to_strength, weight);
    to.enabled = from.enabled || (to.enabled && weight > 0.001 && to.strength > 0.01);
}

pub(super) fn blend_halation_settings(
    from: &redlnx_common::HalationSettings,
    to: &mut redlnx_common::HalationSettings,
    weight: f32,
) {
    let from_strength = if from.enabled { from.strength } else { 0.0 };
    let to_strength = if to.enabled { to.strength } else { 0.0 };
    to.strength = blend_f32_value(from_strength, to_strength, weight);
    to.enabled = from.enabled || (to.enabled && weight > 0.001 && to.strength > 0.01);
}

pub(super) fn blend_pro_mist_settings(
    from: &redlnx_common::ProMistSettings,
    to: &mut redlnx_common::ProMistSettings,
    weight: f32,
) {
    let from_strength = if from.enabled { from.strength } else { 0.0 };
    let to_strength = if to.enabled { to.strength } else { 0.0 };
    to.strength = blend_f32_value(from_strength, to_strength, weight);
    to.enabled = from.enabled || (to.enabled && weight > 0.001 && to.strength > 0.01);
}

pub(super) fn blend_calibration(
    from: &redlnx_common::CameraCalibration,
    to: &mut redlnx_common::CameraCalibration,
    weight: f32,
) {
    to.red_hue = blend_f32_value(from.red_hue, to.red_hue, weight);
    to.red_saturation = blend_f32_value(from.red_saturation, to.red_saturation, weight);
    to.green_hue = blend_f32_value(from.green_hue, to.green_hue, weight);
    to.green_saturation = blend_f32_value(from.green_saturation, to.green_saturation, weight);
    to.blue_hue = blend_f32_value(from.blue_hue, to.blue_hue, weight);
    to.blue_saturation = blend_f32_value(from.blue_saturation, to.blue_saturation, weight);
    to.shadows.tint = blend_f32_value(from.shadows.tint, to.shadows.tint, weight);
    to.shadows.hue = blend_hue_f32(from.shadows.hue, to.shadows.hue, weight);
    to.shadows.saturation = blend_f32_value(from.shadows.saturation, to.shadows.saturation, weight);
    to.primaries.red_hue = blend_f32_value(from.primaries.red_hue, to.primaries.red_hue, weight);
    to.primaries.red_saturation = blend_f32_value(
        from.primaries.red_saturation,
        to.primaries.red_saturation,
        weight,
    );
    to.primaries.green_hue =
        blend_f32_value(from.primaries.green_hue, to.primaries.green_hue, weight);
    to.primaries.green_saturation = blend_f32_value(
        from.primaries.green_saturation,
        to.primaries.green_saturation,
        weight,
    );
    to.primaries.blue_hue = blend_f32_value(from.primaries.blue_hue, to.primaries.blue_hue, weight);
    to.primaries.blue_saturation = blend_f32_value(
        from.primaries.blue_saturation,
        to.primaries.blue_saturation,
        weight,
    );
    if weight < 0.5 {
        to.process_version = from.process_version;
    }
}

pub(super) fn blend_hsl_perceptual(
    from: &redlnx_common::HslPerceptual,
    to: &mut redlnx_common::HslPerceptual,
    weight: f32,
) {
    for (from, to) in from.bands().into_iter().zip(to.bands_mut()) {
        to.hue = blend_f32_value(from.hue, to.hue, weight);
        to.saturation = blend_f32_value(from.saturation, to.saturation, weight);
        to.brightness = blend_f32_value(from.brightness, to.brightness, weight);
    }
}

pub(super) fn blend_colorist(
    from: &redlnx_common::ColoristSettings,
    to: &mut redlnx_common::ColoristSettings,
    weight: f32,
) {
    for (from, to) in from.colours().into_iter().zip(to.colours_mut()) {
        to.hue = blend_f32_value(from.hue, to.hue, weight);
        to.saturation = blend_f32_value(from.saturation, to.saturation, weight);
        to.density = blend_f32_value(from.density, to.density, weight);
        to.range = blend_f32_value(from.range, to.range, weight);
    }
    to.saturation = blend_f32_value(from.saturation, to.saturation, weight);
    to.depth = blend_f32_value(from.depth, to.depth, weight);
    to.skin = blend_f32_value(from.skin, to.skin, weight);
}

pub(super) fn blend_lens_blur(
    from: Option<&redlnx_common::LensBlurSettings>,
    to: Option<&redlnx_common::LensBlurSettings>,
    weight: f32,
) -> Option<redlnx_common::LensBlurSettings> {
    match (from, to) {
        (Some(from), Some(to)) => {
            let mut out = to.clone();
            out.blur_amount = blend_f32_value(from.blur_amount, to.blur_amount, weight);
            out.bokeh_shape_detail =
                blend_f32_value(from.bokeh_shape_detail, to.bokeh_shape_detail, weight);
            out.highlights_threshold =
                blend_f32_value(from.highlights_threshold, to.highlights_threshold, weight);
            out.highlights_boost =
                blend_f32_value(from.highlights_boost, to.highlights_boost, weight);
            out.cat_eye_amount = blend_f32_value(from.cat_eye_amount, to.cat_eye_amount, weight);
            out.cat_eye_scale = blend_f32_value(from.cat_eye_scale, to.cat_eye_scale, weight);
            out.bokeh_aspect = blend_f32_value(from.bokeh_aspect, to.bokeh_aspect, weight);
            out.bokeh_rotation = blend_f32_value(from.bokeh_rotation, to.bokeh_rotation, weight);
            out.spherical_aberration =
                blend_f32_value(from.spherical_aberration, to.spherical_aberration, weight);
            out.enabled = from.enabled || (to.enabled && weight > 0.001 && out.blur_amount > 0.01);
            if weight < 0.5 {
                out.bokeh_shape = from.bokeh_shape;
                out.focal_range = from.focal_range.clone();
                out.focal_range_source = from.focal_range_source.clone();
                out.subject_range = from.subject_range.clone();
                out.sampled_range = from.sampled_range.clone();
                out.sampled_area = from.sampled_area.clone();
                out.depth_source = from.depth_source.clone();
            }
            Some(out)
        }
        (None, Some(to)) => {
            if weight <= 0.001 {
                return None;
            }
            let mut out = to.clone();
            out.blur_amount *= weight;
            out.bokeh_shape_detail *= weight;
            out.highlights_boost *= weight;
            out.cat_eye_amount *= weight;
            out.cat_eye_scale *= weight;
            out.spherical_aberration *= weight;
            out.enabled = to.enabled && out.blur_amount > 0.01;
            Some(out)
        }
        (Some(from), None) => Some(from.clone()),
        (None, None) => None,
    }
}

pub(super) fn mask_adjustments_ref(
    mask: &redlnx_common::Mask,
) -> &redlnx_common::masking::MaskAdjustments {
    match mask {
        redlnx_common::Mask::Subject(mask) => &mask.adjustments,
        redlnx_common::Mask::Sky(mask) => &mask.adjustments,
        redlnx_common::Mask::Background(mask) => &mask.adjustments,
        redlnx_common::Mask::Radial(mask) => &mask.adjustments,
        redlnx_common::Mask::Linear(mask) => &mask.adjustments,
        redlnx_common::Mask::Brush(mask) => &mask.adjustments,
        redlnx_common::Mask::Range(mask) => &mask.adjustments,
        redlnx_common::Mask::DepthRange(mask) => &mask.adjustments,
        redlnx_common::Mask::Combined(mask) => &mask.adjustments,
    }
}

pub(super) fn blend_mask_adjustments_toward(
    from: &redlnx_common::masking::MaskAdjustments,
    to: &mut redlnx_common::masking::MaskAdjustments,
    weight: f32,
) {
    // Shared per-field loop (see `MaskAdjustments::SCALAR_FIELDS`). The
    // table's range clamp leaves a lerp of in-range values unchanged; it only
    // guards out-of-range persisted input.
    for field in &redlnx_common::masking::MaskAdjustments::SCALAR_FIELDS {
        (field.set)(
            to,
            blend_f32_value((field.get)(from), (field.get)(to), weight).clamp(field.min, field.max),
        );
    }
    to.toning_hue = blend_hue_f32(from.toning_hue, to.toning_hue, weight);
    if weight < 0.5 {
        to.point_colors = from.point_colors.clone();
        to.native_point_colors = from.native_point_colors.clone();
        to.skin_match = from.skin_match.clone();
        to.curves = from.curves.clone();
    }
}
