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
// Baked RGB sources enter the shared develop chain as linear Rec.2020 D65.
// Their direct output transform preserves the input ICC rendering instead of
// applying a camera baseline or scene-referred shoulder a second time.

use std::path::Path;

use rayon::prelude::*;
use redlnx_common::DevelopSettings;

use crate::color::{OutputProfile, srgb_decode};
use crate::icc::IccInputError;
use crate::operators::basic::film_negative;
use crate::operators::orientation;
use crate::pipeline::{LinearImage, RenderContext, render_with_profile_luts};
use crate::{RenderError, RenderOptions, Result};

/// Capabilities of the common chain on an already rendered RGB source.
pub struct NonRawOperator {
    pub name: &'static str,
    pub included: bool,
    pub why: &'static str,
}

pub const NONRAW_OPERATOR_SET: &[NonRawOperator] = &[
    NonRawOperator {
        name: "geometry / resize / orientation",
        included: true,
        why: "shared spatial operators; item orientation is applied once",
    },
    NonRawOperator {
        name: "exposure / contrast / H-S-W-B / relative D65 WB",
        included: true,
        why: "linear working-space edits followed by a direct output transform",
    },
    NonRawOperator {
        name: "HSL / grading / saturation / vibrance / masks / looks",
        included: true,
        why: "shared working and display stages",
    },
    NonRawOperator {
        name: "manual NR / detail / lens / vignette / grain",
        included: true,
        why: "explicit edits use the shared spatial stages",
    },
    NonRawOperator {
        name: "camera baseline / capture sharpening / AI RAW NR / ISO seed / reconstruction",
        included: false,
        why: "requires original sensor data",
    },
    NonRawOperator {
        name: "film negative inversion",
        included: true,
        why: "a scan prints as scene light, with the baseline and output model of a RAW",
    },
    NonRawOperator {
        name: "CAM chroma levers / tonal zones",
        included: false,
        why: "requires the scene CAM output model, which only an inverted scan takes",
    },
    NonRawOperator {
        name: "Adobe incremental WB",
        included: false,
        why: "preserved for round-trip; no calibrated Adobe-to-CAT16 mapping",
    },
];

/// Sensor formats remain RAW even when their decoded frame has no CFA.
pub fn is_nonraw_render_extension(ext: &str) -> bool {
    redlnx_core::raw_processor::nonraw::supports_extension(ext)
}

/// Which colour source the decode consumed. Keeps "no profile" apart from
/// "profile present but not used": a fallback must not pass as colour
/// management.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NonRawColorSource {
    /// No embedded ICC profile: the declared legacy policy — the bytes are
    /// decoded with the sRGB EOTF as written.
    AssumedSrgb,
    EmbeddedNclx {
        primaries: u16,
        transfer: u16,
    },
    /// Embedded matrix/TRC profile interpreted; device values are decoded
    /// through the profile's own curves and colorants.
    EmbeddedIcc {
        description: Option<String>,
    },
    /// Embedded profile this reader cannot interpret (LUT-based, non-RGB,
    /// non-XYZ PCS): pixels fall back to sRGB, the profile is not applied.
    EmbeddedIccUnsupported {
        reason: String,
    },
    /// Embedded profile present but unreadable. Same fallback, distinct from
    /// both absence and unsupported-model.
    EmbeddedIccMalformed {
        reason: String,
    },
}

/// Decode a non-raw photo to display-linear sRGB f32, EXIF orientation applied:
/// the same seam as the RAW tail's post-CAM-ODT output, ready for
/// `apply_display_referred_seam`.
pub fn decode_display_linear(path: &Path) -> Result<LinearImage> {
    Ok(decode_display_linear_with_source(path)?.0)
}

/// [`decode_display_linear`] with the colour source explicit. An opRGB or
/// ProPhoto JPEG decodes through its own profile; fallbacks never claim the
/// profile was applied.
pub fn decode_display_linear_with_source(path: &Path) -> Result<(LinearImage, NonRawColorSource)> {
    let (mut image, source, orientation_baked) = decode_linear_input(path)?;
    image
        .pixels
        .iter_mut()
        .for_each(|pixel| *pixel = crate::pipeline::gamut_map_to_unit(*pixel));
    if !orientation_baked {
        let exif = redlnx_core::RawProcessor::new().extract_exif_metadata(path);
        if let Some(tag) = exif.orientation {
            orientation::apply(&mut image, tag);
        }
    }
    Ok((image, source))
}

