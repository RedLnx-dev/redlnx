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

//! Structured IPTC three-way sync for `.lrcat` sources.
//!
//! Runs under `SyncCategory::Metadata`. Diffs and baselines only the 12 keys
//! carried by the structured `.lrcat` tables (`STRUCTURED_IPTC_KEYS`) so
//! XMP-only fields filled by the background packet pass (`title`, `headline`,
//! `persons`, `event`, contact details, etc.) stay untouched and sync never
//! inflates compressed packets synchronously.
//!
//! When a photo's IPTC is catalog-only (`in_xmp = false` and no sidecar with
//! IPTC on disk), apply updates only the `iptc` index table (no sidecar churn).
//! When a photo already has XMP-backed IPTC (`in_xmp = true` or IPTC present
//! in its sidecar), conflicts are checked against disk, sidecars are backed up
//! and rewritten under the canonical write lock before the DB transaction, and
//! undo restores both sidecars and DB rows.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use redlnx_interop::lrcat::{LrcatSnapshot, STRUCTURED_IPTC_KEYS};
use redlnx_xmp::IptcFields;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool, types::Json};
use uuid::Uuid;

use crate::error::{CatalogError, Result};
use crate::iptc::{sanitize_fields, upsert_batch_exact};

use super::sync::{
    FileBackups, LrcatSyncConflict, LrcatSyncSelection, SyncCategory, backup_file_once,
    xmp_write_error,
};

const CHUNK: usize = 5_000;

#[derive(Debug, Clone)]
pub(super) struct IptcChange {
    external_image_id: i64,
    external_global_id: String,
    asset_id: Uuid,
    path: String,
    write_to_xmp: bool,
    /// Non-conflicting per-key updates (`Some(v)` sets, `None` clears).
    write: BTreeMap<String, Option<String>>,
    /// Conflicting per-key updates, applied only when the photographer selects
    /// the `.lrcat` side for this photo or for `SyncCategory::Metadata`.
    contested: BTreeMap<String, Option<String>>,
    local_contested: BTreeMap<String, Option<String>>,
    base_contested: BTreeMap<String, Option<String>>,
    /// What the sidecar, or the catalog for a photo whose IPTC lives there,
    /// held at the review: it is written over only while it still does.
    held: IptcFields,
    /// See [`LocalIptc::unwritten`].
    unwritten: IptcFields,
    /// Nothing to write: only records the structured baseline for future syncs.
    adopt_only: bool,
    baseline: IptcFields,
}

impl IptcChange {
    fn conflicted(&self) -> bool {
        !self.contested.is_empty()
    }
}

/// Summary persisted in `PersistedSyncPlan` so apply can verify that neither
/// the `.lrcat` IPTC tables nor RedLnx's local IPTC changed after review.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct IptcSummary {
    pub(super) changed: usize,
    pub(super) conflicts: Vec<String>,
    #[serde(default)]
    pub(super) hash: String,
    /// What RedLnx held of the photos with a change, and what it was to become.
    #[serde(default)]
    pub(super) local_hash: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct IptcUndo {
    external_image_id: i64,
    pub(super) asset_id: Uuid,
    pub(super) touched: bool,
    row_existed: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    prior_fields: IptcFields,
    prior_in_xmp: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    prior_baseline: Option<serde_json::Value>,
}

#[derive(sqlx::FromRow)]
struct IptcLinkRow {
    external_image_id: i64,
    external_global_id: Option<String>,
    asset_id: Uuid,
    path: String,
    baseline_iptc: Option<serde_json::Value>,
    local_fields: Option<Json<IptcFields>>,
    local_in_xmp: Option<bool>,
}

const LINK_QUERY: &str = "SELECT cas.external_image_id, cas.external_global_id, cas.asset_id, \
        f.path, cas.baseline_iptc, \
        i.fields AS local_fields, i.in_xmp AS local_in_xmp \
 FROM catalog_asset_source cas \
 JOIN asset a ON a.id = cas.asset_id \
 JOIN file f ON f.id = COALESCE(a.primary_file_id, \
     (SELECT id FROM file WHERE asset_id = a.id ORDER BY kind, id LIMIT 1)) \
 LEFT JOIN variant v ON v.id = cas.variant_id \
 LEFT JOIN iptc i ON i.asset_id = cas.asset_id \
 WHERE cas.source_id = $1 AND v.kind IS DISTINCT FROM 'virtual_copy' \
 ORDER BY cas.external_image_id";

