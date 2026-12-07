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

//! Tone curve types: parametric controls and per-channel point curves.

use serde::{Deserialize, Serialize};

/// Tone curve settings combining parametric and point curve controls.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ToneCurveSettings {
    /// Parametric tone curve controls.
    pub parametric: ParametricToneCurve,
    /// RGB tone curves for individual channel adjustments.
    pub rgb_curves: RGBToneCurves,
    /// Point-based curve (if using point curve mode).
    pub point_curve: PointCurve,
    /// Legacy point-curve selection marker retained for XMP compatibility.
    /// Rendering composes every non-identity point curve after the parametric curve.
    pub use_point_curve: bool,
}

/// Parametric tone curve with four-zone control.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParametricToneCurve {
    /// Highlights region, -100 to +100.
    pub highlights: f32,
    /// Lights region, -100 to +100.
    pub lights: f32,
    /// Darks region, -100 to +100.
    pub darks: f32,
    /// Shadows region, -100 to +100.
    pub shadows: f32,
    /// Shadow split point (0-100), defines where shadows end.
    pub shadow_split: u8,
    /// Midtone split point (0-100), defines the dark/light midtone boundary.
    #[serde(default = "default_midtone_split")]
    pub midtone_split: u8,
    /// Highlight split point (0-100), defines where highlights begin.
    pub highlight_split: u8,
}

fn default_midtone_split() -> u8 {
    50
}

impl Default for ParametricToneCurve {
    fn default() -> Self {
        Self {
            highlights: 0.0,
            lights: 0.0,
            darks: 0.0,
            shadows: 0.0,
            shadow_split: 25,
            midtone_split: default_midtone_split(),
            highlight_split: 75,
        }
    }
}

/// RGB tone curves for individual channel adjustments.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RGBToneCurves {
    /// Red channel tone curve points.
    pub red: Vec<ToneCurvePoint>,
    /// Green channel tone curve points.
    pub green: Vec<ToneCurvePoint>,
    /// Blue channel tone curve points.
    pub blue: Vec<ToneCurvePoint>,
    /// Whether to link all channels (use master curve).
    pub link_channels: bool,
}

impl Default for RGBToneCurves {
    fn default() -> Self {
        Self {
            red: vec![ToneCurvePoint::new(0.0, 0.0), ToneCurvePoint::new(1.0, 1.0)],
            green: vec![ToneCurvePoint::new(0.0, 0.0), ToneCurvePoint::new(1.0, 1.0)],
            blue: vec![ToneCurvePoint::new(0.0, 0.0), ToneCurvePoint::new(1.0, 1.0)],
            link_channels: true,
        }
    }
}

/// A single point on a tone curve.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToneCurvePoint {
    /// Input value (x-axis), normalized 0.0-1.0.
    pub input: f32,
    /// Output value (y-axis), normalized 0.0-1.0.
    pub output: f32,
}

impl ToneCurvePoint {
    /// Creates a new tone curve point.
    pub fn new(input: f32, output: f32) -> Self {
        Self {
            input: clamp_unit_finite(input),
            output: clamp_unit_finite(output),
        }
    }
}

fn clamp_unit_finite(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Inputs closer than this collapse to one point. An 8-bit step of the XMP
/// 0-255 domain is 3.9e-3, so nothing distinguishable merges.
const DUPLICATE_INPUT_EPSILON: f32 = 1e-4;

/// Sorted, finite, duplicate-free points whose first and last cannot invert past
/// their neighbour. Endpoints are never inserted nor snapped to x=0/1: their x is
/// the user's, and the curve eval holds flat outside the span (a pedestal).
pub fn protect_tone_curve_endpoints(points: &[ToneCurvePoint]) -> Vec<ToneCurvePoint> {
    let mut protected: Vec<_> = points
        .iter()
        .map(|point| ToneCurvePoint::new(point.input, point.output))
        .collect();
    protected.sort_by(|a, b| {
        a.input
            .partial_cmp(&b.input)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    // A shared input is a vertical step no LUT can hold; the first one wins so
    // the result stays a function of x.
    protected.dedup_by(|later, kept| (later.input - kept.input).abs() <= DUPLICATE_INPUT_EPSILON);

    if protected.len() < 2 {
        return protected;
    }

    let last = protected.len() - 1;
    protected[0].output = protected[0].output.min(protected[1].output);
    protected[last].output = protected[last].output.max(protected[last - 1].output);
    protected
}

/// Point curve using a series of control points.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PointCurve {
    /// Control points defining the curve.
    pub points: Vec<ToneCurvePoint>,
    /// Curve interpolation mode.
    pub interpolation: CurveInterpolation,
}

impl Default for PointCurve {
    fn default() -> Self {
        Self {
            points: vec![
                ToneCurvePoint::new(0.0, 0.0),
                ToneCurvePoint::new(0.25, 0.25),
                ToneCurvePoint::new(0.5, 0.5),
                ToneCurvePoint::new(0.75, 0.75),
                ToneCurvePoint::new(1.0, 1.0),
            ],
            interpolation: CurveInterpolation::CatmullRom,
        }
    }
}

/// Interpolation methods for tone curves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CurveInterpolation {
    /// Linear interpolation between points.
    Linear,
    /// Cubic spline interpolation.
    Cubic,
    /// Catmull-Rom spline for smooth curves.
    CatmullRom,
    /// Bezier curve interpolation.
    Bezier,
}