fn decode_linear_input(path: &Path) -> Result<(LinearImage, NonRawColorSource, bool)> {
    let input =
        redlnx_core::raw_processor::nonraw::decode_file(path).map_err(RenderError::RawDecode)?;
    let decoded = input.image;
    let icc = input.icc;
    let nclx = if icc.is_none() { input.nclx } else { None };
    let nclx_matrix = match nclx {
        Some((primaries, transfer)) => {
            if !matches!(transfer, 1 | 6 | 8 | 13 | 14 | 15) {
                return Err(RenderError::Pipeline(format!(
                    "unsupported HEIF transfer {transfer}"
                )));
            }
            let profile = match primaries {
                1 => OutputProfile::Srgb,
                9 => OutputProfile::Rec2020,
                12 => OutputProfile::DisplayP3,
                _ => {
                    return Err(RenderError::Pipeline(format!(
                        "unsupported HEIF primaries {primaries}"
                    )));
                }
            };
            Some(crate::color::mat3_mul_mat3(
                &crate::color::XYZ_D65_TO_SRGB,
                &profile.rgb_to_xyz(),
            ))
        }
        None => None,
    };
    let (source, transform) = match icc {
        None if input.icc_error.is_some() => {
            let reason = input.icc_error.unwrap();
            tracing::warn!(path = %path.display(), reason, "embedded ICC extraction failed: decoding as sRGB, NOT colour-managed");
            (NonRawColorSource::EmbeddedIccMalformed { reason }, None)
        }
        None => (
            nclx.map_or(NonRawColorSource::AssumedSrgb, |(primaries, transfer)| {
                NonRawColorSource::EmbeddedNclx {
                    primaries,
                    transfer,
                }
            }),
            None,
        ),
        Some(bytes) => match crate::icc::parse_input_profile(&bytes) {
            Ok(profile) => {
                let description = profile.description.clone();
                tracing::info!(
                    target: "redlnx_render::color",
                    path = %path.display(),
                    profile = description.as_deref().unwrap_or("<unnamed ICC>"),
                    "non-raw decode interprets the embedded ICC profile"
                );
                (
                    NonRawColorSource::EmbeddedIcc { description },
                    Some(profile),
                )
            }
            Err(IccInputError::Unsupported(reason)) => {
                tracing::warn!(
                    target: "redlnx_render::color",
                    path = %path.display(),
                    reason,
                    "embedded ICC profile is not supported by this reader: decoding as sRGB, NOT colour-managed"
                );
                (NonRawColorSource::EmbeddedIccUnsupported { reason }, None)
            }
            Err(IccInputError::Malformed(reason)) => {
                tracing::warn!(
                    target: "redlnx_render::color",
                    path = %path.display(),
                    reason,
                    "embedded ICC profile is malformed: decoding as sRGB, NOT colour-managed"
                );
                (NonRawColorSource::EmbeddedIccMalformed { reason }, None)
            }
        },
    };
    // into_rgb32f normalises 8/16-bit to [0,1] but does NOT linearise; the
    // profile (or the declared sRGB policy) defines the input signal domain.
    let rgb = decoded.into_rgb32f();
    let (width, height) = (rgb.width(), rgb.height());
    let pixels = rgb
        .par_chunks_exact(3)
        .map(|p| {
            let encoded = [p[0], p[1], p[2]];
            match &transform {
                Some(profile) => profile.decode_to_linear_srgb(encoded),
                None => match (nclx, nclx_matrix) {
                    (Some((_, transfer)), Some(matrix)) => {
                        let linear = encoded.map(|v| match transfer {
                            8 => v,
                            13 => srgb_decode(v),
                            14 | 15 => OutputProfile::Rec2020.eotf(v),
                            _ if v < 0.081 => v / 4.5,
                            _ => ((v + 0.099) / 1.099).powf(1.0 / 0.45),
                        });
                        crate::color::mat3_mul_vec3(&matrix, linear)
                    }
                    _ => encoded.map(srgb_decode),
                },
            }
        })
        .collect();
    let image = LinearImage {
        width,
        height,
        pixels,
    };
    Ok((image, source, input.orientation_baked))
}

