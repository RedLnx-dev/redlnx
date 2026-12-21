// File - color_grading.rs - `crs:` PV2012 Color Grading wheels (S/M/H/global) in OkLCh on the scene-linear Rec.2020 f32 buffer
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
// Algorithm: `crs:` Color Grading (Process Version 2012) behaviour
// (Shadows / Midtones / Highlights / Global wheels, Blending + Balance).
// Original RedLnx implementation.
// Inspired by darktable's colorbalancergb.c (GPL-3.0+,
// https://github.com/darktable-org/darktable): the wheels + per-zone
// luminance-mask weighting idea. No darktable code is copied
// (colorbalancergb is a 2068-line superset in a bespoke Yrg/JzAzBz
// space with many extra controls). RedLnx code: AGPL-3.0.
//
// Working space: OkLCh via the shared `crate::oklab` SIMD kernel (Bjorn
// Ottosson Oklab, public-domain math), internal only: the buffer stays
// scene-linear Rec.2020. Not
// skin-aware, unlike Vibrance: it is a stylistic tool.
//
// Strengths and zone shapes are measured: one-lever develops on 24 Fuji RAWs,
// read against this operator's response on the GPU export path. The tables
// are per unit slider on the Oklab L the pixel takes after Exposure (fitted at
// Exposure 0), so they include the display tail's compression of the push;
// they hold for the neutral tone they were fitted on.

use redlnx_common::{ColorGrading, DevelopSettings};
use wide::f32x8;

use crate::oklab::process_oklab_simd;
use crate::pipeline::LinearImage;

/// A single wheel: a hue direction, a strength, and a luminance shift.
/// Normalised from the sliders (`hue_deg` the Oklab angle of the wheel's
/// 0..360 hue, see [`prophoto_wheel_oklab_deg`]; `sat` 0..1 from the 0..100
/// slider, `lum` -1..1 from the -100..100 slider).
#[derive(Debug, Clone, Copy, Default)]
pub struct ZoneTint {
    pub hue_deg: f32,
    pub sat: f32,
    pub lum: f32,
}

/// Linear RGB of the fully saturated HSL colour at `wheel_deg`.
fn hsl_wheel_rgb(wheel_deg: f32) -> [f32; 3] {
    let sector = wheel_deg.rem_euclid(360.0) / 60.0;
    let rising = 1.0 - (sector % 2.0 - 1.0).abs();
    match sector as u32 {
        0 => [1.0, rising, 0.0],
        1 => [rising, 1.0, 0.0],
        2 => [0.0, 1.0, rising],
        3 => [0.0, rising, 1.0],
        4 => [rising, 0.0, 1.0],
        _ => [1.0, 0.0, rising],
    }
}

/// The Oklab hue angle, in degrees, of the colour the grading wheel shows at
/// `wheel_deg`. The UI wheel (`ColorGradingPanel.svelte`) is an HSL hue
/// circle on sRGB: red, yellow and blue sit at 0, 60 and 240, where
/// Oklab puts the same colours near 29, 110 and 264. The mask Color swatch
/// reads its hue through this.
pub fn wheel_hue_to_oklab_deg(wheel_deg: f32) -> f32 {
    let srgb_to_working = crate::color::inv3(&crate::color::LIN_REC2020_TO_LIN_SRGB)
        .expect("the sRGB output matrix is invertible");
    let [r, g, b] = crate::color::mat3_mul_vec3(
        &srgb_to_working,
        hsl_wheel_rgb(wheel_deg).map(crate::color::srgb_decode),
    );
    let [_, a, b] = crate::oklab::linear_rgb_to_oklab(r, g, b);
    b.atan2(a).to_degrees().rem_euclid(360.0)
}

/// ProPhoto (ROMM, D50) linear RGB to linear Rec.2020 (D65), Bradford.
const ROMM_TO_LIN_REC2020: [[f32; 3]; 3] = [
    [1.2006766, -0.0574641, -0.1431306],
    [-0.0699239, 1.0805933, -0.0106822],
    [0.0055354, -0.0407677, 1.0350179],
];

