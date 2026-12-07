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

//! EXIF + keyword projection for lrcat sync: backfills what the import left
//! empty and keeps lrcat-authored fields current.
//!
//! Separate from `Metadata` because rating/pick/label are canonical in the XMP
//! sidecar (applying them writes a file), while camera, lens, dimensions and
//! keywords are a catalog index only.
//!
//! The rule, field by field:
//! - local NULL, the lrcat catalog has a value → **fill**. This is the backfill.
//! - local == incoming → nothing.
//! - the lrcat catalog has NULL → **nothing, ever**. An absence on the lrcat
//!   side never erases what RedLnx already knows.
//! - local ≠ incoming and local == baseline → **update**: the lrcat side authored the
//!   change and RedLnx has not touched the field since.
//! - local ≠ incoming and local ≠ baseline (or there is no baseline) →
//!   **conflict**, native kept, surfaced for the photographer to decide. A store
//!   that never synced has no baseline for any row, so a divergence there is
//!   read as native-first rather than as an implicit lrcat overwrite.
//!
//! Keywords merge additively: paths the lrcat catalog has are added, paths it
//! lacks are kept. A removal is replayed only against a known baseline (the
//! lrcat side had it, then dropped it, RedLnx still has it).
//!
//! `gps` is excluded: the position privacy gate lives only in the probe.

use std::collections::{HashMap, HashSet};

use redlnx_interop::lrcat::LrcatSnapshot;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::error::Result;
use crate::keywords;

use super::map;
use super::sync::{KeptExifConflict, LrcatSyncConflict, LrcatSyncSelection, SyncCategory};

/// The lrcat-comparable projection of the `metadata` row: the columns an lrcat
/// can speak about at all (perimeter in `redlnx_interop::lrcat::camera_metadata`).
/// A probe-only column has nothing to sync and is deliberately absent.
macro_rules! exif_projection {
    ($($field:ident: $ty:ty),+ $(,)?) => {
        #[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        pub(super) struct ExifState {
            $(
                #[serde(default, skip_serializing_if = "Option::is_none")]
                pub(super) $field: Option<$ty>,
            )+
        }

        impl ExifState {
            pub(super) fn is_empty(&self) -> bool {
                $(self.$field.is_none() &&)+ true
            }

            fn resolve(local: &Self, base: Option<&Self>, incoming: &Self) -> Resolution {
                let mut resolution = Resolution::default();
                $(
                    match outcome(
                        local.$field.as_ref(),
                        base.and_then(|base| base.$field.as_ref()),
                        incoming.$field.as_ref(),
                    ) {
                        Outcome::Keep => {}
                        Outcome::Write(value) => resolution.write.$field = Some(value),
                        Outcome::Conflict(value) => {
                            resolution.contested.$field = Some(value);
                            resolution.fields.push(stringify!($field));
                        }
                    }
                )+
                resolution
            }

            /// This state read only where `marker` has a field set.
            fn masked_by(&self, marker: &Self) -> Self {
                Self {
                    $($field: marker.$field.as_ref().and(self.$field.clone()),)+
                }
            }

            /// A marker covering every field either side sets; values come from
            /// `first` where both do.
            fn merge_markers(first: &Self, second: &Self) -> Self {
                Self {
                    $($field: first.$field.clone().or_else(|| second.$field.clone()),)+
                }
            }

            /// One bit per field set, in declaration order. Undo restores by
            /// mask because a field filled from NULL has no prior value. Bit
            /// order must match `COLUMN_TYPES` and the `CASE` list in `restore`.
            fn mask(&self) -> i32 {
                let mut bits = 0i32;
                let mut bit = 0;
                $(
                    if self.$field.is_some() {
                        bits |= 1 << bit;
                    }
                    bit += 1;
                )+
                let _ = bit;
                bits
            }

            /// The state as one JSON object keyed by COLUMN name, for the
            /// `jsonb_to_recordset` set-based writes. `stringify!` keeps the
            /// keys and the SQL column list from drifting apart.
            fn sql_row(&self, asset_id: Uuid) -> serde_json::Value {
                let mut row = serde_json::Map::new();
                row.insert("asset_id".to_string(), serde_json::json!(asset_id));
                $(
                    row.insert(
                        stringify!($field).to_string(),
                        serde_json::to_value(&self.$field).unwrap_or(serde_json::Value::Null),
                    );
                )+
                serde_json::Value::Object(row)
            }
        }
    };
}

exif_projection! {
    make: String,
    model: String,
    lens: String,
    focal_length: f32,
    iso: i32,
    aperture: f32,
    shutter_speed: f32,
    orientation: i32,
    width: i32,
    height: i32,
    raw_format: String,
    flash: bool,
}