/// Both container classes enter the same develop/cache/export chain. Rendered
/// pixels keep wide-gamut excursions until the requested output boundary.
pub fn decode_photo_frame(
    path: &Path,
    dcp: Option<&Path>,
    options: redlnx_core::RawDecodeOptions,
) -> Result<redlnx_core::RawLinearFrame> {
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if redlnx_core::files::is_raw_extension(extension) {
        return redlnx_core::RawProcessor::new()
            .extract_raw_linear_frame_with_dcp_options(path, dcp, options)
            .map_err(RenderError::RawDecode);
    }
    let (image, _, orientation_baked) = decode_linear_input(path)?;
    // Pair the input with the locked output matrix; the independently derived
    // profile conversion is not its exact inverse at saturated boundaries.
    let matrix = crate::color::inv3(&crate::color::LIN_REC2020_TO_LIN_SRGB)
        .expect("locked working-to-sRGB matrix invertible");
    let pixels = image
        .pixels
        .into_iter()
        .flat_map(|pixel| crate::color::mat3_mul_vec3(&matrix, pixel))
        .collect();
    redlnx_core::RawLinearFrame::from_rendered_working(
        image.width as usize,
        image.height as usize,
        pixels,
        orientation_baked,
    )
    .map_err(RenderError::RawDecode)
}

/// Sensor-only parameters are refused without altering the saved/style edit.
///
/// The frame's own flag says where the samples come from; the one bound here
/// says which output transform the develop takes. They part on the scan of a
/// film negative: its samples are no sensor's, and its positive is scene light,
/// so it is developed as a RAW is by default.
pub fn bind_source_adjustments(
    adj: &DevelopSettings,
    rendered: bool,
) -> std::borrow::Cow<'_, DevelopSettings> {
    if !rendered && !adj.rendered_source {
        return std::borrow::Cow::Borrowed(adj);
    }
    let mut bound = adj.clone();
    let positive = !film_negative::is_identity(&adj.film_negative);
    bound.rendered_source = rendered && !positive;
    if rendered {
        bound.hl_recon_mode = redlnx_common::HlReconMode::Clip;
        bound.ai_denoise = Default::default();
        bound.capture_sharpen.amount = 0;
    }
    if bound.rendered_source {
        bound.camera_profile = redlnx_common::CameraProfile::AdobeNeutral;
        bound.dcp_look = None;
        bound.chroma_contrast = 0;
        bound.tonal_zones = Default::default();
    } else if rendered && bound.dcp_look.is_none() {
        bound.camera_profile = redlnx_common::CameraProfile::CanonStandard;
    }
    std::borrow::Cow::Owned(bound)
}

/// Fresh rendered photos have no automatic sensor detail treatment.
pub fn fresh_rendered_adjustments() -> DevelopSettings {
    let mut adj = crate::neutral_baseline_adjustments();
    adj.sharpening.amount = 0;
    adj.color_noise_reduction.amount = 0;
    adj.lens_corrections
        .chromatic_aberration
        .remove_chromatic_aberration = false;
    bind_source_adjustments(&adj, true).into_owned()
}

/// Decode and develop through the same operators used by preview and export.
pub fn render_nonraw_with_profile_luts(
    path: &Path,
    adj: &DevelopSettings,
    max_dimension: Option<u32>,
    output_profile: OutputProfile,
    post_luts: &[crate::PostLut],
) -> Result<LinearImage> {
    let frame = decode_photo_frame(path, None, Default::default())?;
    let exif = redlnx_core::RawProcessor::new().extract_exif_metadata(path);
    let ctx = RenderContext {
        max_dimension,
        exif_orientation: crate::frame_orientation(&frame, exif.orientation, adj),
        ..RenderContext::from_exif(&exif)
    };
    render_with_profile_luts(&frame, adj, &ctx, output_profile, post_luts)
}

/// Reuse native export, including semantic masks, metadata and watermarking.
pub fn render_nonraw_to_file(
    path: &Path,
    adj: &DevelopSettings,
    output_path: &Path,
    options: &RenderOptions,
) -> Result<u64> {
    crate::render_adjustments_to_file(path, adj, output_path, options)
}

#[cfg(test)]
#[path = "nonraw_tests.rs"]
mod tests;