/// The Oklab hue angle, in degrees, a frame wheel tints toward at
/// `wheel_deg`: the direction, from grey, of the HSL colour of that hue on
/// ProPhoto primaries. Observed on XMP develops, wheel 30/45/200/220 tint the
/// image at CIELAB hue 45/71/211/248; this circle gives 48/76/211/246, the
/// sRGB one 75/97/236/272.
pub fn prophoto_wheel_oklab_deg(wheel_deg: f32) -> f32 {
    const GREY: f32 = 0.18;
    const STEP: f32 = 0.02;
    let direction = crate::color::mat3_mul_vec3(
        &ROMM_TO_LIN_REC2020,
        hsl_wheel_rgb(wheel_deg).map(|v| v - 0.5),
    );
    let [_, a0, b0] = crate::oklab::linear_rgb_to_oklab(GREY, GREY, GREY);
    let [r, g, b] = direction.map(|v| GREY + STEP * v);
    let [_, a, b] = crate::oklab::linear_rgb_to_oklab(r, g, b);
    (b - b0).atan2(a - a0).to_degrees().rem_euclid(360.0)
}

impl ZoneTint {
    fn from_lr(cg: &ColorGrading) -> Self {
        Self {
            hue_deg: prophoto_wheel_oklab_deg(cg.hue as f32),
            sat: (cg.saturation.clamp(0, 100) as f32) / 100.0,
            lum: (cg.luminance.clamp(-100, 100) as f32) / 100.0,
        }
    }
    #[inline]
    fn active(&self) -> bool {
        self.sat.abs() > 1e-4 || self.lum.abs() > 1e-4
    }
}

/// The full Color Grading parameter set: four wheels plus the two
/// modifiers. Maps 1:1 to the XMP fields.
#[derive(Debug, Clone, Copy)]
pub struct ColorGradingParams {
    pub shadows: ZoneTint,
    pub midtones: ZoneTint,
    pub highlights: ZoneTint,
    pub global: ZoneTint,
    /// 0..1 (`color_grading_blending` / 100): zone overlap; 0.5 is the
    /// slider's default and the fitted shapes.
    pub blending: f32,
    /// -1..1 (`split_toning_balance` / 100): positive hands more of the
    /// tonal range to the highlights wheel, negative to the shadows one.
    pub balance: f32,
    /// The mask Color swatch: the global wheel alone as one uniform Oklab
    /// push (`K_CHROMA`, `K_LUMA` per unit slider). The zone tables were
    /// fitted on the frame wheels only.
    pub uniform_tint: bool,
}

impl ColorGradingParams {
    pub fn from_adjustments(adj: &DevelopSettings) -> Self {
        Self {
            shadows: ZoneTint::from_lr(&adj.shadows_tint),
            midtones: ZoneTint::from_lr(&adj.midtones_tint),
            highlights: ZoneTint::from_lr(&adj.highlights_tint),
            global: ZoneTint::from_lr(&adj.global_tint),
            blending: (adj.color_grading_blending.clamp(0, 100) as f32) / 100.0,
            balance: (adj.split_toning_balance as f32 / 100.0).clamp(-1.0, 1.0),
            uniform_tint: false,
        }
    }
}

impl Default for ColorGradingParams {
    fn default() -> Self {
        // All wheels neutral = identity no-op.
        Self {
            shadows: ZoneTint::default(),
            midtones: ZoneTint::default(),
            highlights: ZoneTint::default(),
            global: ZoneTint::default(),
            blending: 0.5,
            balance: 0.0,
            uniform_tint: false,
        }
    }
}

/// Uniform-tint strengths per unit slider. Oklab in-gamut chroma is
/// ~0..0.4, L is ~0..1.
const K_CHROMA: f32 = 0.15;
const K_LUMA: f32 = 0.15;