fn is_structured_key(key: &str) -> bool {
    STRUCTURED_IPTC_KEYS.contains(&key)
}

fn structured_only(fields: &IptcFields) -> IptcFields {
    let mut clean = sanitize_fields(fields);
    clean.retain(|key, _| is_structured_key(key));
    clean
}

fn feed(hasher: &mut Sha256, bytes: impl AsRef<[u8]>) {
    let bytes = bytes.as_ref();
    hasher.update((bytes.len() as u64).to_le_bytes());
    hasher.update(bytes);
}

/// The values each change was reviewed on: a conflict is settled for the text
/// that was on screen, not for one written since.
fn hash_local(changes: &[IptcChange]) -> Result<String> {
    let mut hasher = Sha256::new();
    for change in changes.iter().filter(|change| !change.adopt_only) {
        feed(&mut hasher, change.external_image_id.to_le_bytes());
        for values in [&change.write, &change.contested, &change.local_contested] {
            feed(&mut hasher, serde_json::to_vec(values)?);
        }
    }
    Ok(hex::encode(hasher.finalize()))
}

fn hash_incoming(incoming: &HashMap<i64, IptcFields>, scoped_ids: &[i64]) -> String {
    let mut hasher = Sha256::new();
    for id in scoped_ids {
        feed(&mut hasher, id.to_le_bytes());
        if let Some(fields) = incoming.get(id) {
            feed(&mut hasher, (fields.len() as u64).to_le_bytes());
            for (k, v) in fields {
                feed(&mut hasher, k.as_bytes());
                feed(&mut hasher, v.as_bytes());
            }
        } else {
            feed(&mut hasher, 0u64.to_le_bytes());
        }
    }
    hex::encode(hasher.finalize())
}

/// The structured IPTC RedLnx has of a photo.
#[derive(Default)]
struct LocalIptc {
    fields: IptcFields,
    /// The part of `fields` where an update is written: the photo's XMP with
    /// `write_to_xmp`, else its row in the catalog.
    held: IptcFields,
    /// Every field the photo's XMP held last, when no file holds any of them now:
    /// the photo still shows them, and an update writes them back with its own.
    unwritten: IptcFields,
    write_to_xmp: bool,
    invalid_xmp: bool,
}

fn embedded_iptc(photo: &Path) -> IptcFields {
    redlnx_xmp::embedded_packet(photo)
        .and_then(|packet| redlnx_xmp::read_iptc(&packet).ok())
        .unwrap_or_default()
}

/// Reads canonical local structured IPTC for a photo whose `.lrcat` IPTC moved
/// (or needs first-time baseline resolution).
fn read_local_iptc(link: &IptcLinkRow) -> LocalIptc {
    let stored = link
        .local_fields
        .as_ref()
        .map(|Json(fields)| structured_only(fields))
        .unwrap_or_default();
    let raw_path = Path::new(&link.path);
    let content = std::fs::read_to_string(redlnx_xmp::resolve_sidecar_path(raw_path));
    if link.local_in_xmp == Some(true) {
        let disk = match &content {
            Ok(content) => redlnx_xmp::read_iptc(content).ok(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Some(embedded_iptc(raw_path))
            }
            Err(_) => None,
        };
        if content.is_err() && disk.as_ref().is_some_and(IptcFields::is_empty) {
            return LocalIptc {
                fields: stored,
                unwritten: link
                    .local_fields
                    .as_ref()
                    .map(|Json(fields)| fields.clone())
                    .unwrap_or_default(),
                write_to_xmp: true,
                ..LocalIptc::default()
            };
        }
        let invalid_xmp = disk.is_none();
        let fields = disk.map_or(stored, |disk| structured_only(&disk));
        return LocalIptc {
            held: fields.clone(),
            fields,
            write_to_xmp: true,
            invalid_xmp,
            ..LocalIptc::default()
        };
    }
    if let Ok(content) = content
        && let Ok(disk) = redlnx_xmp::read_iptc(&content)
        && !disk.is_empty()
    {
        let held = structured_only(&disk);
        let mut fields = stored;
        fields.extend(held.clone());
        return LocalIptc {
            fields,
            held,
            write_to_xmp: true,
            ..LocalIptc::default()
        };
    }
    LocalIptc {
        held: stored.clone(),
        fields: stored,
        ..LocalIptc::default()
    }
}

