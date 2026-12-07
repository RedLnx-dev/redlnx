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
// XMP Point Colors turned into RedLnx samples. The format selects and
// corrects after its tone, in HSV of linear ProPhoto RGB; RedLnx selects in
// Oklab before its tone. The translation finds, through RedLnx's own tone,
// the colour that shows as the format's source, then carries the bars and the
// corrections over through the same tone.
//
// Every constant was measured on reference renders of known colours:
// a hue shift of 1 turns the HSV hue by 0.6 rad; saturation and value scale
// by (1 + k |x|) up or 1 / (1 + k |x|) down, k 0.9 and 1.17; at Range 50 the
// hue bar spans 1.3 sextants; Range stretches only the falloff, half as wide
// at 0, half again at 1.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use redlnx_common::{
    CrsPointColor, DevelopSettings, MaskAdjustments, NativePointColorSample, PointColorBars,
    PointColorPayload, masking::Mask,
};

use crate::color::{
    BRADFORD_D50_TO_D65, LIN_REC2020_TO_LIN_SRGB, XYZ_D65_TO_SRGB, srgb_decode, srgb_encode,
};
use crate::oklab::{linear_rgb_to_oklab, oklab_to_linear_rgb};
use crate::pipeline::LinearImage;

const HUE_SHIFT_SEXTANTS: f32 = 0.6 * 3.0 / std::f32::consts::PI;
const SATURATION_GAIN: f32 = 0.9;
const VALUE_GAIN: f32 = 1.17;
const HUE_WINDOW_SEXTANTS: f32 = 1.3;

/// ROMM (ProPhoto) RGB to XYZ, D50.
const PROPHOTO_TO_XYZ_D50: [[f32; 3]; 3] = [
    [0.797_674_9, 0.135_191_7, 0.031_353_4],
    [0.288_040_2, 0.711_874_1, 0.000_085_7],
    [0.0, 0.0, 0.825_21],
];

/// The frame-wide samples the render applies: XMP Point Colors not yet turned
/// into samples, then RedLnx's own.
pub fn frame_samples(adj: &DevelopSettings) -> Cow<'_, [NativePointColorSample]> {
    match pending(adj.point_colors.as_ref()) {
        None => Cow::Borrowed(&adj.native_point_colors),
        Some(payload) => {
            let mut samples = cached(payload, adj);
            samples.extend(adj.native_point_colors.iter().cloned());
            Cow::Owned(samples)
        }
    }
}

/// Turns every XMP Point Color the edit carries, frame-wide and in each mask,
/// into RedLnx samples ahead of the edit's own, and marks the XMP entries
/// translated. They stay in place so the sidecar round-trips.
pub fn translate_into(adj: &mut DevelopSettings) {
    let tone = tone_adjustments(adj);
    if let Some(payload) = adj.point_colors.as_mut() {
        settle(payload, &mut adj.native_point_colors, &tone, "lightroom");
    }
    for (index, adjustments) in mask_adjustments(adj).into_iter().enumerate() {
        if let Some(payload) = adjustments.point_colors.as_mut() {
            settle(
                payload,
                &mut adjustments.native_point_colors,
                &tone,
                &format!("lightroom-mask{index}"),
            );
        }
    }
}

/// One payload into `samples`. A payload translated before placeholder
/// records were skipped may have left the sample of one among the saved
/// ones: it goes only where it is exactly the sample that record translates
/// to, so an edited or doubtful sample stays.
fn settle(
    payload: &mut PointColorPayload,
    samples: &mut Vec<NativePointColorSample>,
    tone: &DevelopSettings,
    prefix: &str,
) {
    if !payload.translated {
        let mut translated = translate(payload, tone, prefix);
        translated.append(samples);
        *samples = translated;
        payload.translated = true;
        return;
    }
    let placeholders = payload
        .entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| CrsPointColor::parse(entry).is_some_and(|p| p.is_placeholder()))
        .map(|(index, _)| format!("{prefix}-{index}"))
        .collect::<Vec<_>>();
    if placeholders.is_empty() {
        return;
    }
    let ghosts = translate_with(payload, tone, prefix, |_| true)
        .into_iter()
        .filter(|sample| placeholders.contains(&sample.id))
        .collect::<Vec<_>>();
    samples.retain(|sample| !ghosts.contains(sample));
}

