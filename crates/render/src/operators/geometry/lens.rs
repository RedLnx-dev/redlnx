// File - lens.rs - Manual lens distortion + chromatic aberration (R/B) + Auto Lateral CA, geometric resample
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
// Algorithm: manual lens corrections (crs:LensManualDistortionAmount and
// the R/B ChromaticAberration sliders) and the resolved lens-profile remap,
// on the standard models: single-parameter radial distortion and
// per-channel radial-scale lateral CA. Not a port of darktable's lens.cc
// or RawTherapee's cacorrect.cc. Auto lateral CA is served before demosaic
// (pipeline_core::bayer_ca on Bayer; the X-Trans demosaic registers its
// planes, see `demosaic_registers_ca`). RedLnx code: AGPL-3.0.
//
// X-Trans: a pure positional resample of demosaiced channels (Lanczos3),
// no colour math. Each sample is held inside the range of its four nearest
// source pixels, so a high-frequency pattern is never pushed past its own
// local extremes.

use rayon::prelude::*;
use redlnx_common::{
    ChromaticAberrationSettings, EmbeddedLensCorrection, LensCorrections, LensSpline,
    ManualLensCorrections,
};

use super::resample;
use crate::pipeline::LinearImage;

/// Manual distortion slider (-100..100, neg = barrel, pos = pincushion)
/// -> radial k. Eye-tuned span: at |100| ~12% edge displacement.
const DISTORTION_K: f32 = 0.30;
/// Manual CA slider (-100..100) -> per-channel radial scale fraction.
/// At |100| ~1% radial scale (lateral CA is a sub-percent effect).
const CA_MANUAL_K: f32 = 0.01;
// The `crs:AutoLateralCA` measurement (robust radial fit plus local field)
// is applied by the remap here; the estimators live in their own modules. A
// single frame-wide radial fit on edge samples de-registers whole regions
// when coloured edges or LoCA fringes hijack it.

// ── lensfun correction models ───────────────────────────────────────────────
// Applicative forms re-derived from the lensfun source, which applies a
// reduced form of the model the manual documents:
//   distortion  libs/lensfun/mod-coord.cpp  ModifyCoord_Dist_{Poly3,Poly5,PTLens}
//   vignetting  libs/lensfun/mod-color.cpp   ModifyColor_DeVignetting_PA
//   TCA         libs/lensfun/mod-subpix.cpp  ModifyCoord_TCA_{Linear,Poly3}
// All radii are normalised to the half-diagonal (`rn2 = 1` at the image
// corner), matching the rest of this file. Coefficients are applicative
// (post-`rescale_polynomial_coefficients`); the lensfun-DB conversion happens
// upstream, in the engine's lens profile conversion. No lensfun code is linked or
// copied; these are clean-room re-derivations of the published formulas
// (AGPL-3.0). The Dist_*/forward-TCA direction maps an undistorted output
// radius to the distorted source radius, as this operator's resample needs.

/// lensfun radial **distortion** model (applicative, `ModifyCoord_Dist_*`).
/// `factor(rn2)` is the source-radius scale for a destination squared radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RadialDistortion {
    /// `dfac = 1 + k1·r²` — lensfun poly3 (and the manual-slider model).
    Poly3 { k1: f32 },
    /// `dfac = 1 + k1·r² + k2·r⁴` — lensfun poly5.
    Poly5 { k1: f32, k2: f32 },
    /// `dfac = 1 + c·r + b·r² + a·r³` — lensfun ptlens / Hugin.
    PtLens { a: f32, b: f32, c: f32 },
    /// Vendor-supplied destination-radius to source-radius factor.
    Spline(LensSpline),
}

impl RadialDistortion {
    /// Source sample-radius factor for destination `rn2` (squared
    /// half-diagonal radius). The source radius is `r · factor(r²)`.
    #[inline]
    pub fn factor(&self, rn2: f32) -> f32 {
        match *self {
            RadialDistortion::Poly3 { k1 } => 1.0 + k1 * rn2,
            RadialDistortion::Poly5 { k1, k2 } => 1.0 + k1 * rn2 + k2 * rn2 * rn2,
            RadialDistortion::PtLens { a, b, c } => {
                let rn = rn2.sqrt();
                a * rn2 * rn + b * rn2 + c * rn + 1.0
            }
            RadialDistortion::Spline(curve) => curve.at(rn2.sqrt()),
        }
    }