impl ExifState {
    fn from_row(row: &map::MetadataRow) -> Self {
        Self {
            make: row.make.clone(),
            model: row.model.clone(),
            lens: row.lens.clone(),
            focal_length: row.focal_length,
            iso: row.iso,
            aperture: row.aperture,
            shutter_speed: row.shutter_speed,
            orientation: row.orientation,
            width: row.width,
            height: row.height,
            raw_format: row.raw_format.clone(),
            flash: row.flash,
        }
    }
}

enum Outcome<T> {
    Keep,
    Write(T),
    Conflict(T),
}

fn outcome<T: Clone + PartialEq>(
    local: Option<&T>,
    base: Option<&T>,
    incoming: Option<&T>,
) -> Outcome<T> {
    let Some(incoming) = incoming else {
        return Outcome::Keep;
    };
    match local {
        None => Outcome::Write(incoming.clone()),
        Some(local) if local == incoming => Outcome::Keep,
        Some(local) if base == Some(local) => Outcome::Write(incoming.clone()),
        // The lrcat catalog has said nothing new since the last sync: the divergence was
        // already surfaced once and settled in RedLnx's favour.
        Some(_) if base == Some(incoming) => Outcome::Keep,
        Some(_) => Outcome::Conflict(incoming.clone()),
    }
}

#[derive(Default)]
struct Resolution {
    write: ExifState,
    contested: ExifState,
    fields: Vec<&'static str>,
}

/// What the last sync saw on the lrcat side, stored in
/// `catalog_asset_source.baseline_exif`.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExifBaseline {
    #[serde(default)]
    state: ExifState,
    #[serde(default)]
    keywords: Vec<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ExifChange {
    external_image_id: i64,
    external_global_id: String,
    asset_id: Uuid,
    path: String,
    /// Fields to write regardless of how conflicts are resolved.
    #[serde(default, skip_serializing_if = "ExifState::is_empty")]
    write: ExifState,
    /// Fields the lrcat catalog disagrees with, written only if the photographer
    /// picks the lrcat value for this conflict.
    #[serde(default, skip_serializing_if = "ExifState::is_empty")]
    contested: ExifState,
    /// What the planner saw locally at the fields it intends to touch. The
    /// freshness check compares against this, so a field edited after review
    /// stops the apply.
    #[serde(default, skip_serializing_if = "ExifState::is_empty")]
    local_before: ExifState,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    contested_fields: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    keywords_add: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    keywords_remove: Vec<String>,
    /// Nothing to write: the row only records a baseline for the next sync's
    /// three-way merge.
    adopt_only: bool,
    baseline: ExifBaseline,
}

impl ExifChange {
    fn conflicted(&self) -> bool {
        !self.contested_fields.is_empty()
    }
}

/// What the plan claimed. The changes are not persisted (a full backfill would
/// be ~100 MB of JSON): apply recomputes them from the re-read, hash-checked
/// snapshot and refuses if they no longer match this summary.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ExifSummary {
    pub(super) changed: usize,
    pub(super) conflicts: Vec<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ExifUndo {
    external_image_id: i64,
    asset_id: Uuid,
    /// Prior values at the fields the apply wrote. A field filled from NULL
    /// contributes nothing here — `mask` is what remembers it was touched.
    #[serde(default, skip_serializing_if = "ExifState::is_empty")]
    prior: ExifState,
    mask: i32,
    row_existed: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    keywords_added: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    keywords_removed: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    prior_baseline: Option<serde_json::Value>,
}

#[derive(sqlx::FromRow)]
struct ExifLinkRow {
    external_image_id: i64,
    external_global_id: Option<String>,
    asset_id: Uuid,
    path: String,
    baseline_exif: Option<serde_json::Value>,
    make: Option<String>,
    model: Option<String>,
    lens: Option<String>,
    focal_length: Option<f32>,
    iso: Option<i32>,
    aperture: Option<f32>,
    shutter_speed: Option<f32>,
    orientation: Option<i32>,
    width: Option<i32>,
    height: Option<i32>,
    raw_format: Option<String>,
    flash: Option<bool>,
}

impl ExifLinkRow {
    fn local(&self) -> ExifState {
        ExifState {
            make: self.make.clone(),
            model: self.model.clone(),
            lens: self.lens.clone(),
            focal_length: self.focal_length,
            iso: self.iso,
            aperture: self.aperture,
            shutter_speed: self.shutter_speed,
            orientation: self.orientation,
            width: self.width,
            height: self.height,
            raw_format: self.raw_format.clone(),
            flash: self.flash,
        }
    }
}

