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

use super::MAX_OBJECT_POINTS;
use redlnx_common::{SubjectMask, SubjectSelection};
use redlnx_engine::raster_store::RasterStore;

/// Draw `subject` from the lens-corrected, un-oriented model base read from
/// `source` and bind it to its id in `staging`.
pub(crate) fn draw(
    subject: &SubjectMask,
    (session, staging): (&RasterStore, &RasterStore),
    (base, source): (
        &super::super::mask_producer::SubjectInput,
        super::super::face_parts::FaceSource<'_>,
    ),
    exif_orientation: u16,
    device: &str,
    job: &super::super::mask_producer::MaskJob<'_>,
    is_cancelled: &impl Fn() -> bool,
) -> Result<(), String> {
    match &subject.selection {
        SubjectSelection::People => draw_people(
            subject,
            (session, staging),
            (base, source),
            exif_orientation,
            device,
            job,
            is_cancelled,
        ),
        SubjectSelection::Object(prompt) => {
            let step = prompt.points.len().div_ceil(MAX_OBJECT_POINTS).max(1);
            let points = prompt
                .points
                .iter()
                .step_by(step)
                .map(|&[x, y]| {
                    let (x, y) =
                        redlnx_common::sensor_geometry::oriented_to_sensor(x, y, exif_orientation);
                    redlnx_ml::SamPromptPoint {
                        x,
                        y,
                        positive: true,
                    }
                })
                .collect();
            let prompt = redlnx_ml::SamPrompt {
                points,
                selection_box: None,
            };
            super::super::sam_select::run_click_selection(
                base.model_rgb(),
                exif_orientation,
                staging,
                &prompt,
                &subject.id,
                job,
                is_cancelled,
            )?;
            if let Some((raster, _)) = staging.bound_mask_entry(&subject.id) {
                staging.set_producer(
                    &raster,
                    &redlnx_app::mask_selection::producer_identity(
                        redlnx_app::mask_selection::ProducerFamily::Click,
                    ),
                );
            }
            Ok(())
        }
        SubjectSelection::Subject => Err("the salient subject is not a drawn selection".into()),
    }
}

fn draw_people(
    subject: &SubjectMask,
    (session, staging): (&RasterStore, &RasterStore),
    (base, source): (
        &super::super::mask_producer::SubjectInput,
        super::super::face_parts::FaceSource<'_>,
    ),
    exif_orientation: u16,
    device: &str,
    job: &super::super::mask_producer::MaskJob<'_>,
    is_cancelled: &impl Fn() -> bool,
) -> Result<(), String> {
    // The person is found again where the sidecar, or the first draw,
    // placed them: a left-to-right index shifts with the faces found.
    let mut options = subject.people_options.clone();
    if options.reference.is_some() {
        options.person_index = None;
        options.all_people = false;
    }
    let parsed_rgb = super::super::face_parts::parser_rgb(
        source,
        base,
        &options,
        exif_orientation,
        is_cancelled,
    )?;
    // Hair continues past the face crop through the Subject's matting.
    let matting = if options.hair {
        super::super::mask_producer::subject_matting(
            session,
            staging,
            base,
            exif_orientation,
            job,
            is_cancelled,
        )?
    } else {
        None
    };
    let edges = redlnx_engine::face_parts::FacePartEdges {
        frame: Some(base),
        subject: matting.as_deref().map(|entry| {
            redlnx_render::operators::masks_semantic::RasterRef {
                width: entry.width,
                height: entry.height,
                weights: &entry.weights,
            }
        }),
    };
    super::super::face_parts::detect_and_parse_faces(
        parsed_rgb.as_ref().unwrap_or_else(|| base.model_rgb()),
        Some((&options, subject.id.clone())),
        edges,
        device,
        exif_orientation,
        staging,
        is_cancelled,
    )
    .map(|_| ())
}