    /// Scale the correction strength by `s` (0 = identity, 1 = full). The
    /// applicative `factor` is affine in the coeffs (`1 + Σ k·rⁿ`), so scaling
    /// every coeff lerps the source-radius factor between identity and full
    /// correction — the LensProfile `*DistortionScale` modulation.
    #[inline]
    pub fn scaled(self, s: f32) -> Self {
        match self {
            RadialDistortion::Poly3 { k1 } => RadialDistortion::Poly3 { k1: k1 * s },
            RadialDistortion::Poly5 { k1, k2 } => RadialDistortion::Poly5 {
                k1: k1 * s,
                k2: k2 * s,
            },
            RadialDistortion::PtLens { a, b, c } => RadialDistortion::PtLens {
                a: a * s,
                b: b * s,
                c: c * s,
            },
            RadialDistortion::Spline(curve) => RadialDistortion::Spline(curve.scaled(s)),
        }
    }

    /// True when `factor ≡ 1` (no geometric remap) within f32 slack — lets the
    /// resolved-profile path skip a full resample at scale 0 / empty calibration.
    #[inline]
    pub fn is_near_identity(&self) -> bool {
        const E: f32 = 1e-6;
        match *self {
            RadialDistortion::Poly3 { k1 } => k1.abs() < E,
            RadialDistortion::Poly5 { k1, k2 } => k1.abs() < E && k2.abs() < E,
            RadialDistortion::PtLens { a, b, c } => a.abs() < E && b.abs() < E && c.abs() < E,
            RadialDistortion::Spline(curve) => curve.values[..curve.count as usize]
                .iter()
                .all(|value| (value - 1.0).abs() < E),
        }
    }
}

/// lensfun lateral-CA (TCA) per-channel radial scale (`ModifyCoord_TCA_*`).
/// `scale(rn2)` returns `[scale_R, scale_G, scale_B]`; green is the 1.0
/// reference.
// Keep spline pairs inline and Copy: boxing would allocate when resolving a
// profile and turn cheap per-frame model copies into heap-backed ownership.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LateralCa {
    /// `scale = k_c` (constant) — lensfun TCA linear.
    Linear {
        kr: f32,
        kb: f32,
    },
    /// `scale_c = b_c·r² + c_c·r + v_c` — lensfun TCA poly3.
    Poly3 {
        br: f32,
        cr: f32,
        vr: f32,
        bb: f32,
        cb: f32,
        vb: f32,
    },
    Spline {
        red: LensSpline,
        blue: LensSpline,
    },
}

impl LateralCa {
    #[inline]
    pub fn scale(&self, rn2: f32) -> [f32; 3] {
        match *self {
            LateralCa::Linear { kr, kb } => [kr, 1.0, kb],
            LateralCa::Poly3 {
                br,
                cr,
                vr,
                bb,
                cb,
                vb,
            } => {
                let rn = rn2.sqrt();
                [br * rn2 + cr * rn + vr, 1.0, bb * rn2 + cb * rn + vb]
            }
            LateralCa::Spline { red, blue } => {
                let rn = rn2.sqrt();
                [red.at(rn), 1.0, blue.at(rn)]
            }
        }
    }

    /// Scale the CA correction strength by `s` toward identity (`scale ≡ 1`).
    /// The CA "strength" of a channel is the deviation of its scale from the
    /// green reference, so that deviation is lerped: at `s = 0` every channel
    /// scale is 1 (no anti-TCA), at `s = 1` the full TCA scale.
    #[inline]
    pub fn scaled(self, s: f32) -> Self {
        match self {
            LateralCa::Linear { kr, kb } => LateralCa::Linear {
                kr: 1.0 + (kr - 1.0) * s,
                kb: 1.0 + (kb - 1.0) * s,
            },
            LateralCa::Poly3 {
                br,
                cr,
                vr,
                bb,
                cb,
                vb,
            } => LateralCa::Poly3 {
                br: br * s,
                cr: cr * s,
                vr: 1.0 + (vr - 1.0) * s,
                bb: bb * s,
                cb: cb * s,
                vb: 1.0 + (vb - 1.0) * s,
            },
            LateralCa::Spline { red, blue } => LateralCa::Spline {
                red: red.scaled(s),
                blue: blue.scaled(s),
            },
        }
    }

    /// True when every channel scale is the green reference `1` (no anti-TCA)
    /// within f32 slack — lets the resolved-profile path skip a resample.
    #[inline]
    pub fn is_near_identity(&self) -> bool {
        const E: f32 = 1e-6;
        match *self {
            LateralCa::Linear { kr, kb } => (kr - 1.0).abs() < E && (kb - 1.0).abs() < E,
            LateralCa::Poly3 {
                br,
                cr,
                vr,
                bb,
                cb,
                vb,
            } => {
                br.abs() < E
                    && cr.abs() < E
                    && (vr - 1.0).abs() < E
                    && bb.abs() < E
                    && cb.abs() < E
                    && (vb - 1.0).abs() < E
            }
            LateralCa::Spline { red, blue } => [red, blue].iter().all(|curve| {
                curve.values[..curve.count as usize]
                    .iter()
                    .all(|value| (value - 1.0).abs() < E)
            }),
        }
    }
}

