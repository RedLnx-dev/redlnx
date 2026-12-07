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

use std::collections::{HashMap, HashSet};
use std::path::Path;

use chrono::{DateTime, Utc};
use redlnx_common::DevelopSettings;
use uuid::Uuid;

use crate::error::{CatalogError, Result};
use crate::history_file::HistoryAssetRef;
use crate::sidecar_file::{read_sidecar, sidecar_bytes_on_disk, write_sidecar};

pub const PHOTO_VARIANT_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoVariantOrigin {
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_source_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_image_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_global_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pick_status: Option<i32>,
}

impl PhotoVariantOrigin {
    fn key(&self) -> String {
        format!(
            "{}:{}:{}:{}",
            self.source,
            self.catalog_source_id
                .map_or_else(String::new, |id| id.to_string()),
            self.external_image_id
                .map_or_else(String::new, |id| id.to_string()),
            self.external_global_id.as_deref().unwrap_or_default()
        )
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum PhotoVariantChange {
    Create {
        kind: String,
        label: Option<String>,
        sort_order: i32,
        adjustments: DevelopSettings,
        origin: PhotoVariantOrigin,
        /// The [`redlnx_common::RENDER_VERSION`] `adjustments` were saved
        /// under; `None` for a develop from another application or one saved
        /// before records carried it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        render_version: Option<u32>,
    },
    Rename {
        label: Option<String>,
    },
    Reorder {
        sort_order: i32,
    },
    Develop {
        adjustments: DevelopSettings,
        /// A RedLnx save; `None` for one recorded before saves carried the
        /// render version, which reads as
        /// [`redlnx_common::render_version::UNSTAMPED_RENDER_VERSION`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        render_version: Option<u32>,
    },
    Identify,
    Elect,
    ExposureSynced {
        election_event_id: String,
    },
    Delete,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoVariantEvent {
    pub schema_version: u32,
    pub event_id: String,
    pub occurred_at: DateTime<Utc>,
    pub asset: HistoryAssetRef,
    pub variant_id: Uuid,
    pub change: PhotoVariantChange,
}

impl PhotoVariantEvent {
    pub(crate) fn new(
        asset: HistoryAssetRef,
        variant_id: Uuid,
        occurred_at: DateTime<Utc>,
        change: PhotoVariantChange,
    ) -> Self {
        Self {
            schema_version: PHOTO_VARIANT_SCHEMA_VERSION,
            event_id: Uuid::now_v7().to_string(),
            occurred_at,
            asset,
            variant_id,
            change,
        }
    }

    pub(crate) fn imported(
        asset: HistoryAssetRef,
        variant_id: Uuid,
        occurred_at: DateTime<Utc>,
        change: PhotoVariantChange,
    ) -> Result<Self> {
        let identity = serde_json::to_vec(&(asset.clone(), variant_id, occurred_at, &change))?;
        let event_id = format!("blake3:{}", blake3::hash(&identity).to_hex());
        Ok(Self {
            schema_version: PHOTO_VARIANT_SCHEMA_VERSION,
            event_id,
            occurred_at,
            asset,
            variant_id,
            change,
        })
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoVariantRecord {
    pub asset: HistoryAssetRef,
    pub variant_id: Uuid,
    pub kind: String,
    pub label: Option<String>,
    pub sort_order: i32,
    pub adjustments: DevelopSettings,
    /// The render version `adjustments` were saved under, as their event
    /// recorded it.
    pub render_version: Option<u32>,
    pub origins: Vec<PhotoVariantOrigin>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub deleted_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PhotoVariantAppendReport {
    pub events_written: usize,
    pub file_bytes: u64,
}

#[derive(Clone, Eq, PartialEq, Ord, PartialOrd)]
struct Clock(DateTime<Utc>, String);

struct Versioned<T> {
    clock: Clock,
    value: T,
}

impl<T> Versioned<T> {
    fn replace(slot: &mut Option<Self>, clock: &Clock, value: T) {
        if slot.as_ref().is_none_or(|current| clock > &current.clock) {
            *slot = Some(Self {
                clock: clock.clone(),
                value,
            });
        }
    }
}

fn replace_asset(
    slot: &mut Option<Versioned<HistoryAssetRef>>,
    clock: &Clock,
    value: HistoryAssetRef,
) {
    let should_replace = slot.as_ref().is_none_or(|current| {
        let current_has_fingerprint = current.value.content_fingerprint.is_some();
        let incoming_has_fingerprint = value.content_fingerprint.is_some();
        (!current_has_fingerprint && incoming_has_fingerprint)
            || (current_has_fingerprint == incoming_has_fingerprint && clock > &current.clock)
    });
    if should_replace {
        *slot = Some(Versioned {
            clock: clock.clone(),
            value,
        });
    }
}

#[derive(Default)]
struct VariantState {
    asset: Option<Versioned<HistoryAssetRef>>,
    kind: Option<Versioned<String>>,
    label: Option<Versioned<Option<String>>>,
    sort_order: Option<Versioned<i32>>,
    adjustments: Option<Versioned<DevelopSettings>>,
    render_version: Option<Versioned<Option<u32>>>,
    origins: HashMap<String, Versioned<PhotoVariantOrigin>>,
    created_at: Option<DateTime<Utc>>,
    updated_clock: Option<Clock>,
    deleted: Option<Versioned<DateTime<Utc>>>,
}

pub fn read_photo_variant_events(path: &Path) -> Result<Vec<PhotoVariantEvent>> {
    let events = read_sidecar(path)?.variants;
    if events
        .iter()
        .any(|event| event.schema_version != PHOTO_VARIANT_SCHEMA_VERSION)
    {
        return Err(CatalogError::Invalid(format!(
            "sidecar {} holds an unsupported photo variant event schema",
            path.display()
        )));
    }
    Ok(events)
}

pub fn append_photo_variant_events(
    path: &Path,
    events: &[PhotoVariantEvent],
) -> Result<PhotoVariantAppendReport> {
    let mut document = read_sidecar(path)?;
    let mut known: HashSet<String> = document
        .variants
        .iter()
        .map(|event| event.event_id.clone())
        .collect();
    let pending: Vec<_> = events
        .iter()
        .filter(|event| known.insert(event.event_id.clone()))
        .cloned()
        .collect();
    if pending.is_empty() {
        return Ok(PhotoVariantAppendReport {
            file_bytes: sidecar_bytes_on_disk(path),
            ..Default::default()
        });
    }
    let events_written = pending.len();
    document.variants.extend(pending);
    let file_bytes = write_sidecar(path, &document)?;
    Ok(PhotoVariantAppendReport {
        events_written,
        file_bytes,
    })
}

pub fn read_photo_variants(path: &Path) -> Result<Vec<PhotoVariantRecord>> {
    resolve_photo_variant_events(&read_photo_variant_events(path)?)
}

pub fn resolve_photo_variant_events(
    events: &[PhotoVariantEvent],
) -> Result<Vec<PhotoVariantRecord>> {
    let mut states: HashMap<Uuid, VariantState> = HashMap::new();

    for event in events {
        let clock = Clock(event.occurred_at, event.event_id.clone());
        let state = states.entry(event.variant_id).or_default();
        replace_asset(&mut state.asset, &clock, event.asset.clone());
        if state
            .updated_clock
            .as_ref()
            .is_none_or(|current| &clock > current)
        {
            state.updated_clock = Some(clock.clone());
        }
        match &event.change {
            PhotoVariantChange::Create {
                kind,
                label,
                sort_order,
                adjustments,
                origin,
                render_version,
            } => {
                state.created_at = Some(
                    state
                        .created_at
                        .map_or(event.occurred_at, |current| current.min(event.occurred_at)),
                );
                Versioned::replace(&mut state.kind, &clock, kind.clone());
                Versioned::replace(&mut state.label, &clock, label.clone());
                Versioned::replace(&mut state.sort_order, &clock, *sort_order);
                Versioned::replace(&mut state.adjustments, &clock, adjustments.clone());
                Versioned::replace(&mut state.render_version, &clock, *render_version);
                let key = origin.key();
                let slot = state.origins.entry(key).or_insert_with(|| Versioned {
                    clock: clock.clone(),
                    value: origin.clone(),
                });
                if clock > slot.clock {
                    *slot = Versioned {
                        clock: clock.clone(),
                        value: origin.clone(),
                    };
                }
            }
            PhotoVariantChange::Rename { label } => {
                Versioned::replace(&mut state.label, &clock, label.clone());
            }
            PhotoVariantChange::Reorder { sort_order } => {
                Versioned::replace(&mut state.sort_order, &clock, *sort_order);
            }
            PhotoVariantChange::Develop {
                adjustments,
                render_version,
            } => {
                Versioned::replace(&mut state.adjustments, &clock, adjustments.clone());
                Versioned::replace(
                    &mut state.render_version,
                    &clock,
                    Some(
                        render_version
                            .unwrap_or(redlnx_common::render_version::UNSTAMPED_RENDER_VERSION),
                    ),
                );
            }
            PhotoVariantChange::Identify
            | PhotoVariantChange::Elect
            | PhotoVariantChange::ExposureSynced { .. } => {}
            PhotoVariantChange::Delete => {
                Versioned::replace(&mut state.deleted, &clock, event.occurred_at);
            }
        }
    }

    let mut records = Vec::new();
    for (variant_id, state) in states {
        let Some(asset) = state.asset else { continue };
        let Some(kind) = state.kind else { continue };
        let Some(adjustments) = state.adjustments else {
            continue;
        };
        let deleted_at = state.deleted.as_ref().map(|deleted| deleted.value);
        let created_at = state.created_at.ok_or_else(|| {
            CatalogError::Invalid(format!("photo variant {variant_id} has no create event"))
        })?;
        let updated_at = state
            .updated_clock
            .as_ref()
            .map(|clock| clock.0)
            .unwrap_or(created_at);
        let mut origins: Vec<_> = state
            .origins
            .into_values()
            .map(|origin| origin.value)
            .collect();
        origins.sort_by_key(PhotoVariantOrigin::key);
        records.push(PhotoVariantRecord {
            asset: asset.value,
            variant_id,
            kind: kind.value,
            label: state.label.and_then(|field| field.value),
            sort_order: state.sort_order.map_or(0, |field| field.value),
            adjustments: adjustments.value,
            render_version: state.render_version.and_then(|field| field.value),
            origins,
            created_at,
            updated_at,
            deleted_at,
        });
    }
    records.sort_by_key(|record| (record.sort_order, record.created_at, record.variant_id));
    Ok(records)
}

#[cfg(test)]
#[path = "photo_variant_file_tests.rs"]
mod tests;