/// Every mask's own adjustments, whichever list the mask lives in.
fn mask_adjustments(adj: &mut DevelopSettings) -> Vec<&mut MaskAdjustments> {
    let mut all = adj
        .masks
        .iter_mut()
        .map(|mask| match mask {
            Mask::Radial(m) => &mut m.adjustments,
            Mask::Linear(m) => &mut m.adjustments,
            Mask::Range(m) => &mut m.adjustments,
            Mask::DepthRange(m) => &mut m.adjustments,
            Mask::Brush(m) => &mut m.adjustments,
            Mask::Combined(m) => &mut m.adjustments,
            Mask::Subject(m) => &mut m.adjustments,
            Mask::Sky(m) => &mut m.adjustments,
            Mask::Background(m) => &mut m.adjustments,
        })
        .collect::<Vec<_>>();
    all.extend(
        adj.subject_masks
            .iter_mut()
            .map(|mask| &mut mask.adjustments),
    );
    all.extend(adj.sky_mask.iter_mut().map(|mask| &mut mask.adjustments));
    all.extend(
        adj.background_mask
            .iter_mut()
            .map(|mask| &mut mask.adjustments),
    );
    all
}

fn pending(payload: Option<&PointColorPayload>) -> Option<&PointColorPayload> {
    payload.filter(|payload| !payload.translated && !payload.entries.is_empty())
}

/// Translations by entries and tone: a render asks for the same answer many
/// times per frame, and a translation runs the tone dozens of times.
fn cached(payload: &PointColorPayload, adj: &DevelopSettings) -> Vec<NativePointColorSample> {
    static CACHE: OnceLock<Mutex<HashMap<String, Vec<NativePointColorSample>>>> = OnceLock::new();
    let tone = tone_adjustments(adj);
    let key = format!(
        "{:?}|{:?}|{}",
        payload.entries,
        payload.variances,
        serde_json::to_string(&tone).unwrap_or_default()
    );
    let cache = CACHE.get_or_init(Default::default);
    if let Some(samples) = cache.lock().ok().and_then(|cache| cache.get(&key).cloned()) {
        return samples;
    }
    let samples = translate(payload, &tone, "lightroom");
    if let Ok(mut cache) = cache.lock() {
        if cache.len() >= 16 {
            cache.clear();
        }
        cache.insert(key, samples.clone());
    }
    samples
}

/// The edit as the tone sees a lone colour: the spatial tone and chroma
/// levers need a neighbourhood a colour does not have.
fn tone_adjustments(adj: &DevelopSettings) -> DevelopSettings {
    DevelopSettings {
        highlights: 0,
        shadows: 0,
        whites: 0,
        blacks: 0,
        chroma_contrast: 0,
        tonal_zones: Default::default(),
        masks: Vec::new(),
        point_colors: None,
        native_point_colors: Vec::new(),
        ..adj.clone()
    }
}

/// Scene-linear Rec.2020 colours as the tone shows them: display-linear sRGB.
fn shown(tone: &DevelopSettings, colors: &[[f32; 3]]) -> Vec<[f32; 3]> {
    if colors.is_empty() {
        return Vec::new();
    }
    let mut image = LinearImage {
        width: colors.len() as u32,
        height: 1,
        pixels: colors.to_vec(),
    };
    crate::preview::render_tonescale_tail(&mut image, tone);
    image.pixels
}

/// The samples of every record but the format's placeholders. A sample's id
/// is its record's position among all of them, so the ids of real points do
/// not move.
fn translate(
    payload: &PointColorPayload,
    tone: &DevelopSettings,
    prefix: &str,
) -> Vec<NativePointColorSample> {
    translate_with(payload, tone, prefix, |point| !point.is_placeholder())
}

fn translate_with(
    payload: &PointColorPayload,
    tone: &DevelopSettings,
    prefix: &str,
    keep: impl Fn(&CrsPointColor) -> bool,
) -> Vec<NativePointColorSample> {
    let points = payload
        .entries
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| Some((index, CrsPointColor::parse(entry).filter(&keep)?)))
        .collect::<Vec<_>>();
    let targets = points
        .iter()
        .map(|(_, point)| display_from_hsv(point.src_hue, point.src_sat, point.src_lum))
        .collect::<Vec<_>>();
    let sources = invert(tone, &targets);
    points
        .iter()
        .zip(sources)
        .zip(&targets)
        .map(|(((index, point), source), target)| {
            let variance = payload.variances.get(*index).copied().unwrap_or(0.0);
            sample(
                tone,
                point,
                source,
                *target,
                variance,
                format!("{prefix}-{index}"),
            )
        })
        .collect()
}

