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

use super::NOT_DRAWN;
use redlnx_common::{DevelopSettings, Mask, SubjectMask, SubjectSelection};
use redlnx_engine::raster_store::RasterStore;

/// The enabled masks the edit draws from their own prompt, nested included.
pub(crate) fn drawable_selections(adjustments: &DevelopSettings) -> Vec<SubjectMask> {
    fn collect(masks: &[Mask], out: &mut Vec<SubjectMask>) {
        for mask in masks {
            match mask {
                Mask::Subject(subject) if subject.enabled && is_drawable(subject) => {
                    out.push(subject.clone())
                }
                Mask::Combined(combined) if combined.enabled => collect(&combined.components, out),
                _ => {}
            }
        }
    }
    let mut out: Vec<SubjectMask> = adjustments
        .subject_masks
        .iter()
        .filter(|subject| subject.enabled && is_drawable(subject))
        .cloned()
        .collect();
    collect(&adjustments.masks, &mut out);
    out
}

fn is_drawable(subject: &SubjectMask) -> bool {
    match &subject.selection {
        SubjectSelection::People => {
            let options = &subject.people_options;
            options.all_people || options.person_index.is_some() || options.reference.is_some()
        }
        SubjectSelection::Object(prompt) => !prompt.points.is_empty(),
        SubjectSelection::Subject => false,
    }
}

/// The drawable selections `store` has no raster for and has not failed on.
pub(crate) fn pending(store: &RasterStore, adjustments: &DevelopSettings) -> Vec<SubjectMask> {
    drawable_selections(adjustments)
        .into_iter()
        .filter(|subject| {
            store.bound_mask_entry(&subject.id).is_none()
                && !store
                    .unavailable_mask_reason(&subject.id)
                    .is_some_and(|reason| reason.starts_with(NOT_DRAWN))
        })
        .collect()
}