enum FieldOutcome {
    Keep,
    Write(Option<String>),
    Conflict(Option<String>),
}

fn resolve_key(
    local: Option<&String>,
    base: Option<Option<&String>>,
    incoming: Option<&String>,
    invalid_xmp: bool,
) -> FieldOutcome {
    if local == incoming {
        return FieldOutcome::Keep;
    }
    if let Some(base_val) = base {
        if base_val == incoming {
            return FieldOutcome::Keep;
        }
        if invalid_xmp {
            return FieldOutcome::Conflict(incoming.cloned());
        }
        if local == base_val {
            return FieldOutcome::Write(incoming.cloned());
        }
        return FieldOutcome::Conflict(incoming.cloned());
    }
    // No prior baseline (pre-0069 import): absence in `.lrcat` never erases
    // RedLnx; missing local fills; differing non-empty values conflict.
    let Some(incoming_val) = incoming else {
        return FieldOutcome::Keep;
    };
    if invalid_xmp {
        return FieldOutcome::Conflict(Some(incoming_val.clone()));
    }
    match local {
        None => FieldOutcome::Write(Some(incoming_val.clone())),
        Some(_) => FieldOutcome::Conflict(Some(incoming_val.clone())),
    }
}

pub(super) async fn prepare(
    pool: &PgPool,
    source_id: Uuid,
    lrcat_path: &Path,
    snapshot: &LrcatSnapshot,
) -> Result<(Vec<IptcChange>, Vec<LrcatSyncConflict>, String)> {
    let links: Vec<IptcLinkRow> = sqlx::query_as(LINK_QUERY)
        .bind(source_id)
        .fetch_all(pool)
        .await?;
    if links.is_empty() {
        return Ok((Vec::new(), Vec::new(), hash_incoming(&HashMap::new(), &[])));
    }
    let snapshot_masters: HashSet<i64> = snapshot
        .images
        .iter()
        .filter(|image| image.master_image.is_none())
        .map(|image| image.image_id)
        .collect();
    let mut scoped_ids: Vec<i64> = links
        .iter()
        .filter(|link| snapshot_masters.contains(&link.external_image_id))
        .map(|link| link.external_image_id)
        .collect();
    scoped_ids.sort_unstable();
    scoped_ids.dedup();
    if scoped_ids.is_empty() {
        return Ok((Vec::new(), Vec::new(), hash_incoming(&HashMap::new(), &[])));
    }

    let path = PathBuf::from(lrcat_path);
    tokio::task::spawn_blocking(
        move || -> Result<(Vec<IptcChange>, Vec<LrcatSyncConflict>, String)> {
            let scoped_set: HashSet<i64> = scoped_ids.iter().copied().collect();
            let raw_incoming =
                redlnx_interop::lrcat::load_image_iptc(&path, |id| scoped_set.contains(&id))
                    .map_err(CatalogError::LrcatRead)?;
            let incoming_map: HashMap<i64, IptcFields> = raw_incoming
                .into_iter()
                .filter_map(|(id, fields)| {
                    let clean = structured_only(&fields);
                    (!clean.is_empty()).then_some((id, clean))
                })
                .collect();
            let hash = hash_incoming(&incoming_map, &scoped_ids);

            let empty = IptcFields::new();
            let mut changes = Vec::new();
            let mut conflicts = Vec::new();
            let mut seen_assets = HashSet::new();

            for link in &links {
                if !scoped_set.contains(&link.external_image_id) {
                    continue;
                }
                if !seen_assets.insert(link.asset_id) {
                    continue;
                }
                let incoming = incoming_map.get(&link.external_image_id).unwrap_or(&empty);
                let baseline: Option<IptcFields> = link
                    .baseline_iptc
                    .clone()
                    .and_then(|value| serde_json::from_value::<IptcFields>(value).ok())
                    .map(|fields| structured_only(&fields));

                if baseline.as_ref() == Some(incoming) {
                    continue;
                }
                // Legacy row without baseline and nothing in `.lrcat`: adopt empty
                // baseline without opening the sidecar on disk.
                if baseline.is_none() && incoming.is_empty() {
                    changes.push(IptcChange {
                        external_image_id: link.external_image_id,
                        external_global_id: link
                            .external_global_id
                            .clone()
                            .unwrap_or_else(|| format!("local:{}", link.external_image_id)),
                        asset_id: link.asset_id,
                        path: link.path.clone(),
                        write_to_xmp: false,
                        write: BTreeMap::new(),
                        contested: BTreeMap::new(),
                        local_contested: BTreeMap::new(),
                        base_contested: BTreeMap::new(),
                        held: IptcFields::new(),
                        unwritten: IptcFields::new(),
                        adopt_only: true,
                        baseline: IptcFields::new(),
                    });
                    continue;
                }

                let LocalIptc {
                    fields: local,
                    held,
                    unwritten,
                    write_to_xmp,
                    invalid_xmp,
                } = read_local_iptc(link);
                let mut write = BTreeMap::new();
                let mut contested = BTreeMap::new();
                let mut local_contested = BTreeMap::new();
                let mut base_contested = BTreeMap::new();

                for &key in &STRUCTURED_IPTC_KEYS {
                    let local_val = local.get(key);
                    let base_val = baseline.as_ref().map(|b| b.get(key));
                    let incoming_val = incoming.get(key);
                    match resolve_key(local_val, base_val, incoming_val, invalid_xmp) {
                        FieldOutcome::Keep => {}
                        FieldOutcome::Write(target) => {
                            write.insert(key.to_string(), target);
                        }
                        FieldOutcome::Conflict(target) => {
                            contested.insert(key.to_string(), target);
                            local_contested.insert(key.to_string(), local_val.cloned());
                            base_contested.insert(key.to_string(), base_val.flatten().cloned());
                        }
                    }
                }

                let external_global_id = link
                    .external_global_id
                    .clone()
                    .unwrap_or_else(|| format!("local:{}", link.external_image_id));
                let adopt_only = write.is_empty() && contested.is_empty();
                let change = IptcChange {
                    external_image_id: link.external_image_id,
                    external_global_id,
                    asset_id: link.asset_id,
                    path: link.path.clone(),
                    write_to_xmp,
                    write,
                    contested,
                    local_contested,
                    base_contested,
                    held,
                    unwritten,
                    adopt_only,
                    baseline: incoming.clone(),
                };
                if change.conflicted() {
                    conflicts.push(conflict_for(&change));
                }
                changes.push(change);
            }
            Ok((changes, conflicts, hash))
        },
    )
    .await
    .map_err(|error| CatalogError::LrcatRead(error.to_string()))?
}

