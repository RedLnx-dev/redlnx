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

//! Scene-aware, multi-signal white balance.
//!
//! 1. Estimate the illuminant by fusing pre-computed signals (camera CCT,
//!    McCamy, neutral patches, p-norm estimators, raw warmth/tint, scene prior).
//! 2. Write that neutral as the photo's Temperature/Tint (`Neutral` policy).

use redlnx_common::{ColorDistribution, DevelopSettings, ExifMetadata, ImageFeatures};

/// Fallback neutral (~D55) when no estimate is available.
pub const DAYLIGHT_NEUTRAL_CCT: i32 = 5500;

/// Tungsten-band warm-bias trim: the fused neutral measured systematically warm
/// under low-CCT interiors.
const TUNGSTEN_BAND_RAMP_LOW: f32 = 2900.0;
const TUNGSTEN_BAND_FULL_LOW: f32 = 3000.0;
const TUNGSTEN_BAND_FULL_HIGH: f32 = 3500.0;
const TUNGSTEN_BAND_RAMP_HIGH: f32 = 3600.0;
const TUNGSTEN_WARM_BIAS_K: f32 = 100.0;
const TUNGSTEN_WARM_BIAS_MAX_K: f32 = 120.0;

/// Weight for the conservative tungsten-band warm-bias correction.
pub fn tungsten_band_weight(cct: i32) -> f32 {
    let cct = cct as f32;
    if (TUNGSTEN_BAND_FULL_LOW..=TUNGSTEN_BAND_FULL_HIGH).contains(&cct) {
        1.0
    } else if cct > TUNGSTEN_BAND_RAMP_LOW && cct < TUNGSTEN_BAND_FULL_LOW {
        (cct - TUNGSTEN_BAND_RAMP_LOW) / (TUNGSTEN_BAND_FULL_LOW - TUNGSTEN_BAND_RAMP_LOW)
    } else if cct > TUNGSTEN_BAND_FULL_HIGH && cct < TUNGSTEN_BAND_RAMP_HIGH {
        (TUNGSTEN_BAND_RAMP_HIGH - cct) / (TUNGSTEN_BAND_RAMP_HIGH - TUNGSTEN_BAND_FULL_HIGH)
    } else {
        0.0
    }
}

/// Signed kelvin correction applied to a fused neutral CCT in the tungsten band.
pub fn tungsten_warm_bias_correction_k(cct: i32) -> i32 {
    let mag = (TUNGSTEN_WARM_BIAS_K * tungsten_band_weight(cct)).min(TUNGSTEN_WARM_BIAS_MAX_K);
    -(mag.round() as i32)
}

fn apply_tungsten_warm_bias(neutral: IlluminantEstimate) -> IlluminantEstimate {
    let correction = tungsten_warm_bias_correction_k(neutral.cct);
    IlluminantEstimate {
        cct: (neutral.cct + correction).clamp(2000, 15000),
        ..neutral
    }
}

/// Estimated illuminant for a single frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IlluminantEstimate {
    /// Correlated color temperature in Kelvin, clamped to `[2000, 15000]`.
    pub cct: i32,
    /// Tint in crs:Tint units `[-150, +150]` (negative = green).
    pub tint: i32,
    /// `[0.0, 1.0]` agreement across the fused signals.
    pub confidence: f32,
}

impl Default for IlluminantEstimate {
    fn default() -> Self {
        Self {
            cct: DAYLIGHT_NEUTRAL_CCT,
            tint: 0,
            confidence: 0.0,
        }
    }
}

// ───────────────────────── Fusion weights & gates ──────────────────────────
// Tuned together on the diagnostic set and locked by the unit tests. The
// ratios in the table are intentional: never
// recalibrate one constant alone.

/// Tuning constants whose ratios are intentional. Production always uses
/// [`FUSION_CONFIDENCE_TABLE`]; the diagnostic oracle scales one coupling at a time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FusionConfidenceTable {
    pub camera_cct_base_weight: f32,
    pub camera_attenuation: f32,
    pub mccamy_base_weight: f32,
    pub neutral_patch_cap_with_camera: f32,
    pub neutral_patch_cap_no_camera: f32,
    pub shades_base_weight: f32,
    pub gray_edge_base_weight: f32,
    pub scene_prior_weight_outdoor: f32,
    pub scene_prior_weight_indoor: f32,
    pub warmth_skin_attenuation: f32,
    pub warmth_veg_attenuation: f32,
    pub shades_outdoor_factor: f32,
    pub gray_edge_outdoor_factor: f32,
    pub camera_tint_base_weight: f32,
    pub raw_tint_scale: f32,
    pub shades_tint_base_weight: f32,
    pub gray_edge_tint_base_weight: f32,
    pub tint_skin_correction_scale: f32,
    pub tint_veg_correction_scale: f32,
    pub conf_neutral_patch_boost: f32,
    pub conf_camera_boost: f32,
}

