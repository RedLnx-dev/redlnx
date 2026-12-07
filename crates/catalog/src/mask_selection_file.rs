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

//! Raster references in a photo's `.redlnx` sidecar.
//!
//! XMP `crs` has a Subject mask but no place for the selected pixels, and a
//! raster does not belong in a text sidecar. The XMP keeps the interop-safe
//! Subject mask; this section, one record per mask keyed by the `crs:MaskID`
//! that round-trips through the XMP, carries the reference to the raster asset
//! and the RedLnx-only amounts.
//!
//! The bytes live under `masks/<rasterKey>.<encoding>` beside the sidecar,
//! addressed by content. Legacy click selections use PNG; semantic layers use
//! lossless f32 weights so the reopened edit selects the same area.
//!
//! The writer rewrites the whole document, so it reads the sidecar first and
//! puts back what it does not own. Each save replaces its owner slice. A version
//! the edit stops binding stays as a superseded record while a history step
//! cites it, so undo can bind it again. An asset no record or citation in the
//! folder references is collected by [`collect_unreferenced_assets`].

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use redlnx_common::mask_asset_path::MaskAssetEncoding;

use crate::collateral_path::COLLATERAL_FILE_EXT;
use crate::error::Result;
use crate::sidecar_file::{read_sidecar, write_sidecar};

pub const MASK_SELECTION_SCHEMA_VERSION: u32 = 1;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "camelCase")]
pub enum SemanticRasterKind {
    Subject,
    Background,
    Sky,
    Depth,
    // Every landscape plane a mask reads is kept, the vegetation beside the
    // sky included: a reopened edit then selects as it was saved without
    // running the landscape model again.
    Mountains,
    Water,
    Vegetation,
    NaturalGround,
    ArtificialGround,
    Architecture,
    /// The people the hair matting drew beside the sky, at the photo's size:
    /// the sky's edge against them. Kept when it was drawn; a Sky without it
    /// reopens as it was.
    People,
    /// The sky matted over its edge and the crowns near it (ViTMatte-B): the
    /// Sky mask's selection where it was drawn. Kept when it was drawn; a Sky
    /// without it reopens as it was.
    SkyEdge,
}

/// One click selection or semantic raster reference.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaskSelectionRecord {
    pub schema_version: u32,
    /// Absent on master/legacy records; variants own independent binding slices.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant_id: Option<uuid::Uuid>,
    /// Geometry actually used by a semantic producer, never relabeled at save.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geometry_key: Option<String>,
    /// The mask's `crs:MaskID` — the join key that survives the XMP round-trip.
    pub mask_id: String,
    /// Content address of the raster asset (its file name, without extension).
    pub raster_key: String,
    pub width: u32,
    pub height: u32,
    /// Skin-tone correction amount (0-100) carried on this mask.
    #[serde(default)]
    pub skin_tone: f32,
    /// Absent on legacy click selections. Semantic records bind a family; a
    /// nonempty mask_id additionally binds a DepthRange's exact depth_ref.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub semantic_kind: Option<SemanticRasterKind>,
    #[serde(default, skip_serializing_if = "is_png8")]
    pub asset_encoding: MaskAssetEncoding,
    /// The producer that drew the raster (`redlnx_app::mask_selection::
    /// producer_identity`). Absent on records written before it was kept: those
    /// are reused as they are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub producer: Option<String>,
    /// A version the edit no longer binds, kept because a history step cites
    /// it or, for comparison, because another producer replaced it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub superseded: bool,
}

fn is_png8(encoding: &MaskAssetEncoding) -> bool {
    *encoding == MaskAssetEncoding::Png8
}

fn is_false(value: &bool) -> bool {
    !*value
}

impl MaskSelectionRecord {
    pub fn asset_file_name(&self) -> String {
        format!("{}.{}", self.raster_key, self.asset_encoding.extension())
    }

    pub fn new(
        mask_id: String,
        raster_key: String,
        width: u32,
        height: u32,
        skin_tone: f32,
    ) -> Self {
        Self {
            schema_version: MASK_SELECTION_SCHEMA_VERSION,
            variant_id: None,
            geometry_key: None,
            mask_id,
            raster_key,
            width,
            height,
            skin_tone,
            semantic_kind: None,
            asset_encoding: MaskAssetEncoding::Png8,
            producer: None,
            superseded: false,
        }
    }

    pub fn semantic(
        kind: SemanticRasterKind,
        mask_id: String,
        raster_key: String,
        width: u32,
        height: u32,
    ) -> Self {
        Self {
            schema_version: MASK_SELECTION_SCHEMA_VERSION,
            variant_id: None,
            geometry_key: None,
            mask_id,
            raster_key,
            width,
            height,
            skin_tone: 0.0,
            semantic_kind: Some(kind),
            asset_encoding: MaskAssetEncoding::F32Le,
            producer: None,
            superseded: false,
        }
    }
}