/// Zone tables: knots on scene Oklab L at `KNOT_STEP`, clamped past the last.
pub(crate) const KNOTS: usize = 21;
pub(crate) const KNOT_STEP: f32 = 0.05;
/// How far Blending at 0 or 100 sharpens or widens the zone shapes:
/// exponent 2^(±KAPPA) on the normalised shape (Blending 100 against 50 on
/// the balance +50 variant).
const KAPPA: f32 = 0.8;

/// Display lightness (L*/100 of the neutral render) of a grey at each knot:
/// the axis Balance bends.
const DISPLAY_LIGHTNESS: [f32; KNOTS] = [
    0.01919, 0.04727, 0.05923, 0.07044, 0.08140, 0.09804, 0.12330, 0.21322, 0.30758, 0.38731,
    0.50415, 0.58773, 0.64070, 0.69689, 0.75590, 0.78889, 0.81427, 0.83639, 0.88482, 0.89947,
    0.91287,
];
/// Oklab chroma push per unit saturation, per zone.
const SHADOW_CHROMA: [f32; KNOTS] = [
    0.04527, 0.04915, 0.04450, 0.04378, 0.04520, 0.04658, 0.04620, 0.04538, 0.04040, 0.03821,
    0.02675, 0.02004, 0.01828, 0.01568, 0.01309, 0.01119, 0.00940, 0.00777, 0.00509, 0.00628,
    0.00203,
];
const MIDTONE_CHROMA: [f32; KNOTS] = [
    0.00105, 0.00162, 0.00157, 0.00208, 0.00213, 0.00387, 0.00184, 0.01019, 0.01896, 0.02469,
    0.04661, 0.05939, 0.05915, 0.05701, 0.04467, 0.03900, 0.03208, 0.02645, 0.01119, 0.01235,
    0.00566,
];
const HIGHLIGHT_CHROMA: [f32; KNOTS] = [
    0.00028, 0.00053, 0.00052, 0.00062, 0.00070, 0.00121, 0.00059, 0.00260, 0.00377, 0.00475,
    0.00904, 0.01480, 0.01940, 0.03401, 0.05426, 0.06653, 0.07856, 0.09406, 0.11246, 0.14313,
    0.10217,
];
const GLOBAL_CHROMA: [f32; KNOTS] = [
    0.03254, 0.03361, 0.02980, 0.02772, 0.02834, 0.03214, 0.03176, 0.04053, 0.04535, 0.04937,
    0.06376, 0.07468, 0.08062, 0.09143, 0.09972, 0.10219, 0.10187, 0.10359, 0.08548, 0.10162,
    0.06677,
];
/// Luminance per unit slider, per zone: an additive Oklab L push and a
/// relative scale of (L, a, b). The shadows lift toward white (the lift
/// desaturates); midtones and highlights move like an exposure change,
/// chroma with lightness. Fitted per knot on the rendered response to the
/// -100, -50, +50 and +100 sliders of reference renders, pixels at the sRGB
/// gamut edge left out.
const SHADOW_LUMA_ADD: [f32; KNOTS] = [
    0.34342, 0.22835, 0.15441, 0.13625, 0.12854, 0.11825, 0.10717, 0.08567, 0.06938, 0.06074,
    0.04010, 0.02700, 0.02807, 0.02727, 0.02739, 0.02492, 0.02362, 0.01593, 0.01454, 0.00454,
    0.00171,
];
const SHADOW_LUMA_SCALE: [f32; KNOTS] = [
    -0.34342, -0.22835, -0.15441, -0.13625, -0.12854, -0.11825, -0.10717, -0.08567, -0.06938,
    -0.06074, -0.04010, -0.02700, -0.02807, -0.02727, -0.02739, -0.02492, -0.02362, -0.01593,
    -0.01454, -0.00454, -0.00171,
];
const MIDTONE_LUMA_ADD: [f32; KNOTS] = [
    -0.00004, -0.00013, -0.00013, -0.00021, -0.00023, -0.00039, -0.00044, -0.00310, -0.00763,
    -0.01182, -0.01775, -0.01803, -0.01728, -0.01546, -0.01201, -0.00916, -0.00602, -0.00315,
    -0.00235, -0.00099, -0.00030,
];
const MIDTONE_LUMA_SCALE: [f32; KNOTS] = [
    0.00029, 0.00100, 0.00094, 0.00158, 0.00171, 0.00294, 0.00330, 0.02353, 0.05792, 0.08976,
    0.13481, 0.13687, 0.13125, 0.11749, 0.09120, 0.06958, 0.04566, 0.02388, 0.01777, 0.00746,
    0.00228,
];
const HIGHLIGHT_LUMA_ADD: [f32; KNOTS] = [
    0.00000, 0.00000, 0.00000, 0.00000, 0.00000, -0.00001, -0.00001, -0.00023, -0.00294, -0.00837,
    -0.01322, -0.01596, -0.02073, -0.03086, -0.05203, -0.07122, -0.09299, -0.10553, -0.10135,
    -0.14553, -0.16185,
];
const HIGHLIGHT_LUMA_SCALE: [f32; KNOTS] = [
    -0.00001, -0.00001, 0.00000, 0.00001, 0.00001, 0.00004, 0.00003, 0.00085, 0.01101, 0.03125,
    0.04939, 0.05958, 0.07733, 0.11518, 0.19413, 0.26580, 0.34703, 0.39387, 0.37824, 0.54311,
    0.60404,
];
/// The global wheel's own luminance rows (it moves every tone, so it is not
/// the sum of the three zones').
const GLOBAL_LUMA_ADD: [f32; KNOTS] = [
    0.01565, 0.01944, 0.02153, 0.02294, 0.02729, 0.03203, 0.03942, 0.03730, 0.03361, 0.03337,
    0.01520, 0.00051, -0.00203, -0.00816, -0.01839, -0.02599, -0.03035, -0.03161, -0.02599,
    -0.03864, -0.04433,
];
const GLOBAL_LUMA_SCALE: [f32; KNOTS] = [
    -0.01544, -0.01840, -0.02034, -0.02079, -0.02462, -0.02615, -0.03397, -0.01245, 0.01014,
    0.02943, 0.08009, 0.10450, 0.11281, 0.12702, 0.15031, 0.15983, 0.16134, 0.14604, 0.12241,
    0.15580, 0.17018,
];
/// Per zone (shadows, midtones, highlights, global), the factor on its
/// luminance rows when the slider darkens: the response to a negative slider
/// is not the mirror of the positive one.
const LUMA_DARKEN: [[f32; KNOTS]; 4] = [
    [
        0.22817, 0.39215, 0.58251, 0.61955, 0.62375, 0.70389, 1.00695, 1.36387, 1.35776, 1.25149,
        1.31905, 1.41510, 1.40822, 1.40206, 1.42951, 1.48431, 1.42984, 1.19511, 1.06634, 1.06634,
        1.06634,
    ],
    [
        0.28504, 0.28504, 0.28504, 0.28504, 0.28504, 0.28504, 0.38763, 0.62113, 0.78532, 0.84213,
        0.89114, 0.91875, 0.90224, 0.89624, 0.93613, 1.02429, 1.17641, 1.35254, 1.46240, 1.51559,
        1.54819,
    ],
    [
        1.05811, 1.05811, 1.05811, 1.05811, 1.05811, 1.05811, 1.05811, 0.42852, 0.38842, 0.56842,
        0.67434, 0.68067, 0.67177, 0.65584, 0.61669, 0.58353, 0.58359, 0.59357, 0.59579, 0.56444,
        0.50490,
    ],
    [
        1.11099, 1.11286, 1.06312, 0.95893, 0.81692, 0.79855, 0.89648, 0.93733, 0.88790, 0.85725,
        0.88676, 0.91821, 0.89741, 0.85563, 0.82966, 0.84519, 0.90491, 0.96254, 0.97683, 0.91251,
        0.81040,
    ],
];