/// lensfun PA (Pablo D'Angelo) **vignetting correction** gain
/// (`ModifyColor_DeVignetting_PA`): `gain = 1/(1 + k1·r² + k2·r⁴ + k3·r⁶)`,
/// applied as `pixel *= gain`. Corrective, independent of the creative
/// smoothstep vignette in `operators/lens.rs`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VignettingPa {
    pub k1: f32,
    pub k2: f32,
    pub k3: f32,
}

impl VignettingPa {
    /// `gain == 1` everywhere — bit-exact no-op.
    pub const IDENTITY: VignettingPa = VignettingPa {
        k1: 0.0,
        k2: 0.0,
        k3: 0.0,
    };

    #[inline]
    pub fn gain(&self, rn2: f32) -> f32 {
        let r4 = rn2 * rn2;
        let r6 = r4 * rn2;
        1.0 / (1.0 + self.k1 * rn2 + self.k2 * r4 + self.k3 * r6)
    }

    /// Scale the de-vignetting strength by `s` (0 = identity, 1 = full). The
    /// denominator polynomial is affine in `k1/k2/k3`, so `s = 0` collapses to
    /// `IDENTITY` (gain ≡ 1) and `s = 1` is the full correction — the
    /// LensProfile `*VignettingScale` modulation.
    #[inline]
    pub fn scaled(self, s: f32) -> Self {
        VignettingPa {
            k1: self.k1 * s,
            k2: self.k2 * s,
            k3: self.k3 * s,
        }
    }
}

/// Resolved lensfun corrections for one image (render-side carrier), in the
/// engine's half-diagonal applicative normalisation. Populated upstream by
/// `redlnx-engine::lens_profile::resolve_render_correction`; render is the pure
/// applicator. The coeffs are **unscaled** — the per-edit enable toggle and the
/// 0..100 scales (`LensCorrections::{distortion_amount, vignetting_amount,
/// profile_ca_scale}`) are applied at the develop site by [`apply_profile`],
/// because `PreviewBase` is cached across edits: a pre-baked scale would freeze
/// the sliders. Each correction is independent and optional (a calibration may
/// cover only some of the three). `Default` (all `None`) is a bit-exact no-op.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct ResolvedLensCorrection {
    /// Radial distortion (lensfun poly3/poly5/ptlens).
    pub distortion: Option<RadialDistortion>,
    /// Lateral chromatic-aberration (lensfun TCA linear/poly3).
    pub lateral_ca: Option<LateralCa>,
    /// Corrective de-vignetting (lensfun pa).
    pub vignetting: Option<VignettingPa>,
    /// RAW-header calibration, preferred component-by-component to Lensfun.
    pub embedded: Option<EmbeddedLensCorrection>,
    /// What Auto Lateral CA measured on this frame; set per render.
    pub measured_ca: MeasuredCa,
}

/// The render-time profile: `profile` with this frame's measurement.
pub fn with_measured_ca(
    profile: Option<ResolvedLensCorrection>,
    measured_ca: MeasuredCa,
) -> Option<ResolvedLensCorrection> {
    profile.map(|profile| ResolvedLensCorrection {
        measured_ca,
        ..profile
    })
}

/// Where Auto Lateral CA is served before the profile remap, the profile's CA
/// model stays off: stacking it on top would correct the shift twice.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum MeasuredCa {
    #[default]
    None,
    /// The mosaic stage owns lateral CA: the raw Bayer estimator corrected
    /// the mosaic, or the X-Trans demosaic registered the planes
    /// ([`demosaic_registers_ca`]).
    Raw,
}

/// X-Trans: the demosaic owns lateral CA. Its colour-difference interpolation
/// registers R and B on G: four frames left at most 0.26 px at the corners
/// uncorrected, where the embedded Fuji spline (2 px on one frame) and an RGB
/// fit measured after demosaic (up to 1.8 px) overcorrected the ordinary
/// edges. What remains are fringes at bright edges, the defringe row's.
pub fn demosaic_registers_ca(frame: &redlnx_core::RawLinearFrame) -> bool {
    !frame.is_rendered_source()
        && frame
            .cfa()
            .is_some_and(|cfa| cfa.is_rgb() && (cfa.width, cfa.height) == (6, 6))
}

/// Where the corrections a profile applies come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LensProfileSource {
    /// The calibration the lens wrote in the RAW header.
    Photo,
    /// The lens database.
    Database,
    /// The RAW header where it has a component, the database for the rest.
    PhotoAndDatabase,
}