fn sample(
    tone: &DevelopSettings,
    point: &CrsPointColor,
    source: [f32; 3],
    target: [f32; 3],
    variance: f32,
    id: String,
) -> NativePointColorSample {
    let (h, s, v) = (point.src_hue, point.src_sat, point.src_lum);
    let shown_lab = display_lab(target);
    let shown_hue = shown_lab[2].atan2(shown_lab[1]);
    let shown_chroma = shown_lab[1].hypot(shown_lab[2]);
    let source_lab = linear_rgb_to_oklab(source[0], source[1], source[2]);
    let source_chroma = source_lab[1].hypot(source_lab[2]);
    let falloff = 0.5 + point.range_amount.clamp(0.0, 1.0);
    let stretched = |bar: [f32; 4]| {
        [
            bar[1] + (bar[0] - bar[1]) * falloff,
            bar[1],
            bar[2],
            bar[2] + (bar[3] - bar[2]) * falloff,
        ]
    };

    // Hue: offsets on the format's window, measured as the Oklab hue they show.
    let hue = stretched(point.hue_range).map(|position| {
        let lab = display_lab(display_from_hsv(
            h + (position - 0.5) * HUE_WINDOW_SEXTANTS,
            s,
            v,
        ));
        wrap_degrees((lab[2].atan2(lab[1]) - shown_hue).to_degrees())
    });
    // Chroma: absolute saturation points, carried to the source as a ratio.
    let chroma = stretched(point.sat_range).map(|saturation| {
        let lab = display_lab(display_from_hsv(h, saturation.clamp(0.0, 1.0), v));
        let shown = lab[1].hypot(lab[2]);
        if shown_chroma > 1e-4 {
            source_chroma * (shown / shown_chroma - 1.0)
        } else {
            shown - shown_chroma
        }
    });
    // Lightness: the value each point shows, found on the source's own scale.
    let values = stretched(point.lum_range).map(|encoded| srgb_decode(encoded.clamp(0.0, 1.0)));
    let gain = |amount: f32, k: f32| {
        let factor = 1.0 + k * amount.abs();
        if amount < 0.0 { 1.0 / factor } else { factor }
    };
    let mut wanted = values.to_vec();
    wanted.push(v * gain(point.lum_scale, VALUE_GAIN));
    let scales = scale_for_values(tone, source, h, s, &wanted);
    let lightness = [0, 1, 2, 3].map(|i| {
        let lab = scaled_lab(source, scales[i]);
        lab[0] - source_lab[0]
    });

    // Corrections, read off the colour the format's correction makes of the source.
    let turned = display_lab(display_from_hsv(
        h + HUE_SHIFT_SEXTANTS * point.hue_shift,
        s,
        v,
    ));
    let hue_degrees = wrap_degrees((turned[2].atan2(turned[1]) - shown_hue).to_degrees());
    let saturated = display_lab(display_from_hsv(
        h,
        (s * gain(point.sat_scale, SATURATION_GAIN)).clamp(0.0, 1.0),
        v,
    ));
    let saturation = if shown_chroma > 1e-4 {
        saturated[1].hypot(saturated[2]) / shown_chroma
    } else {
        gain(point.sat_scale, SATURATION_GAIN)
    };

    NativePointColorSample {
        id,
        enabled: true,
        sample_rgb: source,
        display_srgb: target
            .map(|value| (srgb_encode(value.clamp(0.0, 1.0)) * 255.0).round() as u8),
        hue: hue_degrees.clamp(-180.0, 180.0),
        saturation: saturation.clamp(0.0, 2.0),
        brightness: scales[4].clamp(0.0, 2.0),
        variance: (variance * 100.0).clamp(-100.0, 100.0),
        range: 50.0,
        skin_tone: 0.0,
        bars: Some(PointColorBars {
            hue,
            chroma,
            lightness,
        }),
        ..NativePointColorSample::default()
    }
}

/// A format HSV colour (linear ProPhoto, hue in sextants) as display-linear sRGB.
fn display_from_hsv(hue: f32, saturation: f32, value: f32) -> [f32; 3] {
    let prophoto = hsv_to_rgb(hue.rem_euclid(6.0), saturation, value);
    let xyz = crate::color::mat3_mul_vec3(&PROPHOTO_TO_XYZ_D50, prophoto);
    let xyz = crate::color::mat3_mul_vec3(&BRADFORD_D50_TO_D65, xyz);
    crate::color::mat3_mul_vec3(&XYZ_D65_TO_SRGB, xyz)
}

fn hsv_to_rgb(hue: f32, saturation: f32, value: f32) -> [f32; 3] {
    let chroma = value * saturation;
    let x = chroma * (1.0 - ((hue % 2.0) - 1.0).abs());
    let m = value - chroma;
    let (r, g, b) = match hue as u32 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    [r + m, g + m, b + m]
}