pub(super) fn summarize(
    changes: &[IptcChange],
    conflicts: &[LrcatSyncConflict],
    hash: String,
) -> Result<IptcSummary> {
    Ok(IptcSummary {
        changed: changes.iter().filter(|change| !change.adopt_only).count(),
        conflicts: conflicts
            .iter()
            .map(|conflict| conflict.id.clone())
            .collect(),
        hash,
        local_hash: hash_local(changes)?,
    })
}

pub(super) fn verify_summary(fresh: &IptcSummary, reviewed: &IptcSummary) -> Result<()> {
    if fresh.hash != reviewed.hash {
        return Err(CatalogError::Invalid(
            "Lightroom IPTC changed after the sync review; prepare the sync again".to_string(),
        ));
    }
    if fresh.changed != reviewed.changed
        || fresh.conflicts != reviewed.conflicts
        || fresh.local_hash != reviewed.local_hash
    {
        return Err(changed_since_review());
    }
    Ok(())
}

fn changed_since_review() -> CatalogError {
    CatalogError::Invalid(
        "RedLnx IPTC metadata changed after the sync review; prepare the sync again".to_string(),
    )
}

fn conflict_id(external_global_id: &str) -> String {
    format!("asset:{external_global_id}:iptc")
}

fn conflict_for(change: &IptcChange) -> LrcatSyncConflict {
    LrcatSyncConflict {
        id: conflict_id(&change.external_global_id),
        asset_id: Some(change.asset_id),
        path: Some(change.path.clone()),
        category: SyncCategory::Metadata,
        base: serde_json::to_value(&change.base_contested).unwrap_or(serde_json::Value::Null),
        local: serde_json::to_value(&change.local_contested).unwrap_or(serde_json::Value::Null),
        incoming: serde_json::to_value(&change.contested).unwrap_or(serde_json::Value::Null),
    }
}