impl ResolvedLensCorrection {
    /// Which source each applied component comes from: the RAW header wins
    /// component by component, as `remap_models` and the de-vignetting do.
    pub fn source(&self) -> LensProfileSource {
        let embedded = self.embedded.unwrap_or_default();
        let database = (self.distortion.is_some() && embedded.distortion.is_none())
            || (self.lateral_ca.is_some() && !embedded.has_ca())
            || (self.vignetting.is_some() && embedded.vignetting.is_none());
        match (embedded.has_any(), database) {
            (true, true) => LensProfileSource::PhotoAndDatabase,
            (true, false) => LensProfileSource::Photo,
            (false, _) => LensProfileSource::Database,
        }
    }

    /// Stable identity of the spatial profile remap, excluding radial gains.
    pub fn geometry_fingerprint(&self, lc: &LensCorrections) -> String {
        fn floats(hash: &mut blake3::Hasher, values: &[f32]) {
            for value in values {
                hash.update(&value.to_bits().to_le_bytes());
            }
        }
        fn spline(hash: &mut blake3::Hasher, curve: &LensSpline) {
            let count = usize::from(curve.count).min(curve.knots.len());
            hash.update(&[curve.count]);
            floats(hash, &curve.knots[..count]);
            floats(hash, &curve.values[..count]);
        }
        let mut hash = blake3::Hasher::new();
        hash.update(b"redlnx-lens-remap-v1");
        let (distortion, ca) = if lc.enable_profile_corrections {
            self.remap_models(lc)
        } else {
            (None, None)
        };
        match distortion {
            None => {
                hash.update(&[0]);
            }
            Some(RadialDistortion::Poly3 { k1 }) => {
                hash.update(&[1]);
                floats(&mut hash, &[k1]);
            }
            Some(RadialDistortion::Poly5 { k1, k2 }) => {
                hash.update(&[2]);
                floats(&mut hash, &[k1, k2]);
            }
            Some(RadialDistortion::PtLens { a, b, c }) => {
                hash.update(&[3]);
                floats(&mut hash, &[a, b, c]);
            }
            Some(RadialDistortion::Spline(curve)) => {
                hash.update(&[4]);
                spline(&mut hash, &curve);
            }
        }
        match ca {
            None => {
                hash.update(&[0]);
            }
            Some(LateralCa::Linear { kr, kb }) => {
                hash.update(&[1]);
                floats(&mut hash, &[kr, kb]);
            }
            Some(LateralCa::Poly3 {
                br,
                cr,
                vr,
                bb,
                cb,
                vb,
            }) => {
                hash.update(&[2]);
                floats(&mut hash, &[br, cr, vr, bb, cb, vb]);
            }
            Some(LateralCa::Spline { red, blue }) => {
                hash.update(&[3]);
                spline(&mut hash, &red);
                spline(&mut hash, &blue);
            }
        }
        hash.finalize().to_hex().to_string()
    }

    fn ca_measured(&self, lc: &LensCorrections) -> bool {
        lc.chromatic_aberration.remove_chromatic_aberration && self.measured_ca != MeasuredCa::None
    }

    pub fn remap_models(
        &self,
        lc: &LensCorrections,
    ) -> (Option<RadialDistortion>, Option<LateralCa>) {
        let embedded = self.embedded.unwrap_or_default();
        let dist = embedded
            .distortion
            .map(RadialDistortion::Spline)
            .or(self.distortion);
        let ca = match (embedded.ca_red, embedded.ca_blue) {
            _ if self.ca_measured(lc) => None,
            (Some(red), Some(blue)) => Some(LateralCa::Spline { red, blue }),
            _ => self.lateral_ca,
        };
        (
            dist.map(|d| d.scaled((lc.distortion_amount / 100.0).clamp(0.0, 1.5))),
            ca.map(|c| c.scaled((lc.profile_ca_scale / 100.0).clamp(0.0, 1.5))),
        )
    }
}

/// Lanczos3 sample of a single channel `c`, edge-clamped (lens correction
/// shrinks/expands content; clamping the border avoids a spurious black ring
/// for mild distortion).
#[inline]
fn sample_channel(src: &[[f32; 3]], w: usize, h: usize, fx: f32, fy: f32, c: usize) -> f32 {
    resample::sample_lanczos3(src, w, h, fx, fy, [c])[0]
}