const LINK_QUERY: &str = "SELECT cas.external_image_id, cas.external_global_id, cas.asset_id, \
        f.path, cas.baseline_exif, \
        m.make, m.model, m.lens, m.focal_length, m.iso, m.aperture, m.shutter_speed, \
        m.orientation, m.width, m.height, m.raw_format, m.flash \
 FROM catalog_asset_source cas \
 JOIN asset a ON a.id = cas.asset_id \
 JOIN file f ON f.id = COALESCE(a.primary_file_id, \
     (SELECT id FROM file WHERE asset_id = a.id ORDER BY kind, id LIMIT 1)) \
 LEFT JOIN metadata m ON m.asset_id = cas.asset_id \
 WHERE cas.source_id = $1 ORDER BY cas.external_image_id";

pub(super) async fn prepare(
    pool: &sqlx::PgPool,
    source_id: Uuid,
    snapshot: &LrcatSnapshot,
) -> Result<(Vec<ExifChange>, Vec<LrcatSyncConflict>)> {
    let links: Vec<ExifLinkRow> = sqlx::query_as(LINK_QUERY)
        .bind(source_id)
        .fetch_all(pool)
        .await?;
    if links.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let asset_ids: Vec<Uuid> = links.iter().map(|link| link.asset_id).collect();
    let mut connection = pool.acquire().await?;
    let local_keywords = keywords::paths_by_asset(&mut connection, &asset_ids).await?;
    drop(connection);
    let incoming_keywords = incoming_keyword_paths(snapshot);

    // Virtual copies share their master's asset: their link rows would plan the
    // same write twice, and the second would read the first as a divergence.
    let incoming_exif: HashMap<i64, ExifState> = snapshot
        .images
        .iter()
        .filter(|image| image.master_image.is_none())
        .filter_map(|image| {
            map::metadata_row(image, Uuid::nil())
                .map(|row| (image.image_id, ExifState::from_row(&row)))
        })
        .collect();

    let mut changes = Vec::new();
    let mut conflicts = Vec::new();
    let mut seen_assets = HashSet::new();
    for link in &links {
        let Some(incoming) = incoming_exif.get(&link.external_image_id) else {
            continue;
        };
        if !seen_assets.insert(link.asset_id) {
            continue;
        }
        let baseline: Option<ExifBaseline> = link
            .baseline_exif
            .clone()
            .and_then(|value| serde_json::from_value(value).ok());
        let local = link.local();
        let resolution = ExifState::resolve(&local, baseline.as_ref().map(|b| &b.state), incoming);

        let local_paths = keyword_texts(local_keywords.get(&link.asset_id));
        let incoming_paths: Vec<String> = incoming_keywords
            .get(&link.external_image_id)
            .cloned()
            .unwrap_or_default();
        let base_paths = baseline.as_ref().map(|baseline| &baseline.keywords);
        let (keywords_add, keywords_remove) =
            keyword_delta(&local_paths, base_paths, &incoming_paths);

        let external_global_id = link
            .external_global_id
            .clone()
            .unwrap_or_else(|| format!("local:{}", link.external_image_id));
        let nothing_to_write = resolution.write.is_empty()
            && resolution.fields.is_empty()
            && keywords_add.is_empty()
            && keywords_remove.is_empty();
        let baseline_changed = baseline.as_ref().is_none_or(|baseline| {
            baseline.state != *incoming || baseline.keywords != incoming_paths
        });
        if nothing_to_write && !baseline_changed {
            continue;
        }

        let touched = ExifState::merge_markers(&resolution.write, &resolution.contested);
        let change = ExifChange {
            external_image_id: link.external_image_id,
            external_global_id,
            asset_id: link.asset_id,
            path: link.path.clone(),
            write: resolution.write,
            contested: resolution.contested,
            local_before: local.masked_by(&touched),
            contested_fields: resolution.fields.iter().map(|f| f.to_string()).collect(),
            keywords_add,
            keywords_remove,
            adopt_only: nothing_to_write,
            baseline: ExifBaseline {
                state: incoming.clone(),
                keywords: incoming_paths,
            },
        };
        if change.conflicted() {
            conflicts.push(conflict_for(&change, baseline.as_ref()));
        }
        changes.push(change);
    }
    Ok((changes, conflicts))
}

pub(super) fn summarize(changes: &[ExifChange], conflicts: &[LrcatSyncConflict]) -> ExifSummary {
    ExifSummary {
        changed: changes.iter().filter(|change| !change.adopt_only).count(),
        conflicts: conflicts
            .iter()
            .map(|conflict| conflict.id.clone())
            .collect(),
    }
}