/// Oklab of a display-linear sRGB colour.
fn display_lab(srgb: [f32; 3]) -> [f32; 3] {
    let rec2020 = crate::color::mat3_mul_vec3(&srgb_to_rec2020(), srgb);
    linear_rgb_to_oklab(rec2020[0], rec2020[1], rec2020[2])
}

fn srgb_to_rec2020() -> [[f32; 3]; 3] {
    crate::color::inv3(&LIN_REC2020_TO_LIN_SRGB).expect("Rec.2020 to sRGB is invertible")
}

fn wrap_degrees(degrees: f32) -> f32 {
    degrees - 360.0 * (degrees / 360.0).round()
}

fn scaled_lab(source: [f32; 3], scale: f32) -> [f32; 3] {
    linear_rgb_to_oklab(source[0] * scale, source[1] * scale, source[2] * scale)
}

/// For each wanted format value, the factor on the source that the tone
/// shows at that value's lightness. Bisection on a log scale, all values at once.
fn scale_for_values(
    tone: &DevelopSettings,
    source: [f32; 3],
    hue: f32,
    saturation: f32,
    values: &[f32],
) -> Vec<f32> {
    let wanted = values
        .iter()
        .map(|&value| display_lab(display_from_hsv(hue, saturation, value))[0])
        .collect::<Vec<_>>();
    let mut low = vec![-14.0f32; values.len()];
    let mut high = vec![6.0f32; values.len()];
    for _ in 0..24 {
        let colors = low
            .iter()
            .zip(&high)
            .map(|(lo, hi)| source.map(|channel| channel * (0.5 * (lo + hi)).exp2()))
            .collect::<Vec<_>>();
        for (index, shown) in shown(tone, &colors).into_iter().enumerate() {
            let mid = 0.5 * (low[index] + high[index]);
            if display_lab(shown)[0] < wanted[index] {
                low[index] = mid;
            } else {
                high[index] = mid;
            }
        }
    }
    values
        .iter()
        .enumerate()
        .map(|(index, &value)| {
            if value <= 0.0 {
                0.0
            } else {
                (0.5 * (low[index] + high[index])).exp2()
            }
        })
        .collect()
}

/// The scene-linear Rec.2020 colours the tone shows as each display-linear
/// sRGB target: Gauss-Newton in Oklab with a numerical Jacobian.
fn invert(tone: &DevelopSettings, targets: &[[f32; 3]]) -> Vec<[f32; 3]> {
    const STEP: f32 = 1e-3;
    let goals = targets
        .iter()
        .map(|target| display_lab(*target))
        .collect::<Vec<_>>();
    let mut guesses = goals.clone();
    for _ in 0..24 {
        let mut probes = Vec::with_capacity(guesses.len() * 4);
        for guess in &guesses {
            probes.push(oklab_to_linear_rgb(guess[0], guess[1], guess[2]));
            for axis in 0..3 {
                let mut moved = *guess;
                moved[axis] += STEP;
                probes.push(oklab_to_linear_rgb(moved[0], moved[1], moved[2]));
            }
        }
        let seen = shown(tone, &probes)
            .into_iter()
            .map(display_lab)
            .collect::<Vec<_>>();
        let mut settled = true;
        for (index, guess) in guesses.iter_mut().enumerate() {
            let at = seen[index * 4];
            let residual = [0, 1, 2].map(|axis| goals[index][axis] - at[axis]);
            if residual.iter().map(|r| r * r).sum::<f32>() < 1e-10 {
                continue;
            }
            settled = false;
            let jacobian = [0, 1, 2].map(|row| {
                [0, 1, 2].map(|axis| (seen[index * 4 + 1 + axis][row] - at[row]) / STEP)
            });
            let Some(inverse) = crate::color::inv3(&jacobian) else {
                continue;
            };
            let mut step = crate::color::mat3_mul_vec3(&inverse, residual);
            let length = step.iter().map(|s| s * s).sum::<f32>().sqrt();
            if length > 0.1 {
                step = step.map(|s| s * 0.1 / length);
            }
            for axis in 0..3 {
                guess[axis] += step[axis];
            }
            guess[0] = guess[0].max(0.0);
        }
        if settled {
            break;
        }
    }
    guesses
        .into_iter()
        .map(|lab| oklab_to_linear_rgb(lab[0], lab[1], lab[2]))
        .collect()
}

#[cfg(test)]
#[path = "crs_point_color_tests.rs"]
mod tests;