/// Read the raster references recorded for the photo whose sidecar is `path`.
/// A missing sidecar is not an error.
pub fn read_mask_selections(path: &Path) -> Result<Vec<MaskSelectionRecord>> {
    Ok(read_sidecar(path)?.selections)
}

/// Replace the raster-reference section of `path` with `records`, preserving the
/// history and variant sections around it.
pub fn write_mask_selections(path: &Path, records: &[MaskSelectionRecord]) -> Result<()> {
    let mut document = read_sidecar(path)?;
    if document.selections == records {
        return Ok(());
    }
    document.selections = records.to_vec();
    write_sidecar(path, &document)?;
    Ok(())
}

/// Replace one owner's current bindings without losing other variants or the
/// exact selections referenced by saved history and variant develop events.
pub fn write_mask_selections_for_owner(
    path: &Path,
    owner: Option<uuid::Uuid>,
    records: &[MaskSelectionRecord],
) -> Result<Vec<MaskSelectionRecord>> {
    write_mask_selections_for_owner_with(path, owner, records, MaskSelectionWrite::default())
}

/// How an owner's write treats the versions it no longer binds.
#[derive(Debug, Clone, Copy)]
pub struct MaskSelectionWrite {
    /// The records are the rasters a producer bound for the newest saved
    /// state: that history step cites them as its own.
    pub cite_latest_step: bool,
    /// Keep the version another producer replaced, for comparison. Off past
    /// the folder's space threshold; a version a step cites is kept anyway.
    pub keep_replaced_versions: bool,
}

impl Default for MaskSelectionWrite {
    fn default() -> Self {
        Self {
            cite_latest_step: false,
            keep_replaced_versions: true,
        }
    }
}

/// [`write_mask_selections_for_owner`] with its version policy. A version the
/// owner stops binding stays, marked superseded, while a history step cites
/// its asset; a click's id names one raster, so a new record for it replaces
/// the old one. The newest record of a slot comes last.
pub fn write_mask_selections_for_owner_with(
    path: &Path,
    owner: Option<uuid::Uuid>,
    records: &[MaskSelectionRecord],
    write: MaskSelectionWrite,
) -> Result<Vec<MaskSelectionRecord>> {
    let mut document = read_sidecar(path)?;
    let mut changed = false;
    if write.cite_latest_step
        && owner.is_none()
        && let Some(latest) = document.history.iter_mut().max_by(|left, right| {
            (left.occurred_at, left.sequence, &left.step_id).cmp(&(
                right.occurred_at,
                right.sequence,
                &right.step_id,
            ))
        })
    {
        for name in records.iter().map(MaskSelectionRecord::asset_file_name) {
            if !latest.mask_assets.contains(&name) {
                latest.mask_assets.push(name);
                changed = true;
            }
        }
    }
    let mut history_ids = HashSet::new();
    for step in &document.history {
        collect_click_ids(&step.adjustments, &mut history_ids);
    }
    for event in &document.variants {
        match &event.change {
            crate::photo_variant_file::PhotoVariantChange::Create { adjustments, .. }
            | crate::photo_variant_file::PhotoVariantChange::Develop { adjustments, .. } => {
                collect_click_ids(adjustments, &mut history_ids);
            }
            _ => {}
        }
    }
    let cited: HashSet<&str> = document
        .history
        .iter()
        .flat_map(|step| step.mask_assets.iter().map(String::as_str))
        .collect();
    let same_slot = |left: &MaskSelectionRecord, right: &MaskSelectionRecord| {
        left.semantic_kind == right.semantic_kind && left.mask_id == right.mask_id
    };
    let mut compared = HashSet::new();
    // Newest first, so the version kept per replaced producer is its last.
    let mut kept: Vec<MaskSelectionRecord> = Vec::new();
    for previous in document.selections.iter().rev() {
        if previous.variant_id != owner {
            kept.push(previous.clone());
            continue;
        }
        let rewritten: Vec<_> = records
            .iter()
            .filter(|record| same_slot(record, previous))
            .collect();
        if rewritten.iter().any(|record| {
            record.raster_key == previous.raster_key && record.geometry_key == previous.geometry_key
        }) {
            continue;
        }
        let cites = cited.contains(previous.asset_file_name().as_str());
        let keep = if previous.semantic_kind.is_none() {
            rewritten.is_empty() && (cites || history_ids.contains(&previous.mask_id))
        } else {
            cites
                || (write.keep_replaced_versions
                    && previous.producer.is_some()
                    && !rewritten.is_empty()
                    && rewritten
                        .iter()
                        .all(|record| record.producer != previous.producer)
                    && compared.insert((
                        previous.semantic_kind,
                        previous.mask_id.clone(),
                        previous.producer.clone(),
                    )))
        };
        if keep {
            let mut version = previous.clone();
            version.superseded = true;
            kept.push(version);
        }
    }
    kept.reverse();
    let mut merged = kept;
    merged.extend(records.iter().cloned().map(|mut record| {
        record.variant_id = owner;
        record
    }));
    // Stable: within a slot the versions keep their age, the newest last.
    merged.sort_by(|left, right| {
        (left.variant_id, left.mask_id.as_str(), left.semantic_kind).cmp(&(
            right.variant_id,
            right.mask_id.as_str(),
            right.semantic_kind,
        ))
    });
    if changed || document.selections != merged {
        document.selections = merged.clone();
        write_sidecar(path, &document)?;
    }
    Ok(merged)
}