#[inline]
// cohesive params; struct-ifying is a separate refactor
#[allow(clippy::too_many_arguments)]
fn lens_pixel(
    sref: &[[f32; 3]],
    w: usize,
    h: usize,
    cx: f32,
    cy: f32,
    inv_half2: f32,
    dist: RadialDistortion,
    ca: LateralCa,
    zoom: f32,
    x: usize,
    y: usize,
) -> [f32; 3] {
    let source = remap_source(cx, cy, inv_half2, dist, ca, zoom, x as f32, y as f32);
    // Without lateral CA the three channels sit at one position: one gather
    // gives each channel the sums its own gather would.
    if source[0] == source[1] && source[2] == source[1] {
        return resample::sample_lanczos3(sref, w, h, source[1][0], source[1][1], [0, 1, 2]);
    }
    let mut o = [0.0_f32; 3];
    for c in 0..3 {
        o[c] = sample_channel(sref, w, h, source[c][0], source[c][1], c);
    }
    o
}

/// Per-channel source position the remap reads for destination `(x, y)`.
#[inline]
#[allow(clippy::too_many_arguments)]
fn remap_source(
    cx: f32,
    cy: f32,
    inv_half2: f32,
    dist: RadialDistortion,
    ca: LateralCa,
    zoom: f32,
    x: f32,
    y: f32,
) -> [[f32; 2]; 3] {
    // Crop-to-fill zoom about the distortion centre (see `fill_scale`).
    // `zoom == 1.0` is bit-exact identity (IEEE `x * 1.0 == x`).
    let dvy = (y - cy) * zoom;
    let dvx = (x - cx) * zoom;
    let rn2 = (dvx * dvx + dvy * dvy) * inv_half2;
    let dfac = dist.factor(rn2);
    let chan_scale = ca.scale(rn2);
    std::array::from_fn(|c| {
        let f = dfac * chan_scale[c];
        [cx + dvx * f, cy + dvy * f]
    })
}

/// One engaged radial remap, resolved against a buffer extent exactly as the
/// CPU/GPU rows resolve it.
#[derive(Clone, Copy)]
struct RemapPlan {
    cx: f32,
    cy: f32,
    inv_half2: f32,
    distortion: RadialDistortion,
    lateral_ca: LateralCa,
    zoom: f32,
}

impl RemapPlan {
    fn new(
        w: usize,
        h: usize,
        (cx, cy, half, distortion, lateral_ca): (f32, f32, f32, RadialDistortion, LateralCa),
        auto_scale: bool,
    ) -> Self {
        let inv_half2 = 1.0 / (half * half);
        let zoom = if auto_scale {
            fill_scale(w, h, cx, cy, inv_half2, distortion)
        } else {
            1.0
        };
        Self {
            cx,
            cy,
            inv_half2,
            distortion,
            lateral_ca,
            zoom,
        }
    }

    fn source(&self, x: f32, y: f32) -> [[f32; 2]; 3] {
        remap_source(
            self.cx,
            self.cy,
            self.inv_half2,
            self.distortion,
            self.lateral_ca,
            self.zoom,
            x,
            y,
        )
    }
}

/// Mean of the `(2·radius+1)²` destination patch centred on `(x, y)` of the
/// frame the lens rows write (`lens_profile`, then `lens_distortion_ca` on
/// top), read from `image`, the buffer those rows read. Each channel follows
/// its own remap chain, like the anti-TCA resample, and is sampled once
/// with the remap's kernel at the composed source position. Radial gains
/// (de-vignetting) are not applied: they scale the three channels alike.
/// `None` when a tap leaves the source, where the frame shows a clamped edge
/// instead.
pub fn source_patch_mean(
    image: &LinearImage,
    profile: Option<&ResolvedLensCorrection>,
    lc: &LensCorrections,
    x: i64,
    y: i64,
    radius: i64,
) -> Option<[f32; 3]> {
    let (w, h) = (image.width as usize, image.height as usize);
    if w < 4 || h < 4 || image.pixels.len() != w * h {
        return None;
    }
    let profile_plan = profile
        .filter(|_| lc.enable_profile_corrections)
        .and_then(|profile| {
            let (distortion, lateral_ca) = profile.remap_models(lc);
            resolved_remap_terms(w, h, distortion, lateral_ca)
        })
        .map(|terms| RemapPlan::new(w, h, terms, lc.auto_scale));
    let manual_plan = manual_remap_terms(
        &LinearImage {
            width: image.width,
            height: image.height,
            pixels: Vec::new(),
        },
        &lc.manual,
        &lc.chromatic_aberration,
    )
    .map(|terms| RemapPlan::new(w, h, terms, true));
    let (max_x, max_y) = (w as f32 - 1.0, h as f32 - 1.0);
    let inside = |[sx, sy]: [f32; 2]| sx >= 0.0 && sy >= 0.0 && sx <= max_x && sy <= max_y;
    let mut sum = [0.0_f64; 3];
    let mut taps = 0.0_f64;
    for dy in -radius..=radius {
        for dx in -radius..=radius {
            let destination = [(x + dx) as f32, (y + dy) as f32];
            if !inside(destination) {
                return None;
            }
            for (c, total) in sum.iter_mut().enumerate() {
                // The manual remap reads the profile output: undo it first.
                let mut position = destination;
                for plan in [manual_plan, profile_plan].into_iter().flatten() {
                    position = plan.source(position[0], position[1])[c];
                    if !inside(position) {
                        return None;
                    }
                }
                let value = sample_channel(&image.pixels, w, h, position[0], position[1], c);
                if !value.is_finite() {
                    return None;
                }
                *total += f64::from(value);
            }
            taps += 1.0;
        }
    }
    Some(sum.map(|total| (total / taps) as f32))
}

