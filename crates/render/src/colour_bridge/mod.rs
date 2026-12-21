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
// The bridge between the colour modes: a develop's colour carried into the
// controls of another mode, so the picture stays and the edit becomes
// editable there. It holds no conversion table: the colour rows run through
// their own CPU code on sample colours and a solver finds the target values
// whose picture is closest, moving only the controls the edit needs
// (`sparse`), so a change to any operator is followed with nothing to refit. The modes do not move the same colours alike (the
// Classic luminance shift reaches pale colours in full, the Perceptual and
// Colorist moves grow with chroma), so no one setting matches every photo:
// given the photo's own colours, the solve matches those first, with the
// fixed set counting less (`samples`); without them, the fixed set alone.
//
// Switching to a mode folds every set that mode does not show into the sets
// it shows, then clears them: Classic shows `hsl` and the Calibration,
// Perceptual `hsl_perceptual` and the Calibration, Colorist `colorist`. A
// target set that already has values is the solve's start, and the source
// folds into it: the whole picture is the goal, so the work in it stays. An
// effect the target has no control for stays active where it was and is named
// in the residual: Calibration's ShadowTint when going to Colorist. Exact by
// construction, with no solve: nothing to fold, and a Calibration matrix with
// nothing else into an untouched Colorist set (`exact`).
//
// The result is one develop, the source untouched, for the caller to record
// as one undoable step.

mod evaluate;
mod exact;
mod fit;
mod metric;
mod primaries;
mod residual;
mod samples;
mod sparse;
mod to_classic;
mod to_colorist;
mod to_perceptual;

use redlnx_common::{
    CameraCalibration, ColoristSettings, ColourMode, DevelopSettings, HSLAdjustments, HslPerceptual,
};

pub use residual::{Kept, Residual};
pub use samples::{Family, PHOTO_SAMPLES};

use fit::Goal;

use crate::operators::colour::{calibration, colorist, hsl, hsl_perceptual};

/// A develop carried into another colour mode.
#[derive(Clone, Debug)]
pub struct Conversion {
    /// The target mode's sets written, the folded sets cleared, `colour_mode`
    /// set.
    pub develop: DevelopSettings,
    pub residual: Residual,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BridgeError {
    /// The solve left a value or the picture non-finite; the develop must be
    /// kept as it is.
    NotFinite,
}

/// Which sets carry colour the target mode does not show.
struct Fold {
    hsl: bool,
    perceptual: bool,
    primaries: bool,
    colorist: bool,
}

impl Fold {
    fn of(develop: &DevelopSettings, target: ColourMode) -> Self {
        let hsl = !hsl::is_identity(&develop.hsl);
        let perceptual = !hsl_perceptual::is_identity(&develop.hsl_perceptual);
        let colorist = !colorist::is_identity(&develop.colorist);
        match target {
            ColourMode::Classic => Self {
                hsl: false,
                perceptual,
                primaries: false,
                colorist,
            },
            ColourMode::Perceptual => Self {
                hsl,
                perceptual: false,
                primaries: false,
                colorist,
            },
            ColourMode::Colorist => Self {
                hsl,
                perceptual,
                primaries: primaries::active(&develop.calibration),
                colorist: false,
            },
        }
    }

