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

//! Colour-identity guard.
//!
//! Colour identity (grading-wheel tint, per-channel HSL chroma, split-toning
//! balance) is a decision, not a quantity to average. Across collections that
//! point in opposite directions, a median/dominant aggregate silently picks
//! one pole (e.g. `hsl_blue.sat` spanning −17…+18 aggregated to +18).
//!
//! Rule: a dimension whose per-collection distribution is multi-modal
//! (significant mass on opposing poles) goes to neutral (0), never the mean,
//! never a pole. A unimodal distribution passes through untouched.
//!
//! Perimeter: grading wheels (hue+sat), per-channel HSL (hue+sat), camera
//! calibration primaries (6 signed R/G/B hue+sat scalars), split-toning
//! balance. Tonals, global saturation/vibrance and white balance are averaged.

use redlnx_common::{ColorGrading, DevelopSettings};

/// Magnitude below which a signed colour value is noise, not a pole; matches
/// the slider fitter's `MIN_IQR_WIDTH`.
const COLOR_POLE_DEADBAND: i32 = 5;

/// Share of the collections each opposing pole must hold (and at least
/// [`MIN_POLE_COUNT`]) to count as a second mode rather than an outlier.
const MIN_POLE_FRACTION: f32 = 0.20;

/// Absolute floor for a pole's mass, so with a tiny `n` one collection is
/// never a pole.
const MIN_POLE_COUNT: usize = 2;

/// Below this many collections a second mode cannot be told from noise; the
/// aggregate is left as-is.
const MIN_COLLECTIONS_FOR_GUARD: usize = 3;

/// Mean resultant length (R̄ = |Σ chroma_vec| / Σ|chroma_vec|) below which the
/// grading-wheel tints are incoherent (opposing hues, or present/absent).
/// 0.5 ≈ vectors spread past ~120°; a single coherent tint keeps R̄ ≈ 1.
const WHEEL_COHERENCE_MIN: f32 = 0.5;

/// Wheels whose strongest per-collection saturation is at/below this are
/// skipped as ~neutral (also avoids dividing by zero chroma).
const WHEEL_SAT_FLOOR: i32 = 3;

/// Per-collection pole mass required on each side of zero for a real second mode.
fn min_pole_mass(n: usize) -> usize {
    ((n as f32 * MIN_POLE_FRACTION).ceil() as usize).max(MIN_POLE_COUNT)
}

/// A SIGNED colour scalar (HSL hue/sat, split-toning balance) is bimodal when
/// both signs carry pole mass past the deadband.
fn is_sign_bimodal(values: &[i32]) -> bool {
    let n = values.len();
    if n < MIN_COLLECTIONS_FOR_GUARD {
        return false;
    }
    let m = min_pole_mass(n);
    let pos = values.iter().filter(|&&v| v >= COLOR_POLE_DEADBAND).count();
    let neg = values
        .iter()
        .filter(|&&v| v <= -COLOR_POLE_DEADBAND)
        .count();
    pos >= m && neg >= m
}

/// A grading wheel (hue 0-360, sat 0-100) is incoherent when the per-collection
/// chroma vectors `sat·(cosθ, sinθ)` do not point the same way. `false` for a
/// faint/empty set.
fn wheel_is_incoherent(wheels: &[ColorGrading]) -> bool {
    let n = wheels.len();
    if n < MIN_COLLECTIONS_FOR_GUARD {
        return false;
    }
    let mut sum_x = 0.0f32;
    let mut sum_y = 0.0f32;
    let mut total_mag = 0.0f32;
    let mut max_sat = 0;
    for w in wheels {
        max_sat = max_sat.max(w.saturation);
        let sat = w.saturation as f32;
        let theta = (w.hue as f32).to_radians();
        sum_x += sat * theta.cos();
        sum_y += sat * theta.sin();
        total_mag += sat.abs();
    }
    if max_sat <= WHEEL_SAT_FLOOR || total_mag <= f32::EPSILON {
        return false;
    }
    let resultant = (sum_x * sum_x + sum_y * sum_y).sqrt();
    (resultant / total_mag) < WHEEL_COHERENCE_MIN
}

/// Collapse a wheel's hue+sat to neutral, keeping luminance (tonal, out of
/// perimeter).
fn neutralize_wheel(wheel: &mut ColorGrading) {
    wheel.hue = 0;
    wheel.saturation = 0;
}

