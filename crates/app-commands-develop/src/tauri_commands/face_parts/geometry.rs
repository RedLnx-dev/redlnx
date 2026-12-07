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

use redlnx_engine::face_parts::FacePartCandidate;

use redlnx_common::PeopleMaskOptions;

/// A face box `[x, y, width, height]` of the upright canvas on the displayed
/// frame, as its corners land through the geometry.
pub(super) fn display_box(
    [x, y, width, height]: [f32; 4],
    (canvas_width, canvas_height): (u32, u32),
    transform: &redlnx_common::TransformSettings,
) -> Option<[f32; 4]> {
    let corners = [
        (x, y),
        (x + width, y),
        (x, y + height),
        (x + width, y + height),
    ]
    .map(|(px, py)| {
        redlnx_render::operators::geometry::transform::pre_geometry_to_display_normalized_unclamped(
            px,
            py,
            canvas_width,
            canvas_height,
            transform,
        )
    });
    let corners: Vec<(f32, f32)> = corners.into_iter().collect::<Option<_>>()?;
    let fold = |pick: fn(&(f32, f32)) -> f32, start: f32, keep: fn(f32, f32) -> f32| {
        corners.iter().map(pick).fold(start, keep)
    };
    Some([
        fold(|c| c.0, f32::INFINITY, f32::min),
        fold(|c| c.1, f32::INFINITY, f32::min),
        fold(|c| c.0, f32::NEG_INFINITY, f32::max),
        fold(|c| c.1, f32::NEG_INFINITY, f32::max),
    ])
}

/// A person chosen by index keeps where their face is on the oriented canvas,
/// so the mask is found again, and written as an XMP People mask, without
/// the index.
pub(super) fn with_person_reference(
    options: &PeopleMaskOptions,
    candidates: &[FacePartCandidate],
) -> PeopleMaskOptions {
    let mut options = options.clone();
    if options.all_people {
        options.reference = None;
    } else if let Some(face) = options
        .person_index
        .and_then(|index| candidates.iter().find(|face| face.person_index == index))
    {
        let [x, y, width, height] = face.bbox;
        options.reference = Some(redlnx_common::PersonReference {
            point: Some([x + width / 2.0, y + height / 2.0]),
            bounds: Some([x, y, x + width, y + height]),
        });
    }
    options
}

impl super::FacePartSelection {
    pub(super) fn project_boxes(&mut self, transform: &redlnx_common::TransformSettings) {
        self.display_boxes = self
            .candidates
            .iter()
            .map(|face| display_box(face.bbox, (self.width, self.height), transform))
            .collect();
    }
}