/// Linear interpolation of a knot table at scene Oklab L `l`.
fn sample(table: &[f32; KNOTS], l: f32) -> f32 {
    let t = (l / KNOT_STEP).clamp(0.0, (KNOTS - 1) as f32);
    let i = (t as usize).min(KNOTS - 2);
    let f = t - i as f32;
    table[i] + (table[i + 1] - table[i]) * f
}

/// The scene Oklab L whose grey shows display lightness `x`.
fn scene_of_display(x: f32) -> f32 {
    let i = DISPLAY_LIGHTNESS
        .partition_point(|&d| d <= x)
        .clamp(1, KNOTS - 1);
    let (d0, d1) = (DISPLAY_LIGHTNESS[i - 1], DISPLAY_LIGHTNESS[i]);
    let f = ((x - d0) / (d1 - d0)).clamp(0.0, 1.0);
    ((i - 1) as f32 + f) * KNOT_STEP
}

/// A zone table under Balance and Blending. Balance bends display lightness
/// (x -> x^(4^-balance): the split moves from L* 57 to 31 and 75 at +50 and
/// -50, as observed); Blending raises the shape, normalised to its peak, to
/// 2^((0.5 - blending) * 2 * KAPPA). `compensation` is the part of a chroma
/// table that stays at the pixel's own lightness: the display tail's chroma
/// response, read off the global wheel.
fn shaped(
    table: &[f32; KNOTS],
    compensation: Option<&[f32; KNOTS]>,
    balance: f32,
    blending: f32,
) -> [f32; KNOTS] {
    let comp = |k: usize| compensation.map_or(1.0, |c| c[k].max(1e-6));
    let ratio: [f32; KNOTS] = std::array::from_fn(|k| table[k] / comp(k));
    let gamma = 4f32.powf(-balance);
    let mut shape: [f32; KNOTS] = std::array::from_fn(|k| {
        sample(
            &ratio,
            scene_of_display(DISPLAY_LIGHTNESS[k].max(1e-4).powf(gamma)),
        )
    });
    let peak = shape.iter().fold(0.0f32, |m, v| m.max(v.abs())).max(1e-9);
    let power = 2f32.powf((0.5 - blending) * 2.0 * KAPPA);
    for (k, value) in shape.iter_mut().enumerate() {
        *value = peak * value.signum() * (value.abs() / peak).powf(power) * comp(k);
    }
    shape
}

