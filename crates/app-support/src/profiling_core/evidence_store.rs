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

//! Durable evidence archive: the only store a pack refits from.
//!
//! A record is a photo revision (content fingerprint + variant + edit
//! revision) plus the quantized state/target the projection reads and, for
//! records mined by the pack pipeline, the full [`DumpedSample`] the fit
//! consumes. Pack membership travels here so a later collection can be joined
//! by refitting the signature over old + new samples instead of averaging
//! profiles. Records written before membership existed stay readable and are
//! never claimed as belonging to a pack.

use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use redlnx_common::{DevelopSettings, ImageFeatures, MaskSummaryEntry};
use redlnx_engine::adaptive_model::{EditProvenance, normalized_slider_values};
use serde::{Deserialize, Serialize};

use super::sample_dump::DumpedSample;

pub const EVIDENCE_FILE_NAME: &str = "evidence-v1.zst";
pub const EVIDENCE_SCHEMA_VERSION: u32 = 1;
const FEATURE_SCHEMA_ID: &str = "adaptive-context-v1";
const EDIT_SCHEMA_ID: &str = "lr-sliders-60-v1";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvidenceRecord {
    pub profile: String,
    pub content_fingerprint: String,
    pub raw_path_hint: String,
    pub variant_key: String,
    pub edit_revision_hash: String,
    pub feature_schema_id: String,
    pub edit_schema_id: String,
    pub state_u16: Vec<u16>,
    pub state_missing: Vec<u8>,
    pub target_u16: Vec<u16>,
    pub black_and_white: bool,
    pub camera_profile: String,
    pub crop: Option<[u16; 5]>,
    pub mask_summary: Vec<MaskSummaryEntry>,
    pub provenance: EditProvenance,
    pub effective_weight_u16: u16,
    pub reason_bits: u32,
    pub valid_from: i64,
    pub superseded_by: Option<String>,
    /// Pack this revision was mined for. `None` on legacy records and on
    /// non-pack runs; absence means "not a member", never "member of the pack
    /// being joined".
    #[serde(default)]
    pub pack_id: Option<String>,
    /// Stable source ids of the collections this revision belongs to. A photo
    /// shared by two collections carries both.
    #[serde(default)]
    pub collection_source_ids: Vec<String>,
    /// The fit input, verbatim. Without it a record can be projected and read
    /// but cannot be refitted, which is what makes a legacy pack refuse a join.
    #[serde(default)]
    pub sample: Option<DumpedSample>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct EvidenceArchive {
    version: u32,
    records: Vec<EvidenceRecord>,
}

pub struct EvidenceSampleInput<'a> {
    pub raw_path: &'a str,
    pub content_fingerprint: String,
    pub variant_key: &'a str,
    pub feature_row: &'a [f32],
    pub adjustments: &'a DevelopSettings,
    pub image_features: &'a ImageFeatures,
    pub provenance: EditProvenance,
    pub weight: f32,
    pub valid_from: i64,
}

impl EvidenceRecord {
    pub fn from_sample(input: EvidenceSampleInput<'_>) -> Result<Self, String> {
        let EvidenceSampleInput {
            raw_path,
            content_fingerprint,
            variant_key,
            feature_row,
            adjustments,
            image_features: _,
            provenance,
            weight,
            valid_from,
        } = input;
        let canonical = serde_json::to_value(adjustments)
            .and_then(|value| serde_json::to_vec(&value))
            .map_err(|e| format!("canonical adjustments: {e}"))?;
        let edit_revision_hash =
            redlnx_core::content_identity::fingerprint_bytes_tagged(&canonical);
        let (state_u16, state_missing) = quantize_state(feature_row);
        let target_u16 = normalized_slider_values(adjustments)
            .into_iter()
            .map(quantize_unit)
            .collect();
        let reason_bits = provenance_reason_bits(&provenance);
        Ok(Self {
            profile: "alter-ego".into(),
            content_fingerprint,
            raw_path_hint: raw_path.into(),
            variant_key: variant_key.into(),
            edit_revision_hash,
            feature_schema_id: FEATURE_SCHEMA_ID.into(),
            edit_schema_id: EDIT_SCHEMA_ID.into(),
            state_u16,
            state_missing,
            target_u16,
            black_and_white: adjustments.is_blackwhite(),
            camera_profile: format!("{:?}", adjustments.camera_profile),
            crop: None,
            mask_summary: adjustments.mask_summary(),
            provenance,
            effective_weight_u16: quantize_unit(weight),
            reason_bits,
            valid_from,
            superseded_by: None,
            pack_id: None,
            collection_source_ids: Vec::new(),
            sample: None,
        })
    }

    pub fn with_membership(
        mut self,
        pack_id: Option<String>,
        collection_source_ids: Vec<String>,
    ) -> Self {
        self.pack_id = pack_id;
        self.collection_source_ids = unique_sorted(collection_source_ids);
        self
    }

    /// Attach the fit payload that makes this revision refittable.
    pub fn with_sample(mut self, sample: DumpedSample) -> Self {
        self.sample = Some(sample);
        self
    }

    pub fn identity_key(&self) -> (String, String) {
        (self.content_fingerprint.clone(), self.variant_key.clone())
    }
}

fn unique_sorted(values: Vec<String>) -> Vec<String> {
    values
        .into_iter()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// Active pack corpus: the not-superseded revisions of `pack_id`, or of every
/// pack without one, that still carry their fit payload. A pack whose records
/// predate the payload yields an empty corpus — the signal a join must refuse
/// on rather than guess.
pub fn active_pack_samples<'a>(
    records: &'a [EvidenceRecord],
    pack_id: Option<&str>,
) -> Vec<&'a EvidenceRecord> {
    records
        .iter()
        .filter(|record| {
            record.superseded_by.is_none()
                && record.sample.is_some()
                && match pack_id {
                    Some(pack_id) => record.pack_id.as_deref() == Some(pack_id),
                    None => record.pack_id.is_some(),
                }
        })
        .collect()
}