    fn any(&self) -> bool {
        self.hsl || self.perceptual || self.primaries || self.colorist
    }
}

/// Whether the sets `target` shows move a colour.
fn target_active(develop: &DevelopSettings, target: ColourMode) -> bool {
    match target {
        ColourMode::Classic => {
            !hsl::is_identity(&develop.hsl) || !calibration::is_identity(&develop.calibration)
        }
        ColourMode::Perceptual => {
            !hsl_perceptual::is_identity(&develop.hsl_perceptual)
                || !calibration::is_identity(&develop.calibration)
        }
        ColourMode::Colorist => !colorist::is_identity(&develop.colorist),
    }
}

/// Clears every set `target` does not show; Calibration's ShadowTint stays.
fn clear_foreign(develop: &mut DevelopSettings, target: ColourMode) {
    if target != ColourMode::Classic {
        develop.hsl = HSLAdjustments::default();
    }
    if target != ColourMode::Perceptual {
        develop.hsl_perceptual = HslPerceptual::default();
    }
    if target != ColourMode::Colorist {
        // Keep `skin`: it also guards Color Grading outside Colorist mode.
        develop.colorist = ColoristSettings {
            skin: develop.colorist.skin,
            ..ColoristSettings::default()
        };
    } else {
        primaries::write(&mut develop.calibration, &[0.0; primaries::COUNT]);
    }
}

fn shadow_tint_active(calibration: &CameraCalibration) -> bool {
    !calibration::is_identity(calibration)
}

/// Whether switching `develop` to `target` carries a colour edit into the
/// target's sets. When not, [`convert`] solves nothing and reads no photo
/// colour.
pub fn folds(develop: &DevelopSettings, target: ColourMode) -> bool {
    Fold::of(develop, target).any()
}

/// `develop` carried into `target`; see the module comment for the rules.
/// `photo` holds the frame's colours as the colour rows read them, before
/// Exposure, when the caller has them; without, the fixed set alone.
pub fn convert(
    develop: &DevelopSettings,
    target: ColourMode,
    photo: Option<&[[f32; 3]]>,
) -> Result<Conversion, BridgeError> {
    let own = photo
        .map(|colours| samples::photo(colours, develop.exposure.exp2()))
        .unwrap_or_default();
    let samples = if own.is_empty() {
        samples::all()
    } else {
        &own[..]
    };
    let source = evaluate::picture(develop, samples);
    let reference = metric::lab(&source);
    let fold = Fold::of(develop, target);
    let combined = fold.any() && target_active(develop, target);
    let mut out = develop.clone();
    out.colour_mode = target;
    clear_foreign(&mut out, target);
    let kept: Vec<Kept> = (target == ColourMode::Colorist && shadow_tint_active(&out.calibration))
        .then_some(Kept::ShadowTint)
        .into_iter()
        .collect();
    let mut exact = !fold.any();
    if !exact {
        let goal = Goal {
            samples,
            reference: &reference,
        };
        match target {
            ColourMode::Colorist => {
                // The matrix is exact on its own and the best start otherwise.
                if fold.primaries
                    && develop.colorist.is_default()
                    && let Some(settings) = exact::calibration_as_colorist(&develop.calibration)
                {
                    out.colorist = settings;
                    exact = !fold.hsl && !fold.perceptual && kept.is_empty();
                }
                if !exact {
                    let space = to_colorist::space(&out);
                    let bar = sparse::bar(&out, &space, &goal);
                    out = sparse::solve(&out, &space, &goal, bar);
                }
            }
            ColourMode::Classic | ColourMode::Perceptual => {
                let equalizer = if target == ColourMode::Classic {
                    to_classic::space(&out)
                } else {
                    to_perceptual::space(&out)
                };
                let bar = sparse::bar(&out, &equalizer, &goal);
                out = sparse::solve(&out, &equalizer, &goal, bar);
                // With a Colorist set, the Calibration primaries then take,
                // alone, what the equalizer could not carry: solved together
                // the two trade against each other and the values run off.
                // Their bar stays the edit's, not a share of what is left.
                if fold.colorist {
                    out = sparse::solve(&out, &primaries::space(&out), &goal, bar);
                }
            }
        }
    }
    let mut residual = Residual::measure(&source, &evaluate::picture(&out, samples), samples);
    residual.exact = exact;
    residual.combined = combined;
    residual.kept = kept;
    if !residual.is_finite() {
        return Err(BridgeError::NotFinite);
    }
    Ok(Conversion {
        develop: out,
        residual,
    })
}