/// The resolved row: per zone (shadows, midtones, highlights, global) the
/// Oklab a, b push at unit weight and the luminance slider; per knot the
/// four zones' chroma weight, additive L and relative scale per unit
/// luminance. The GPU arm uploads these same tables.
#[derive(Debug, Clone, Copy)]
pub(crate) struct GradingPlan {
    pub pushes: [[f32; 4]; 4],
    pub chroma: [[f32; 4]; KNOTS],
    pub luma_add: [[f32; 4]; KNOTS],
    pub luma_scale: [[f32; 4]; KNOTS],
    /// x: the Oklab gain of [`GradingPlan::after_exposure`], y: its inverse;
    /// z: skin guard fraction in `[-1, 1]` (0 is off); 1 grades the buffer as
    /// is.
    pub exposure: [f32; 4],
}

impl GradingPlan {
    pub(crate) fn resolve(params: &ColorGradingParams) -> Self {
        let zones = [
            params.shadows,
            params.midtones,
            params.highlights,
            params.global,
        ];
        let mut pushes = zones.map(|z| {
            let r = z.hue_deg.to_radians();
            [z.sat * r.cos(), z.sat * r.sin(), z.lum, 0.0]
        });
        let mut plan = Self {
            pushes,
            chroma: [[0.0; 4]; KNOTS],
            luma_add: [[0.0; 4]; KNOTS],
            luma_scale: [[0.0; 4]; KNOTS],
            exposure: [1.0, 1.0, 0.0, 0.0],
        };
        if params.uniform_tint {
            for push in &mut pushes[..3] {
                *push = [0.0; 4];
            }
            plan.pushes = pushes;
            for k in 0..KNOTS {
                plan.chroma[k][3] = K_CHROMA;
                plan.luma_add[k][3] = K_LUMA;
            }
            return plan;
        }
        let (balance, blending) = (params.balance, params.blending);
        let chroma = [
            shaped(&SHADOW_CHROMA, Some(&GLOBAL_CHROMA), balance, blending),
            shaped(&MIDTONE_CHROMA, Some(&GLOBAL_CHROMA), balance, blending),
            shaped(&HIGHLIGHT_CHROMA, Some(&GLOBAL_CHROMA), balance, blending),
            GLOBAL_CHROMA,
        ];
        let luma = |add: &[f32; KNOTS], scale: &[f32; KNOTS]| {
            (
                shaped(add, None, balance, blending),
                shaped(scale, None, balance, blending),
            )
        };
        // A zone darkening reads its rows through `LUMA_DARKEN`.
        let rows = |z: usize, add: &[f32; KNOTS], scale: &[f32; KNOTS]| {
            let gain = if zones[z].lum < 0.0 {
                LUMA_DARKEN[z]
            } else {
                [1.0; KNOTS]
            };
            let by = |t: &[f32; KNOTS]| -> [f32; KNOTS] { std::array::from_fn(|k| t[k] * gain[k]) };
            (by(add), by(scale))
        };
        let (sa, ss) = rows(0, &SHADOW_LUMA_ADD, &SHADOW_LUMA_SCALE);
        let (ma, ms) = rows(1, &MIDTONE_LUMA_ADD, &MIDTONE_LUMA_SCALE);
        let (ha, hs) = rows(2, &HIGHLIGHT_LUMA_ADD, &HIGHLIGHT_LUMA_SCALE);
        let (ga, gs) = rows(3, &GLOBAL_LUMA_ADD, &GLOBAL_LUMA_SCALE);
        let (s_add, s_scale) = luma(&sa, &ss);
        let (m_add, m_scale) = luma(&ma, &ms);
        let (h_add, h_scale) = luma(&ha, &hs);
        for k in 0..KNOTS {
            plan.chroma[k] = chroma.map(|table| table[k]);
            plan.luma_add[k] = [s_add[k], m_add[k], h_add[k], ga[k]];
            plan.luma_scale[k] = [s_scale[k], m_scale[k], h_scale[k], gs[k]];
        }
        plan
    }