/// Neutralise every multi-modal colour-identity dimension of `global` in place,
/// judged over the per-collection medians `per_collection`. Returns the number
/// of dimensions neutralised (0 ⇒ `global` untouched).
pub fn neutralize_bimodal_color_identity(
    global: &mut DevelopSettings,
    per_collection: &[DevelopSettings],
) -> usize {
    if per_collection.len() < MIN_COLLECTIONS_FOR_GUARD {
        return 0;
    }
    let mut neutralized = 0usize;

    // ── Grading wheels: chroma-vector coherence (hue is circular). ──
    #[allow(clippy::type_complexity)] // local signature; a type alias wouldn't improve clarity
    let wheels: [(&str, fn(&mut DevelopSettings) -> &mut ColorGrading); 4] = [
        ("shadows_tint", |a| &mut a.shadows_tint),
        ("midtones_tint", |a| &mut a.midtones_tint),
        ("highlights_tint", |a| &mut a.highlights_tint),
        ("global_tint", |a| &mut a.global_tint),
    ];
    for (name, accessor) in wheels {
        let samples: Vec<ColorGrading> = per_collection
            .iter()
            .map(|adj| match name {
                "shadows_tint" => adj.shadows_tint.clone(),
                "midtones_tint" => adj.midtones_tint.clone(),
                "highlights_tint" => adj.highlights_tint.clone(),
                _ => adj.global_tint.clone(),
            })
            .collect();
        if wheel_is_incoherent(&samples) {
            let wheel = accessor(global);
            if wheel.hue != 0 || wheel.saturation != 0 {
                neutralize_wheel(wheel);
                neutralized += 1;
            }
        }
    }

    // Per-channel HSL: identity is a signed scalar per named colour, not an angle.
    let hsl_channels: [fn(&redlnx_common::HSLAdjustments) -> &redlnx_common::HSLChannel; 8] = [
        |h| &h.red,
        |h| &h.orange,
        |h| &h.yellow,
        |h| &h.green,
        |h| &h.aqua,
        |h| &h.blue,
        |h| &h.purple,
        |h| &h.magenta,
    ];
    let hsl_channels_mut: [fn(&mut redlnx_common::HSLAdjustments) -> &mut redlnx_common::HSLChannel;
        8] = [
        |h| &mut h.red,
        |h| &mut h.orange,
        |h| &mut h.yellow,
        |h| &mut h.green,
        |h| &mut h.aqua,
        |h| &mut h.blue,
        |h| &mut h.purple,
        |h| &mut h.magenta,
    ];
    for (get, get_mut) in hsl_channels.into_iter().zip(hsl_channels_mut) {
        let sats: Vec<i32> = per_collection
            .iter()
            .map(|adj| get(&adj.hsl).saturation)
            .collect();
        let hues: Vec<i32> = per_collection.iter().map(|adj| get(&adj.hsl).hue).collect();
        // Opposing hue shifts conflict even under a coherent saturation.
        if is_sign_bimodal(&sats) || is_sign_bimodal(&hues) {
            let channel = get_mut(&mut global.hsl);
            if channel.hue != 0 || channel.saturation != 0 {
                channel.hue = 0;
                channel.saturation = 0;
                neutralized += 1;
            }
        }
    }

    // Camera-calibration primaries: 6 signed R/G/B hue+sat scalars (−100..+100),
    // each judged independently like an HSL channel.
    #[allow(clippy::type_complexity)] // local signature; a type alias wouldn't improve clarity
    let cal_dims: [(
        fn(&DevelopSettings) -> f32,
        fn(&mut DevelopSettings) -> &mut f32,
    ); 6] = [
        (|a| a.calibration.red_hue, |a| &mut a.calibration.red_hue),
        (
            |a| a.calibration.red_saturation,
            |a| &mut a.calibration.red_saturation,
        ),
        (
            |a| a.calibration.green_hue,
            |a| &mut a.calibration.green_hue,
        ),
        (
            |a| a.calibration.green_saturation,
            |a| &mut a.calibration.green_saturation,
        ),
        (|a| a.calibration.blue_hue, |a| &mut a.calibration.blue_hue),
        (
            |a| a.calibration.blue_saturation,
            |a| &mut a.calibration.blue_saturation,
        ),
    ];
    for (get, get_mut) in cal_dims {
        let values: Vec<i32> = per_collection
            .iter()
            .map(|adj| get(adj).round() as i32)
            .collect();
        if is_sign_bimodal(&values) {
            let field = get_mut(global);
            if *field != 0.0 {
                *field = 0.0;
                neutralized += 1;
            }
        }
    }

    // ── Split-toning balance (signed −100..+100). ──
    let balances: Vec<i32> = per_collection
        .iter()
        .map(|adj| adj.split_toning_balance)
        .collect();
    if is_sign_bimodal(&balances) && global.split_toning_balance != 0 {
        global.split_toning_balance = 0;
        neutralized += 1;
    }

    neutralized
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)] // test fixtures build config structs field-by-field
#[path = "color_identity_guard_tests.rs"]
mod tests;
