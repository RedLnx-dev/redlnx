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
// Color primitives: working space conversions, sRGB gamma, Planckian locus
// for white balance, Bradford chromatic adaptation D50<->D65.
//
// References:
// - Bruce Lindbloom: http://www.brucelindbloom.com/
// - sRGB IEC 61966-2-1
// - CIE 015:2018 (Planckian locus)

// Canonical published color-science constants (IEC sRGB, Bradford, Ottosson
// Oklab, McCamy/CIE Planckian locus) authored at full literature precision. An
// f32 truncation would be bit-lossless but obscure the reference values, so we
// keep them verbatim and silence the excessive-precision lint file-wide.
#![allow(clippy::excessive_precision)]

use std::sync::OnceLock;

/// CIE XYZ D65 -> linear sRGB primaries (sRGB / IEC 61966-2-1).
pub const XYZ_D65_TO_SRGB: [[f32; 3]; 3] = [
    [3.2409699419, -1.5373831776, -0.4986107603],
    [-0.9692436363, 1.8759675015, 0.0415550574],
    [0.0556300797, -0.2039769589, 1.0569715142],
];

/// CIE XYZ D65 -> linear Rec.2020 (ITU-R BT.2020 primaries, D65): the
/// working-space ingest matrix.
pub const XYZ_D65_TO_LIN_REC2020: [[f32; 3]; 3] = [
    [1.716_651_2, -0.355_670_8, -0.253_366_3],
    [-0.666_684_4, 1.616_481_2, 0.015_768_5],
    [0.017_639_9, -0.042_770_6, 0.942_103_1],
];

/// Bradford chromatic adaptation D50 -> D65. Applied after `cam_to_xyz` (which
/// is D50-referenced as rawler stores it) before the working-primaries matrix.
pub const BRADFORD_D50_TO_D65: [[f32; 3]; 3] = [
    [0.9554734215, -0.0230984549, 0.0632592432],
    [-0.0283697093, 1.0099953981, 0.0210414412],
    [0.0123140149, -0.0205076493, 1.3303659262],
];

/// Invert a 3x3 matrix (cofactor / determinant). Returns `None` if singular.
/// Used to derive the output transform (working -> sRGB) and the Oklab M1
/// from the published forward matrices, so the inverses are never hand-typed.
pub fn inv3(m: &[[f32; 3]; 3]) -> Option<[[f32; 3]; 3]> {
    let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    if det.abs() < 1e-12 {
        return None;
    }
    let inv_det = 1.0 / det;
    Some([
        [
            (m[1][1] * m[2][2] - m[1][2] * m[2][1]) * inv_det,
            (m[0][2] * m[2][1] - m[0][1] * m[2][2]) * inv_det,
            (m[0][1] * m[1][2] - m[0][2] * m[1][1]) * inv_det,
        ],
        [
            (m[1][2] * m[2][0] - m[1][0] * m[2][2]) * inv_det,
            (m[0][0] * m[2][2] - m[0][2] * m[2][0]) * inv_det,
            (m[0][2] * m[1][0] - m[0][0] * m[1][2]) * inv_det,
        ],
        [
            (m[1][0] * m[2][1] - m[1][1] * m[2][0]) * inv_det,
            (m[0][1] * m[2][0] - m[0][0] * m[2][1]) * inv_det,
            (m[0][0] * m[1][1] - m[0][1] * m[1][0]) * inv_det,
        ],
    ])
}

/// Linear Rec.2020 (D65) -> linear sRGB (D65), the output transform of the
/// default sRGB export: `XYZ_D65_TO_SRGB · inv(XYZ_D65_TO_LIN_REC2020)`, locked
/// by `rec2020_to_srgb_matches_derivation`. Out-of-gamut colours land outside
/// [0,1] here and are gamut-mapped at export.
pub const LIN_REC2020_TO_LIN_SRGB: [[f32; 3]; 3] = [
    [1.6604910021, -0.5876411388, -0.0728498633],
    [-0.1245504745, 1.1328998971, -0.0083494226],
    [-0.0181507634, -0.1005788980, 1.1187296614],
];

