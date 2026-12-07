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

//! The levers the Mood writes: the regression's slider surface plus the
//! effect and detail levers only the Mood moves. Every getter reads a disabled
//! effect as 0, so an amount added and later taken away leaves the effect off.

use redlnx_common::{ColorGrading, DevelopSettings, ToneCurvePoint};

use crate::adaptive_model::{DETAIL_SPECS, SLIDER_SPECS, SliderSpec};

const MOOD_LEVERS: [SliderSpec; 17] = [
    spec(
        "sharpen_amount",
        0.0,
        150.0,
        |a| a.sharpening.amount as f32,
        |a, v| a.sharpening.amount = v.round() as i32,
    ),
    spec(
        "chroma_contrast",
        -100.0,
        100.0,
        |a| a.chroma_contrast as f32,
        |a, v| a.chroma_contrast = v.round() as i32,
    ),
    spec(
        "colorist_purity",
        -100.0,
        100.0,
        |a| a.colorist.saturation,
        |a, v| a.colorist.saturation = v,
    ),
    spec(
        "ceq_fine",
        -100.0,
        100.0,
        |a| a.contrast_equalizer.fine as f32,
        |a, v| a.contrast_equalizer.fine = v.round() as i32,
    ),
    spec(
        "ceq_coarse",
        -100.0,
        100.0,
        |a| a.contrast_equalizer.coarse as f32,
        |a, v| a.contrast_equalizer.coarse = v.round() as i32,
    ),
    spec(
        "ceq_edge",
        -100.0,
        100.0,
        |a| a.contrast_equalizer.edge as f32,
        |a, v| a.contrast_equalizer.edge = v.round() as i32,
    ),
    spec(
        "nr_luminance",
        0.0,
        100.0,
        |a| a.noise_reduction.luminance as f32,
        |a, v| a.noise_reduction.luminance = v.round() as i32,
    ),
    spec(
        "ai_denoise_strength",
        0.0,
        100.0,
        |a| a.ai_denoise.render_strength() * 100.0,
        |a, v| {
            a.ai_denoise.enabled = v > 0.01;
            a.ai_denoise.strength = if a.ai_denoise.enabled { v } else { 0.0 };
        },
    ),
    spec(
        "monochrome",
        0.0,
        1.0,
        |a| f32::from(u8::from(a.convert_to_grayscale)),
        |a, v| a.convert_to_grayscale = v >= 0.5,
    ),
    spec("curve_black", 0.0, 0.5, get_curve_black, set_curve_black),
    spec(
        "soften_mix",
        0.0,
        100.0,
        |a| effect(a.soften.enabled, a.soften.mix),
        |a, v| {
            let d = redlnx_common::SoftenSettings::default();
            (a.soften.enabled, a.soften.mix) = set_effect(v, d.mix);
        },
    ),
    spec(
        "bloom_strength",
        0.0,
        100.0,
        |a| effect(a.bloom.enabled, a.bloom.strength),
        |a, v| {
            let d = redlnx_common::BloomSettings::default();
            (a.bloom.enabled, a.bloom.strength) = set_effect(v, d.strength);
        },
    ),
    spec(
        "halation_strength",
        0.0,
        100.0,
        |a| effect(a.halation.enabled, a.halation.strength),
        |a, v| {
            let d = redlnx_common::HalationSettings::default();
            (a.halation.enabled, a.halation.strength) = set_effect(v, d.strength);
        },
    ),
    spec(
        "pro_mist_strength",
        0.0,
        100.0,
        |a| effect(a.pro_mist.enabled, a.pro_mist.strength),
        |a, v| {
            let d = redlnx_common::ProMistSettings::default();
            (a.pro_mist.enabled, a.pro_mist.strength) = set_effect(v, d.strength);
        },
    ),
    spec(
        "dark_orton_strength",
        0.0,
        100.0,
        |a| effect(a.dark_orton.enabled, a.dark_orton.strength),
        |a, v| {
            let d = redlnx_common::DarkOrtonSettings::default();
            (a.dark_orton.enabled, a.dark_orton.strength) = set_effect(v, d.strength);
        },
    ),
    spec(
        "crisp_strength",
        0.0,
        100.0,
        |a| effect(a.crisp.enabled, a.crisp.strength),
        |a, v| {
            let d = redlnx_common::CrispSettings::default();
            (a.crisp.enabled, a.crisp.strength) = set_effect(v, d.strength);
        },
    ),
    spec(
        "bleach_strength",
        0.0,
        100.0,
        |a| effect(a.bleach_bypass.enabled, a.bleach_bypass.strength),
        |a, v| {
            let d = redlnx_common::BleachBypassSettings::default();
            (a.bleach_bypass.enabled, a.bleach_bypass.strength) = set_effect(v, d.strength);
        },
    ),
];