    /// The plan for a develop whose Exposure slider, applied later in the tone
    /// stage, scales the frame by `2^exposure_ev`. Oklab is homogeneous: that
    /// gain scales L, a and b by its cube root, so the row grades the pixel
    /// there and scales the result back, as if it ran after Exposure.
    pub(crate) fn after_exposure(self, exposure_ev: f32) -> Self {
        let gain = (exposure_ev / 3.0).exp2();
        Self {
            exposure: [gain, 1.0 / gain, self.exposure[2], 0.0],
            ..self
        }
    }

    /// `skin_percent` is `ColoristSettings::skin` (`-100..=100`): positive
    /// protects skin from the grade, negative restricts the grade to skin, 0
    /// is off.
    pub(crate) fn with_skin_guard(mut self, skin_percent: f32) -> Self {
        self.exposure[2] = crate::operators::colour::colorist::skin_fraction(skin_percent);
        self
    }

    /// One Oklab pixel through the row; the shader's `apply_color_grading_weights`.
    #[inline]
    fn grade(&self, big_l: f32, a: f32, b: f32) -> [f32; 3] {
        let t = (big_l / KNOT_STEP).clamp(0.0, (KNOTS - 1) as f32);
        let i = (t as usize).min(KNOTS - 2);
        let f = t - i as f32;
        let lerp =
            |rows: &[[f32; 4]; KNOTS], z: usize| rows[i][z] + (rows[i + 1][z] - rows[i][z]) * f;
        let (mut da, mut db, mut dl, mut ds) = (0.0, 0.0, 0.0, 0.0);
        for (z, push) in self.pushes.iter().enumerate() {
            let w = lerp(&self.chroma, z);
            da += push[0] * w;
            db += push[1] * w;
            dl += push[2] * lerp(&self.luma_add, z);
            ds += push[2] * lerp(&self.luma_scale, z);
        }
        let scale = 1.0 + ds;
        [big_l * scale + dl, a * scale + da, b * scale + db]
    }
}

