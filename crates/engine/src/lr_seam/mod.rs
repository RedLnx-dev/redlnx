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

//! Translation seam: the only place where imported crs: lever values become
//! the values that make RedLnx operators reproduce the measured response of
//! those levers.
//!
//! The translation is a view for the renderer, never persisted: the parsed
//! [`DevelopSettings`] stays the persisted truth in crs grammar, and the
//! writer never sees the translated copy, so parse→write round-trips. The
//! input is never mutated; a new copy is returned.
//!
//! Behind the [`SeamVersion`] toggle, which every caller leaves off unless
//! asked (`lr_seam_v1`): the develop preview, exports and the pipeline's
//! NativeExport arm then translate at the render boundary, and the
//! plan/provenance stamp reads [`TRANSLATION_SEAM_VERSION_V1`] only when v1
//! is active.

pub mod curves;

use redlnx_common::{DevelopSettings, ProcessVersion};

/// Seam version of adjustments with no translation applied (v0 identity).
/// Re-exported by `batch_plan`.
pub const TRANSLATION_SEAM_VERSION: &str = "lr-native-v0";

/// Provenance tag for the calibrated v1 seam, the seam version a plan and
/// the writes on a develop's record carry only when v1 is active.
pub const TRANSLATION_SEAM_VERSION_V1: &str = "lr-native-v1";

/// Which seam translates an import for the render (spec §4.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SeamVersion {
    /// No translation: the render sees the parsed `crs:` values as-is.
    V0Identity,
    /// The measured v1 transfer curves (golden table in [`curves`]).
    #[default]
    V1Calibrated,
}

impl SeamVersion {
    /// Map the plain `bool` toggle carried by config/IPC layers that must
    /// stay engine-free (`PipelineConfig::lr_seam_v1`, the develop snapshot).
    pub fn from_v1_toggle(v1: bool) -> Self {
        if v1 {
            Self::V1Calibrated
        } else {
            Self::V0Identity
        }
    }

    /// The provenance tag for this seam version.
    pub fn provenance_tag(self) -> &'static str {
        match self {
            Self::V0Identity => TRANSLATION_SEAM_VERSION,
            Self::V1Calibrated => TRANSLATION_SEAM_VERSION_V1,
        }
    }
}

/// Honesty class of a lever's translation, straight from the golden table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeamClass {
    /// (a): fitted curve, median relative residual < 15%.
    Translated,
    /// (b): fitted curve applied, but declared approximate (residual ≥ 15%).
    DeclaredApproximate,
    /// (c): no translation — value passes through, flagged in the report.
    Passthrough,
}

impl SeamClass {
    fn from_code(code: u8) -> Self {
        match code {
            0 => Self::Translated,
            1 => Self::DeclaredApproximate,
            _ => Self::Passthrough,
        }
    }
}

/// Per-lever line of the [`SeamReport`].
#[derive(Debug, Clone, PartialEq)]
pub struct LeverReport {
    /// Lever name as in the golden table.
    pub lever: &'static str,
    /// Honesty class from the table.
    pub class: SeamClass,
    /// Input value (`crs:` grammar).
    pub input: f32,
    /// Output value handed to the render view (before integer rounding for
    /// the `i32` levers).
    pub output: f32,
    /// The curve was applied. `false` for class (c) passthrough and for the
    /// WB levers when the as-shot sentinel is preserved.
    pub applied: bool,
    /// The input left the fitted node domain (extrapolated) and/or the
    /// output was clamped to the lever's natural range.
    pub clamped: bool,
}

/// What the seam did to one adjustments struct: effective version, the
/// PV-guard abstention, and one line per v1 lever.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SeamReport {
    /// The version EFFECTIVELY applied ([`SeamVersion::V0Identity`] when the
    /// PV guard abstained).
    pub version: SeamVersion,
    /// Process version < 2012: the 2010/2003 levers mean something else, so
    /// the seam abstains (identity).
    pub abstained: bool,
    /// Per-lever class/flag/clamp lines (empty for v0 identity).
    pub levers: Vec<LeverReport>,
}

/// Translate a parsed develop state into the render view.
///
/// Returns a new copy plus the per-lever report. The copy is for the renderer
/// only: persisting it would break the crs round-trip.
pub fn translate_for_render(
    adj: &DevelopSettings,
    version: SeamVersion,
) -> (DevelopSettings, SeamReport) {
    match version {
        SeamVersion::V0Identity => (
            adj.clone(),
            SeamReport {
                version: SeamVersion::V0Identity,
                ..SeamReport::default()
            },
        ),
        SeamVersion::V1Calibrated => translate_v1(adj),
    }
}

/// Clamp `w` to the lever's natural range, flagging when it bites.
fn clamp_range(w: f32, lo: f32, hi: f32) -> (f32, bool) {
    if w < lo {
        (lo, true)
    } else if w > hi {
        (hi, true)
    } else {
        (w, false)
    }
}