const fn spec(
    key: &'static str,
    min: f32,
    max: f32,
    getter: fn(&DevelopSettings) -> f32,
    setter: fn(&mut DevelopSettings, f32),
) -> SliderSpec {
    SliderSpec {
        key,
        min,
        max,
        getter,
        setter,
    }
}

fn effect(enabled: bool, strength: f32) -> f32 {
    if enabled { strength } else { 0.0 }
}

/// An effect at `v`; at zero it goes off and keeps its default strength, so a
/// Mood taken away leaves no trace in the sidecar.
fn set_effect(v: f32, default_strength: f32) -> (bool, f32) {
    if v > 0.01 {
        (true, v)
    } else {
        (false, default_strength)
    }
}

/// The points a curve starts and ends on, by input.
fn end_points(points: &[ToneCurvePoint]) -> Option<(&ToneCurvePoint, &ToneCurvePoint)> {
    let first = points.iter().min_by(|p, q| p.input.total_cmp(&q.input))?;
    let last = points.iter().max_by(|p, q| p.input.total_cmp(&q.input))?;
    Some((first, last))
}

/// The outputs the point curve starts and ends on; a curve that is off or
/// empty is the identity.
fn curve_ends(a: &DevelopSettings) -> (f32, f32) {
    let settings = &a.tone_curve_settings;
    match end_points(&settings.point_curve.points) {
        Some((first, last)) if settings.use_point_curve => (first.output, last.output),
        _ => (0.0, 1.0),
    }
}

/// The black point of the point curve: the output it starts on.
fn get_curve_black(a: &DevelopSettings) -> f32 {
    curve_ends(a).0
}

fn is_identity(points: &[ToneCurvePoint]) -> bool {
    points.iter().all(|p| (p.output - p.input).abs() <= 1e-4)
}

/// The point curve is on and draws nothing.
pub(super) fn curve_is_identity(a: &DevelopSettings) -> bool {
    is_identity(&a.tone_curve_settings.point_curve.points)
}

/// Half the 8-bit step the sidecar keeps a curve output in.
const HALF_CURVE_STEP: f32 = 0.5 / 255.0;

/// A curve that is one straight line keeps its two ends only: the line
/// between them draws the same, and a hand shaping the curve afterwards
/// starts from no point but its own.
fn straighten(points: &mut Vec<ToneCurvePoint>) {
    let Some((first, last)) = end_points(points) else {
        return;
    };
    let (first, last) = (first.clone(), last.clone());
    let span = last.input - first.input;
    if points.len() <= 2 || span <= 1e-4 {
        return;
    }
    let slope = (last.output - first.output) / span;
    let on_line = |p: &ToneCurvePoint| {
        let line = first.output + (p.input - first.input) * slope;
        (p.output - line).abs() <= HALF_CURVE_STEP
    };
    if points.iter().all(on_line) {
        *points = vec![first, last];
    }
}