/// The operator's own identity gate, so a caller that must know whether this
/// row writes reads the same condition the fast path below returns on.
pub fn is_identity(params: &ColorGradingParams) -> bool {
    !(params.shadows.active()
        || params.midtones.active()
        || params.highlights.active()
        || params.global.active())
}

/// Apply Color Grading to the scene-linear f32 buffer in Oklab via the shared
/// SIMD kernel: each wheel pushes chroma toward its hue and moves luminance,
/// weighted by its zone table at the pixel's Oklab L.
pub fn apply(image: &mut LinearImage, params: &ColorGradingParams) {
    apply_after_exposure(image, params, 0.0);
}

/// `exposure_ev` is the Exposure slider, which the tone stage applies later:
/// the zones read the lightness the pixel ends with
/// ([`GradingPlan::after_exposure`]).
pub fn apply_after_exposure(
    image: &mut LinearImage,
    params: &ColorGradingParams,
    exposure_ev: f32,
) {
    apply_after_exposure_with_skin(image, params, exposure_ev, 0.0);
}

/// Like [`apply_after_exposure`], modulated by `skin_percent`
/// (`ColoristSettings::skin` in `-100..=100`).
pub fn apply_after_exposure_with_skin(
    image: &mut LinearImage,
    params: &ColorGradingParams,
    exposure_ev: f32,
    skin_percent: f32,
) {
    if is_identity(params) {
        return;
    }
    let plan = GradingPlan::resolve(params)
        .after_exposure(exposure_ev)
        .with_skin_guard(skin_percent);
    let skin_amount = plan.exposure[2];
    let [gain, inverse, ..] = plan.exposure.map(f32x8::splat);
    let width = image.width as usize;
    process_oklab_simd(&mut image.pixels, width, |big_l, a, b| {
        let (big_l, a, b) = (big_l * gain, a * gain, b * gain);
        let before = (a * a + b * b).sqrt();
        let (l_arr, a_arr, b_arr) = (big_l.to_array(), a.to_array(), b.to_array());
        let mut out = [[0.0f32; 8]; 3];
        for lane in 0..8 {
            let graded = plan.grade(l_arr[lane], a_arr[lane], b_arr[lane]);
            for channel in 0..3 {
                out[channel][lane] = graded[channel];
            }
        }
        let mut graded_l = f32x8::from(out[0]);
        let (mut graded_a, mut graded_b) =
            crate::operators::basic::vibrance_saturation::bound_ab_to_ap1(
                graded_l,
                f32x8::from(out[1]),
                f32x8::from(out[2]),
                before,
            );
        if skin_amount != 0.0 {
            let mut keep = [0.0f32; 8];
            for lane in 0..8 {
                let likelihood = crate::operators::colour::colorist::skin_likelihood_lab(
                    [l_arr[lane], a_arr[lane], b_arr[lane]],
                    crate::operators::colour::colorist::SKIN_LIGHTNESS_CEILING,
                );
                keep[lane] = crate::operators::colour::colorist::skin_keep(skin_amount, likelihood);
            }
            let k = f32x8::from(keep);
            graded_l = big_l + k * (graded_l - big_l);
            graded_a = a + k * (graded_a - a);
            graded_b = b + k * (graded_b - b);
        }
        (graded_l * inverse, graded_a * inverse, graded_b * inverse)
    });
}