/// Freshness check: the delta recomputed over current local state must match
/// the reviewed summary.
pub(super) fn verify_summary(fresh: &ExifSummary, reviewed: &ExifSummary) -> Result<()> {
    if fresh.changed == reviewed.changed && fresh.conflicts == reviewed.conflicts {
        return Ok(());
    }
    Err(crate::error::CatalogError::Invalid(
        "RedLnx metadata changed after the sync review; prepare the sync again".to_string(),
    ))
}

fn keyword_texts(paths: Option<&Vec<Vec<String>>>) -> Vec<String> {
    let mut texts: Vec<String> = paths
        .map(|paths| paths.iter().map(|path| path.join("|")).collect())
        .unwrap_or_default();
    texts.sort();
    texts.dedup();
    texts
}

/// Additive merge with baseline-gated removal: see the module header.
fn keyword_delta(
    local: &[String],
    base: Option<&Vec<String>>,
    incoming: &[String],
) -> (Vec<String>, Vec<String>) {
    let local_set: HashSet<&String> = local.iter().collect();
    let incoming_set: HashSet<&String> = incoming.iter().collect();
    let add: Vec<String> = incoming
        .iter()
        .filter(|path| !local_set.contains(path))
        .cloned()
        .collect();
    let remove: Vec<String> = base
        .map(|base| {
            base.iter()
                .filter(|path| !incoming_set.contains(path) && local_set.contains(path))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    (add, remove)
}

fn incoming_keyword_paths(snapshot: &LrcatSnapshot) -> HashMap<i64, Vec<String>> {
    let tree = &snapshot.keyword_tree;
    let by_id: HashMap<i64, (Option<i64>, &str)> = tree
        .keywords
        .iter()
        .map(|(id, parent, name)| (*id, (*parent, name.as_str())))
        .collect();
    let mut text_of: HashMap<i64, String> = HashMap::new();
    for &(id, _, _) in &tree.keywords {
        let mut segments = Vec::new();
        let mut cursor = Some(id);
        let mut guard = 0usize;
        while let Some(current) = cursor {
            let Some((parent, name)) = by_id.get(&current) else {
                break;
            };
            segments.push(*name);
            cursor = *parent;
            guard += 1;
            // A parent cycle in the lrcat would loop forever; the tree is at
            // most as deep as it is wide.
            if guard > by_id.len() {
                break;
            }
        }
        segments.reverse();
        text_of.insert(id, segments.join("|"));
    }

    let mut by_image: HashMap<i64, Vec<String>> = HashMap::new();
    for &(image_id, keyword_id) in &tree.memberships {
        if let Some(text) = text_of.get(&keyword_id).filter(|text| !text.is_empty()) {
            by_image.entry(image_id).or_default().push(text.clone());
        }
    }
    for paths in by_image.values_mut() {
        paths.sort();
        paths.dedup();
    }
    by_image
}

fn conflict_for(change: &ExifChange, baseline: Option<&ExifBaseline>) -> LrcatSyncConflict {
    LrcatSyncConflict {
        id: conflict_id(&change.external_global_id),
        asset_id: Some(change.asset_id),
        path: Some(change.path.clone()),
        category: SyncCategory::Exif,
        base: baseline
            .map(|baseline| serde_json::to_value(&baseline.state))
            .transpose()
            .unwrap_or_default()
            .unwrap_or(serde_json::Value::Null),
        local: serde_json::to_value(change.local_before.masked_by(&change.contested))
            .unwrap_or(serde_json::Value::Null),
        incoming: serde_json::to_value(&change.contested).unwrap_or(serde_json::Value::Null),
    }
}

fn conflict_id(external_global_id: &str) -> String {
    format!("asset:{external_global_id}:exif")
}

fn use_lrcat(selection: &LrcatSyncSelection, change: &ExifChange) -> bool {
    selection.use_lrcat_categories.contains(&SyncCategory::Exif)
        || selection
            .use_lrcat_conflicts
            .iter()
            .any(|id| id == &conflict_id(&change.external_global_id))
}

/// Rows per statement, so one `jsonb_to_recordset` never carries the whole
/// backfill in one parameter.
const CHUNK: usize = 5_000;

/// The projected columns, in the order the mask bits are assigned. The `CASE`
/// list in [`restore`] and the record definitions below read the same order.
const COLUMN_TYPES: &str = "asset_id uuid, make text, model text, lens text, \
     focal_length real, iso int, aperture real, shutter_speed real, orientation int, \
     width int, height int, raw_format text, flash boolean";

pub(super) struct ApplyOutcome {
    pub(super) applied: usize,
    pub(super) kept: Vec<KeptExifConflict>,
    pub(super) undo: Vec<ExifUndo>,
}

/// What one change decided, before anything is written; deciding the whole set
/// first lets the writes be batched.
struct Decision<'a> {
    change: &'a ExifChange,
    state: ExifState,
    keywords_add: &'a [String],
    keywords_remove: &'a [String],
}

pub(super) async fn apply(
    tx: &mut PgConnection,
    source_id: Uuid,
    changes: &[ExifChange],
    selection: &LrcatSyncSelection,
) -> Result<ApplyOutcome> {
    if !selection.exif || changes.is_empty() {
        return Ok(ApplyOutcome {
            applied: 0,
            kept: Vec::new(),
            undo: Vec::new(),
        });
    }

    let mut kept = Vec::new();
    let mut decisions = Vec::with_capacity(changes.len());
    for change in changes {
        if change.adopt_only {
            decisions.push(Decision {
                change,
                state: ExifState::default(),
                keywords_add: &[],
                keywords_remove: &[],
            });
            continue;
        }
        let take_lrcat = !change.conflicted() || use_lrcat(selection, change);
        if !take_lrcat {
            kept.push(KeptExifConflict {
                path: change.path.clone(),
                fields: change.contested_fields.clone(),
            });
        }
        let state = if take_lrcat {
            ExifState::merge_markers(&change.contested, &change.write)
        } else {
            change.write.clone()
        };
        decisions.push(Decision {
            change,
            state,
            keywords_add: &change.keywords_add,
            keywords_remove: if take_lrcat {
                change.keywords_remove.as_slice()
            } else {
                &[]
            },
        });
    }

    let touched_assets: Vec<Uuid> = decisions
        .iter()
        .filter(|decision| decision.touches_anything())
        .map(|decision| decision.change.asset_id)
        .collect();
    let prior_rows = load_prior_rows(tx, &touched_assets).await?;
    let keyword_ids = resolve_keyword_ids(tx, &decisions).await?;

    let mut undo = Vec::with_capacity(decisions.len());
    for decision in &decisions {
        let touched = decision.touches_anything();
        undo.push(ExifUndo {
            external_image_id: decision.change.external_image_id,
            asset_id: decision.change.asset_id,
            prior: touched
                .then(|| {
                    prior_rows
                        .get(&decision.change.asset_id)
                        .map(|prior| prior.masked_by(&decision.state))
                })
                .flatten()
                .unwrap_or_default(),
            mask: decision.state.mask(),
            row_existed: !touched || prior_rows.contains_key(&decision.change.asset_id),
            keywords_added: decision.keywords_add.to_vec(),
            keywords_removed: decision.keywords_remove.to_vec(),
            prior_baseline: None,
        });
    }
    load_prior_baselines(tx, source_id, &mut undo).await?;

    write_states(tx, &decisions).await?;
    tag_assets(tx, &decisions, &keyword_ids).await?;
    untag_assets(tx, &decisions, &keyword_ids).await?;
    write_baselines(tx, source_id, &decisions).await?;

    let applied = decisions
        .iter()
        .filter(|decision| decision.touches_anything())
        .count();
    Ok(ApplyOutcome {
        applied,
        kept,
        undo,
    })
}

impl Decision<'_> {
    fn touches_anything(&self) -> bool {
        !self.state.is_empty() || !self.keywords_add.is_empty() || !self.keywords_remove.is_empty()
    }
}