/// Linear Rec.2020 (D65) -> ACES AP1 (D60) through Bradford, and back: the gamut the
/// ACES reference gamut compression and the Output Transform clamp work in. f64
/// oracle of the CTL's `calculate_rgb_to_rgb_matrix(Rec.2020, AP1)`, aces-core
/// 069b0bc; the white stays D65 on the RedLnx side.
pub const LIN_REC2020_TO_AP1: [[f32; 3]; 3] = [
    [0.974_894_98, 0.019_599_109, 0.005_505_913_4],
    [0.002_179_562_8, 0.995_535_47, 0.002_284_968_3],
    [0.004_797_239_7, 0.024_532_017, 0.970_670_74],
];
pub const AP1_TO_LIN_REC2020: [[f32; 3]; 3] = [
    [1.025_824_7, -0.020_053_191, -0.005_771_556_8],
    [-0.002_234_369_5, 1.004_586_5, -0.002_352_132_4],
    [-0.005_013_351_5, -0.025_290_072, 1.030_303_4],
];

/// Multiply a 3x3 matrix by a 3-vector.
#[inline]
pub fn mat3_mul_vec3(m: &[[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

/// Compose two 3x3 matrices: returns `a * b`.
pub fn mat3_mul_mat3(a: &[[f32; 3]; 3], b: &[[f32; 3]; 3]) -> [[f32; 3]; 3] {
    let mut out = [[0.0_f32; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            out[i][j] = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
        }
    }
    out
}

/// Build a camera-RGB -> linear working-space (Rec.2020, D65) 3x3 matrix from a
/// `cam_to_xyz` as stored by `rawler` (D50 reference, 3x4 with an unused 4th
/// column). sRGB is only the
/// default output space, via `LIN_REC2020_TO_LIN_SRGB`.
pub fn build_cam_to_working(cam_to_xyz: &[[f32; 4]; 3]) -> [[f32; 3]; 3] {
    let cam_to_xyz_3x3 = [
        [cam_to_xyz[0][0], cam_to_xyz[0][1], cam_to_xyz[0][2]],
        [cam_to_xyz[1][0], cam_to_xyz[1][1], cam_to_xyz[1][2]],
        [cam_to_xyz[2][0], cam_to_xyz[2][1], cam_to_xyz[2][2]],
    ];
    let d65 = mat3_mul_mat3(&BRADFORD_D50_TO_D65, &cam_to_xyz_3x3);
    mat3_mul_mat3(&XYZ_D65_TO_LIN_REC2020, &d65)
}

/// Interleaved Gradient Noise (Jimenez, *Next Generation Post Processing in
/// Call of Duty*, SIGGRAPH 2014 course). One hash per pixel, no tables. The
/// constants are digit-for-digit the ones in `display.wgsl`: `fract` amplifies
/// any last-ulp difference into a different pixel pattern.
#[inline]
pub fn ign(x: u32, y: u32) -> f32 {
    let gradient = (0.067_110_56_f32 * x as f32 + 0.005_837_15_f32 * y as f32).fract();
    // The literal keeps the digits of the WGSL twin, not f32's shortest form:
    // `fract` turns a last-ulp difference into a different pixel pattern.
    #[allow(clippy::excessive_precision)]
    (52.982_918_9_f32 * gradient).fract()
}

/// Quantize one OETF-encoded channel with a centered dither offset. The offset
/// `(noise - 0.5)` is added before rounding: zero-mean, |Δ| < 1 DN pre-round,
/// so the output moves by at most one code against the undithered quantizer.
#[inline]
pub fn quantize_dithered(encoded01: f32, noise: f32) -> u8 {
    let dn = encoded01 * 255.0 + (noise - 0.5);
    (dn.round().clamp(0.0, 255.0)) as u8
}

pub use redlnx_common::utils::{srgb_decode, srgb_encode};

#[inline]
pub fn srgb_encode_rgb(rgb: [f32; 3]) -> [f32; 3] {
    [
        srgb_encode(rgb[0]),
        srgb_encode(rgb[1]),
        srgb_encode(rgb[2]),
    ]
}

const SRGB_U8_MAX: u32 = u8::MAX as u32;
/// Input bins of the start-code estimate. 4096 keeps the whole table at 4 KB
/// and the climb below in single digits even in the steep 12.92x toe.
const SRGB_U8_ESTIMATE_BINS: usize = 4096;

/// Exact sRGB OETF quantizer for 8-bit output: one f32 transition threshold per
/// code, so a sample's code is found by comparison instead of a power. The
/// thresholds are derived from [`srgb_encode`] at first use, so the result is
/// bit-identical to the scalar OETF + `round`.
///
/// 8-bit only: 255 thresholds (1 KB) plus the 4 KB estimate table stay
/// L1-resident. At 16 bits (65535 thresholds, 256 KB) it measured slower than
/// `powf` (24 MP export: 80.8 ms vs 76.7 ms), so `to_srgb_u16` keeps the
/// scalar OETF.
struct SrgbQuantizer {
    /// `thresholds[k]`: the smallest input that encodes to code `k + 1`.
    thresholds: Box<[f32]>,
    /// Start code per input bin, refined by the scan in `quantize`.
    estimates: Box<[u8]>,
}

impl SrgbQuantizer {
    fn build_u8() -> Self {
        let scalar = |value: f32| -> u32 {
            (srgb_encode(value) * SRGB_U8_MAX as f32)
                .round()
                .clamp(0.0, SRGB_U8_MAX as f32) as u32
        };
        // Bisection in BIT space over the monotone OETF: the first f32 that
        // rounds up to `code` is the exact transition, so no tolerance enters.
        let mut thresholds = Vec::with_capacity(SRGB_U8_MAX as usize);
        for code in 1..=SRGB_U8_MAX {
            let mut lo = 0_u32;
            let mut hi = 1.0_f32.to_bits();
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                if scalar(f32::from_bits(mid)) >= code {
                    hi = mid;
                } else {
                    lo = mid + 1;
                }
            }
            thresholds.push(f32::from_bits(lo));
        }
        let estimates = (0..SRGB_U8_ESTIMATE_BINS)
            .map(|index| scalar(index as f32 / (SRGB_U8_ESTIMATE_BINS - 1) as f32) as u8)
            .collect();
        Self {
            thresholds: thresholds.into_boxed_slice(),
            estimates,
        }
    }

    #[inline]
    fn quantize(&self, value: f32) -> u8 {
        // NaN: the scalar path ends in `NaN as u8`, which saturates to 0.
        if value.is_nan() {
            return 0;
        }
        let value = value.clamp(0.0, 1.0);
        let index = (value * (SRGB_U8_ESTIMATE_BINS - 1) as f32).floor() as usize;
        let mut code = u32::from(self.estimates[index]);
        // The bin's own value is <= `value` and the OETF is monotone, so the
        // estimate is a lower bound and the scan climbs; the descent covers the
        // f32 rounding edge of the bin index itself.
        while code < SRGB_U8_MAX && value >= self.thresholds[code as usize] {
            code += 1;
        }
        while code > 0 && value < self.thresholds[code as usize - 1] {
            code -= 1;
        }
        code as u8
    }
}

static SRGB_U8_QUANTIZER: OnceLock<SrgbQuantizer> = OnceLock::new();

/// Quantize display-linear input straight to 8-bit encoded sRGB without a power
/// per sample. Bit-identical to `(srgb_encode(v) * 255.0).round().clamp(0, 255)`
/// on every input, out-of-range and NaN included; see [`SrgbQuantizer`].
#[inline]
pub fn srgb_quantize_u8(value: f32) -> u8 {
    SRGB_U8_QUANTIZER
        .get_or_init(SrgbQuantizer::build_u8)
        .quantize(value)
}

/// Applies the shared film/profile gamma contrast to one scene-linear channel.
/// Negative Rec.2020 lobes are out-of-gamut light and pass through unhandled
/// (a saturated blue frame measured 99.74% affected pixels, down to R=-1.03).
#[inline]
pub(crate) fn apply_gamma_contrast_preserving_negative(channel: &mut f32, strength: f32) {
    let value = *channel;
    if !(0.0..=1.0).contains(&value) {
        return;
    }
    let encoded = srgb_encode(value);
    let centered = encoded - 0.5;
    let shaped = 0.5 + centered + centered * (1.0 - centered.abs()) * strength;
    *channel = srgb_decode(shaped.clamp(0.0, 1.0));
}

// ── Output color profiles (selectable export space, matrix-only) ──────────────
//
// The working space stays linear Rec.2020 (D65); the OutputProfile picks the
// primaries + transfer function (+ ICC tag, see `icc.rs`) of the encoded file.
// Every matrix is derived from the published CIE primaries via
// [`rgb_to_xyz_d65_from_primaries`], cross-checked in tests against the
// published sRGB matrix. sRGB reuses [`LIN_REC2020_TO_LIN_SRGB`].

/// Selectable output color space for export. All matrix-shaper; ProPhoto is
/// defined on D50 and adapted to the pipeline's D65 by Bradford.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum OutputProfile {
    /// sRGB / IEC 61966-2-1 (default).
    #[default]
    Srgb,
    /// opRGB (IEC 61966-2-5) — wider green, pure gamma 2.19921875 TRC.
    AdobeRgb,
    /// Display P3 — DCI-P3 primaries, D65 white, sRGB piecewise TRC (Apple).
    DisplayP3,
    /// ITU-R BT.2020 — the working primaries; BT.709/2020 OETF.
    Rec2020,
    /// ProPhoto RGB (ROMM) — D50 primaries, pure gamma 1.8 TRC.
    ProPhoto,
}

impl OutputProfile {
    /// Stable lowercase token for UI/CLI/serde round-tripping.
    pub const fn token(self) -> &'static str {
        match self {
            Self::Srgb => "srgb",
            Self::AdobeRgb => "adobe-rgb",
            Self::DisplayP3 => "display-p3",
            Self::Rec2020 => "rec2020",
            Self::ProPhoto => "prophoto",
        }
    }

    /// Parse a UI/CLI token (case-insensitive, tolerant of separators).
    pub fn from_token(s: &str) -> Option<Self> {
        let norm = s.trim().to_ascii_lowercase().replace([' ', '_'], "-");
        match norm.as_str() {
            "srgb" | "s-rgb" => Some(Self::Srgb),
            "adobe-rgb" | "adobergb" | "adobe-rgb-1998" | "argb" => Some(Self::AdobeRgb),
            "display-p3" | "displayp3" | "p3" => Some(Self::DisplayP3),
            "rec2020" | "rec-2020" | "bt2020" | "bt-2020" => Some(Self::Rec2020),
            "prophoto" | "prophoto-rgb" | "romm" => Some(Self::ProPhoto),
            _ => None,
        }
    }

    #[inline]
    pub fn is_srgb(self) -> bool {
        matches!(self, Self::Srgb)
    }

    /// Human-readable profile description (embedded in the generated ICC `desc`).
    pub const fn description(self) -> &'static str {
        match self {
            Self::Srgb => "sRGB IEC61966-2.1",
            Self::AdobeRgb => "RedLnx Adobe RGB (1998) compatible",
            Self::DisplayP3 => "RedLnx Display P3",
            Self::Rec2020 => "RedLnx Rec.2020",
            Self::ProPhoto => "RedLnx ProPhoto RGB",
        }
    }

    /// Published CIE 1931 (x, y) primaries (R, G, B). White is D65, D50 for
    /// ProPhoto.
    pub const fn primaries_xy(self) -> [[f32; 2]; 3] {
        match self {
            // Rec.709 / sRGB primaries.
            Self::Srgb => [[0.640, 0.330], [0.300, 0.600], [0.150, 0.060]],
            // opRGB (IEC 61966-2-5): wide green, sRGB red/blue.
            Self::AdobeRgb => [[0.640, 0.330], [0.210, 0.710], [0.150, 0.060]],
            // DCI-P3 (D65 variant).
            Self::DisplayP3 => [[0.680, 0.320], [0.265, 0.690], [0.150, 0.060]],
            // ITU-R BT.2020.
            Self::Rec2020 => [[0.708, 0.292], [0.170, 0.797], [0.131, 0.046]],
            // ROMM RGB (ISO 22028-2).
            Self::ProPhoto => [[0.7347, 0.2653], [0.1596, 0.8404], [0.0366, 0.0001]],
        }
    }

    /// linear profile-RGB -> CIE XYZ (D65), derived from the primaries.
    pub fn rgb_to_xyz(self) -> [[f32; 3]; 3] {
        match self {
            Self::ProPhoto => mat3_mul_mat3(
                &BRADFORD_D50_TO_D65,
                &rgb_to_xyz_from_primaries(self.primaries_xy(), D50_WHITE_XYZ),
            ),
            _ => rgb_to_xyz_d65_from_primaries(self.primaries_xy()),
        }
    }

    /// Working (linear Rec.2020 D65) -> this profile's linear RGB. sRGB returns
    /// [`LIN_REC2020_TO_LIN_SRGB`]; the others are derived.
    pub fn working_to_output(self) -> [[f32; 3]; 3] {
        if self.is_srgb() {
            return LIN_REC2020_TO_LIN_SRGB;
        }
        let xyz_to_out = inv3(&self.rgb_to_xyz()).expect("output primaries invertible");
        let rec2020_to_xyz = inv3(&XYZ_D65_TO_LIN_REC2020).expect("Rec.2020 invertible");
        mat3_mul_mat3(&xyz_to_out, &rec2020_to_xyz)
    }

    /// display-linear sRGB -> this profile's linear RGB. Used where the buffer is
    /// sRGB by construction and the file is not: the non-raw path, and the RAW
    /// tail's sRGB-look compatibility branch. sRGB is a subset of every profile
    /// here, so this is a plain re-container. Identity for sRGB.
    pub fn srgb_to_output(self) -> [[f32; 3]; 3] {
        if self.is_srgb() {
            return IDENTITY3;
        }
        let xyz_to_out = inv3(&self.rgb_to_xyz()).expect("output primaries invertible");
        let srgb_to_xyz = inv3(&XYZ_D65_TO_SRGB).expect("sRGB invertible");
        mat3_mul_mat3(&xyz_to_out, &srgb_to_xyz)
    }

    /// OETF (linear -> gamma-encoded) for this profile. The generated ICC TRC
    /// samples [`Self::eotf`], its device-to-linear inverse.
    #[inline]
    pub fn oetf(self, c: f32) -> f32 {
        match self {
            // sRGB and Display P3 share the IEC sRGB piecewise transfer.
            Self::Srgb | Self::DisplayP3 => srgb_encode(c),
            // opRGB: pure gamma 563/256 = 2.19921875.
            Self::AdobeRgb => c.clamp(0.0, 1.0).powf(1.0 / 2.199_218_75),
            Self::ProPhoto => c.clamp(0.0, 1.0).powf(1.0 / 1.8),
            // ITU-R BT.2020 OETF (same shape as BT.709, 12-bit constants).
            Self::Rec2020 => {
                let c = c.clamp(0.0, 1.0);
                const A: f32 = 1.099_296_8;
                const B: f32 = 0.018_053_97;
                if c < B {
                    4.5 * c
                } else {
                    A * c.powf(0.45) - (A - 1.0)
                }
            }
        }
    }

    /// Inverse of [`Self::oetf`]. The watermark blends encoded and hands the
    /// result back linear, so the pair must be exact over `[0, 1]`.
    #[inline]
    pub fn eotf(self, c: f32) -> f32 {
        let c = c.clamp(0.0, 1.0);
        match self {
            Self::Srgb | Self::DisplayP3 => srgb_decode(c),
            Self::AdobeRgb => c.powf(2.199_218_75),
            Self::ProPhoto => c.powf(1.8),
            Self::Rec2020 => {
                const A: f32 = 1.099_296_8;
                const B: f32 = 0.018_053_97;
                if c < 4.5 * B {
                    c / 4.5
                } else {
                    ((c + (A - 1.0)) / A).powf(1.0 / 0.45)
                }
            }
        }
    }
}