pub const FUSION_CONFIDENCE_TABLE: FusionConfidenceTable = FusionConfidenceTable {
    camera_cct_base_weight: 3.0,
    camera_attenuation: 0.10,
    mccamy_base_weight: 0.45,
    neutral_patch_cap_with_camera: 0.18,
    neutral_patch_cap_no_camera: 0.75,
    shades_base_weight: 0.22,
    gray_edge_base_weight: 0.30,
    scene_prior_weight_outdoor: 0.25,
    scene_prior_weight_indoor: 0.15,
    warmth_skin_attenuation: 0.6,
    warmth_veg_attenuation: 0.7,
    shades_outdoor_factor: 0.88,
    gray_edge_outdoor_factor: 1.04,
    camera_tint_base_weight: 2.5,
    raw_tint_scale: 1.4,
    shades_tint_base_weight: 0.22,
    gray_edge_tint_base_weight: 0.30,
    tint_skin_correction_scale: 8.0,
    tint_veg_correction_scale: 12.0,
    conf_neutral_patch_boost: 0.40,
    conf_camera_boost: 0.55,
};

impl FusionConfidenceTable {
    /// Scale every member of one named coupling. Diagnostics only.
    pub fn scaled_coupling(mut self, name: &str, factor: f32) -> Option<Self> {
        match name {
            // Camera CCT weight and non-camera attenuation define the
            // physical-signal dominance ratio.
            "camera_dominance" => {
                self.camera_cct_base_weight *= factor;
                self.camera_attenuation *= factor;
            }
            // McCamy > Gray Edge > Shades is the tuned non-camera CCT ordering.
            "pnorm_cct_hierarchy" => {
                self.mccamy_base_weight *= factor;
                self.shades_base_weight *= factor;
                self.gray_edge_base_weight *= factor;
            }
            // Camera-present and camera-absent caps are two regimes of one
            // patch signal.
            "neutral_patch_caps" => {
                self.neutral_patch_cap_with_camera *= factor;
                self.neutral_patch_cap_no_camera *= factor;
            }
            // Outdoor classification gets a stronger prior than indoor/concert.
            "scene_prior_balance" => {
                self.scene_prior_weight_outdoor *= factor;
                self.scene_prior_weight_indoor *= factor;
            }
            // Skin and vegetation jointly suppress biased raw warmth.
            "warmth_attenuation" => {
                self.warmth_skin_attenuation *= factor;
                self.warmth_veg_attenuation *= factor;
            }
            // Shades trim and Gray Edge boost transfer trust on natural scenes.
            "outdoor_pnorm_balance" => {
                self.shades_outdoor_factor *= factor;
                self.gray_edge_outdoor_factor *= factor;
            }
            // Camera CCT and tint weights implement the same dominance design.
            "camera_axis_balance" => {
                self.camera_cct_base_weight *= factor;
                self.camera_tint_base_weight *= factor;
            }
            // Raw tint scale and skin/vegetation corrections form one
            // preview-bias model.
            "raw_tint_bias" => {
                self.raw_tint_scale *= factor;
                self.tint_skin_correction_scale *= factor;
                self.tint_veg_correction_scale *= factor;
            }
            // Shades and Gray Edge keep matching weights on CCT and tint axes.
            "pnorm_axis_mirror" => {
                self.shades_base_weight *= factor;
                self.gray_edge_base_weight *= factor;
                self.shades_tint_base_weight *= factor;
                self.gray_edge_tint_base_weight *= factor;
            }
            // Camera and neutral-patch boosts set the high-confidence hierarchy.
            "confidence_camera_patch" => {
                self.conf_neutral_patch_boost *= factor;
                self.conf_camera_boost *= factor;
            }
            _ => return None,
        }
        Some(self)
    }
}

/// Raw R-B warmth signal base weight (weakest CCT signal, always present).
const WARMTH_BASE_WEIGHT: f32 = 0.15;
/// Kelvin per raw-warmth unit; maps the ±100 warmth range to ±2500K around
/// `DAYLIGHT_NEUTRAL_CCT`.
const WARMTH_TO_KELVIN: f32 = 25.0;
/// Fixed pull toward 5500K when EXIF alone indicates outdoor daylight.
const DAYLIGHT_EXIF_WEIGHT: f32 = 0.20;