async fn load_prior_rows(
    tx: &mut PgConnection,
    asset_ids: &[Uuid],
) -> Result<HashMap<Uuid, ExifState>> {
    let mut prior = HashMap::with_capacity(asset_ids.len());
    for chunk in asset_ids.chunks(CHUNK) {
        let rows: Vec<PriorRow> = sqlx::query_as(
            "SELECT asset_id, make, model, lens, focal_length, iso, aperture, shutter_speed, \
                    orientation, width, height, raw_format, flash \
             FROM metadata WHERE asset_id = ANY($1)",
        )
        .bind(chunk)
        .fetch_all(&mut *tx)
        .await?;
        prior.extend(rows.into_iter().map(|row| (row.asset_id, row.state)));
    }
    Ok(prior)
}

struct PriorRow {
    asset_id: Uuid,
    state: ExifState,
}

impl<'r> sqlx::FromRow<'r, sqlx::postgres::PgRow> for PriorRow {
    fn from_row(row: &'r sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        Ok(PriorRow {
            asset_id: row.try_get("asset_id")?,
            state: ExifState {
                make: row.try_get("make")?,
                model: row.try_get("model")?,
                lens: row.try_get("lens")?,
                focal_length: row.try_get("focal_length")?,
                iso: row.try_get("iso")?,
                aperture: row.try_get("aperture")?,
                shutter_speed: row.try_get("shutter_speed")?,
                orientation: row.try_get("orientation")?,
                width: row.try_get("width")?,
                height: row.try_get("height")?,
                raw_format: row.try_get("raw_format")?,
                flash: row.try_get("flash")?,
            },
        })
    }
}