/// 3x3 identity.
pub const IDENTITY3: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// Build a linear-RGB -> CIE XYZ (D65) matrix from CIE (x, y) primaries using the
/// standard scale-by-white-point derivation. The white point is the working D65
/// ([`d65_white_xyz`]). Used by every [`OutputProfile`] matrix and verified
/// against the published sRGB matrix in `output_profile_srgb_matches_published`.
pub fn rgb_to_xyz_d65_from_primaries(xy: [[f32; 2]; 3]) -> [[f32; 3]; 3] {
    rgb_to_xyz_from_primaries(xy, d65_white_xyz())
}

/// CIE XYZ of the D50 white, as the ICC PCS spells it.
const D50_WHITE_XYZ: [f32; 3] = [0.9642, 1.0, 0.8249];

/// [`rgb_to_xyz_d65_from_primaries`] for the white point `w`.
fn rgb_to_xyz_from_primaries(xy: [[f32; 2]; 3], w: [f32; 3]) -> [[f32; 3]; 3] {
    let xyz_of = |p: [f32; 2]| -> [f32; 3] {
        let (x, y) = (p[0], p[1]);
        [x / y, 1.0, (1.0 - x - y) / y]
    };
    let r = xyz_of(xy[0]);
    let g = xyz_of(xy[1]);
    let b = xyz_of(xy[2]);
    // Columns are the primary XYZs; solve for per-primary luminance scales so the
    // unit RGB maps exactly to the white point.
    let cols = [[r[0], g[0], b[0]], [r[1], g[1], b[1]], [r[2], g[2], b[2]]];
    let s = mat3_mul_vec3(&inv3(&cols).expect("primaries are independent"), w);
    [
        [r[0] * s[0], g[0] * s[1], b[0] * s[2]],
        [r[1] * s[0], g[1] * s[1], b[1] * s[2]],
        [r[2] * s[0], g[2] * s[1], b[2] * s[2]],
    ]
}