/// Per-signal vegetation gate strengths (gate = 1 − dominance × strength).
/// Tuned relative to each other: neutral patches are the most foliage-robust
/// (0.25), the raw warmth/cast readings the least (0.7 / 0.8).
const MCCAMY_VEG_GATE: f32 = 0.6;
const NEUTRAL_PATCH_VEG_GATE: f32 = 0.25;
const SHADES_VEG_GATE: f32 = 0.5;
const GRAY_EDGE_VEG_GATE: f32 = 0.45;
/// Cast-strength foliage discount: a large "cast" on green frames is the
/// foliage itself, not the illuminant.
const CAST_VEG_GATE: f32 = 0.8;
/// Lab cast magnitude mapped to cast_strength 1.0 at this full scale.
const CAST_MAGNITUDE_FULL_SCALE: f32 = 30.0;

const RAW_TINT_BASE_WEIGHT: f32 = 0.55;
const NEUTRAL_PATCH_TINT_BASE_WEIGHT: f32 = 0.60;
/// Confidence terms not participating in a documented coupling.
const CONF_DIVERGENCE_WEIGHT: f32 = 0.6;
const CONF_NO_MCCAMY_DIVERGENCE: f32 = 0.7;
const CONF_DIVERGENCE_FULL_SCALE_K: f32 = 4000.0;
const CONF_CAST_BOOST: f32 = 0.2;
const CONF_DAYLIGHT_BOOST: f32 = 0.15;
const CONF_SHADES_BOOST: f32 = 0.08;
const CONF_GRAY_EDGE_BOOST: f32 = 0.06;
const CONF_BASE: f32 = 0.1;

/// Stable signal names, shared between the CCT and tint fusions (a tint
/// signal reuses the name of the CCT signal it derives from).
pub const SIG_CAMERA: &str = "camera";
pub const SIG_MCCAMY: &str = "mccamy";
pub const SIG_NEUTRAL_PATCH: &str = "neutral_patch";
pub const SIG_SHADES_OF_GRAY: &str = "shades_of_gray";
pub const SIG_GRAY_EDGE: &str = "gray_edge";
pub const SIG_WARMTH: &str = "warmth";
pub const SIG_SCENE_PRIOR: &str = "scene_prior";
pub const SIG_DAYLIGHT_EXIF: &str = "daylight_exif";
pub const SIG_RAW_TINT: &str = "raw_tint";

/// One named multiplicative gate on a signal's base weight (camera, skin or
/// foliage attenuation, per-scene rebalance).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SignalGate {
    pub name: &'static str,
    pub factor: f32,
}

/// A single illuminant estimator's contribution to a weighted-mean fusion.
///
/// `estimate` is Kelvin in the CCT fusion, crs:Tint units in the tint fusion.
/// An absent estimator stays in the slice with `base_weight == 0.0` so the f32
/// summation order, and the exact result, stays fixed.
#[derive(Debug, Clone, PartialEq)]
pub struct IlluminantSignal {
    pub name: &'static str,
    pub estimate: f32,
    pub base_weight: f32,
    pub gates: Vec<SignalGate>,
}

impl IlluminantSignal {
    fn absent(name: &'static str) -> Self {
        Self {
            name,
            estimate: 0.0,
            base_weight: 0.0,
            gates: Vec::new(),
        }
    }

    /// Base weight folded through the gates in declaration order. The order is
    /// part of the contract: reordering changes the f32 result.
    pub fn weight(&self) -> f32 {
        self.gates
            .iter()
            .fold(self.base_weight, |w, g| w * g.factor)
    }
}

/// Weighted mean of the estimates, accumulated in slice order (oracle-locked:
/// do not reorder). `None` when no signal carries weight.
pub fn fuse(signals: &[IlluminantSignal]) -> Option<f32> {
    let mut total_weight = 0.0_f32;
    let mut weighted = 0.0_f32;
    for signal in signals {
        let w = signal.weight();
        total_weight += w;
        if w > 0.0 {
            weighted += signal.estimate * w;
        }
    }
    if total_weight > 0.0 {
        Some(weighted / total_weight)
    } else {
        None
    }
}

fn weight_of(signals: &[IlluminantSignal], name: &str) -> f32 {
    signals
        .iter()
        .find(|s| s.name == name)
        .map(|s| s.weight())
        .unwrap_or(0.0)
}

