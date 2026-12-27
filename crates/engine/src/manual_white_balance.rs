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
//! Fit in native render units, then express the result in the editor's grammar.
//! The forward seam still runs exactly once at the existing render boundary.

use std::sync::Arc;

use crate::lr_seam::{SeamVersion, curves, translate_for_render};
use redlnx_common::{DevelopSettings, ProcessVersion};
use redlnx_render::operators::basic::{film_negative, white_balance};
use redlnx_render::operators::detail::DetailScale;
use redlnx_render::operators::geometry::{lens, transform};
use redlnx_render::operators::orientation;
use redlnx_render::{LinearImage, PreviewBase};

#[derive(Clone, Copy, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WbSolution {
    pub temperature: i32,
    pub tint: i32,
    /// Maximum relative channel error after rounding and the actual forward seam.
    pub neutral_residual: f32,
}

pub fn valid_as_shot(cct: f32, tint: f32) -> bool {
    (2000.0..=25000.0).contains(&cct) && tint.is_finite() && tint.abs() <= 150.0
}

/// The pixels of `base`, fitted inside `max_dim`, as the film negative
/// inversion receives them under `edit`: through the lens rows, whose gain
/// shifts the colour of a print, each channel being raised to its own exponent.
pub fn inversion_input(
    base: &PreviewBase,
    edit: &DevelopSettings,
    max_dim: u32,
) -> Result<LinearImage, String> {
    let mut image = base
        .image
        .read_host_fitted(max_dim)
        .map_err(|error| error.to_string())?;
    lens::apply_rows(
        &mut image,
        base.resolved_lens_profile(edit).as_ref(),
        &edit.lens_corrections,
    );
    Ok(image)
}

/// The pixels of `base` the white balance receives under `edit`: its own, or
/// the positive of a film negative ([`inversion_input`]).
pub(crate) fn scene_input(
    base: &PreviewBase,
    edit: &DevelopSettings,
) -> Result<Arc<LinearImage>, String> {
    if film_negative::is_identity(&edit.film_negative) {
        return base.image.read_host().map_err(|error| error.to_string());
    }
    let mut positive = inversion_input(base, edit, redlnx_core::previews::MAX_VIEWER_MAX_DIM)?;
    film_negative::apply(&mut positive, &edit.film_negative);
    Ok(Arc::new(positive))
}

/// [`scene_input`] for a reader that meters the whole of it: of a film
/// negative only what the crop leaves, since the holder around the film prints
/// white and its rebate black.
pub fn metered_input(
    base: &PreviewBase,
    edit: &DevelopSettings,
) -> Result<Arc<LinearImage>, String> {
    let mut scene = scene_input(base, edit)?;
    if edit.transform.crop.enabled && !film_negative::is_identity(&edit.film_negative) {
        let fitted = scene.width.max(scene.height) as f32
            / base.image.width.max(base.image.height).max(1) as f32;
        let framed = Arc::make_mut(&mut scene);
        orientation::apply(framed, base.orientation_for(&edit.transform).unwrap_or(1));
        transform::apply_scaled(
            framed,
            &edit.transform,
            DetailScale::from_factor(base.detail_scale * fitted),
        );
    }
    Ok(scene)
}