pub fn update_evidence_file(path: &Path, incoming: Vec<EvidenceRecord>) -> Result<usize, String> {
    let mut archive = if path.exists() {
        read_evidence_file(path)?
    } else {
        EvidenceArchive {
            version: EVIDENCE_SCHEMA_VERSION,
            records: Vec::new(),
        }
    };
    for record in incoming {
        if let Some(old) = archive.records.iter_mut().find(|old| {
            old.content_fingerprint == record.content_fingerprint
                && old.variant_key == record.variant_key
                && old.edit_revision_hash == record.edit_revision_hash
        }) {
            merge_membership(old, record.pack_id, record.collection_source_ids);
            if record.sample.is_some() {
                old.sample = record.sample;
            }
            continue;
        }
        for old in archive.records.iter_mut().filter(|old| {
            old.content_fingerprint == record.content_fingerprint
                && old.variant_key == record.variant_key
                && old.superseded_by.is_none()
        }) {
            old.superseded_by = Some(record.edit_revision_hash.clone());
        }
        archive.records.push(record);
    }
    write_archive(path, &archive)?;
    Ok(archive.records.len())
}

/// A second collection over the same photo must not erase the first: the
/// membership sets union, and a pack id is only ever set, never cleared by an
/// incoming record that carries none.
fn merge_membership(
    old: &mut EvidenceRecord,
    incoming_pack_id: Option<String>,
    incoming_collections: Vec<String>,
) {
    if incoming_pack_id.is_some() {
        old.pack_id = incoming_pack_id;
    }
    if incoming_collections.is_empty() {
        return;
    }
    let mut merged = std::mem::take(&mut old.collection_source_ids);
    merged.extend(incoming_collections);
    old.collection_source_ids = unique_sorted(merged);
}

/// Drop the records mined for `pack_id`, once the pack itself is gone.
/// Returns whether the archive held any.
pub fn drop_pack(path: &Path, pack_id: &str) -> Result<bool, String> {
    if !path.exists() {
        return Ok(false);
    }
    let mut archive = read_evidence_file(path)?;
    let before = archive.records.len();
    archive
        .records
        .retain(|record| record.pack_id.as_deref() != Some(pack_id));
    if archive.records.len() == before {
        return Ok(false);
    }
    write_archive(path, &archive)?;
    Ok(true)
}

pub fn evidence_records(path: &Path) -> Result<Vec<EvidenceRecord>, String> {
    Ok(read_evidence_file(path)?.records)
}

/// Reader for the join path, where "no archive yet" is a legitimate state and
/// an empty corpus is the answer the caller must refuse on.
pub fn evidence_records_if_present(path: &Path) -> Result<Vec<EvidenceRecord>, String> {
    if path.exists() {
        evidence_records(path)
    } else {
        Ok(Vec::new())
    }
}

pub fn repack_evidence_file(path: &Path) -> Result<usize, String> {
    let archive = read_evidence_file(path)?;
    let count = archive.records.len();
    write_archive(path, &archive)?;
    Ok(count)
}

fn read_evidence_file(path: &Path) -> Result<EvidenceArchive, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    let mut decoder = zstd::Decoder::new(file).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    decoder.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    let archive: EvidenceArchive = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if archive.version != EVIDENCE_SCHEMA_VERSION {
        return Err(format!("unsupported evidence version {}", archive.version));
    }
    Ok(archive)
}

fn write_archive(path: &Path, archive: &EvidenceArchive) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let bytes = serde_json::to_vec(archive).map_err(|e| e.to_string())?;
    // The whole archive is rewritten after every training, so the level favours
    // speed over size. A frame decodes at any level.
    let mut encoder = zstd::Encoder::new(Vec::new(), 3).map_err(|e| e.to_string())?;
    encoder.write_all(&bytes).map_err(|e| e.to_string())?;
    let compressed = encoder.finish().map_err(|e| e.to_string())?;
    redlnx_common::canonical_io::atomic_write_canonical(path, &compressed)
        .map_err(|e| format!("write {}: {e}", path.display()))
}

fn quantize_state(values: &[f32]) -> (Vec<u16>, Vec<u8>) {
    let mut missing = vec![0u8; values.len().div_ceil(8)];
    let quantized = values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            if value.is_finite() {
                quantize_unit((*value + 1.0) * 0.5)
            } else {
                missing[index / 8] |= 1 << (index % 8);
                0
            }
        })
        .collect();
    (quantized, missing)
}

fn quantize_unit(value: f32) -> u16 {
    (value.clamp(0.0, 1.0) * u16::MAX as f32).round() as u16
}

fn provenance_reason_bits(provenance: &EditProvenance) -> u32 {
    match provenance {
        EditProvenance::Untouched => 1 << 0,
        EditProvenance::Unknown => 1 << 1,
        EditProvenance::AdaptiveProfile => 1 << 2,
        EditProvenance::BridgeApplied => 1 << 3,
        EditProvenance::PresetBulk { .. } => 1 << 4,
        EditProvenance::Adjusted {
            delta_from_preset: Some(_),
        } => 1 << 5,
        EditProvenance::Adjusted {
            delta_from_preset: None,
        } => 0,
    }
}

pub fn evidence_path(alter_ego_dir: &Path) -> PathBuf {
    alter_ego_dir.join(EVIDENCE_FILE_NAME)
}