/// Cross-signal gate values shared by the CCT fusion, the tint fusion and the
/// confidence model. Computed once per frame.
struct FusionGates {
    /// Table `camera_attenuation` when the camera signal is present, else 1.0:
    /// demotes every other estimator to tiebreaker.
    camera_attenuation: f32,
    /// Skin discount on raw R-B warmth / preview tint (skin biases R-B, not the
    /// illuminant).
    skin_attenuation: f32,
    /// Foliage discount on the raw R-B warmth / preview tint.
    veg_attenuation: f32,
    /// Outdoor-natural rebalance of the two p-norm estimators (coupled pair).
    shades_scene_factor: f32,
    gray_edge_scene_factor: f32,
    vegetation_dominance: f32,
}

impl FusionGates {
    fn new(
        cd: &ColorDistribution,
        vegetation_dominance: f32,
        outdoor_natural_profile: bool,
        camera_present: bool,
        table: FusionConfidenceTable,
    ) -> Self {
        Self {
            camera_attenuation: if camera_present {
                table.camera_attenuation
            } else {
                1.0
            },
            skin_attenuation: (1.0 - cd.skin_tone_score * table.warmth_skin_attenuation)
                .clamp(0.4, 1.0),
            veg_attenuation: (1.0 - vegetation_dominance * table.warmth_veg_attenuation)
                .clamp(0.3, 1.0),
            shades_scene_factor: if outdoor_natural_profile {
                table.shades_outdoor_factor
            } else {
                1.0
            },
            gray_edge_scene_factor: if outdoor_natural_profile {
                table.gray_edge_outdoor_factor
            } else {
                1.0
            },
            vegetation_dominance,
        }
    }
}

/// Map raw R-B warmth (-100..+100) to a CCT around daylight; positive warmth
/// gives lower kelvin. Diagnostics call this, never re-derive it.
pub fn warmth_to_cct(warmth: f32) -> i32 {
    DAYLIGHT_NEUTRAL_CCT - (warmth * WARMTH_TO_KELVIN).round() as i32
}

/// Signal 0: camera CCT from `wb_coeffs · cam_to_xyz`, the most reliable
/// estimate. When present, `camera_attenuation` demotes the others to tiebreakers.
fn camera_cct_signal(cd: &ColorDistribution, table: FusionConfidenceTable) -> IlluminantSignal {
    if cd.camera_neutral_cct > 0 {
        IlluminantSignal {
            name: SIG_CAMERA,
            estimate: cd.camera_neutral_cct as f32,
            base_weight: table.camera_cct_base_weight,
            gates: vec![SignalGate {
                name: "camera_confidence",
                factor: cd.camera_neutral_confidence.clamp(0.0, 1.0),
            }],
        }
    } else {
        IlluminantSignal::absent(SIG_CAMERA)
    }
}

