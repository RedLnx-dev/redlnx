// File - parametric.rs - Parametric four-zone tone curve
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
// The shape is measured, not modelled: `parametric_camera_raw.json` holds the
// reference curves measured on a neutral ramp,
// on the sRGB-encoded axis the user curve lives on.
//
// Structure read off those measurements: Shadows and Highlights act first, on
// the two sides of the midtone split; one joint Darks/Lights curve then acts on
// the whole range (pairs compose exactly, to 0.15/255). Slider values between
// the measured 25-steps interpolate with Catmull-Rom. Splits: Shadows is
// tabulated against its split; Highlights and Darks/Lights move with the
// midtone/highlight split by a Schlick bias conjugation, which reproduces the
// highlight split to 0.9/255 and the midtone split to a few levels (residual
// checked against the held-out fixture in `parametric_tests`).
//
// The curve composes with the master point curve into one tone curve, applied
// hue-preserving by `point_curves::baked_tone_table`.

use redlnx_common::ParametricToneCurve;

/// Parameters of the parametric tone curve. The four region sliders are
/// normalised from the XMP `crs:` -100..+100 range to `[-1.0, 1.0]`; the three
/// split points are the `crs:` 0..100 boundaries normalised to `[0, 1]`.
#[derive(Debug, Clone, Copy)]
pub struct ParametricParams {
    pub highlights: f32,
    pub lights: f32,
    pub darks: f32,
    pub shadows: f32,
    pub shadow_split: f32,
    pub midtone_split: f32,
    pub highlight_split: f32,
}

impl ParametricParams {
    pub fn from_settings(p: &ParametricToneCurve) -> Self {
        Self {
            highlights: p.highlights / 100.0,
            lights: p.lights / 100.0,
            darks: p.darks / 100.0,
            shadows: p.shadows / 100.0,
            shadow_split: p.shadow_split as f32 / 100.0,
            midtone_split: p.midtone_split as f32 / 100.0,
            highlight_split: p.highlight_split as f32 / 100.0,
        }
    }

    fn is_identity(&self) -> bool {
        [self.highlights, self.lights, self.darks, self.shadows]
            .iter()
            .all(|value| value.abs() < 1e-4)
    }
}

impl Default for ParametricParams {
    fn default() -> Self {
        // All four region sliders zero = identity (the split points are then
        // irrelevant). Split defaults are the `crs:Parametric*Split` defaults
        // (25 / 50 / 75).
        Self {
            highlights: 0.0,
            lights: 0.0,
            darks: 0.0,
            shadows: 0.0,
            shadow_split: 0.25,
            midtone_split: 0.50,
            highlight_split: 0.75,
        }
    }
}

const KNOTS: usize = 65;

#[derive(serde::Deserialize)]
struct Table {
    values: [f64; 9],
    shadow_splits: [f64; 5],
    shadows: Vec<Vec<Vec<f64>>>,
    highlights: Vec<Vec<f64>>,
    darks_lights: Vec<Vec<Vec<f64>>>,
}

fn table() -> &'static Table {
    static TABLE: std::sync::OnceLock<Table> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        serde_json::from_str(include_str!("parametric_camera_raw.json"))
            .expect("the measured parametric table is valid JSON")
    })
}

/// Catmull-Rom weights over the measured slider values (-100..100 by 25).
fn value_weights(value: f64, values: &[f64; 9]) -> [f64; 9] {
    let step = values[1] - values[0];
    let t = (value.clamp(values[0], values[8]) - values[0]) / step;
    let i = (t.floor() as usize).min(7);
    let f = t - i as f64;
    let coefficients = [
        (-f + 2.0 * f * f - f * f * f) / 2.0,
        (2.0 - 5.0 * f * f + 3.0 * f * f * f) / 2.0,
        (f + 4.0 * f * f - 3.0 * f * f * f) / 2.0,
        (-f * f + f * f * f) / 2.0,
    ];
    let mut weights = [0.0; 9];
    for (offset, coefficient) in coefficients.into_iter().enumerate() {
        weights[(i + offset).saturating_sub(1).min(8)] += coefficient;
    }
    weights
}