// ── General (profile-parameterized) Oklab, for the output-gamut boundary ──────
//
// The sRGB output path uses the Oklab desaturation in `oklab.rs`. For another
// OutputProfile the gamut boundary is that profile's [0,1] cube, so Oklab is
// parameterized by the profile's RGB->XYZ (matrices built once per export)
// with the fixed Ottosson XYZ->LMS / LMS'->Lab constants below.

/// Ottosson Oklab: CIE XYZ (D65) -> LMS.
pub const OKLAB_XYZ_TO_LMS: [[f32; 3]; 3] = [
    [0.8189330101, 0.3618667424, -0.1288597137],
    [0.0329845436, 0.9293118715, 0.0361456387],
    [0.0482003018, 0.2643662691, 0.6338517070],
];
/// Ottosson Oklab: nonlinear LMS' -> Lab.
pub const OKLAB_LMS_P_TO_LAB: [[f32; 3]; 3] = [
    [0.2104542553, 0.7936177850, -0.0040720468],
    [1.9779984951, -2.4285922050, 0.4505937099],
    [0.0259040371, 0.7827717662, -0.8086757660],
];

/// linear profile-RGB -> Oklab, given the profile's RGB->XYZ matrix.
#[inline]
pub fn oklab_from_linear_rgb(rgb: [f32; 3], rgb_to_xyz: &[[f32; 3]; 3]) -> [f32; 3] {
    let xyz = mat3_mul_vec3(rgb_to_xyz, rgb);
    let lms = mat3_mul_vec3(&OKLAB_XYZ_TO_LMS, xyz);
    let lms_p = [lms[0].cbrt(), lms[1].cbrt(), lms[2].cbrt()];
    mat3_mul_vec3(&OKLAB_LMS_P_TO_LAB, lms_p)
}