fn use_lrcat(selection: &LrcatSyncSelection, change: &IptcChange) -> bool {
    selection
        .use_lrcat_categories
        .contains(&SyncCategory::Metadata)
        || selection
            .use_lrcat_conflicts
            .iter()
            .any(|id| id == &conflict_id(&change.external_global_id))
}

pub(super) struct IptcDecision<'a> {
    change: &'a IptcChange,
    patch: BTreeMap<String, Option<String>>,
    written_xmp_fields: Option<IptcFields>,
    conflict_kept: bool,
}

impl IptcDecision<'_> {
    fn touches_iptc(&self) -> bool {
        !self.patch.is_empty()
    }

    /// Whether `now` still holds what the patch was reviewed over, in every field
    /// the update writes.
    fn still_over(&self, now: &IptcFields) -> bool {
        let same = |key: &String| now.get(key) == self.change.held.get(key);
        self.patch.keys().all(same) && self.change.unwritten.keys().all(same)
    }
}

pub(super) fn decide<'a>(
    changes: &'a [IptcChange],
    selection: &LrcatSyncSelection,
) -> Vec<IptcDecision<'a>> {
    if !selection.metadata || changes.is_empty() {
        return Vec::new();
    }
    let mut decisions = Vec::with_capacity(changes.len());
    for change in changes {
        if change.adopt_only {
            decisions.push(IptcDecision {
                change,
                patch: BTreeMap::new(),
                written_xmp_fields: None,
                conflict_kept: false,
            });
            continue;
        }
        let take_lrcat = !change.conflicted() || use_lrcat(selection, change);
        let mut patch = change.write.clone();
        if take_lrcat {
            patch.extend(change.contested.clone());
        }
        decisions.push(IptcDecision {
            change,
            patch,
            written_xmp_fields: None,
            conflict_kept: change.conflicted() && !take_lrcat,
        });
    }
    decisions
}