/// Duplicate references only; the content-addressed raster assets stay shared.
pub fn clone_mask_selection_owner(
    path: &Path,
    source_owner: Option<uuid::Uuid>,
    target_owner: uuid::Uuid,
) -> Result<usize> {
    let source: Vec<_> = read_mask_selections(path)?
        .into_iter()
        .filter(|record| record.variant_id == source_owner)
        .collect();
    let count = source.len();
    write_mask_selections_for_owner(path, Some(target_owner), &source)?;
    Ok(count)
}

fn collect_click_ids(adjustments: &redlnx_common::DevelopSettings, ids: &mut HashSet<String>) {
    fn collect(mask: &redlnx_common::Mask, ids: &mut HashSet<String>) {
        match mask {
            redlnx_common::Mask::Subject(subject) if subject.owns_raster() => {
                ids.insert(subject.id.clone());
            }
            redlnx_common::Mask::Combined(combined) => {
                for component in &combined.components {
                    collect(component, ids);
                }
            }
            _ => {}
        }
    }
    for subject in &adjustments.subject_masks {
        if subject.owns_raster() {
            ids.insert(subject.id.clone());
        }
    }
    for mask in &adjustments.masks {
        collect(mask, ids);
    }
}

/// Raster file names the sidecars in `sidecar_dir` still reference, by a record
/// or a history step's citation, ignoring the sidecars listed in `except`.
///
/// Assets are content-addressed and shared across the folder, so no single
/// sidecar can decide. An unreadable sidecar aborts the answer: it must never
/// narrow the keeper set, because what falls out of it gets erased.
pub fn referenced_rasters(
    sidecar_dir: &Path,
    except: &HashSet<PathBuf>,
) -> Result<HashSet<String>> {
    let mut referenced = HashSet::new();
    if !sidecar_dir.is_dir() {
        return Ok(referenced);
    }
    for entry in std::fs::read_dir(sidecar_dir)? {
        let path = entry?.path();
        let is_sidecar = path
            .extension()
            .is_some_and(|extension| extension == COLLATERAL_FILE_EXT);
        if !is_sidecar || except.contains(&path) {
            continue;
        }
        let document = read_sidecar(&path)?;
        referenced.extend(
            document
                .selections
                .iter()
                .map(MaskSelectionRecord::asset_file_name),
        );
        referenced.extend(
            document
                .history
                .into_iter()
                .flat_map(|step| step.mask_assets),
        );
    }
    Ok(referenced)
}

/// Delete raster assets in `asset_dir` that no live record references any more.
///
/// The keeper set comes from the caller ([`referenced_rasters`]): assets are
/// shared across the folder. Returns how many files were removed.
pub fn collect_unreferenced_assets(
    asset_dir: &Path,
    referenced: &HashSet<String>,
) -> Result<usize> {
    collect_unreferenced_assets_older_than(asset_dir, referenced, std::time::Duration::ZERO)
}

/// [`collect_unreferenced_assets`] sparing the files written in the last
/// `min_age`: a save writes its asset before the record that names it, so a
/// sweep running beside it must not take the new file.
pub fn collect_unreferenced_assets_older_than(
    asset_dir: &Path,
    referenced: &HashSet<String>,
    min_age: std::time::Duration,
) -> Result<usize> {
    if !asset_dir.exists() {
        return Ok(0);
    }
    let mut removed = 0;
    for entry in std::fs::read_dir(asset_dir)? {
        let path = entry?.path();
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string());
        let settled = || {
            min_age.is_zero()
                || std::fs::metadata(&path)
                    .and_then(|metadata| metadata.modified())
                    .is_ok_and(|modified| modified.elapsed().is_ok_and(|age| age >= min_age))
        };
        if path.is_file()
            && name.is_some_and(|name| {
                (name.ends_with(".png") || name.ends_with(".f32")) && !referenced.contains(&name)
            })
            && settled()
        {
            std::fs::remove_file(&path)?;
            removed += 1;
        }
    }
    Ok(removed)
}

#[cfg(test)]
#[path = "mask_selection_file_tests.rs"]
mod tests;