/// Convert a colour temperature (Kelvin) to CIE 1931 (x, y) chromaticity with
/// the McCamy / CIE 015:2018 polynomial approximations of the Planckian locus,
/// valid in roughly 1667K..25000K and clamped outside.
pub fn cct_to_xy(kelvin: f32) -> (f32, f32) {
    let t = kelvin.clamp(1667.0, 25000.0);
    let t2 = t * t;
    let t3 = t2 * t;

    let x = if t <= 4000.0 {
        -0.2661239e9 / t3 - 0.2343580e6 / t2 + 0.8776956e3 / t + 0.179910
    } else {
        -3.0258469e9 / t3 + 2.1070379e6 / t2 + 0.2226347e3 / t + 0.240390
    };

    let y = if t <= 2222.0 {
        -1.1063814 * x.powi(3) - 1.34811020 * x.powi(2) + 2.18555832 * x - 0.20219683
    } else if t <= 4000.0 {
        -0.9549476 * x.powi(3) - 1.37418593 * x.powi(2) + 2.09137015 * x - 0.16748867
    } else {
        3.0817580 * x.powi(3) - 5.87338670 * x.powi(2) + 3.75112997 * x - 0.37001483
    };

    (x, y)
}

/// Convert (x, y) chromaticity at Y=1.0 to CIE XYZ.
#[inline]
pub fn xy_to_xyz(x: f32, y: f32) -> [f32; 3] {
    if y <= f32::EPSILON {
        [0.0, 0.0, 0.0]
    } else {
        [x / y, 1.0, (1.0 - x - y) / y]
    }
}