/// The eight CCT signals in fusion order (camera, McCamy, neutral patch,
/// shades-of-gray, gray edge, warmth, scene prior, daylight EXIF). The order
/// fixes the f32 summation in `fuse` and must not change.
fn cct_signals(
    cd: &ColorDistribution,
    camera: IlluminantSignal,
    gates: &FusionGates,
    scene_prior_cct: Option<i32>,
    outdoor_daylight: bool,
    table: FusionConfidenceTable,
) -> Vec<IlluminantSignal> {
    let camera_present = camera.weight() > 0.0;
    let mut signals = Vec::with_capacity(8);
    signals.push(camera);

    // Signal 1: McCamy CCT (0 = not computed). On a post-AWB preview it is a
    // tiebreaker at best, misleading under mixed light.
    let mean_cct = if cd.raw_linear_cct > 0 {
        cd.raw_linear_cct
    } else {
        cd.estimated_cct
    };
    signals.push(if mean_cct > 0 {
        IlluminantSignal {
            name: SIG_MCCAMY,
            estimate: mean_cct as f32,
            base_weight: table.mccamy_base_weight,
            gates: vec![
                SignalGate {
                    name: "vegetation",
                    factor: 1.0 - gates.vegetation_dominance * MCCAMY_VEG_GATE,
                },
                SignalGate {
                    name: "camera_attenuation",
                    factor: gates.camera_attenuation,
                },
            ],
        }
    } else {
        IlluminantSignal::absent(SIG_MCCAMY)
    });

    // Signal 1b: near-neutral patches (bright, low-chroma, unclipped). With the
    // camera present it takes the camera-present cap instead of
    // camera_attenuation: patches misfire on textured scenes (foliage, fabric,
    // walls) yet measured worth ~2× the other attenuated signals.
    signals.push(if cd.neutral_patch_cct > 0 {
        let cap = if camera_present {
            table.neutral_patch_cap_with_camera
        } else {
            table.neutral_patch_cap_no_camera
        };
        IlluminantSignal {
            name: SIG_NEUTRAL_PATCH,
            estimate: cd.neutral_patch_cct as f32,
            base_weight: cap,
            gates: vec![
                SignalGate {
                    name: "patch_confidence",
                    factor: cd.neutral_patch_confidence.clamp(0.0, 1.0),
                },
                SignalGate {
                    name: "vegetation",
                    factor: 1.0 - gates.vegetation_dominance * NEUTRAL_PATCH_VEG_GATE,
                },
            ],
        }
    } else {
        IlluminantSignal::absent(SIG_NEUTRAL_PATCH)
    });

    // Signal 1c: Shades-of-Gray (p=6), between Gray World and White Patch;
    // weighted below the patch signal.
    signals.push(if cd.shades_of_gray_cct > 0 {
        IlluminantSignal {
            name: SIG_SHADES_OF_GRAY,
            estimate: cd.shades_of_gray_cct as f32,
            base_weight: table.shades_base_weight,
            gates: vec![
                SignalGate {
                    name: "outdoor_scene_factor",
                    factor: gates.shades_scene_factor,
                },
                SignalGate {
                    name: "confidence",
                    factor: cd.shades_of_gray_confidence.clamp(0.0, 1.0),
                },
                SignalGate {
                    name: "vegetation",
                    factor: 1.0 - gates.vegetation_dominance * SHADES_VEG_GATE,
                },
                SignalGate {
                    name: "camera_attenuation",
                    factor: gates.camera_attenuation,
                },
            ],
        }
    } else {
        IlluminantSignal::absent(SIG_SHADES_OF_GRAY)
    });

    // Signal 1d: Gray Edge, the p-norm on derivatives; helps textured scenes
    // without a neutral patch.
    signals.push(if cd.gray_edge_cct > 0 {
        IlluminantSignal {
            name: SIG_GRAY_EDGE,
            estimate: cd.gray_edge_cct as f32,
            base_weight: table.gray_edge_base_weight,
            gates: vec![
                SignalGate {
                    name: "outdoor_scene_factor",
                    factor: gates.gray_edge_scene_factor,
                },
                SignalGate {
                    name: "confidence",
                    factor: cd.gray_edge_confidence.clamp(0.0, 1.0),
                },
                SignalGate {
                    name: "vegetation",
                    factor: 1.0 - gates.vegetation_dominance * GRAY_EDGE_VEG_GATE,
                },
                SignalGate {
                    name: "camera_attenuation",
                    factor: gates.camera_attenuation,
                },
            ],
        }
    } else {
        IlluminantSignal::absent(SIG_GRAY_EDGE)
    });

    // Signal 2: raw R-B warmth, always present. Skin and vegetation bias R-B,
    // so both attenuate it by their dominance.
    signals.push(IlluminantSignal {
        name: SIG_WARMTH,
        estimate: warmth_to_cct(cd.warmth) as f32,
        base_weight: WARMTH_BASE_WEIGHT,
        gates: vec![
            SignalGate {
                name: "skin_attenuation",
                factor: gates.skin_attenuation,
            },
            SignalGate {
                name: "veg_attenuation",
                factor: gates.veg_attenuation,
            },
            SignalGate {
                name: "camera_attenuation",
                factor: gates.camera_attenuation,
            },
        ],
    });

    // Signal 4: scene-classifier prior (None when EXIF contradicts it, see
    // `scene_type_prior_cct`).
    signals.push(match scene_prior_cct {
        Some(prior) => IlluminantSignal {
            name: SIG_SCENE_PRIOR,
            estimate: prior as f32,
            base_weight: if outdoor_daylight {
                table.scene_prior_weight_outdoor
            } else {
                table.scene_prior_weight_indoor
            },
            gates: vec![SignalGate {
                name: "camera_attenuation",
                factor: gates.camera_attenuation,
            }],
        },
        None => IlluminantSignal::absent(SIG_SCENE_PRIOR),
    });

    // Outdoor-daylight EXIF: fixed pull toward 5500K, independent of the classifier.
    signals.push(if outdoor_daylight {
        IlluminantSignal {
            name: SIG_DAYLIGHT_EXIF,
            estimate: DAYLIGHT_NEUTRAL_CCT as f32,
            base_weight: DAYLIGHT_EXIF_WEIGHT,
            gates: vec![SignalGate {
                name: "camera_attenuation",
                factor: gates.camera_attenuation,
            }],
        }
    } else {
        IlluminantSignal::absent(SIG_DAYLIGHT_EXIF)
    });

    signals
}