/// Translate one `i32` lever on the [-100, 100] range through its golden
/// curve, accumulating its off-diagonal exposure term.
fn translate_i32_lever(
    lever: &'static str,
    input: i32,
    exposure_extra: &mut f32,
    levers: &mut Vec<LeverReport>,
) -> i32 {
    let eval = curves::eval(lever, input as f32).expect("every v1 lever has a golden row");
    let class = SeamClass::from_code(eval.class);
    if class == SeamClass::Passthrough {
        levers.push(LeverReport {
            lever,
            class,
            input: input as f32,
            output: input as f32,
            applied: false,
            clamped: false,
        });
        return input;
    }
    let (w, range_clamped) = clamp_range(eval.w, -100.0, 100.0);
    if eval.secondary_lever == "exposure" {
        *exposure_extra += eval.secondary_w;
    }
    levers.push(LeverReport {
        lever,
        class,
        input: input as f32,
        output: w,
        applied: true,
        clamped: range_clamped || eval.out_of_domain,
    });
    w.round() as i32
}

fn translate_v1(adj: &DevelopSettings) -> (DevelopSettings, SeamReport) {
    // Pre-2012 process versions: abstain (v0 identity + flag).
    if adj.calibration.process_version == ProcessVersion::V2010 {
        return (
            adj.clone(),
            SeamReport {
                version: SeamVersion::V0Identity,
                abstained: true,
                levers: Vec::new(),
            },
        );
    }

    let mut out = adj.clone();
    let mut levers = Vec::with_capacity(10);
    // Off-diagonal EV contributions of the tone levers, added to exposure below.
    let mut exposure_extra = 0.0f32;

    out.contrast = translate_i32_lever("contrast", adj.contrast, &mut exposure_extra, &mut levers);
    out.highlights = translate_i32_lever(
        "highlights",
        adj.highlights,
        &mut exposure_extra,
        &mut levers,
    );
    out.shadows = translate_i32_lever("shadows", adj.shadows, &mut exposure_extra, &mut levers);
    out.whites = translate_i32_lever("whites", adj.whites, &mut exposure_extra, &mut levers);
    out.blacks = translate_i32_lever("blacks", adj.blacks, &mut exposure_extra, &mut levers);
    out.vibrance = translate_i32_lever("vibrance", adj.vibrance, &mut exposure_extra, &mut levers);
    out.saturation = translate_i32_lever(
        "saturation",
        adj.saturation,
        &mut exposure_extra,
        &mut levers,
    );

    // Exposure: own curve plus the off-diagonal terms, clamped to the EV range.
    let eval = curves::eval("exposure", adj.exposure).expect("exposure has a golden row");
    let class = SeamClass::from_code(eval.class);
    if class == SeamClass::Passthrough {
        levers.push(LeverReport {
            lever: "exposure",
            class,
            input: adj.exposure,
            output: adj.exposure,
            applied: false,
            clamped: false,
        });
    } else {
        let (w, range_clamped) = clamp_range(eval.w + exposure_extra, -5.0, 5.0);
        out.exposure = w;
        levers.push(LeverReport {
            lever: "exposure",
            class,
            input: adj.exposure,
            output: w,
            applied: true,
            clamped: range_clamped || eval.out_of_domain,
        });
    }

    // `temperature <= 0` is the as-shot sentinel (no explicit Kelvin);
    // translating it would destroy it.
    if adj.temperature > 0 {
        let temp = curves::eval("temp", adj.temperature as f32).expect("temp has a golden row");
        let (w, range_clamped) = clamp_range(temp.w, 2000.0, 50000.0);
        out.temperature = w.round() as i32;
        levers.push(LeverReport {
            lever: "temp",
            class: SeamClass::from_code(temp.class),
            input: adj.temperature as f32,
            output: w,
            applied: true,
            clamped: range_clamped || temp.out_of_domain,
        });
        let tint = curves::eval("tint", adj.tint as f32).expect("tint has a golden row");
        let (w, range_clamped) = clamp_range(tint.w, -150.0, 150.0);
        out.tint = w.round() as i32;
        levers.push(LeverReport {
            lever: "tint",
            class: SeamClass::from_code(tint.class),
            input: adj.tint as f32,
            output: w,
            applied: true,
            clamped: range_clamped || tint.out_of_domain,
        });
    } else {
        for (lever, input) in [("temp", adj.temperature), ("tint", adj.tint)] {
            let class = SeamClass::from_code(
                curves::eval(lever, 0.0)
                    .expect("WB levers have golden rows")
                    .class,
            );
            levers.push(LeverReport {
                lever,
                class,
                input: input as f32,
                output: input as f32,
                applied: false,
                clamped: false,
            });
        }
    }

    (
        out,
        SeamReport {
            version: SeamVersion::V1Calibrated,
            abstained: false,
            levers,
        },
    )
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
