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

//! The document a photo's `.redlnx` sidecar contains, and the only code that
//! reads or writes it.
//!
//! Plain JSON, one file per photo: the develop history steps, the
//! photo-variant events and the click-selection masks whose rasters the XMP
//! cannot hold, in named sections so a writer touching one section never drops
//! the others. No framing or compression: a save rewrites only this photo's
//! steps. A serialized document past `SIDECAR_MAX_BYTES` fails instead of
//! being written.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::cull_choice::CullRecord;
use crate::error::{CatalogError, Result};
use crate::history_file::HistoryStep;
use crate::mask_selection_file::MaskSelectionRecord;
use crate::photo_variant_file::PhotoVariantEvent;

pub const SIDECAR_SCHEMA_VERSION: u32 = 1;
pub(crate) const SIDECAR_MAX_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SidecarDocument {
    pub schema_version: u32,
    #[serde(default)]
    pub history: Vec<HistoryStep>,
    #[serde(default)]
    pub variants: Vec<PhotoVariantEvent>,
    /// Click-selection masks: the reference to each raster asset plus the
    /// RedLnx-native amounts that have no XMP counterpart. The raster bytes
    /// live beside this file under `masks/`, never in it.
    #[serde(default)]
    pub selections: Vec<MaskSelectionRecord>,
    /// Each save of the photo from the Cull page, so the choice travels with
    /// the folder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cull: Vec<CullRecord>,
}

impl Default for SidecarDocument {
    fn default() -> Self {
        Self {
            schema_version: SIDECAR_SCHEMA_VERSION,
            history: Vec::new(),
            variants: Vec::new(),
            selections: Vec::new(),
            cull: Vec::new(),
        }
    }
}

pub(crate) fn read_sidecar(path: &Path) -> Result<SidecarDocument> {
    if !path.exists() {
        return Ok(SidecarDocument::default());
    }
    let document: SidecarDocument = serde_json::from_slice(&std::fs::read(path)?)?;
    if document.schema_version != SIDECAR_SCHEMA_VERSION {
        return Err(CatalogError::Invalid(format!(
            "unsupported sidecar schema {} in {}",
            document.schema_version,
            path.display()
        )));
    }
    Ok(document)
}

/// Replace the sidecar with `document`, atomically. The collateral directory is
/// created here because this is the only writer that knows the resolved path.
pub(crate) fn write_sidecar(path: &Path, document: &SidecarDocument) -> Result<u64> {
    let mut bytes = serde_json::to_vec_pretty(document)?;
    bytes.push(b'\n');
    if bytes.len() > SIDECAR_MAX_BYTES {
        return Err(CatalogError::Invalid(format!(
            "sidecar {} would be {} bytes, over the {SIDECAR_MAX_BYTES} byte ceiling",
            path.display(),
            bytes.len()
        )));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    redlnx_common::canonical_io::atomic_write_canonical(path, &bytes)?;
    Ok(bytes.len() as u64)
}

/// Bring the history steps, copy events and Cull saves of the sidecar at
/// `from` into the one at `to`, each once. Click selections stay behind: their
/// rasters are not part of the document. Returns whether `to` changed.
pub fn merge_sidecar(from: &Path, to: &Path) -> Result<bool> {
    if from == to || !from.is_file() {
        return Ok(false);
    }
    let incoming = read_sidecar(from)?;
    let mut document = read_sidecar(to)?;
    let before = (
        document.history.len(),
        document.variants.len(),
        document.cull.len(),
    );
    // A step both hold and only one names keeps the name.
    let names: HashMap<&str, &String> = incoming
        .history
        .iter()
        .filter_map(|step| Some((step.step_id.as_str(), step.label.as_ref()?)))
        .collect();
    let mut named = false;
    for step in &mut document.history {
        if step.label.is_none()
            && let Some(name) = names.get(step.step_id.as_str())
        {
            step.label = Some((*name).clone());
            named = true;
        }
    }
    let steps: HashSet<String> = document
        .history
        .iter()
        .map(|step| step.step_id.clone())
        .collect();
    document.history.extend(
        incoming
            .history
            .into_iter()
            .filter(|step| !steps.contains(&step.step_id)),
    );
    let events: HashSet<String> = document
        .variants
        .iter()
        .map(|event| event.event_id.clone())
        .collect();
    document.variants.extend(
        incoming
            .variants
            .into_iter()
            .filter(|event| !events.contains(&event.event_id)),
    );
    let sessions: HashSet<uuid::Uuid> = document
        .cull
        .iter()
        .map(|record| record.session_id)
        .collect();
    document.cull.extend(
        incoming
            .cull
            .into_iter()
            .filter(|record| !sessions.contains(&record.session_id)),
    );
    let after = (
        document.history.len(),
        document.variants.len(),
        document.cull.len(),
    );
    let changed = named || before != after;
    if changed {
        write_sidecar(to, &document)?;
    }
    Ok(changed)
}

pub(crate) fn sidecar_bytes_on_disk(path: &Path) -> u64 {
    std::fs::metadata(path).map_or(0, |metadata| metadata.len())
}
