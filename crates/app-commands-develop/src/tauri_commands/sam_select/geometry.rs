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

use super::{SamClickPoint, SamSelectionBox};
use redlnx_ml::{SamPrompt, SamPromptBox, SamPromptPoint};

/// Invert the whole display chain for one clicked point.
///
/// The click lands on the final frame; the model reads the preview base, which
/// precedes every geometry row. The render applies `orientation`, then
/// `transform` (crop, straighten, perspective, flips), so the inverse runs
/// transform first, on the displayed dimensions, then orientation, mirroring
/// `op_table`.
///
/// Lens distortion is not inverted: it applies upstream of both rows and
/// `prepare_subject_input` gives the model the same corrected base.
fn display_to_source(
    x: f32,
    y: f32,
    exif_orientation: u16,
    displayed: (u32, u32),
    transform: &redlnx_common::TransformSettings,
) -> (f32, f32) {
    let (pre_geometry_x, pre_geometry_y) =
        redlnx_render::operators::geometry::transform::display_to_pre_geometry_normalized(
            x,
            y,
            displayed.0,
            displayed.1,
            transform,
        )
        .unwrap_or((x, y));
    redlnx_render::operators::orientation::display_to_source_normalized(
        pre_geometry_x,
        pre_geometry_y,
        exif_orientation,
    )
}

pub(super) fn source_prompt(
    points: Vec<SamClickPoint>,
    selection_box: Option<SamSelectionBox>,
    exif_orientation: u16,
    displayed: (u32, u32),
    transform: &redlnx_common::TransformSettings,
) -> SamPrompt {
    let points = points
        .into_iter()
        .map(|point| {
            let (x, y) =
                display_to_source(point.x, point.y, exif_orientation, displayed, transform);
            SamPromptPoint {
                x,
                y,
                positive: point.positive,
            }
        })
        .collect();
    let selection_box = selection_box.map(|selection_box| {
        let first = display_to_source(
            selection_box.left,
            selection_box.top,
            exif_orientation,
            displayed,
            transform,
        );
        let second = display_to_source(
            selection_box.right,
            selection_box.bottom,
            exif_orientation,
            displayed,
            transform,
        );
        SamPromptBox {
            left: first.0.min(second.0),
            top: first.1.min(second.1),
            right: first.0.max(second.0),
            bottom: first.1.max(second.1),
        }
    });
    SamPrompt {
        points,
        selection_box,
    }
}