/// Apply manual lens distortion + chromatic aberration; bit-exact no-op when
/// there is nothing to do.
pub fn apply(
    image: &mut LinearImage,
    manual: &ManualLensCorrections,
    ca: &ChromaticAberrationSettings,
) {
    let Some((cx, cy, half, distortion, lateral_ca)) = manual_remap_terms(image, manual, ca) else {
        return;
    };
    remap_distortion_ca(image, cx, cy, half, distortion, lateral_ca, true);
}

/// The manual-slider → applicative-model mapping shared by the CPU remap and
/// its GPU port: centre, half-diagonal and the distortion/CA models, or
/// `None` on the identity fast path.
pub(crate) fn manual_remap_terms(
    image: &LinearImage,
    manual: &ManualLensCorrections,
    ca: &ChromaticAberrationSettings,
) -> Option<(f32, f32, f32, RadialDistortion, LateralCa)> {
    let dist = manual.distortion.clamp(-100.0, 100.0) / 100.0;
    let man_r = ca.red_cyan.clamp(-100.0, 100.0) / 100.0;
    let man_b = ca.blue_yellow.clamp(-100.0, 100.0) / 100.0;
    let nothing = dist.abs() < 1e-4 && man_r.abs() < 1e-4 && man_b.abs() < 1e-4;
    if nothing {
        return None; // identity no-op fast path
    }

    let w = image.width as usize;
    let h = image.height as usize;
    if w < 4 || h < 4 {
        return None;
    }
    // Distortion centre: `center_x/y` are -1..1 offsets of the frame.
    let cx = (w as f32 - 1.0) * 0.5 * (1.0 + manual.center_x.clamp(-1.0, 1.0));
    let cy = (h as f32 - 1.0) * 0.5 * (1.0 + manual.center_y.clamp(-1.0, 1.0));
    let half = (((w as f32 - 1.0) * 0.5).powi(2) + ((h as f32 - 1.0) * 0.5).powi(2))
        .sqrt()
        .max(1.0);

    let (sr, sb) = (man_r * CA_MANUAL_K, man_b * CA_MANUAL_K);
    // Distortion: source radius factor for a destination radius rd
    // (normalised). k>0 (pincushion slider) samples further in; k<0
    // (barrel) samples further out. Midpoint scales the reference.
    let mid = (manual.distortion_midpoint.clamp(0.0, 100.0) / 100.0).clamp(0.05, 1.0);
    let k = dist * DISTORTION_K / (mid * mid);
    // Manual sliders map onto the lensfun applicative models: the radial
    // slider is poly3 (`1 + k·r²`), manual lateral CA the constant
    // per-channel scale (TCA linear).
    let distortion = RadialDistortion::Poly3 { k1: k };
    let lateral_ca = LateralCa::Linear {
        kr: 1.0 + sr,
        kb: 1.0 + sb,
    };
    Some((cx, cy, half, distortion, lateral_ca))
}

/// Scattered-gather radial resample (distortion + per-channel lateral-CA),
/// centred on `(cx, cy)` with frame half-diagonal `half`. The shared core of
/// the manual-slider path ([`apply`]) and the resolved-profile path
/// ([`apply_resolved_with_auto_scale`]).
fn remap_distortion_ca(
    image: &mut LinearImage,
    cx: f32,
    cy: f32,
    half: f32,
    distortion: RadialDistortion,
    lateral_ca: LateralCa,
    auto_scale: bool,
) {
    let w = image.width as usize;
    let h = image.height as usize;
    if w < 4 || h < 4 {
        return;
    }
    let inv_half2 = 1.0 / (half * half);
    let zoom = if auto_scale {
        fill_scale(w, h, cx, cy, inv_half2, distortion)
    } else {
        1.0
    };
    let src = std::mem::take(&mut image.pixels);
    // The `move` per-row closure captures this Copy reference, not the Vec.
    let sref: &[[f32; 3]] = &src;
    let mut out = vec![[0.0_f32; 3]; w * h];
    resample::fill_tiled(&mut out, w, h, |x, y| {
        lens_pixel(
            sref, w, h, cx, cy, inv_half2, distortion, lateral_ca, zoom, x, y,
        )
    });
    image.pixels = out;
}

