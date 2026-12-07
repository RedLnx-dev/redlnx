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
// Curve panel operators. darktable ports are their baseline.

pub mod local;
pub mod parametric;
pub mod point_curves;
pub mod profile_curve;

use crate::operators::colour::camera_profile_presets::CameraProfileBaseline;
use crate::pipeline::LinearImage;
use redlnx_common::ToneCurveSettings;

pub(crate) const LUMA: [f32; 3] = crate::operators::dcp::PROPHOTO_TO_XYZ[1];

pub(crate) fn matrices(output: crate::color::OutputProfile) -> ([[f32; 3]; 3], [[f32; 3]; 3]) {
    let (mut to, _) = crate::operators::dcp::matrices(output);
    // Reconcile the published D50 white conventions while retaining Bradford.
    for row in &mut to {
        let white: f32 = row.iter().sum();
        for value in row {
            *value /= white;
        }
    }
    (to, crate::color::inv3(&to).unwrap())
}

pub(crate) fn return_to_working(output: crate::color::OutputProfile) -> [[f32; 3]; 3] {
    crate::color::mat3_mul_mat3(
        &crate::color::inv3(&output.working_to_output()).unwrap(),
        &matrices(output).1,
    )
}

/// Suspend channel colouring in B&W without changing the saved curves.
pub fn settings_for_treatment(
    adj: &redlnx_common::DevelopSettings,
) -> std::borrow::Cow<'_, ToneCurveSettings> {
    if adj.is_strict_blackwhite() {
        let mut settings = adj.tone_curve_settings.clone();
        settings.rgb_curves = Default::default();
        std::borrow::Cow::Owned(settings)
    } else {
        std::borrow::Cow::Borrowed(&adj.tone_curve_settings)
    }
}

/// Display-referred tone curve stack: the camera profile's baseline curve
/// first, then the user's: the parametric four-zone and the master point curve
/// composed into one hue-preserving tone curve, then the per-channel point
/// curves.
///
/// The point UI defines bounded display values, not scene exposure, so the
/// stack stays after CAM-ODT: inside tonescale-J it would change both its domain
/// and its per-channel colour semantics.
///
/// Profile first means the user's edits act on the profile's output: a
/// straight user curve yields the profile's look.
///
/// Single source for the export seam and the preview tonescale tail, so the two
/// stay byte-identical. Timing is inlined (mirror of `pipeline`'s `timed!`) to
/// keep the per-op breakdown; preview passes a throwaway vec.
///
/// This entry consumes ProPhoto D50; display tails use `apply_display_curves`.
pub fn apply_profile_and_user_curves(
    image: &mut LinearImage,
    profile: CameraProfileBaseline,
    settings: &ToneCurveSettings,
    timings: &mut Vec<(&'static str, u128)>,
) {
    let tp = std::time::Instant::now();
    profile_curve::apply(image, profile);
    timings.push(("profile_curve", tp.elapsed().as_micros()));

    if let Some(table) = point_curves::baked_tone_table(settings) {
        let t0 = std::time::Instant::now();
        point_curves::apply_tone_table(image, &table);
        timings.push(("tone_curve", t0.elapsed().as_micros()));
    }

    if let Some(luts) = point_curves::baked_rgb_luts(settings) {
        let t1 = std::time::Instant::now();
        point_curves::apply_baked_channel_luts(image, &luts, false);
        timings.push(("point_curves", t1.elapsed().as_micros()));
    }
}

/// Temporary ProPhoto D50 curve controls between the ODT and output RGB.
pub fn apply_display_curves(
    image: &mut LinearImage,
    profile: CameraProfileBaseline,
    settings: &ToneCurveSettings,
    output: crate::color::OutputProfile,
    local: Option<&local::Stack>,
    timings: &mut Vec<(&'static str, u128)>,
) {
    let tables = display_curve_tables(profile, settings);
    let local = local.filter(|stack| local::engages(image, stack));
    if tables.is_identity() && local.is_none() {
        return;
    }
    let (to, _) = matrices(output);
    use rayon::prelude::*;
    image.pixels.par_iter_mut().for_each(|px| {
        *px = crate::color::mat3_mul_vec3(&to, *px);
    });
    if let Some(luts) = tables.profile {
        let t = std::time::Instant::now();
        point_curves::apply_baked_channel_luts(image, &luts, false);
        timings.push(("profile_curve", t.elapsed().as_micros()));
    }
    if let Some(table) = tables.tone {
        let t = std::time::Instant::now();
        point_curves::apply_tone_table(image, &table);
        timings.push(("tone_curve", t.elapsed().as_micros()));
    }
    if let Some(luts) = tables.point {
        let t = std::time::Instant::now();
        point_curves::apply_baked_channel_luts(image, &luts, false);
        timings.push(("point_curves", t.elapsed().as_micros()));
    }
    if let Some(stack) = local {
        let t = std::time::Instant::now();
        let mut stack = stack.clone();
        stack.luma = LUMA;
        local::apply(image, &stack);
        timings.push(("local_curves", t.elapsed().as_micros()));
    }
    let from_prophoto = return_to_working(output);
    let matrix = output.working_to_output();
    // The Output Transform already compressed the gamut; what the display curves push
    // out of it is clipped per channel. A constant-lightness map here halves the
    // chroma of dark saturated blues and turns them cyan.
    image.pixels.par_iter_mut().for_each(|px| {
        let working = crate::color::mat3_mul_vec3(&from_prophoto, *px);
        *px = crate::color::mat3_mul_vec3(&matrix, working).map(|v| v.clamp(0.0, 1.0));
    });
}

/// The three baked tables of the stack, in stack order, or `None` per row for
/// a row that is identity on this profile and these settings.
///
/// Read-only and derived from profile + settings alone, so the display-run
/// planner can decide whether the span between the CAM ODT and the post-LUTs is
/// crossable without applying anything. Every table comes from the operator
/// that owns it, so a device run and the CPU rows cannot diverge.
pub struct DisplayCurveTables {
    pub dcp: Option<std::sync::Arc<redlnx_common::DcpLook>>,
    pub profile: Option<[Vec<f32>; 3]>,
    /// Parametric then master curve, hue-preserving (`point_curves::baked_tone_table`).
    pub tone: Option<Vec<f32>>,
    /// The R, G and B point curves.
    pub point: Option<[Vec<f32>; 3]>,
}

impl DisplayCurveTables {
    /// The stack of a seam that carries no curve row at all — the preview
    /// tonescale tail, whose curves and looks are applied outside its run.
    pub fn none() -> Self {
        Self {
            dcp: None,
            profile: None,
            tone: None,
            point: None,
        }
    }

    pub fn is_identity(&self) -> bool {
        self.dcp.is_none() && self.profile.is_none() && self.tone.is_none() && self.point.is_none()
    }
}

pub fn display_curve_tables(
    profile: CameraProfileBaseline,
    settings: &ToneCurveSettings,
) -> DisplayCurveTables {
    DisplayCurveTables {
        dcp: None,
        profile: profile_curve::baseline_settings(profile)
            .map(|s| point_curves::baked_profile_luts(&s)),
        tone: point_curves::baked_tone_table(settings),
        point: point_curves::baked_rgb_luts(settings),
    }
}

/// Whether the whole display-referred curve stack leaves the buffer untouched.
/// With the default profile (baseline `Standard`) this is
/// false: the profile row writes on a default export, so a planner that assumes
/// otherwise plans a run that skips a row which actually moves pixels.
pub fn is_identity(profile: CameraProfileBaseline, settings: &ToneCurveSettings) -> bool {
    display_curve_tables(profile, settings).is_identity()
}