/// Refit the point curve so it starts on `black` and ends on `white`: every
/// output keeps its place between the two ends, as Levels' output sliders
/// leave a curve's shape alone. An end moved by itself bends a curve of the
/// photo's own around its other points. A curve that does not rise, or ends
/// that would meet, are left as they are. A straight line is left on its two
/// ends, whoever wrote the points between them.
///
/// A curve that is off is switched on only when an end leaves its place, and
/// starts again from its two endpoints: a curve of its own that was switched
/// off is not brought back. Switching it off again is the caller's, which
/// knows who switched it on.
fn refit_curve(a: &mut DevelopSettings, black: f32, white: f32) {
    let (lo, hi) = curve_ends(a);
    let settings = &mut a.tone_curve_settings;
    let points = &mut settings.point_curve.points;
    if !settings.use_point_curve {
        if (black - lo).abs() <= 1e-4 && (white - hi).abs() <= 1e-4 {
            return;
        }
        points.clear();
        settings.use_point_curve = true;
    }
    if points.is_empty() {
        *points = vec![ToneCurvePoint::new(0.0, 0.0), ToneCurvePoint::new(1.0, 1.0)];
    }
    if hi - lo <= 1e-4 || white - black <= 1e-4 {
        return;
    }
    let scale = (white - black) / (hi - lo);
    for point in points.iter_mut() {
        point.output = black + (point.output - lo) * scale;
    }
    straighten(points);
}

/// Raise the black point, the white point held.
fn set_curve_black(a: &mut DevelopSettings, v: f32) {
    let (_, white) = curve_ends(a);
    refit_curve(a, v, white);
}

/// The step the XMP keeps `key` in, where it is coarser than the lever: a
/// value on that step reads back from the sidecar unchanged.
pub(crate) fn xmp_step(key: &str) -> Option<f32> {
    match key {
        "exposure" => Some(0.01),
        "pcv_amount" => Some(1.0),
        "curve_black" => Some(1.0 / 255.0),
        _ => None,
    }
}

/// `amount` on the step the XMP keeps `key` in.
pub(super) fn stepped(key: &str, amount: f32) -> f32 {
    xmp_step(key).map_or(amount, |step| (amount / step).round() * step)
}

/// Every lever a writer can leave a value on: the slider surface first, then
/// the Mood's own and the Detail levers a style learns. A key listed twice
/// reads the same field.
pub(crate) fn all() -> impl Iterator<Item = &'static SliderSpec> {
    SLIDER_SPECS
        .iter()
        .chain(MOOD_LEVERS.iter())
        .chain(DETAIL_SPECS.iter())
}

/// The lever `key`.
pub(crate) fn lever(key: &str) -> Option<&'static SliderSpec> {
    all().find(|spec| spec.key == key)
}

/// Grading wheels as Cartesian points (hue the angle, saturation the radius),
/// so a wheel contribution adds and comes away like any other lever.
pub(super) fn grading<'a>(a: &'a mut DevelopSettings, key: &str) -> Option<&'a mut ColorGrading> {
    match key {
        "cg_shadows" => Some(&mut a.shadows_tint),
        "cg_midtones" => Some(&mut a.midtones_tint),
        "cg_highlights" => Some(&mut a.highlights_tint),
        "cg_global" => Some(&mut a.global_tint),
        _ => None,
    }
}

pub(super) fn grading_point(grading: &ColorGrading) -> [f32; 2] {
    let (sin, cos) = (grading.hue as f32).to_radians().sin_cos();
    let r = grading.saturation as f32;
    [r * cos, r * sin]
}

pub(super) fn set_grading_point(grading: &mut ColorGrading, point: [f32; 2]) {
    let r = point[0].hypot(point[1]).min(100.0);
    grading.saturation = r.round() as i32;
    // A wheel back at its centre returns to the untouched grading's hue.
    grading.hue = if grading.saturation > 0 {
        point[1]
            .atan2(point[0])
            .to_degrees()
            .rem_euclid(360.0)
            .round() as i32
            % 360
    } else {
        0
    };
}
