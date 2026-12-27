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

use super::super::mask_producer::SubjectInput;
use super::models::detector;
use redlnx_common::PeopleMaskOptions;
use redlnx_common::resource_budget::Permit;

/// The base a face-part selection reads its model inputs from, with the lens
/// correction and the film inversion they take.
#[derive(Clone, Copy)]
pub(crate) struct FaceSource<'a> {
    pub(crate) base: &'a redlnx_render::preview::PreviewBase,
    pub(crate) lens_profile:
        Option<&'a redlnx_render::operators::geometry::lens::ResolvedLensCorrection>,
    pub(crate) lens: &'a redlnx_common::LensCorrections,
    pub(crate) film_negative: &'a redlnx_common::FilmNegativeSettings,
}

impl FaceSource<'_> {
    /// The input fitted inside `long_side`, with the permit that holds its
    /// host peak in the masks part.
    fn read(
        self,
        long_side: u32,
        is_cancelled: impl Fn() -> bool,
    ) -> Result<(SubjectInput, Option<Permit>), String> {
        let (width, height) = (self.base.image.width, self.base.image.height);
        let memory =
            super::super::mask_producer::admit_input(width, height, long_side, is_cancelled);
        let input = super::super::mask_producer::fitted_subject_input(
            self.base,
            long_side,
            self.lens_profile,
            self.lens,
            self.film_negative,
        )?;
        Ok((input, memory))
    }
}

/// The model RGB the parser reads `options`' faces from where `input` is too
/// small for them: the base read again at the long side where the smallest
/// face crop reaches the parser's side, at most the base's own. The parser
/// needs resolution on the faces, not on the whole frame. `None` = `input`'s
/// model RGB serves.
pub(crate) fn parser_rgb(
    source: FaceSource<'_>,
    input: &SubjectInput,
    options: &PeopleMaskOptions,
    exif_orientation: u16,
    is_cancelled: impl Fn() -> bool,
) -> Result<Option<image::RgbImage>, String> {
    let rgb = input.model_rgb();
    let faces = redlnx_engine::face_parts::detect_face_candidates(
        &detector()?.model,
        rgb.as_raw(),
        rgb.width(),
        rgb.height(),
        exif_orientation,
        options.confidence_threshold,
    )?;
    // A person found by reference may be any of the faces: the engine picks it.
    let smallest = faces
        .iter()
        .filter(|face| {
            face.detection_confidence >= options.confidence_threshold
                && (options.all_people
                    || options
                        .person_index
                        .is_none_or(|index| index == face.person_index))
        })
        .filter_map(|face| face.crop)
        .map(|[_, _, width, height]| width.max(height))
        .min();
    let input_side = rgb.width().max(rgb.height());
    let base_side = source.base.image.width.max(source.base.image.height);
    let Some(side) = smallest
        .filter(|crop| (*crop as usize) < redlnx_ml::FACE_PARSER_SIZE)
        .map(|crop| {
            (u64::from(input_side) * redlnx_ml::FACE_PARSER_SIZE as u64)
                .div_ceil(u64::from(crop.max(1)))
                .min(u64::from(base_side)) as u32
        })
        .filter(|side| *side > input_side)
    else {
        return Ok(None);
    };
    let (parsed, _memory) = source.read(side, is_cancelled)?;
    Ok(Some(parsed.into_model_rgb()))
}
