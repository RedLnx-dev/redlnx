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

//! Editor saves own the masks in their opening snapshot, including deletions.
//! Masks outside that snapshot retain the merge writer's preservation contract.

use super::{
    XmpWriter, document::*, embedded_seed, in_sensor_frame, mask_groups::remove_corrections,
    masks::*, read_existing_xmp,
};
use redlnx_common::{DevelopSettings, Result, mask_codec::mask_id};
use std::{collections::HashSet, path::Path};

fn mask_ids(adj: &DevelopSettings) -> HashSet<String> {
    let mut ids = HashSet::new();
    if let Some(mask) = &adj.sky_mask {
        ids.insert(mask.id.clone());
    }
    ids.extend(adj.subject_masks.iter().map(|mask| mask.id.clone()));
    if let Some(mask) = &adj.background_mask {
        ids.insert(mask.id.clone());
    }
    ids.extend(adj.masks.iter().map(|mask| mask_id(mask).to_string()));
    ids
}

fn item_id_is_deleted(item: &str, deleted: &HashSet<String>) -> bool {
    ["crs:MaskID", "crs:MaskSyncID"]
        .into_iter()
        .filter_map(|key| extract_attr_from_fragment(item, key))
        .any(|id| deleted.contains(&id))
}

fn remove_deleted_flat_masks(content: &str, deleted: &HashSet<String>) -> String {
    let mut out = content.to_string();
    for item in extract_mask_items(content) {
        if item_id_is_deleted(&item, deleted) {
            out = out.replacen(&item, "", 1);
        }
    }
    if !mask_blocks_contain_items(&out) {
        strip_mask_blocks(&out)
    } else {
        out
    }
}

fn mask_blocks_contain_items(content: &str) -> bool {
    let mut search_from = 0;
    while let Some(start_rel) = content[search_from..].find("<crs:Mask>") {
        let start = search_from + start_rel + "<crs:Mask>".len();
        let Some(end_rel) = content[start..].find("</crs:Mask>") else {
            return true;
        };
        if content[start..start + end_rel].contains("<rdf:li") {
            return true;
        }
        search_from = start + end_rel + "</crs:Mask>".len();
    }
    false
}

impl XmpWriter {
    /// Removes only mask IDs explicitly deleted relative to the editor baseline.
    pub fn write_editor(
        &self,
        path: &Path,
        adjustments: &DevelopSettings,
        baseline: &DevelopSettings,
    ) -> Result<()> {
        let _guard = redlnx_common::canonical_io::lock_canonical_path(path)?;
        let current = mask_ids(adjustments);
        let deleted = mask_ids(baseline)
            .difference(&current)
            .cloned()
            .collect::<HashSet<_>>();
        let existing = read_existing_xmp(path)?.or_else(|| embedded_seed(path));
        let orientation = self.frame_orientation(adjustments, existing.as_deref());
        let sensor = in_sensor_frame(adjustments, orientation);
        let mut content = match existing {
            Some(existing) => {
                let existing = remove_deleted_flat_masks(&existing, &deleted);
                let existing = remove_corrections(&existing, &deleted);
                self.merge_or_generate(&existing, &sensor)
            }
            None => self.generate_xmp(&sensor),
        };
        // The merge keeps a sidecar's Upright mode against a style; the editor's
        // own mode must replace it, or a mode turned off returns on reopen and
        // re-solves on the neutral sliders.
        content = set_description_attr(
            &content,
            "crs:UprightMode",
            &super::camera::encode_upright_mode(&sensor.transform.upright_mode),
        );
        content = Self::declare_orientation(
            content,
            orientation,
            adjustments.transform.orientation.is_some(),
        );
        // The historical typed mask slots cannot express the editor's cross-kind
        // stack order. This additive sequence lets only RedLnx editor sidecars
        // reconstruct that order while foreign/ordinary XMP keeps slot routing.
        let stack_order = adjustments
            .masks
            .iter()
            .map(|mask| mask_id(mask).to_string())
            .collect::<Vec<_>>();
        if !stack_order.is_empty() {
            content = set_description_attr(&content, "xmlns:redlnx", super::REDLNX_NATIVE_NS);
        }
        content = replace_prefixed_sequence_block(&content, "redlnx:MaskStackOrder", &stack_order);
        content = self.stamp_render_version(content);
        if let Some(raw_filename) = super::find_raw_filename_for_xmp(path) {
            content = set_description_attr(&content, "crs:RawFileName", &raw_filename);
        }
        redlnx_common::canonical_io::atomic_write_canonical(path, content.as_bytes())
            .map_err(redlnx_common::PhotoStyleError::Io)?;
        Ok(())
    }
}
