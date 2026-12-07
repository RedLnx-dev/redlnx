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

use redlnx_catalog::mask_selection_file::MaskSelectionRecord;
use redlnx_common::{DevelopSettings, Mask};
use std::collections::HashSet;

/// Masks drawn from their own raster (clicks, people parts, objects) the edit
/// references, top-level slot and nested.
pub fn click_selection_ids(adjustments: &DevelopSettings) -> Vec<String> {
    let mut ids: Vec<String> = adjustments
        .subject_masks
        .iter()
        .filter(|subject| subject.owns_raster())
        .map(|subject| subject.id.clone())
        .collect();
    fn collect(mask: &Mask, ids: &mut Vec<String>) {
        match mask {
            Mask::Subject(subject) if subject.owns_raster() => ids.push(subject.id.clone()),
            Mask::Combined(combined) => {
                for child in &combined.components {
                    collect(child, ids);
                }
            }
            _ => {}
        }
    }
    for mask in &adjustments.masks {
        collect(mask, &mut ids);
    }
    ids.sort();
    ids.dedup();
    ids
}

/// Selections drawn again from their own prompt (a person's parts, an object).
pub fn regenerable_selection_ids(adjustments: &DevelopSettings) -> HashSet<String> {
    click_selection_ids(adjustments)
        .into_iter()
        .filter(|id| {
            find_subject(adjustments, id).is_some_and(|subject| !subject.selection.is_subject())
        })
        .collect()
}

/// The geometry key an exact selection is saved under. A selection drawn from
/// its own prompt adds a digest of that prompt, so a raster made for other
/// parts or another gesture under the same id does not come back.
pub fn selection_geometry_key(
    adjustments: &DevelopSettings,
    mask_id: &str,
    geometry: &str,
) -> String {
    match find_subject(adjustments, mask_id).filter(|subject| !subject.selection.is_subject()) {
        Some(subject) => {
            let prompt = serde_json::to_vec(&(&subject.selection, &subject.people_options))
                .unwrap_or_default();
            format!("{geometry}+{}", &blake3::hash(&prompt).to_hex()[..16])
        }
        None => geometry.to_string(),
    }
}

fn find_subject<'a>(
    adjustments: &'a DevelopSettings,
    mask_id: &str,
) -> Option<&'a redlnx_common::SubjectMask> {
    adjustments
        .subject_masks
        .iter()
        .find(|subject| subject.id == mask_id)
        .or_else(|| {
            adjustments
                .masks
                .iter()
                .find_map(|mask| subject_in_tree(mask, mask_id))
        })
}

/// The skin-tone amount carried by the mask `mask_id`, or `None` when no mask
/// in this edit owns that id (a stale binding, or the depth producer's base
/// key — which is bound by id but is not a user mask).
pub(super) fn selection_skin_tone(adjustments: &DevelopSettings, mask_id: &str) -> Option<f32> {
    if let Some(subject) = adjustments
        .subject_masks
        .iter()
        .find(|subject| subject.id == mask_id)
    {
        return Some(subject.adjustments.skin_tone);
    }
    adjustments.masks.iter().find_map(|mask| {
        subject_in_tree(mask, mask_id).map(|subject| subject.adjustments.skin_tone)
    })
}

pub(super) fn subject_in_tree<'a>(
    mask: &'a Mask,
    mask_id: &str,
) -> Option<&'a redlnx_common::SubjectMask> {
    match mask {
        Mask::Subject(subject) if subject.id == mask_id => Some(subject),
        Mask::Combined(combined) => combined
            .components
            .iter()
            .find_map(|child| subject_in_tree(child, mask_id)),
        _ => None,
    }
}

fn subject_in_tree_mut<'a>(
    mask: &'a mut Mask,
    mask_id: &str,
) -> Option<&'a mut redlnx_common::SubjectMask> {
    match mask {
        Mask::Subject(subject) if subject.id == mask_id => Some(subject),
        Mask::Combined(combined) => combined
            .components
            .iter_mut()
            .find_map(|child| subject_in_tree_mut(child, mask_id)),
        _ => None,
    }
}

/// Put a recorded selection back into the list the render consumes, carrying
/// its native amount. Order among restored selections follows the sidecar; the
/// original interleaving with XMP masks is not recoverable once the XMP
/// slot split them, and inventing one would be worse than appending.
pub(super) fn rehydrate_mask(
    adjustments: &mut DevelopSettings,
    record: &MaskSelectionRecord,
    restore_native_amounts: bool,
) -> bool {
    if let Some(index) = adjustments
        .subject_masks
        .iter()
        .position(|subject| subject.id == record.mask_id)
    {
        let mut subject = adjustments.subject_masks.remove(index);
        if restore_native_amounts {
            subject.adjustments.skin_tone = record.skin_tone;
        }
        adjustments.masks.push(Mask::Subject(subject));
        return true;
    }
    for mask in adjustments.masks.iter_mut() {
        if let Some(subject) = subject_in_tree_mut(mask, &record.mask_id) {
            if restore_native_amounts {
                subject.adjustments.skin_tone = record.skin_tone;
            }
            return true;
        }
    }
    false
}