/// The five tint signals in fusion order (raw preview tint, camera, neutral
/// patch, shades-of-gray, gray edge), in crs:Tint units. The camera tint
/// (Planckian-locus distance) dominates like the camera CCT; the rest take
/// `camera_attenuation` so averaging cannot dilute it (fluorescent +60 → 0).
/// A tint signal is present iff its CCT counterpart carried weight.
fn tint_signals(
    cd: &ColorDistribution,
    gates: &FusionGates,
    cct_signals: &[IlluminantSignal],
    table: FusionConfidenceTable,
) -> Vec<IlluminantSignal> {
    let mut signals = Vec::with_capacity(5);
    let normalized_tint = cd.wb_estimator_version == 1;

    signals.push(IlluminantSignal {
        name: SIG_RAW_TINT,
        estimate: cd.tint * table.raw_tint_scale,
        base_weight: RAW_TINT_BASE_WEIGHT,
        gates: vec![
            SignalGate {
                name: "skin_attenuation",
                factor: gates.skin_attenuation,
            },
            SignalGate {
                name: "veg_attenuation",
                factor: gates.veg_attenuation,
            },
            SignalGate {
                name: "camera_attenuation",
                factor: gates.camera_attenuation,
            },
        ],
    });

    signals.push(if weight_of(cct_signals, SIG_CAMERA) > 0.0 {
        IlluminantSignal {
            name: SIG_CAMERA,
            estimate: cd.camera_neutral_tint,
            base_weight: table.camera_tint_base_weight,
            gates: vec![SignalGate {
                name: "camera_confidence",
                factor: cd.camera_neutral_confidence.clamp(0.0, 1.0),
            }],
        }
    } else {
        IlluminantSignal::absent(SIG_CAMERA)
    });

    signals.push(
        if normalized_tint && weight_of(cct_signals, SIG_NEUTRAL_PATCH) > 0.0 {
            IlluminantSignal {
                name: SIG_NEUTRAL_PATCH,
                estimate: cd.neutral_patch_tint,
                base_weight: NEUTRAL_PATCH_TINT_BASE_WEIGHT,
                gates: vec![
                    SignalGate {
                        name: "patch_confidence",
                        factor: cd.neutral_patch_confidence.clamp(0.0, 1.0),
                    },
                    SignalGate {
                        name: "camera_attenuation",
                        factor: gates.camera_attenuation,
                    },
                ],
            }
        } else {
            IlluminantSignal::absent(SIG_NEUTRAL_PATCH)
        },
    );

    signals.push(
        if normalized_tint && weight_of(cct_signals, SIG_SHADES_OF_GRAY) > 0.0 {
            IlluminantSignal {
                name: SIG_SHADES_OF_GRAY,
                estimate: cd.shades_of_gray_tint,
                base_weight: table.shades_tint_base_weight,
                gates: vec![
                    SignalGate {
                        name: "outdoor_scene_factor",
                        factor: gates.shades_scene_factor,
                    },
                    SignalGate {
                        name: "confidence",
                        factor: cd.shades_of_gray_confidence.clamp(0.0, 1.0),
                    },
                    SignalGate {
                        name: "camera_attenuation",
                        factor: gates.camera_attenuation,
                    },
                ],
            }
        } else {
            IlluminantSignal::absent(SIG_SHADES_OF_GRAY)
        },
    );

    signals.push(
        if normalized_tint && weight_of(cct_signals, SIG_GRAY_EDGE) > 0.0 {
            IlluminantSignal {
                name: SIG_GRAY_EDGE,
                estimate: cd.gray_edge_tint,
                base_weight: table.gray_edge_tint_base_weight,
                gates: vec![
                    SignalGate {
                        name: "outdoor_scene_factor",
                        factor: gates.gray_edge_scene_factor,
                    },
                    SignalGate {
                        name: "confidence",
                        factor: cd.gray_edge_confidence.clamp(0.0, 1.0),
                    },
                    SignalGate {
                        name: "camera_attenuation",
                        factor: gates.camera_attenuation,
                    },
                ],
            }
        } else {
            IlluminantSignal::absent(SIG_GRAY_EDGE)
        },
    );

    signals
}

/// Fuse the tint signals and apply the skin/foliage green-bias corrections.
fn fuse_tint(
    cd: &ColorDistribution,
    gates: &FusionGates,
    cct_signals: &[IlluminantSignal],
    table: FusionConfidenceTable,
) -> i32 {
    // Undo the bias the preview tint picks up on skin or foliage; fades with
    // camera_attenuation because the camera tint lacks that bias.
    let tint_skin_correction =
        (cd.skin_tone_score * table.tint_skin_correction_scale * gates.camera_attenuation).round()
            as i32;
    let tint_veg_correction =
        (gates.vegetation_dominance * table.tint_veg_correction_scale * gates.camera_attenuation)
            .round() as i32;

    let signals = tint_signals(cd, gates, cct_signals, table);
    let fused = match fuse(&signals) {
        Some(mean) => mean.round() as i32,
        // Unreachable: the raw tint signal always carries weight.
        None => (cd.tint * table.raw_tint_scale).round() as i32,
    };
    (fused - tint_skin_correction - tint_veg_correction).clamp(-150, 150)
}