async fn load_prior_baselines(
    tx: &mut PgConnection,
    source_id: Uuid,
    undo: &mut [ExifUndo],
) -> Result<()> {
    let ids: Vec<i64> = undo.iter().map(|entry| entry.external_image_id).collect();
    let mut stored: HashMap<i64, serde_json::Value> = HashMap::new();
    for chunk in ids.chunks(CHUNK) {
        let rows: Vec<(i64, Option<serde_json::Value>)> = sqlx::query_as(
            "SELECT external_image_id, baseline_exif FROM catalog_asset_source \
             WHERE source_id = $1 AND external_image_id = ANY($2)",
        )
        .bind(source_id)
        .bind(chunk)
        .fetch_all(&mut *tx)
        .await?;
        stored.extend(
            rows.into_iter()
                .filter_map(|(id, value)| value.map(|value| (id, value))),
        );
    }
    for entry in undo {
        entry.prior_baseline = stored.remove(&entry.external_image_id);
    }
    Ok(())
}

/// Every distinct keyword path the batch touches, resolved once: the tree is
/// shared, and find-or-create must not race with itself.
async fn resolve_keyword_ids(
    tx: &mut PgConnection,
    decisions: &[Decision<'_>],
) -> Result<HashMap<String, Uuid>> {
    let mut wanted: HashSet<&str> = HashSet::new();
    let mut removable: HashSet<&str> = HashSet::new();
    for decision in decisions {
        wanted.extend(decision.keywords_add.iter().map(String::as_str));
        removable.extend(decision.keywords_remove.iter().map(String::as_str));
    }
    let mut ids = HashMap::with_capacity(wanted.len() + removable.len());
    for path in wanted {
        let segments: Vec<String> = path.split('|').map(str::to_string).collect();
        if let Some(id) = keywords::resolve_path(&mut *tx, &segments).await? {
            ids.insert(path.to_string(), id);
        }
    }
    for path in removable {
        if ids.contains_key(path) {
            continue;
        }
        let segments: Vec<String> = path.split('|').map(str::to_string).collect();
        if let Some(id) = keywords::resolve_existing_path(&mut *tx, &segments).await? {
            ids.insert(path.to_string(), id);
        }
    }
    Ok(ids)
}

async fn write_states(tx: &mut PgConnection, decisions: &[Decision<'_>]) -> Result<()> {
    let rows: Vec<serde_json::Value> = decisions
        .iter()
        .filter(|decision| !decision.state.is_empty())
        .map(|decision| decision.state.sql_row(decision.change.asset_id))
        .collect();
    // COALESCE, not assignment: a field this plan is not writing arrives NULL
    // and must leave the stored value alone.
    let sql = format!(
        "INSERT INTO metadata (asset_id, make, model, lens, focal_length, iso, aperture, \
             shutter_speed, orientation, width, height, raw_format, flash) \
         SELECT asset_id, make, model, lens, focal_length, iso, aperture, shutter_speed, \
             orientation, width, height, raw_format, flash \
         FROM jsonb_to_recordset($1::jsonb) AS source({COLUMN_TYPES}) \
         ON CONFLICT (asset_id) DO UPDATE SET \
             make = COALESCE(EXCLUDED.make, metadata.make), \
             model = COALESCE(EXCLUDED.model, metadata.model), \
             lens = COALESCE(EXCLUDED.lens, metadata.lens), \
             focal_length = COALESCE(EXCLUDED.focal_length, metadata.focal_length), \
             iso = COALESCE(EXCLUDED.iso, metadata.iso), \
             aperture = COALESCE(EXCLUDED.aperture, metadata.aperture), \
             shutter_speed = COALESCE(EXCLUDED.shutter_speed, metadata.shutter_speed), \
             orientation = COALESCE(EXCLUDED.orientation, metadata.orientation), \
             width = COALESCE(EXCLUDED.width, metadata.width), \
             height = COALESCE(EXCLUDED.height, metadata.height), \
             raw_format = COALESCE(EXCLUDED.raw_format, metadata.raw_format), \
             flash = COALESCE(EXCLUDED.flash, metadata.flash)"
    );
    for chunk in rows.chunks(CHUNK) {
        sqlx::query(sqlx::AssertSqlSafe(sql.clone()))
            .bind(serde_json::Value::Array(chunk.to_vec()))
            .execute(&mut *tx)
            .await?;
    }
    Ok(())
}

fn keyword_pairs<'a>(
    decisions: &'a [Decision<'a>],
    ids: &HashMap<String, Uuid>,
    pick: impl Fn(&'a Decision<'a>) -> &'a [String],
) -> (Vec<Uuid>, Vec<Uuid>) {
    let mut assets = Vec::new();
    let mut keywords = Vec::new();
    for decision in decisions {
        for path in pick(decision) {
            if let Some(id) = ids.get(path) {
                assets.push(decision.change.asset_id);
                keywords.push(*id);
            }
        }
    }
    (assets, keywords)
}