// ── White-balance cone space (Von Kries / CAT16) ──────────────────────────────
//
// Chromatic adaptation in the cone (LMS) space, not as a diagonal scale in the
// working primaries: the Rec.2020 primaries are not cone fundamentals, so a
// diagonal there injects hue cross-talk on a CCT change.
//
// CAT16 cone matrices re-implemented from darktable
// `src/common/chromatic_adaptation.h` (CAT16, GPL-3.0+); RedLnx code AGPL-3.0.
// CAT16 (CIECAM16) over Bradford: better hue constancy under the large
// illuminant shifts the Temperature slider produces.

/// XYZ → CAT16 LMS cone response.
pub const XYZ_TO_CAT16_LMS: [[f32; 3]; 3] = [
    [0.401288, 0.650173, -0.051461],
    [-0.250268, 1.204414, 0.045854],
    [-0.002079, 0.048952, 0.953127],
];
/// CAT16 LMS → XYZ (inverse of [`XYZ_TO_CAT16_LMS`]).
pub const CAT16_LMS_TO_XYZ: [[f32; 3]; 3] = [
    [1.862068, -1.011255, 0.149187],
    [0.387527, 0.621447, -0.008974],
    [-0.015841, -0.034123, 1.049964],
];

/// Share of the white's distance from the spectral boundary (`1 - x - y`) that
/// the Tint axis may consume.
///
/// A full green Tint (+150, Duv 0.05) names a light outside the spectral locus
/// below ~3700 K: `Z` turns negative and the cone-space blue gain diverges.
/// Keeping half bounds the 2000 K blue gain; Tint +50 is untouched from 3050 K
/// up, +100 from 4100 K, ±150 from 4950 K.
const TINT_LOCUS_HEADROOM_KEEP: f64 = 0.5;