/// Border samples per frame edge for the fill-scale scan.
const FILL_EDGE_SAMPLES: usize = 33;

/// Crop-to-fill zoom for the radial remap (idea: darktable lens
/// autoscale, src/iop/lens.cc, GPL-3.0-or-later; no code copied). When
/// the distortion factor samples outside the source at the frame border
/// (`f > 1`: undistorting barrel, the pincushion slider), the frame is
/// zoomed so no border pixel is an edge-clamp smear. Returns the max
/// `zoom <= 1` such that every border destination pixel samples
/// in-bounds; exactly `1.0` when nothing overshoots, keeping the
/// no-correction path bit-identical. Only the distortion term counts:
/// lateral CA is sub-percent and stays edge-clamped per channel.
pub(crate) fn fill_scale(
    w: usize,
    h: usize,
    cx: f32,
    cy: f32,
    inv_half2: f32,
    dist: RadialDistortion,
) -> f32 {
    let wf = w as f32 - 1.0;
    let hf = h as f32 - 1.0;
    let inside = |z: f32| -> bool {
        let n = (FILL_EDGE_SAMPLES - 1) as f32;
        for i in 0..FILL_EDGE_SAMPLES {
            let t = i as f32 / n;
            for (x, y) in [(wf * t, 0.0), (wf * t, hf), (0.0, hf * t), (wf, hf * t)] {
                let dvx = (x - cx) * z;
                let dvy = (y - cy) * z;
                let rn2 = (dvx * dvx + dvy * dvy) * inv_half2;
                let f = dist.factor(rn2);
                let fx = cx + dvx * f;
                let fy = cy + dvy * f;
                if fx < 0.0 || fy < 0.0 || fx > wf || fy > hf {
                    return false;
                }
            }
        }
        true
    };
    if inside(1.0) {
        return 1.0;
    }
    let (mut lo, mut hi) = (0.4_f32, 1.0_f32);
    if !inside(lo) {
        return 1.0; // pathological coefficients: don't zoom into garbage
    }
    for _ in 0..24 {
        let mid = 0.5 * (lo + hi);
        if inside(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

/// Apply resolved-profile distortion + anti-TCA (lensfun applicative coeffs,
/// already in the half-diagonal normalisation), with an explicit crop-to-fill
/// choice. Centred on the frame (lensfun's optical axis = centre; the profile
/// carries no manual centre offset). Runs the same remap machinery as
/// [`apply`] but driven by pre-resolved coeffs (no manual-slider mapping).
/// Bit-exact no-op when both are `None` / identity.
pub fn apply_resolved_with_auto_scale(
    image: &mut LinearImage,
    distortion: Option<RadialDistortion>,
    lateral_ca: Option<LateralCa>,
    auto_scale: bool,
) {
    let Some((cx, cy, half, distortion, lateral_ca)) = resolved_remap_terms(
        image.width as usize,
        image.height as usize,
        distortion,
        lateral_ca,
    ) else {
        return;
    };
    remap_distortion_ca(image, cx, cy, half, distortion, lateral_ca, auto_scale);
}

/// The resolved-profile remap terms (frame-centred, identity coeffs filtered)
/// shared by [`apply_resolved_with_auto_scale`] and its GPU port, or `None` when nothing
/// remaps.
pub(crate) fn resolved_remap_terms(
    w: usize,
    h: usize,
    distortion: Option<RadialDistortion>,
    lateral_ca: Option<LateralCa>,
) -> Option<(f32, f32, f32, RadialDistortion, LateralCa)> {
    let distortion = distortion.filter(|d| !d.is_near_identity());
    let lateral_ca = lateral_ca.filter(|c| !c.is_near_identity());
    if distortion.is_none() && lateral_ca.is_none() {
        return None; // nothing to remap
    }
    if w < 4 || h < 4 {
        return None;
    }
    let cx = (w as f32 - 1.0) * 0.5;
    let cy = (h as f32 - 1.0) * 0.5;
    let half = (cx * cx + cy * cy).sqrt().max(1.0);
    let distortion = distortion.unwrap_or(RadialDistortion::Poly3 { k1: 0.0 });
    let lateral_ca = lateral_ca.unwrap_or(LateralCa::Linear { kr: 1.0, kb: 1.0 });
    Some((cx, cy, half, distortion, lateral_ca))
}

/// Apply a resolved LensProfile to `image`, modulated by the per-edit toggle +
/// 0..100 scales in `lc`. Order is **lensfun's**: de-vignette (radial gain,
/// before any remap) → undistort → anti-TCA. The coeffs in `profile` are
/// unscaled (per-image, resolved upstream in `redlnx-engine`); the three
/// scales (`distortion_amount` / `vignetting_amount` / `profile_ca_scale`, each
/// 0..100, 100 = full) lerp each correction toward identity here at develop
/// time, never pre-baked, so the cached `PreviewBase` doesn't freeze the
/// sliders. No-op when `enable_profile_corrections` is off, nothing matched, or
/// all scales are zero. The manual Lens-panel sliders compose on top of this.
pub fn apply_profile(
    image: &mut LinearImage,
    profile: &ResolvedLensCorrection,
    lc: &LensCorrections,
) {
    if !lc.enable_profile_corrections {
        return;
    }
    // De-vignette before the remap: lensfun order.
    if let Some(spline) = profile.embedded.and_then(|embedded| embedded.vignetting) {
        apply_devignetting_spline(
            image,
            &spline.scaled((lc.vignetting_amount / 100.0).clamp(0.0, 1.5)),
        );
    } else if let Some(vig) = profile.vignetting {
        let s = (lc.vignetting_amount / 100.0).clamp(0.0, 1.5);
        apply_devignetting_pa(image, &vig.scaled(s));
    }
    // Undistort + anti-TCA (one resample pass).
    let (distortion, lateral_ca) = profile.remap_models(lc);
    apply_resolved_with_auto_scale(image, distortion, lateral_ca, lc.auto_scale);
}

/// The host counterpart of `gpu::spatial::ops::lens::apply_input_resident`:
/// the profile row then the manual row, on an analysis copy of the frame.
pub fn apply_input(
    image: &mut LinearImage,
    profile: Option<&ResolvedLensCorrection>,
    lc: &LensCorrections,
) {
    if let Some(profile) = profile {
        apply_profile(image, profile, lc);
    }
    apply(image, &lc.manual, &lc.chromatic_aberration);
}

/// Every lens row in the chain's order, on an analysis copy of the frame:
/// [`apply_input`] with the manual vignette, for a reader its gain moves.
pub fn apply_rows(
    image: &mut LinearImage,
    profile: Option<&ResolvedLensCorrection>,
    lc: &LensCorrections,
) {
    if let Some(profile) = profile {
        apply_profile(image, profile, lc);
    }
    crate::operators::lens::apply(image, &lc.manual);
    apply(image, &lc.manual, &lc.chromatic_aberration);
}

pub fn apply_devignetting_spline(image: &mut LinearImage, curve: &LensSpline) {
    let (w, h) = (image.width as usize, image.height as usize);
    if w < 2 || h < 2 {
        return;
    }
    let cx = (w as f32 - 1.0) * 0.5;
    let cy = (h as f32 - 1.0) * 0.5;
    let inv_half = 1.0 / (cx * cx + cy * cy).sqrt().max(1.0);
    image
        .pixels
        .par_iter_mut()
        .enumerate()
        .for_each(|(i, pixel)| {
            let gain = curve.at(((i % w) as f32 - cx).hypot((i / w) as f32 - cy) * inv_half);
            for channel in pixel.iter_mut() {
                *channel *= gain;
            }
        });
}

/// Corrective de-vignetting pass (lensfun PA model). Per-pixel radial gain
/// (`pixel *= 1/(1 + k1·r² + k2·r⁴ + k3·r⁶)`), no resample, centred on the
/// frame (lensfun's PA vignetting is anchored to the optical axis = centre).
/// Bit-exact no-op for the identity coefficients. Called by
/// [`apply_profile`] when the profile has no embedded vignetting spline.
pub fn apply_devignetting_pa(image: &mut LinearImage, vig: &VignettingPa) {
    if *vig == VignettingPa::IDENTITY {
        return; // identity no-op fast path
    }
    let w = image.width as usize;
    let h = image.height as usize;
    if w < 2 || h < 2 {
        return;
    }
    let cx = (w as f32 - 1.0) * 0.5;
    let cy = (h as f32 - 1.0) * 0.5;
    let inv_half2 = 1.0 / (cx * cx + cy * cy).max(1.0);
    let pixels_w = w;
    image.pixels.par_iter_mut().enumerate().for_each(|(i, px)| {
        let x = (i % pixels_w) as f32;
        let y = (i / pixels_w) as f32;
        let dvx = x - cx;
        let dvy = y - cy;
        let rn2 = (dvx * dvx + dvy * dvy) * inv_half2;
        let g = vig.gain(rn2);
        for v in px.iter_mut() {
            *v *= g;
        }
    });
}