/// Linear weights of `value` over ascending `grid`, clamped to its ends.
fn grid_weights(value: f64, grid: &[f64; 5]) -> [f64; 5] {
    let value = value.clamp(grid[0], grid[4]);
    let i = grid
        .windows(2)
        .position(|pair| value <= pair[1])
        .unwrap_or(3);
    let f = (value - grid[i]) / (grid[i + 1] - grid[i]);
    let mut weights = [0.0; 5];
    weights[i] = 1.0 - f;
    weights[i + 1] = f;
    weights
}

/// Schlick's bias: maps 0.5 to `b`; `bias(·, 1 - b)` is its inverse.
fn bias(t: f64, b: f64) -> f64 {
    t / ((1.0 / b - 2.0) * (1.0 - t) + 1.0)
}

/// Knot values of `x + delta` for the weighted curves, kept non-decreasing:
/// the measurements are flat at the clipped ends and Catmull-Rom weights can
/// dip below zero, so a blend may wobble by a fraction of a level there.
fn blend<'a>(curves: impl IntoIterator<Item = (f64, &'a Vec<f64>)>) -> [f64; KNOTS] {
    let mut knots: [f64; KNOTS] = std::array::from_fn(|k| k as f64 / (KNOTS - 1) as f64);
    for (weight, deltas) in curves {
        if weight != 0.0 {
            for (knot, delta) in knots.iter_mut().zip(deltas) {
                *knot += weight * delta;
            }
        }
    }
    for k in 1..KNOTS {
        knots[k] = knots[k].max(knots[k - 1]);
    }
    knots
}

fn interpolate(knots: &[f64; KNOTS], x: f64) -> f64 {
    let f = x.clamp(0.0, 1.0) * (KNOTS - 1) as f64;
    let i = (f as usize).min(KNOTS - 2);
    knots[i] + (f - i as f64) * (knots[i + 1] - knots[i])
}

/// The parametric curve on the sRGB-encoded axis.
pub(crate) struct ParametricShape {
    shadows: [f64; KNOTS],
    highlights: [f64; KNOTS],
    darks_lights: [f64; KNOTS],
    midtone: f64,
    highlight_ratio: f64,
}

impl ParametricShape {
    /// `None` when every region slider is zero: the curve is the identity.
    pub(crate) fn new(params: &ParametricParams) -> Option<Self> {
        if params.is_identity() {
            return None;
        }
        let table = table();
        let shadow = (params.shadow_split as f64).clamp(0.02, 0.96);
        let midtone = (params.midtone_split as f64).clamp(shadow + 0.01, 0.98);
        let highlight = (params.highlight_split as f64).clamp(midtone + 0.01, 0.99);
        let slider = |value: f32| value_weights(value as f64 * 100.0, &table.values);
        // Shadows live on [0, midtone], measured with the midtone at 0.5: the
        // split enters as its share of that half.
        let split = grid_weights(50.0 * shadow / midtone, &table.shadow_splits);
        let shadows = slider(params.shadows);
        let darks = slider(params.darks);
        let lights = slider(params.lights);
        Some(Self {
            shadows: blend(split.iter().enumerate().flat_map(|(r, &split_weight)| {
                shadows
                    .iter()
                    .zip(&table.shadows[r])
                    .map(move |(&w, deltas)| (split_weight * w, deltas))
            })),
            highlights: blend(slider(params.highlights).into_iter().zip(&table.highlights)),
            darks_lights: blend(darks.iter().enumerate().flat_map(|(d, &dw)| {
                lights
                    .iter()
                    .zip(&table.darks_lights[d])
                    .map(move |(&lw, deltas)| (dw * lw, deltas))
            })),
            midtone,
            highlight_ratio: (highlight - midtone) / (1.0 - midtone),
        })
    }

    pub(crate) fn sample(&self, x: f64) -> f64 {
        let x = x.clamp(0.0, 1.0);
        let m = self.midtone;
        let zoned = if x < m {
            interpolate(&self.shadows, x * 0.5 / m) * m / 0.5
        } else {
            // Highlights on [m, 1], measured on [0.5, 1] with its split at 0.75.
            let t = bias((x - m) / (1.0 - m), 1.0 - self.highlight_ratio);
            let measured = (interpolate(&self.highlights, 0.5 + 0.5 * t) - 0.5) / 0.5;
            m + (1.0 - m) * bias(measured.clamp(0.0, 1.0), self.highlight_ratio)
        };
        let joint = interpolate(&self.darks_lights, bias(zoned, 1.0 - m));
        bias(joint.clamp(0.0, 1.0), m).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
#[path = "parametric_tests.rs"]
mod tests;