fn inverse_curve(lever: &str, target: f32, low: i32, high: i32) -> i32 {
    let eval = |v: i32| curves::eval(lever, v as f32).expect("WB seam curve").w;
    let (mut lo, mut hi) = (low, high);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if eval(mid) < target {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    let previous = (lo - 1).max(low);
    if (eval(previous) - target).abs() < (eval(lo) - target).abs() {
        previous
    } else {
        lo
    }
}

/// Reject an unreachable neutral instead of silently presenting a clamped fit.
pub fn fit_with_white(
    sample: [f32; 3],
    as_shot_cct: f32,
    as_shot_tint: f32,
    capture_white: Option<redlnx_core::CaptureWhite>,
    adjustments: &DevelopSettings,
    seam: SeamVersion,
) -> Option<WbSolution> {
    let (kelvin, tint) = white_balance::fit_neutralizing_wb_with_white(
        sample,
        as_shot_cct,
        as_shot_tint,
        capture_white,
    )?;
    let calibrated = seam == SeamVersion::V1Calibrated
        && adjustments.calibration.process_version != ProcessVersion::V2010;
    let (temperature, tint) = if calibrated {
        (
            inverse_curve("temp", kelvin, 2000, 50000),
            inverse_curve("tint", tint, -150, 150),
        )
    } else {
        (kelvin.round() as i32, tint.round() as i32)
    };
    let mut edit = adjustments.clone();
    edit.temperature = temperature;
    edit.tint = tint;
    let (render, _) = translate_for_render(&edit, seam);
    let mut patch = LinearImage {
        width: 1,
        height: 1,
        pixels: vec![sample],
    };
    white_balance::apply_with_white(
        &mut patch,
        render.temperature,
        render.tint,
        as_shot_cct,
        as_shot_tint,
        capture_white,
    );
    let p = patch.pixels[0];
    if p.iter().any(|v| !v.is_finite() || *v <= 0.0) {
        return None;
    }
    let residual = (p[0] / p[1] - 1.0).abs().max((p[2] / p[1] - 1.0).abs());
    (residual <= 0.02).then_some(WbSolution {
        temperature,
        tint,
        neutral_residual: residual,
    })
}

/// A weak neutral is a hint, not permission to erase intentional scene colour.
/// Fit it through the same native/seam path as the picker, then take a bounded
/// fraction of the proposed move *from the capture anchor*, never the current
/// sliders. Repeating Pro therefore cannot compound a weak correction.
pub fn fit_weak_hint_with_white(
    sample: [f32; 3],
    as_shot_cct: f32,
    as_shot_tint: f32,
    capture_white: Option<redlnx_core::CaptureWhite>,
    adjustments: &DevelopSettings,
    seam: SeamVersion,
    protect_scene_colour: bool,
) -> Option<WbSolution> {
    if !valid_as_shot(as_shot_cct, as_shot_tint) {
        return None;
    }
    let fitted = fit_with_white(
        sample,
        as_shot_cct,
        as_shot_tint,
        capture_white,
        adjustments,
        seam,
    )?;
    let mut edit = adjustments.clone();
    edit.temperature = fitted.temperature;
    edit.tint = fitted.tint;
    let (native, _) = translate_for_render(&edit, seam);
    let weight = if protect_scene_colour { 0.20 } else { 0.40 };
    let temperature =
        as_shot_cct + ((native.temperature as f32 - as_shot_cct) * weight).clamp(-900.0, 900.0);
    let tint = as_shot_tint + ((native.tint as f32 - as_shot_tint) * weight).clamp(-20.0, 20.0);
    let calibrated = seam == SeamVersion::V1Calibrated
        && adjustments.calibration.process_version != ProcessVersion::V2010;
    let (temperature, tint) = if calibrated {
        (
            inverse_curve("temp", temperature, 2000, 50000),
            inverse_curve("tint", tint, -150, 150),
        )
    } else {
        (temperature.round() as i32, tint.round() as i32)
    };
    edit.temperature = temperature;
    edit.tint = tint;
    let (render, _) = translate_for_render(&edit, seam);
    if (render.temperature as f32 - as_shot_cct).abs() > 904.0
        || (render.tint as f32 - as_shot_tint).abs() > 21.0
    {
        return None;
    }
    let mut patch = LinearImage {
        width: 1,
        height: 1,
        pixels: vec![sample],
    };
    white_balance::apply_with_white(
        &mut patch,
        render.temperature,
        render.tint,
        as_shot_cct,
        as_shot_tint,
        capture_white,
    );
    let p = patch.pixels[0];
    if p.iter().any(|v| !v.is_finite() || *v <= 0.0) {
        return None;
    }
    let residual = (p[0] / p[1] - 1.0).abs().max((p[2] / p[1] - 1.0).abs());
    Some(WbSolution {
        temperature,
        tint,
        neutral_residual: residual,
    })
}

/// The reference linear base a light sequence's probe is read on, without a
/// session: `frame`, the photo as decoded without a DCP, at the viewer tier
/// (Pro's tile agreement needs edges a thumbnail-sized base blurs away). It
/// carries the capture identity of `exif`, which leaves its pixels alone: a
/// render of it stands upright and seeds its noise reduction from the ISO.
pub fn probe_base(
    frame: &redlnx_core::RawLinearFrame,
    exif: &redlnx_common::ExifMetadata,
) -> Option<redlnx_render::PreviewBase> {
    let ctx = redlnx_render::RenderContext {
        max_dimension: Some(redlnx_core::previews::MAX_VIEWER_MAX_DIM),
        ..redlnx_render::RenderContext::from_exif(exif)
    };
    redlnx_render::prepare_preview_base(frame, &ctx).ok()
}

/// The Develop's Pro automatic white point on a [`probe_base`]: the same
/// tile statistics, the strong fit, Pro's weak hint, then the as-shot anchor.
/// Native Kelvin/tint: no seam, the grammar the style path writes the
/// camera's point in. The colour-protecting weak weight is not used: no scene
/// is known yet here.
pub fn auto_white_point(base: &redlnx_render::PreviewBase) -> Option<(u32, f32)> {
    let (cct, tint) = (base.as_shot_cct, base.as_shot_tint);
    let solution = auto_white_solution(
        base,
        &DevelopSettings::default(),
        SeamVersion::V0Identity,
        0.0,
    )
    .ok()?;
    Some(match solution {
        Some(solution) => (solution.temperature.max(0) as u32, solution.tint as f32),
        None => (cct.round() as u32, tint),
    })
}

/// Pro's white point on a pre-develop `base`: the strong fit, then the weak
/// hint, in the grammar of `seam`, with `kept` (0 to 1) of the way from the
/// as-shot point to the neutral it found left undone. `Ok(None)` leaves the
/// as-shot point; an error when the analysis fails or the base carries no
/// valid as-shot point.
pub fn auto_white_solution(
    base: &redlnx_render::PreviewBase,
    adjustments: &DevelopSettings,
    seam: SeamVersion,
    kept: f32,
) -> Result<Option<WbSolution>, String> {
    use redlnx_render::operators::basic::auto_white_balance::{Method, analyze};

    let image = metered_input(base, adjustments)?;
    let analysis = analyze(&image, rayon::current_num_threads(), Method::Pro)?;
    let (cct, tint) = (base.as_shot_cct, base.as_shot_tint);
    if !valid_as_shot(cct, tint) {
        return Err("no valid as-shot white point".into());
    }
    // The base is balanced at the as-shot point, so its neutral is [1, 1, 1]:
    // a neutral raised to `1 - kept` lies that share of the way back to it.
    let toward = |rgb: [f32; 3]| rgb.map(|v| v.max(1e-6).powf(1.0 - kept.clamp(0.0, 1.0)));
    Ok(analysis
        .estimate
        .and_then(|e| {
            fit_with_white(
                toward(e.sample_rgb),
                cct,
                tint,
                base.capture_white,
                adjustments,
                seam,
            )
        })
        .or_else(|| {
            analysis.fallback.and_then(|e| {
                fit_weak_hint_with_white(
                    toward(e.sample_rgb),
                    cct,
                    tint,
                    base.capture_white,
                    adjustments,
                    seam,
                    false,
                )
            })
        }))
}

#[cfg(test)]
#[path = "manual_white_balance_tests.rs"]
mod tests;