/// White point (XYZ, Y=1) of the light a Temperature/Tint pair names, on the
/// DNG temperature scale (`redlnx_core::dng_temperature`: Robertson isotherms,
/// Tint = -3000·Duv), so tint 0 is the Planckian locus. `tint` is the slider
/// negated (positive = magenta light, lower `y`). The one illuminant model of
/// the WB operator, its picker and the GPU payload.
pub fn illuminant_white_xyz(kelvin: f32, tint: f32) -> [f32; 3] {
    use redlnx_core::dng_temperature::temperature_tint_to_xy;
    let kelvin = f64::from(kelvin.clamp(1667.0, 100_000.0));
    let gap = |(x, y): (f64, f64)| 1.0 - x - y;
    let floor = gap(temperature_tint_to_xy(kelvin, 0.0)) * TINT_LOCUS_HEADROOM_KEEP;
    let named = |share: f64| temperature_tint_to_xy(kelvin, -f64::from(tint) * share);
    // Guard, never arithmetic: a white passes untouched until it would come
    // closer to the boundary than the headroom allows, and then stops there.
    let (x, y) = if gap(named(1.0)) >= floor {
        named(1.0)
    } else {
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..40 {
            let mid = 0.5 * (lo + hi);
            if gap(named(mid)) >= floor {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        named(lo)
    };
    xy_to_xyz(x as f32, y as f32)
}

/// CIE D65 white in XYZ (Y=1) — the working-space (lin Rec.2020 D65) illuminant,
/// the adaptation target for the absolute WB correction.
pub fn d65_white_xyz() -> [f32; 3] {
    xy_to_xyz(0.312_72, 0.329_03)
}

/// Von Kries chromatic adaptation in CAT16 cone space as a single working-RGB
/// (lin Rec.2020) → working-RGB 3×3 matrix: it maps a neutral under `src_white`
/// to a neutral under `dst_white`.
///
/// ```text
/// RGB → XYZ → LMS(CAT16) → diag(LMS_dst / LMS_src) → XYZ → RGB
/// ```
///
/// The diagonal lives in cone space, so the result is a *non-diagonal* RGB
/// matrix that adapts colour without the hue cross-talk a diagonal RGB scale
/// introduces. `src_white == dst_white` ⇒ identity.
pub fn cat16_adapt_rgb(src_white_xyz: [f32; 3], dst_white_xyz: [f32; 3]) -> [[f32; 3]; 3] {
    let rgb_to_xyz = inv3(&XYZ_D65_TO_LIN_REC2020).expect("Rec.2020↔XYZ is invertible");
    let lms_src = mat3_mul_vec3(&XYZ_TO_CAT16_LMS, src_white_xyz);
    let lms_dst = mat3_mul_vec3(&XYZ_TO_CAT16_LMS, dst_white_xyz);
    let diag = [
        [lms_dst[0] / lms_src[0].max(1e-6), 0.0, 0.0],
        [0.0, lms_dst[1] / lms_src[1].max(1e-6), 0.0],
        [0.0, 0.0, lms_dst[2] / lms_src[2].max(1e-6)],
    ];
    // XYZ→XYZ adaptation, then sandwich with RGB↔XYZ to land in working RGB.
    let xyz_adapt = mat3_mul_mat3(&mat3_mul_mat3(&CAT16_LMS_TO_XYZ, &diag), &XYZ_TO_CAT16_LMS);
    mat3_mul_mat3(
        &mat3_mul_mat3(&XYZ_D65_TO_LIN_REC2020, &xyz_adapt),
        &rgb_to_xyz,
    )
}

/// Luma weights for the working space (linear Rec.2020 / BT.2020 primaries,
/// D65): the Y row of Rec.2020->XYZ. Red at 0.2627 (Rec.709 gives 0.2126) keeps
/// the tone-map luma norm from crushing vivid low-luma reds.
pub const LUMA_R: f32 = 0.2627;
pub const LUMA_G: f32 = 0.6780;
pub const LUMA_B: f32 = 0.0593;

/// Rec.709 / sRGB luma weights, not the working-space luma (`LUMA_*`). Kept only
/// for looks calibrated against Rec.709-weighted references (film simulation vs
/// in-camera JPEGs): switching to `LUMA_*` changes a calibrated look and needs a
/// visual A/B.
pub const REC709_LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];

#[inline]
pub fn luma_linear(rgb: [f32; 3]) -> f32 {
    LUMA_R * rgb[0] + LUMA_G * rgb[1] + LUMA_B * rgb[2]
}

/// Change a linear pixel's cube-root working luma `p` (its perceptual
/// lightness) by `delta`, scaling the pixel along its chromaticity. Texture and
/// clarity measure detail in this domain, so the same texture weighs the same
/// in the shadows and the highlights. A negative delta decays `p` by
/// `exp(delta / p)`: never black.
#[inline]
pub fn add_perceptual_delta(rgb: [f32; 3], p: f32, delta: f32) -> [f32; 3] {
    if p <= 0.0 {
        return rgb;
    }
    let q = if delta >= 0.0 {
        p + delta
    } else {
        p * (delta / p).exp()
    };
    let ratio = (q / p).powi(3);
    rgb.map(|c| c * ratio)
}

/// Change a linear pixel's working luma by `delta`, as the detail operators
/// (sharpening, texture, clarity, luma NR, ...) do. The pixel is scaled along
/// its own chromaticity, so hue and saturation hold and no channel can cross
/// zero; a negative delta decays the luma by `exp(delta / luma)`, equal to
/// subtracting `delta` while it is small against the pixel and never black.
/// Adding `delta` to every channel instead washes a saturated colour out when
/// brightening and, when darkening, zeroes its weak channels into black specks.
#[inline]
pub fn add_luma_delta(rgb: [f32; 3], delta: f32) -> [f32; 3] {
    let luma = luma_linear(rgb);
    if luma <= 0.0 {
        return rgb.map(|c| c + delta);
    }
    let target = if delta >= 0.0 {
        luma + delta
    } else {
        luma * (delta / luma).exp()
    };
    let ratio = target / luma;
    rgb.map(|c| c * ratio)
}

/// RGB -> HSL. Hue in turns (0..1), saturation and lightness in 0..1.
/// Achromatic pixels return hue 0, saturation 0. Some operators still carry
/// private copies.
#[inline]
pub fn rgb_to_hsl(rgb: [f32; 3]) -> (f32, f32, f32) {
    let (r, g, b) = (rgb[0], rgb[1], rgb[2]);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    let d = max - min;
    if d.abs() < 1e-6 {
        return (0.0, 0.0, l);
    }
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if (max - r).abs() < 1e-6 {
        ((g - b) / d + if g < b { 6.0 } else { 0.0 }) / 6.0
    } else if (max - g).abs() < 1e-6 {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    (h, s, l)
}

#[cfg(test)]
#[path = "color_tests.rs"]
mod tests;