/// Fusion confidence: agreement between McCamy and the raw warmth mapping,
/// plus additive boosts from each physical signal's own confidence.
fn fusion_confidence(
    cd: &ColorDistribution,
    gates: &FusionGates,
    outdoor_daylight: bool,
    table: FusionConfidenceTable,
) -> f32 {
    let mean_cct = if cd.raw_linear_cct > 0 {
        cd.raw_linear_cct
    } else {
        cd.estimated_cct
    };
    let divergence = if mean_cct > 0 {
        let mccamy_cct = mean_cct as i32;
        ((mccamy_cct - warmth_to_cct(cd.warmth)).abs() as f32 / CONF_DIVERGENCE_FULL_SCALE_K)
            .clamp(0.0, 1.0)
    } else {
        CONF_NO_MCCAMY_DIVERGENCE
    };
    // A large Lab cast means a single dominant illuminant — unless the frame
    // is foliage-dominated, in which case the "cast" is the vegetation itself.
    let cast_strength = (cd.color_cast_magnitude / CAST_MAGNITUDE_FULL_SCALE).clamp(0.0, 1.0)
        * (1.0 - gates.vegetation_dominance * CAST_VEG_GATE);
    let cast_boost = cast_strength * CONF_CAST_BOOST;
    let daylight_boost = if outdoor_daylight {
        CONF_DAYLIGHT_BOOST
    } else {
        0.0
    };
    let neutral_patch_boost =
        cd.neutral_patch_confidence.clamp(0.0, 1.0) * table.conf_neutral_patch_boost;
    let shades_boost = cd.shades_of_gray_confidence.clamp(0.0, 1.0) * CONF_SHADES_BOOST;
    let gray_edge_boost = cd.gray_edge_confidence.clamp(0.0, 1.0) * CONF_GRAY_EDGE_BOOST;
    // Strongest booster: the camera's own neutral.
    let camera_boost = cd.camera_neutral_confidence.clamp(0.0, 1.0) * table.conf_camera_boost;
    ((1.0 - divergence) * CONF_DIVERGENCE_WEIGHT
        + cast_boost
        + daylight_boost
        + neutral_patch_boost
        + shades_boost
        + gray_edge_boost
        + camera_boost
        + CONF_BASE)
        .clamp(0.0, 1.0)
}

/// Estimate the illuminant from extracted features and an optional scene prior;
/// CCT and tint are fused separately over shared `FusionGates`.
pub fn estimate_scene_illuminant(
    features: &ImageFeatures,
    scene: Option<&str>,
) -> IlluminantEstimate {
    estimate_scene_illuminant_with_table(features, scene, FUSION_CONFIDENCE_TABLE)
}

/// Diagnostic entry point for sensitivity sweeps. Production callers use
/// [`estimate_scene_illuminant`], which always supplies the canonical table.
pub fn estimate_scene_illuminant_with_table(
    features: &ImageFeatures,
    scene: Option<&str>,
    table: FusionConfidenceTable,
) -> IlluminantEstimate {
    let cd = &features.color_distribution;

    // EXIF daylight overrides a Concert/Indoor label (low ISO, fast shutter is
    // outdoor; the tungsten prior would pull toward 3200K). A corroborated
    // outdoor scene also admits overcast daylight without relaxing the detector.
    let outdoor_daylight = is_outdoor_daylight(&features.exif)
        || (features.exif.flash != Some(true)
            && is_outdoor_natural_profile(scene, true)
            && cd.camera_neutral_confidence >= 0.8
            && (4500..=10000).contains(&cd.camera_neutral_cct));
    let scene_prior_cct = scene.and_then(|s| scene_type_prior_cct(s, outdoor_daylight));

    // Saturated green/yellow-green is foliage, not a green illuminant:
    // down-weight signals that would read it as cast.
    let vegetation = vegetation_dominance(cd);
    let outdoor_natural_profile = is_outdoor_natural_profile(scene, outdoor_daylight);

    let camera = camera_cct_signal(cd, table);
    let gates = FusionGates::new(
        cd,
        vegetation,
        outdoor_natural_profile,
        camera.weight() > 0.0,
        table,
    );
    let signals = cct_signals(cd, camera, &gates, scene_prior_cct, outdoor_daylight, table);

    let cct = fuse(&signals)
        .map(|mean| mean.round() as i32)
        .unwrap_or(DAYLIGHT_NEUTRAL_CCT)
        .clamp(2000, 15000);
    let tint = fuse_tint(cd, &gates, &signals, table);
    let confidence = fusion_confidence(cd, &gates, outdoor_daylight, table);

    IlluminantEstimate {
        cct,
        tint,
        confidence,
    }
}