/// Apply sidecar writes for XMP-backed photos BEFORE the database transaction
/// opens so file I/O does not hold DB locks and failures roll back via `backups`.
pub(super) fn write_sidecars(
    decisions: &mut [IptcDecision<'_>],
    backups: &mut FileBackups,
    cancel: &AtomicBool,
) -> Result<()> {
    for decision in decisions {
        if cancel.load(Ordering::Relaxed) {
            return Err(CatalogError::Invalid(
                "Lightroom sync cancelled".to_string(),
            ));
        }
        if !decision.change.write_to_xmp || !decision.touches_iptc() {
            continue;
        }
        let raw_path = Path::new(&decision.change.path);
        let sidecar = redlnx_xmp::writable_sidecar_path(raw_path);
        let guard = redlnx_common::canonical_io::lock_canonical_path(&sidecar)?;
        // The one the photo reads now: shared with a namesake until the write.
        let original = redlnx_xmp::existing_sidecar_path(raw_path)
            .map(std::fs::read_to_string)
            .transpose()?;
        let now = match &original {
            Some(content) => redlnx_xmp::read_iptc(content).map_err(CatalogError::Invalid)?,
            None => embedded_iptc(raw_path),
        };
        if !decision.still_over(&sanitize_fields(&now)) {
            return Err(changed_since_review());
        }
        backup_file_once(backups, &sidecar)?;
        redlnx_xmp::claim_locked(raw_path, &guard)?;
        backups.wrote(&sidecar)?;
        let mut xmp_patch = decision.change.unwritten.clone();
        xmp_patch.extend(
            decision
                .patch
                .iter()
                .map(|(key, value)| (key.clone(), value.clone().unwrap_or_default())),
        );
        redlnx_xmp::XmpWriter::new()
            .write_iptc_locked(&guard, raw_path, original, &xmp_patch)
            .map_err(xmp_write_error)?;
        backups.wrote(&sidecar)?;
        let written = std::fs::read_to_string(guard.path())?;
        let parsed = redlnx_xmp::read_iptc(&written).map_err(CatalogError::Invalid)?;
        decision.written_xmp_fields = Some(sanitize_fields(&parsed));
    }
    Ok(())
}

pub(super) struct ApplyOutcome {
    pub(super) applied: usize,
    pub(super) kept: usize,
    pub(super) undo: Vec<IptcUndo>,
}

pub(super) async fn apply_db(
    tx: &mut PgConnection,
    source_id: Uuid,
    decisions: &[IptcDecision<'_>],
) -> Result<ApplyOutcome> {
    if decisions.is_empty() {
        return Ok(ApplyOutcome {
            applied: 0,
            kept: 0,
            undo: Vec::new(),
        });
    }

    let touched_assets: Vec<Uuid> = decisions
        .iter()
        .filter(|decision| decision.touches_iptc())
        .map(|decision| decision.change.asset_id)
        .collect();
    let mut prior_rows: HashMap<Uuid, (IptcFields, bool)> =
        HashMap::with_capacity(touched_assets.len());
    for chunk in touched_assets.chunks(CHUNK) {
        // Held to the commit, with the photos themselves: a row not there yet can
        // then not be added by an edit between the comparison and the update.
        sqlx::query("SELECT id FROM asset WHERE id = ANY($1) ORDER BY id FOR UPDATE")
            .bind(chunk)
            .execute(&mut *tx)
            .await?;
        let rows: Vec<(Uuid, Json<IptcFields>, bool)> = sqlx::query_as(
            "SELECT asset_id, fields, in_xmp FROM iptc WHERE asset_id = ANY($1) \
             ORDER BY asset_id FOR UPDATE",
        )
        .bind(chunk)
        .fetch_all(&mut *tx)
        .await?;
        prior_rows.extend(
            rows.into_iter()
                .map(|(id, Json(fields), in_xmp)| (id, (fields, in_xmp))),
        );
    }

    let external_ids: Vec<i64> = decisions
        .iter()
        .map(|decision| decision.change.external_image_id)
        .collect();
    let mut prior_baselines: HashMap<i64, serde_json::Value> =
        HashMap::with_capacity(external_ids.len());
    for chunk in external_ids.chunks(CHUNK) {
        let rows: Vec<(i64, Option<serde_json::Value>)> = sqlx::query_as(
            "SELECT external_image_id, baseline_iptc FROM catalog_asset_source \
             WHERE source_id = $1 AND external_image_id = ANY($2)",
        )
        .bind(source_id)
        .bind(chunk)
        .fetch_all(&mut *tx)
        .await?;
        prior_baselines.extend(
            rows.into_iter()
                .filter_map(|(id, value)| value.map(|value| (id, value))),
        );
    }

    let mut to_upsert: Vec<(Uuid, IptcFields, bool)> = Vec::new();
    let mut to_delete: Vec<Uuid> = Vec::new();
    let mut undo = Vec::with_capacity(decisions.len());
    let mut applied = 0usize;
    let mut kept = 0usize;

    for decision in decisions {
        if decision.conflict_kept {
            kept += 1;
        }
        let touched = decision.touches_iptc();
        let prior = prior_rows.get(&decision.change.asset_id);
        if touched && !decision.change.write_to_xmp {
            let (fields, in_xmp) = prior.cloned().unwrap_or_default();
            if in_xmp || !decision.still_over(&sanitize_fields(&fields)) {
                return Err(changed_since_review());
            }
        }
        undo.push(IptcUndo {
            external_image_id: decision.change.external_image_id,
            asset_id: decision.change.asset_id,
            touched,
            row_existed: prior.is_some(),
            prior_fields: prior.map(|(fields, _)| fields.clone()).unwrap_or_default(),
            prior_in_xmp: prior.is_some_and(|(_, in_xmp)| *in_xmp),
            prior_baseline: prior_baselines.remove(&decision.change.external_image_id),
        });
        if !touched {
            continue;
        }
        applied += 1;
        if let Some(written) = &decision.written_xmp_fields {
            // Fields the catalog alone holds stay there until the photo's
            // first edit writes them.
            let (mut fields, in_xmp) = match prior {
                Some((fields, false)) => (fields.clone(), false),
                _ => (IptcFields::new(), true),
            };
            fields.retain(|key, _| !decision.patch.contains_key(key));
            fields.extend(written.clone());
            to_upsert.push((decision.change.asset_id, fields, in_xmp));
        } else {
            let mut merged = prior.map(|(fields, _)| fields.clone()).unwrap_or_default();
            for (key, value) in &decision.patch {
                match value {
                    Some(v) => {
                        merged.insert(key.clone(), v.clone());
                    }
                    None => {
                        merged.remove(key);
                    }
                }
            }
            let merged = sanitize_fields(&merged);
            if merged.is_empty() {
                to_delete.push(decision.change.asset_id);
            } else {
                to_upsert.push((decision.change.asset_id, merged, false));
            }
        }
    }

    if !to_delete.is_empty() {
        for chunk in to_delete.chunks(CHUNK) {
            sqlx::query("DELETE FROM iptc WHERE asset_id = ANY($1)")
                .bind(chunk)
                .execute(&mut *tx)
                .await?;
        }
    }
    if !to_upsert.is_empty() {
        upsert_batch_exact(tx, &to_upsert).await?;
    }

    let baselines: Vec<serde_json::Value> = decisions
        .iter()
        .map(|decision| {
            serde_json::to_value(&decision.change.baseline).unwrap_or(serde_json::Value::Null)
        })
        .collect();
    for (id_chunk, baseline_chunk) in external_ids.chunks(CHUNK).zip(baselines.chunks(CHUNK)) {
        sqlx::query(
            "UPDATE catalog_asset_source AS cas \
             SET baseline_iptc = fresh.baseline, last_seen_ts = now() \
             FROM unnest($2::bigint[], $3::jsonb[]) AS fresh(external_image_id, baseline) \
             WHERE cas.source_id = $1 AND cas.external_image_id = fresh.external_image_id",
        )
        .bind(source_id)
        .bind(id_chunk)
        .bind(baseline_chunk)
        .execute(&mut *tx)
        .await?;
    }

    Ok(ApplyOutcome {
        applied,
        kept,
        undo,
    })
}

pub(super) async fn restore(
    tx: &mut PgConnection,
    source_id: Uuid,
    undo: &[IptcUndo],
) -> Result<()> {
    if undo.is_empty() {
        return Ok(());
    }
    let vanished: Vec<Uuid> = undo
        .iter()
        .filter(|entry| entry.touched && !entry.row_existed)
        .map(|entry| entry.asset_id)
        .collect();
    for chunk in vanished.chunks(CHUNK) {
        sqlx::query("DELETE FROM iptc WHERE asset_id = ANY($1)")
            .bind(chunk)
            .execute(&mut *tx)
            .await?;
    }

    let restored: Vec<(Uuid, IptcFields, bool)> = undo
        .iter()
        .filter(|entry| entry.touched && entry.row_existed)
        .map(|entry| {
            (
                entry.asset_id,
                entry.prior_fields.clone(),
                entry.prior_in_xmp,
            )
        })
        .collect();
    if !restored.is_empty() {
        upsert_batch_exact(tx, &restored).await?;
    }

    let ids: Vec<i64> = undo.iter().map(|entry| entry.external_image_id).collect();
    let baselines: Vec<Option<serde_json::Value>> = undo
        .iter()
        .map(|entry| entry.prior_baseline.clone())
        .collect();
    for (id_chunk, baseline_chunk) in ids.chunks(CHUNK).zip(baselines.chunks(CHUNK)) {
        sqlx::query(
            "UPDATE catalog_asset_source AS cas SET baseline_iptc = prior.baseline \
             FROM unnest($2::bigint[], $3::jsonb[]) AS prior(external_image_id, baseline) \
             WHERE cas.source_id = $1 AND cas.external_image_id = prior.external_image_id",
        )
        .bind(source_id)
        .bind(id_chunk)
        .bind(baseline_chunk)
        .execute(&mut *tx)
        .await?;
    }
    Ok(())
}