async fn tag_assets(
    tx: &mut PgConnection,
    decisions: &[Decision<'_>],
    ids: &HashMap<String, Uuid>,
) -> Result<()> {
    let (assets, keywords) = keyword_pairs(decisions, ids, |decision| decision.keywords_add);
    for (asset_chunk, keyword_chunk) in assets.chunks(CHUNK).zip(keywords.chunks(CHUNK)) {
        sqlx::query(
            "INSERT INTO asset_keyword (asset_id, keyword_id) \
             SELECT * FROM unnest($1::uuid[], $2::uuid[]) ON CONFLICT DO NOTHING",
        )
        .bind(asset_chunk)
        .bind(keyword_chunk)
        .execute(&mut *tx)
        .await?;
    }
    Ok(())
}

async fn untag_assets(
    tx: &mut PgConnection,
    decisions: &[Decision<'_>],
    ids: &HashMap<String, Uuid>,
) -> Result<()> {
    let (assets, keywords) = keyword_pairs(decisions, ids, |decision| decision.keywords_remove);
    for (asset_chunk, keyword_chunk) in assets.chunks(CHUNK).zip(keywords.chunks(CHUNK)) {
        sqlx::query(
            "DELETE FROM asset_keyword ak USING unnest($1::uuid[], $2::uuid[]) \
                 AS doomed(asset_id, keyword_id) \
             WHERE ak.asset_id = doomed.asset_id AND ak.keyword_id = doomed.keyword_id",
        )
        .bind(asset_chunk)
        .bind(keyword_chunk)
        .execute(&mut *tx)
        .await?;
    }
    Ok(())
}

async fn write_baselines(
    tx: &mut PgConnection,
    source_id: Uuid,
    decisions: &[Decision<'_>],
) -> Result<()> {
    let ids: Vec<i64> = decisions
        .iter()
        .map(|decision| decision.change.external_image_id)
        .collect();
    let baselines: Vec<serde_json::Value> = decisions
        .iter()
        .map(|decision| {
            serde_json::to_value(&decision.change.baseline).unwrap_or(serde_json::Value::Null)
        })
        .collect();
    for (id_chunk, baseline_chunk) in ids.chunks(CHUNK).zip(baselines.chunks(CHUNK)) {
        sqlx::query(
            "UPDATE catalog_asset_source AS cas \
             SET baseline_exif = fresh.baseline, last_seen_ts = now() \
             FROM unnest($2::bigint[], $3::jsonb[]) AS fresh(external_image_id, baseline) \
             WHERE cas.source_id = $1 AND cas.external_image_id = fresh.external_image_id",
        )
        .bind(source_id)
        .bind(id_chunk)
        .bind(baseline_chunk)
        .execute(&mut *tx)
        .await?;
    }
    Ok(())
}

/// Undo restores exactly the columns the apply touched, by mask. Keyword nodes
/// created by the apply stay: they are shared, and deleting one could orphan
/// another asset's ancestry.
pub(super) async fn restore(
    tx: &mut PgConnection,
    source_id: Uuid,
    undo: &[ExifUndo],
) -> Result<()> {
    if undo.is_empty() {
        return Ok(());
    }
    let vanished: Vec<Uuid> = undo
        .iter()
        .filter(|entry| !entry.row_existed)
        .map(|entry| entry.asset_id)
        .collect();
    for chunk in vanished.chunks(CHUNK) {
        sqlx::query("DELETE FROM metadata WHERE asset_id = ANY($1)")
            .bind(chunk)
            .execute(&mut *tx)
            .await?;
    }

    let rows: Vec<serde_json::Value> = undo
        .iter()
        .filter(|entry| entry.row_existed && entry.mask != 0)
        .map(|entry| {
            let mut row = entry.prior.sql_row(entry.asset_id);
            if let serde_json::Value::Object(fields) = &mut row {
                fields.insert("mask".to_string(), serde_json::json!(entry.mask));
            }
            row
        })
        .collect();
    // Bit order is the declaration order of `exif_projection!`; see `mask`.
    let sql = format!(
        "UPDATE metadata AS m SET \
             make = CASE WHEN (p.mask & 1) > 0 THEN p.make ELSE m.make END, \
             model = CASE WHEN (p.mask & 2) > 0 THEN p.model ELSE m.model END, \
             lens = CASE WHEN (p.mask & 4) > 0 THEN p.lens ELSE m.lens END, \
             focal_length = CASE WHEN (p.mask & 8) > 0 THEN p.focal_length \
                 ELSE m.focal_length END, \
             iso = CASE WHEN (p.mask & 16) > 0 THEN p.iso ELSE m.iso END, \
             aperture = CASE WHEN (p.mask & 32) > 0 THEN p.aperture ELSE m.aperture END, \
             shutter_speed = CASE WHEN (p.mask & 64) > 0 THEN p.shutter_speed \
                 ELSE m.shutter_speed END, \
             orientation = CASE WHEN (p.mask & 128) > 0 THEN p.orientation \
                 ELSE m.orientation END, \
             width = CASE WHEN (p.mask & 256) > 0 THEN p.width ELSE m.width END, \
             height = CASE WHEN (p.mask & 512) > 0 THEN p.height ELSE m.height END, \
             raw_format = CASE WHEN (p.mask & 1024) > 0 THEN p.raw_format \
                 ELSE m.raw_format END, \
             flash = CASE WHEN (p.mask & 2048) > 0 THEN p.flash ELSE m.flash END \
         FROM jsonb_to_recordset($1::jsonb) AS p({COLUMN_TYPES}, mask int) \
         WHERE m.asset_id = p.asset_id"
    );
    for chunk in rows.chunks(CHUNK) {
        sqlx::query(sqlx::AssertSqlSafe(sql.clone()))
            .bind(serde_json::Value::Array(chunk.to_vec()))
            .execute(&mut *tx)
            .await?;
    }

    restore_keywords(tx, undo).await?;

    let ids: Vec<i64> = undo.iter().map(|entry| entry.external_image_id).collect();
    let baselines: Vec<Option<serde_json::Value>> = undo
        .iter()
        .map(|entry| entry.prior_baseline.clone())
        .collect();
    for (id_chunk, baseline_chunk) in ids.chunks(CHUNK).zip(baselines.chunks(CHUNK)) {
        sqlx::query(
            "UPDATE catalog_asset_source AS cas SET baseline_exif = prior.baseline \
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

async fn restore_keywords(tx: &mut PgConnection, undo: &[ExifUndo]) -> Result<()> {
    let mut paths: HashSet<&str> = HashSet::new();
    for entry in undo {
        paths.extend(entry.keywords_added.iter().map(String::as_str));
        paths.extend(entry.keywords_removed.iter().map(String::as_str));
    }
    let mut ids = HashMap::with_capacity(paths.len());
    for path in paths {
        let segments: Vec<String> = path.split('|').map(str::to_string).collect();
        if let Some(id) = keywords::resolve_existing_path(&mut *tx, &segments).await? {
            ids.insert(path.to_string(), id);
        }
    }

    let mut untag = (Vec::new(), Vec::new());
    let mut retag = (Vec::new(), Vec::new());
    for entry in undo {
        for path in &entry.keywords_added {
            if let Some(id) = ids.get(path) {
                untag.0.push(entry.asset_id);
                untag.1.push(*id);
            }
        }
        for path in &entry.keywords_removed {
            if let Some(id) = ids.get(path) {
                retag.0.push(entry.asset_id);
                retag.1.push(*id);
            }
        }
    }
    for (asset_chunk, keyword_chunk) in untag.0.chunks(CHUNK).zip(untag.1.chunks(CHUNK)) {
        sqlx::query(
            "DELETE FROM asset_keyword ak USING unnest($1::uuid[], $2::uuid[]) \
                 AS doomed(asset_id, keyword_id) \
             WHERE ak.asset_id = doomed.asset_id AND ak.keyword_id = doomed.keyword_id",
        )
        .bind(asset_chunk)
        .bind(keyword_chunk)
        .execute(&mut *tx)
        .await?;
    }
    for (asset_chunk, keyword_chunk) in retag.0.chunks(CHUNK).zip(retag.1.chunks(CHUNK)) {
        sqlx::query(
            "INSERT INTO asset_keyword (asset_id, keyword_id) \
             SELECT * FROM unnest($1::uuid[], $2::uuid[]) ON CONFLICT DO NOTHING",
        )
        .bind(asset_chunk)
        .bind(keyword_chunk)
        .execute(&mut *tx)
        .await?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "sync_exif_tests.rs"]
mod tests;