/// Typical illuminant for a scene class, keyed by the wire-pinned `SceneLabel`
/// string. With outdoor-daylight EXIF the indoor/concert/night priors return
/// None so the fusion ignores the classifier.
pub fn scene_type_prior_cct(scene: &str, outdoor_daylight: bool) -> Option<i32> {
    match scene {
        "Landscape" | "Forest" | "Water" | "Architecture" | "Panorama" => Some(5800),
        "Portrait" | "Wedding" | "Ceremony" => Some(5200),
        "Indoor" | "Food" if outdoor_daylight => None,
        "Indoor" | "Food" => Some(3800),
        "Concert" | "Night" if outdoor_daylight => Some(5500),
        "Concert" | "Night" => Some(3200),
        "Sports" | "Wildlife" | "Street" | "Urban" => Some(5500),
        // Document / Underwater / Monochrome / HDR / Generic and any unknown
        // scene take neutral daylight.
        _ => Some(5500),
    }
}

fn is_outdoor_natural_profile(scene: Option<&str>, outdoor_daylight: bool) -> bool {
    if !outdoor_daylight {
        return false;
    }
    matches!(
        scene,
        Some(
            "Landscape"
                | "Forest"
                | "Water"
                | "Architecture"
                | "Panorama"
                | "Sports"
                | "Wildlife"
                | "Street"
                | "Urban"
        )
    )
}

/// Outdoor-daylight heuristic from EXIF: low ISO, fast shutter and non-extreme
/// aperture together.
pub fn is_outdoor_daylight(exif: &ExifMetadata) -> bool {
    let iso = exif.iso.unwrap_or(u32::MAX);
    let shutter = exif.shutter_speed.unwrap_or(f32::MAX);
    let aperture = exif.aperture.unwrap_or(0.0);
    iso <= 800 && shutter <= 1.0 / 100.0 && aperture >= 1.8
}

/// 0..1 share of the frame that is likely foliage: green-yellow hues
/// (80-150°) with non-trivial chroma, which rarely come from illuminant casts.
pub fn vegetation_dominance(cd: &redlnx_common::ColorDistribution) -> f32 {
    let hue = cd.dominant_hue;
    let in_green_band = (80.0..=150.0).contains(&hue);
    if !in_green_band {
        return 0.0;
    }
    // Distance from band center (115°) is 0 at center, 1 at edge.
    let band_center = 115.0;
    let band_radius = 35.0;
    let proximity = 1.0 - ((hue - band_center).abs() / band_radius).clamp(0.0, 1.0);
    let chroma_drive = (cd.avg_chroma / 30.0).clamp(0.0, 1.0);
    let saturation_drive = (cd.avg_saturation / 60.0).clamp(0.0, 1.0);
    (proximity * chroma_drive.max(saturation_drive)).clamp(0.0, 1.0)
}

/// The estimators emit crs:Temperature kelvin but tint as a `y` offset of 0.030
/// per 150 units off the locus, the scale they were tuned on. Convert it to
/// crs:Tint so the neutral renders the light it was tuned for.
fn crs_tint_reading(estimate: IlluminantEstimate) -> IlluminantEstimate {
    const LEGACY_TINT_Y_PER_UNIT: f32 = 0.030 / 150.0;
    let (x, y) = redlnx_render::color::cct_to_xy(estimate.cct as f32);
    let read = |tint: i32| {
        let y = y + tint as f32 * LEGACY_TINT_Y_PER_UNIT;
        redlnx_core::dng_temperature::xy_to_temperature_tint(f64::from(x), f64::from(y)).1
    };
    IlluminantEstimate {
        tint: (read(estimate.tint) - read(0)).round().clamp(-150.0, 150.0) as i32,
        ..estimate
    }
}

/// Write the scene-neutral Temperature/Tint of the estimated illuminant into
/// `adjustments`.
pub fn apply_neutral_white_balance(
    adjustments: &mut DevelopSettings,
    estimate: IlluminantEstimate,
) {
    let neutral = crs_tint_reading(apply_tungsten_warm_bias(estimate));
    adjustments.temperature = neutral.cct.clamp(2000, 50000);
    adjustments.tint = neutral.tint.clamp(-150, 150);
}

#[cfg(test)]
mod tests;
