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

//! Canonical per-photo develop history: the `history` section of the sidecar.

use std::collections::HashSet;
use std::path::Path;

use chrono::{DateTime, Utc};
use redlnx_common::{AutoStamp, DevelopSettings};
use uuid::Uuid;

use crate::error::{CatalogError, Result};
use crate::sidecar_file::{read_sidecar, sidecar_bytes_on_disk, write_sidecar};

pub const HISTORY_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HistorySource {
    User,
    ImportLr,
    Bridge,
    /// The XMP as changed elsewhere after a RedLnx save.
    External,
    /// The Develop's Auto, as it was put on the photo.
    Auto,
}

impl HistorySource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::ImportLr => "import-lr",
            Self::Bridge => "bridge",
            Self::External => "external",
            Self::Auto => "auto",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryAssetRef {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_fingerprint: Option<String>,
    pub raw_path_hint: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryVariantRef {
    pub key: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_source_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_image_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_global_id: Option<String>,
}

impl HistoryVariantRef {
    pub fn new(
        kind: impl Into<String>,
        label: Option<String>,
        catalog_source_id: Option<Uuid>,
        external_image_id: Option<i64>,
        external_global_id: Option<String>,
        asset: &HistoryAssetRef,
    ) -> Self {
        let kind = kind.into();
        let key = variant_key(
            catalog_source_id,
            external_image_id,
            external_global_id.as_deref(),
            asset.content_fingerprint.as_deref(),
            &asset.raw_path_hint,
            &kind,
            label.as_deref(),
        );
        Self {
            key,
            kind,
            label,
            catalog_source_id,
            external_image_id,
            external_global_id,
        }
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryStep {
    pub schema_version: u32,
    pub step_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_step_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_step_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_source_id: Option<Uuid>,
    pub asset: HistoryAssetRef,
    pub variant: HistoryVariantRef,
    pub occurred_at: DateTime<Utc>,
    pub sequence: i64,
    pub source: HistorySource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_digest: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub source_has_big_data: bool,
    pub adjustment_hash: String,
    pub adjustments: DevelopSettings,
    /// The mask raster assets (`masks/` file names) bound for this state, so
    /// undo binds the same pixels. Not part of the step's identity: a raster a
    /// producer binds after the save is cited by the step it was drawn for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mask_assets: Vec<String>,
    /// What the Auto decided, on the step that put it on the photo. Not part
    /// of the step's identity: `adjustments` already carries the develop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto: Option<AutoStamp>,
}

#[derive(Debug, Clone)]
pub struct HistoryStepInput {
    pub external_step_id: Option<String>,
    pub parent_step_id: Option<String>,
    pub origin_source_id: Option<Uuid>,
    pub asset: HistoryAssetRef,
    pub variant: HistoryVariantRef,
    pub occurred_at: DateTime<Utc>,
    pub sequence: i64,
    pub source: HistorySource,
    pub label: Option<String>,
    pub source_digest: Option<String>,
    pub source_has_big_data: bool,
    pub adjustments: DevelopSettings,
}

impl HistoryStep {
    pub fn from_input(input: HistoryStepInput) -> Result<Self> {
        let adjustment_hash = tagged_hash(&serde_json::to_vec(&input.adjustments)?);
        #[derive(serde::Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Identity<'a> {
            schema_version: u32,
            external_step_id: &'a Option<String>,
            parent_step_id: &'a Option<String>,
            origin_source_id: Option<Uuid>,
            asset: &'a HistoryAssetRef,
            variant: &'a HistoryVariantRef,
            occurred_at: DateTime<Utc>,
            sequence: i64,
            source: HistorySource,
            label: &'a Option<String>,
            source_digest: &'a Option<String>,
            source_has_big_data: bool,
            adjustment_hash: &'a str,
        }
        let identity = Identity {
            schema_version: HISTORY_SCHEMA_VERSION,
            external_step_id: &input.external_step_id,
            parent_step_id: &input.parent_step_id,
            origin_source_id: input.origin_source_id,
            asset: &input.asset,
            variant: &input.variant,
            occurred_at: input.occurred_at,
            sequence: input.sequence,
            source: input.source,
            label: &input.label,
            source_digest: &input.source_digest,
            source_has_big_data: input.source_has_big_data,
            adjustment_hash: &adjustment_hash,
        };
        let step_id = tagged_hash(&serde_json::to_vec(&identity)?);
        Ok(Self {
            schema_version: HISTORY_SCHEMA_VERSION,
            step_id,
            external_step_id: input.external_step_id,
            parent_step_id: input.parent_step_id,
            origin_source_id: input.origin_source_id,
            asset: input.asset,
            variant: input.variant,
            occurred_at: input.occurred_at,
            sequence: input.sequence,
            source: input.source,
            label: input.label,
            source_digest: input.source_digest,
            source_has_big_data: input.source_has_big_data,
            adjustment_hash,
            adjustments: input.adjustments,
            mask_assets: Vec::new(),
            auto: None,
        })
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HistoryAppendReport {
    pub steps_written: usize,
    pub file_bytes: u64,
}

pub fn read_history_file(path: &Path) -> Result<Vec<HistoryStep>> {
    let steps = read_sidecar(path)?.history;
    if steps
        .iter()
        .any(|step| step.schema_version != HISTORY_SCHEMA_VERSION)
    {
        return Err(CatalogError::Invalid(format!(
            "sidecar {} holds an unsupported history step schema",
            path.display()
        )));
    }
    Ok(steps)
}

pub fn append_history_steps(path: &Path, steps: &[HistoryStep]) -> Result<HistoryAppendReport> {
    let mut document = read_sidecar(path)?;
    let mut known: HashSet<String> = document
        .history
        .iter()
        .map(|step| step.step_id.clone())
        .collect();
    let pending: Vec<HistoryStep> = steps
        .iter()
        .filter(|step| known.insert(step.step_id.clone()))
        .cloned()
        .collect();
    if pending.is_empty() {
        return Ok(HistoryAppendReport {
            file_bytes: sidecar_bytes_on_disk(path),
            ..Default::default()
        });
    }
    let steps_written = pending.len();
    document.history.extend(pending);
    let file_bytes = write_sidecar(path, &document)?;
    Ok(HistoryAppendReport {
        steps_written,
        file_bytes,
    })
}

/// Names one step, or takes its name off when `label` is `None`. Its id was
/// taken when it was written and stays, so the steps after it keep their parent.
pub(crate) fn label_history_step(
    path: &Path,
    step_id: &str,
    label: Option<String>,
) -> Result<HistoryStep> {
    let mut document = read_sidecar(path)?;
    let step = document
        .history
        .iter_mut()
        .find(|step| step.step_id == step_id)
        .ok_or_else(|| {
            CatalogError::Invalid(format!(
                "sidecar {} has no history step {step_id}",
                path.display()
            ))
        })?;
    step.label = label;
    let step = step.clone();
    write_sidecar(path, &document)?;
    Ok(step)
}

pub fn previous_history_step(
    path: &Path,
    variant_key: &str,
    current_step_id: Option<&str>,
) -> Result<Option<HistoryStep>> {
    let mut steps: Vec<HistoryStep> = read_history_file(path)?
        .into_iter()
        .filter(|step| step.variant.key == variant_key)
        .collect();
    steps.sort_by(|left, right| {
        (left.occurred_at, left.sequence, &left.step_id).cmp(&(
            right.occurred_at,
            right.sequence,
            &right.step_id,
        ))
    });
    let current = match current_step_id {
        Some(id) => steps.iter().position(|step| step.step_id == id),
        None => steps.len().checked_sub(1),
    };
    Ok(current
        .and_then(|index| index.checked_sub(1))
        .and_then(|index| steps.get(index).cloned()))
}

pub(crate) fn latest_history_step(path: &Path, variant_key: &str) -> Result<Option<HistoryStep>> {
    let mut steps: Vec<HistoryStep> = read_history_file(path)?
        .into_iter()
        .filter(|step| step.variant.key == variant_key)
        .collect();
    steps.sort_by(|left, right| {
        (left.occurred_at, left.sequence, &left.step_id).cmp(&(
            right.occurred_at,
            right.sequence,
            &right.step_id,
        ))
    });
    Ok(steps.pop())
}

/// Spool encoding for the lrcat import stager: one JSON step per line, so
/// a huge catalog streams to a temp file instead of living in memory. It is not
/// the sidecar format and never reaches the photo folder.
pub(crate) fn encode_staged_steps(steps: &[HistoryStep]) -> Result<Vec<u8>> {
    let mut encoded = Vec::new();
    for step in steps {
        encoded.extend(serde_json::to_vec(step)?);
        encoded.push(b'\n');
    }
    Ok(encoded)
}

pub(crate) fn decode_staged_steps(bytes: &[u8]) -> Result<Vec<HistoryStep>> {
    bytes
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
        .map(|line| serde_json::from_slice(line).map_err(CatalogError::from))
        .collect()
}

fn variant_key(
    source_id: Option<Uuid>,
    external_image_id: Option<i64>,
    external_global_id: Option<&str>,
    fingerprint: Option<&str>,
    path_hint: &str,
    kind: &str,
    label: Option<&str>,
) -> String {
    let identity = if let (Some(source_id), Some(global_id)) = (source_id, external_global_id) {
        format!("lrcat:{source_id}:{global_id}")
    } else if let (Some(source_id), Some(image_id)) = (source_id, external_image_id) {
        format!("lrcat:{source_id}:local:{image_id}")
    } else if let Some(fingerprint) = fingerprint {
        fingerprint.to_string()
    } else {
        format!("path:{}", path_hint.trim().replace('\\', "/"))
    };
    format!("{identity}:{kind}:{}", label.unwrap_or_default())
}

fn tagged_hash(bytes: &[u8]) -> String {
    redlnx_common::fingerprint::tag_fingerprint(blake3::hash(bytes).as_bytes())
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[cfg(test)]
#[path = "history_file_tests.rs"]
mod tests;
