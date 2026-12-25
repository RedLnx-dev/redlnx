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

//! PostgreSQL catalog persistence, aggregate rows, and indexed query execution.
//! This module owns relational and semantic data access; interaction policy
//! stays in the app layer. Facet predicates and aggregate counts must describe
//! the same photo population exposed to the UI.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use sqlx::{FromRow, PgPool, Postgres, QueryBuilder};
use uuid::Uuid;

use crate::error::Result;
use crate::ingest::{hnsw_index_name, model_literal, model_vector};
use crate::path_text::canonical_path_text;
use crate::query::{SortDir, SortKey, SortSpec};

pub const STABLE_SEMANTIC_PAGE_CAP: i64 = 1000;

/// Search availability is distinct from queue progress: a model can have
/// vectors while its shared HNSW index is not yet usable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SimilarIndexState {
    NoVectors,
    Absent,
    Building,
    Invalid,
    Ready,
}

/// Relational facets: the WHERE restricts, the embedding distance orders.
/// Persisted inside the
/// `QueryIr` jsonb: fields are only ever added, never renamed. Ranges are
/// inclusive except `capture_to` (exclusive, so month/year ranges compose);
/// string facets match the exact DISTINCT value the parser resolved.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct FacetFilter {
    pub make: Option<String>,
    pub model: Option<String>,
    pub lens: Option<String>,
    pub focal_min: Option<f32>,
    pub focal_max: Option<f32>,
    pub iso_min: Option<i32>,
    pub iso_max: Option<i32>,
    pub aperture_min: Option<f32>,
    pub aperture_max: Option<f32>,
    pub capture_from: Option<DateTime<Utc>>,
    pub capture_to: Option<DateTime<Utc>>,
    pub rating_min: Option<i32>,
    pub rating_max: Option<i32>,
    pub pick: Option<bool>,
    pub reject: Option<bool>,
    pub color_label: Option<i32>,
    pub keyword: Option<String>,
    /// Photos showing this person: a face of theirs in `face_assignment`.
    pub person_id: Option<Uuid>,
    /// Subtree filter via `collection_closure`: the parent includes children.
    pub collection_id: Option<Uuid>,
    /// Direct members only, without expanding the collection subtree.
    pub collection_exact: Option<Uuid>,
    /// External catalog provenance. An asset imported by several sources
    /// matches every one of them without duplicating the logical photo.
    pub source_id: Option<Uuid>,
    /// Directory filter on `file.path`, strict directory boundary, both
    /// separators (`/a/b` matches `/a/b/x.raf` and `C:\a\b\x.raf`-style
    /// children, never `/a/bb`).
    pub folder: Option<String>,
    /// Exact parent directory for bounded scope paging (filmstrip/editor).
    pub folder_exact: Option<String>,
    /// Filename-stem lookup: case-insensitive substring match on the basename
    /// of any photo file of the asset ("dscf0001" matches `DSCF0001.RAF`).
    /// Absent in older persisted IRs.
    pub filename: Option<String>,
    /// Typed IPTC field filters (`creator:`, `city:`, `caption:`, `copyright:`),
    /// served by partial-word `pg_trgm` GIN indexes.
    pub creator: Option<String>,
    pub city: Option<String>,
    pub caption: Option<String>,
    pub copyright: Option<String>,
    pub missing: Option<bool>,
    /// Captured within the last span counted back from now ("last 30 days"):
    /// relative, so a saved query keeps meaning "recent".
    pub captured_within: Option<RelativeSpan>,
    /// Some develop saved on any variant (`true`) or none at all (`false`).
    pub developed: Option<bool>,
    /// A GPS location in the catalog (`true`) or none (`false`). The map's
    /// "to place" list asks it together with a folder or collection facet.
    pub located: Option<bool>,
    /// Inside a workspace's lens: resolved before execution
    /// (`Store::resolve_smart_scope`) into the folders and collections the
    /// workspace names; the SQL builder never sees it.
    pub workspace_id: Option<Uuid>,
    /// A workspace lens as `Store::resolve_workspace_scope` resolves it: the
    /// photos under one of these folders or in one of these collection
    /// subtrees, as two set conditions rather than one per folder and per
    /// collection (a workspace names dozens). Never persisted.
    #[serde(skip)]
    pub lens_folders: Vec<String>,
    #[serde(skip)]
    pub lens_collections: Vec<Uuid>,
    /// Every stored spelling of the maker, camera and lens named above, as
    /// `Store::resolve_camera_spellings` finds them: the metadata writes one
    /// camera several ways and the filter is one entry. Never persisted.
    #[serde(skip)]
    pub make_spellings: Vec<String>,
    #[serde(skip)]
    pub model_spellings: Vec<String>,
    #[serde(skip)]
    pub lens_spellings: Vec<String>,
    /// The photos whose IPTC fields hold every word of the search text, as
    /// `Store::resolve_smart_scope` finds them: they lead a text search and
    /// restrict nothing. Never persisted.
    #[serde(skip)]
    pub iptc_matches: Vec<Uuid>,
    /// The photos whose IPTC fields hold the word `filename` was typed as:
    /// they match that facet beside the files it names. Never persisted.
    #[serde(skip)]
    pub filename_matches: Vec<Uuid>,
    /// The typed job-identifier word to match against `iptc.search_text` beside
    /// `filename`, resolved via `iptc_search_trgm_idx` in SQL without fetching
    /// an unbounded UUID list. Never persisted.
    #[serde(skip)]
    pub filename_iptc: Option<String>,
    /// "Any" and "none" groups: a photo matches when it matches at least one
    /// of `any` (each entry a conjunction of its own facets) and none of
    /// `none`. Empty = no group.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub any: Vec<FacetFilter>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub none: Vec<FacetFilter>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SpanUnit {
    Days,
    Weeks,
    Months,
    Years,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RelativeSpan {
    pub amount: i32,
    pub unit: SpanUnit,
}

impl FacetFilter {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub(crate) fn needs_flags(&self) -> bool {
        self.rating_min.is_some()
            || self.rating_max.is_some()
            || self.pick.is_some()
            || self.reject.is_some()
            || self.color_label.is_some()
            || self.groups().any(FacetFilter::needs_flags)
    }

    fn needs_capture(&self) -> bool {
        self.capture_from.is_some()
            || self.capture_to.is_some()
            || self.captured_within.is_some()
            || self.groups().any(FacetFilter::needs_capture)
    }

    fn groups(&self) -> impl Iterator<Item = &FacetFilter> {
        self.any.iter().chain(&self.none)
    }
}

/// Bucket key for months with no `capture_ts` (sorted after all real months).
pub const UNKNOWN_BUCKET: &str = "unknown";

#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BucketGranularity {
    #[default]
    Month,
    Day,
    Hour,
    Year,
}

impl BucketGranularity {
    fn format(self) -> &'static str {
        match self {
            Self::Month => "YYYY-MM",
            Self::Day => "YYYY-MM-DD",
            Self::Hour => "YYYY-MM-DD HH24",
            Self::Year => "YYYY",
        }
    }
}

/// File kinds in the library grid (paged by capture-month bucket, never by
/// offset); video/other are display-only and stay out of it.
pub(crate) const PHOTO_KINDS_SQL: &str = "('raw','dng','jpeg')";

/// The assets the grid never shows, their primary file not being a photo: few,
/// so a count takes them off instead of joining every member to its file.
fn not_photos_cte() -> String {
    format!(
        "not_photo AS MATERIALIZED (\
           SELECT id FROM asset WHERE primary_file_id IS NULL \
              OR primary_file_id IN (SELECT id FROM file WHERE kind NOT IN {PHOTO_KINDS_SQL}))"
    )
}

/// `SELECT … FROM` for `CollectionCard`, shared by the browse list and the
/// search head so the two cannot drift; the caller appends WHERE and ORDER BY.
/// The aggregate walks `collection_closure` once for all cards and returns the
/// ordered preview strip with the count, keeping covers consistent with the
/// `collection_id` facet used by the opened grid: photos only, and a stack
/// whose top is in the collection counts as that top.
///
/// One sort serves the count and the covers: a photo in two collections of a
/// subtree takes one rank, so the last rank is the number of photos. A stack is
/// matched from its own few photos, not from every member against every other.
fn collection_card_source() -> String {
    format!(
        "WITH {not_photos}, under_top AS MATERIALIZED (\
           SELECT DISTINCT mc.ancestor AS collection_id, sm.asset_id \
           FROM stack s \
           JOIN stack_member sm ON sm.stack_id = s.id AND sm.asset_id <> s.pick_asset_id \
           JOIN collection_member m ON m.asset_id = sm.asset_id \
           JOIN collection_closure mc ON mc.descendant = m.collection_id \
           JOIN collection_member top ON top.asset_id = s.pick_asset_id \
           JOIN collection_closure tc ON tc.descendant = top.collection_id \
                AND tc.ancestor = mc.ancestor \
           WHERE s.pick_asset_id NOT IN (SELECT id FROM not_photo)\
         ), ranked AS (\
           SELECT cc.ancestor AS collection_id, a.id AS asset_id, a.capture_ts, a.created_ts, \
                  dense_rank() OVER (\
                    PARTITION BY cc.ancestor \
                    ORDER BY a.capture_ts DESC NULLS LAST, a.id DESC\
                  ) AS preview_rank \
           FROM collection_closure cc \
           JOIN collection_member cm ON cm.collection_id = cc.descendant \
           JOIN asset a ON a.id = cm.asset_id \
           WHERE a.id NOT IN (SELECT id FROM not_photo) \
             AND NOT EXISTS (SELECT 1 FROM under_top u \
                  WHERE u.collection_id = cc.ancestor AND u.asset_id = cm.asset_id)\
         ), collection_card_agg AS (\
           SELECT collection_id, max(preview_rank) AS count, \
                  max(capture_ts) AS latest_capture_ts, \
                  max(created_ts) AS latest_import_ts, \
                  array_agg(asset_id) FILTER (WHERE preview_rank <= 4) AS cover_ids, \
                  array_agg(preview_rank) FILTER (WHERE preview_rank <= 4) AS cover_ranks \
           FROM ranked \
           GROUP BY collection_id\
         ) \
         SELECT c.id, c.parent_id, c.name, c.origin, c.kind, c.query, c.train_include, \
                COALESCE(agg.count, 0) AS count, agg.latest_capture_ts, agg.latest_import_ts, \
                COALESCE(c.cover_asset_id, (covers.asset_ids)[1]) AS cover_asset_id, \
                COALESCE(covers.asset_ids, ARRAY[]::uuid[]) AS preview_asset_ids, \
                COALESCE(covers.paths, ARRAY[]::text[]) AS preview_paths \
         FROM collection c \
         LEFT JOIN collection_card_agg agg ON agg.collection_id = c.id \
         LEFT JOIN LATERAL (\
           SELECT array_agg(a.id ORDER BY cover.rank) AS asset_ids, \
                  array_agg(f.path ORDER BY cover.rank) AS paths \
           FROM (SELECT DISTINCT * FROM unnest(agg.cover_ids, agg.cover_ranks) AS u(id, rank)) cover \
           JOIN asset a ON a.id = cover.id \
           JOIN file f ON f.id = a.primary_file_id\
         ) covers ON true",
        not_photos = not_photos_cte()
    )
}

/// Photo count per folder; `file_filter` narrows the files before the
/// aggregate (`f`), which over the whole catalog costs ~0.9 s.
fn folder_count_source(file_filter: &str) -> String {
    format!(
        "SELECT sub.dir, count(DISTINCT sub.asset_id) AS count, \
                (tf.dir IS NOT NULL) AS train_include, \
                max(a.created_ts) AS last_import_ts FROM (\
           SELECT f.asset_id, regexp_replace(f.path, '[/\\\\][^/\\\\]*$', '') AS dir \
           FROM file f WHERE f.kind IN {PHOTO_KINDS_SQL}{file_filter}) sub \
         JOIN asset a ON a.id = sub.asset_id \
         LEFT JOIN train_folder tf ON tf.dir = sub.dir \
         GROUP BY sub.dir, tf.dir"
    )
}

fn escaped_search_needle(needle: &str) -> Option<(String, String)> {
    let exact = needle.trim().to_lowercase();
    if exact.is_empty() {
        return None;
    }
    let escaped = exact
        .replace('#', "##")
        .replace('%', "#%")
        .replace('_', "#_");
    Some((escaped, exact))
}

/// `needle` opens a word of `name_lower`: at its start or after a character
/// that is not a letter or a digit. "red" opens a word of "red fang" and of
/// "august burns red", not of "sacred reich".
fn opens_a_word(name_lower: &str, needle: &str) -> bool {
    name_lower.match_indices(needle).any(|(start, _)| {
        !name_lower[..start]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric)
    })
}

/// The needle as a POSIX pattern matching where it opens a word, for the
/// suggestions SQL filters by name.
fn word_start_pattern(exact: &str) -> String {
    let mut pattern = String::from("(^|[^[:alnum:]])");
    for c in exact.chars() {
        if "\\.^$|?*+()[]{}".contains(c) {
            pattern.push('\\');
        }
        pattern.push(c);
    }
    pattern
}

/// Collections with a word of their NAME opening with `needle`, for the head
/// of the search response, picked from the cards the collections view already
/// loaded (re-aggregating them costs ~1.7 s on 285k photos). Ranked exact
/// match, name prefix, another word's prefix, then by name; bounded.
pub fn collection_card_suggestions(
    cards: &[CollectionCard],
    needle: &str,
    limit: usize,
) -> Vec<CollectionCard> {
    let Some((_, exact)) = escaped_search_needle(needle) else {
        return Vec::new();
    };
    let mut hits: Vec<(u8, &CollectionCard)> = cards
        .iter()
        .filter_map(|card| {
            let name = card.name.to_lowercase();
            let rank = if name == exact {
                0
            } else if name.starts_with(&exact) {
                1
            } else if opens_a_word(&name, &exact) {
                2
            } else {
                return None;
            };
            Some((rank, card))
        })
        .collect();
    hits.sort_by(|left, right| {
        left.0
            .cmp(&right.0)
            .then_with(|| left.1.name.cmp(&right.1.name))
    });
    hits.into_iter()
        .take(limit.clamp(1, 50))
        .map(|(_, card)| card.clone())
        .collect()
}

/// The viewer's "Similar" kNN over `model_id`'s `dims`-wide vectors.
fn similar_by_asset_sql(model_id: &str, dims: usize) -> String {
    let vector = model_vector("", dims);
    let model = model_literal(model_id);
    format!(
        "SELECT asset_id, \
                ({vector} <=> (SELECT {vector} FROM embedding \
                               WHERE asset_id = $1 AND model_id = {model})) AS distance \
         FROM embedding \
         WHERE model_id = {model} AND asset_id <> $1 \
         ORDER BY distance LIMIT $2"
    )
}

#[derive(Debug, Clone, FromRow, serde::Serialize)]
pub struct MonthBucket {
    pub year_month: String,
    pub count: i64,
}

#[derive(Debug, Clone, FromRow, serde::Serialize)]
pub struct FolderCount {
    pub dir: String,
    pub count: i64,
    pub train_include: bool,
    /// Newest `asset.created_ts` under the dir: when the folder last entered
    /// the catalog, not when its photos were shot; the console orders by it.
    pub last_import_ts: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, FromRow, serde::Serialize)]
pub struct KeywordCount {
    pub name: String,
    pub count: i64,
}

#[derive(Debug, Clone, FromRow, serde::Serialize)]
pub struct CollectionNode {
    pub id: Uuid,
    pub parent_id: Option<Uuid>,
    pub name: String,
    pub origin: String,
    pub direct_count: i64,
    pub train_include: bool,
    /// Presentation state (migration 0026): manual position among siblings plus
    /// the pin/colour/icon triple the sidebar renders.
    pub sort_index: i32,
    pub pinned: bool,
    pub color: Option<String>,
    pub icon: Option<String>,
    /// `manual` | `smart` (migration 0040). A smart node carries its saved
    /// `query` and counts the query's relational results as its own.
    pub kind: String,
    pub query: Option<serde_json::Value>,
    #[sqlx(default)]
    pub query_error: Option<String>,
}

#[derive(Debug, Clone, FromRow, serde::Serialize)]
pub struct CollectionCard {
    pub id: Uuid,
    pub parent_id: Option<Uuid>,
    pub name: String,
    pub origin: String,
    pub kind: String,
    pub query: Option<serde_json::Value>,
    #[sqlx(default)]
    pub query_error: Option<String>,
    pub train_include: bool,
    pub count: i64,
    pub cover_asset_id: Option<Uuid>,
    pub preview_asset_ids: Vec<Uuid>,
    pub preview_paths: Vec<String>,
    /// Newest `asset.capture_ts` in the subtree (`FolderCount` orders by
    /// import instead). `None` for an empty set or one with no capture dates.
    pub latest_capture_ts: Option<DateTime<Utc>>,
    /// Newest `asset.created_ts` in the subtree, the import axis of
    /// `FolderCount::last_import_ts`. `None` for an empty set and for a smart
    /// collection, which has no members.
    pub latest_import_ts: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, FromRow, serde::Serialize)]
pub struct AssetCard {
    pub asset_id: Uuid,
    pub capture_ts: Option<DateTime<Utc>>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub orientation: Option<i32>,
    pub path: String,
    pub kind: String,
    /// Star rating 1..5 (`None` when unrated), decoded from `ratings_flags`.
    pub rating: Option<i32>,
    pub pick: bool,
    pub reject: bool,
    /// Color-label code 1..6 (`None` when unlabelled); see `import::flags`.
    pub color_label: Option<i32>,
    /// Stable display labels (`name · short-id`) for every source provenance.
    pub source_labels: Vec<String>,
    /// The develop this row is. A photo with alternatives yields one card per
    /// live variant.
    pub variant_id: Uuid,
    pub variant_kind: String,
    pub variant_label: Option<String>,
    /// This variant has a saved develop that is an edit (not one Lightroom
    /// never developed): the `developed` search facet, per card.
    pub developed: bool,
}

/// Keyset cursor: the last card of the page just returned. `capture_ts` is
/// `None` only inside the unknown bucket (ordered by `id` alone). Round-trips to
/// the UI, which echoes it back verbatim to fetch the next page.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AssetCursor {
    pub capture_ts: Option<DateTime<Utc>>,
    pub asset_id: Uuid,
}

/// Card columns shared by every listing, once. `$1` is not bound here: the
/// caller supplies the FROM.
fn card_columns() -> String {
    use crate::import::flags::{
        COLOR_LABEL_MASK, COLOR_LABEL_SHIFT, PICK_BIT, RATING_MASK, REJECT_BIT,
    };
    format!(
        "a.id AS asset_id, a.capture_ts, m.width, m.height, m.orientation, f.path, f.kind,          NULLIF(COALESCE(vrf.flags, rf.flags, 0) & {RATING_MASK}, 0) AS rating,          (COALESCE(vrf.flags, rf.flags, 0) & {PICK_BIT}) <> 0 AS pick,          (COALESCE(vrf.flags, rf.flags, 0) & {REJECT_BIT}) <> 0 AS reject,          NULLIF((COALESCE(vrf.flags, rf.flags, 0) & {COLOR_LABEL_MASK}) >> {COLOR_LABEL_SHIFT}, 0) AS color_label,          COALESCE(src.labels, ARRAY[]::text[]) AS source_labels,          v.id AS variant_id, v.kind AS variant_kind, v.label AS variant_label, \
         EXISTS (SELECT 1 FROM develop d WHERE d.variant_id = v.id AND NOT d.lr_untouched) \
         AS developed"
    )
}

/// Provenance labels aggregated once per photo rather than per output row
/// (one row per copy); the caller bounds the CTE to the page it is drawing.
const CARD_SOURCES_CTE: &str = " asset_sources AS (SELECT cas.asset_id,      array_agg(cs.label || ', ' || left(cs.id::text, 8) ORDER BY cs.label, cs.id) AS labels      FROM catalog_asset_source cas JOIN catalog_source cs ON cs.id = cas.source_id ";

/// The joins the card columns need, variants included: one row per live
/// variant, so a virtual copy shows wherever its photo does.
const CARD_JOINS: &str = " JOIN file f ON f.id = a.primary_file_id      LEFT JOIN metadata m ON m.asset_id = a.id      LEFT JOIN ratings_flags rf ON rf.asset_id = a.id      JOIN variant v ON v.asset_id = a.id AND v.deleted_ts IS NULL      LEFT JOIN variant_ratings_flags vrf ON vrf.variant_id = v.id      LEFT JOIN asset_sources src ON src.asset_id = a.id ";

const CARD_VARIANT_ORDER: &str = " (v.kind = 'master') DESC, v.sort_order, v.id ";

/// One keyset page of a month bucket plus the cursor for the next page (`None`
/// once the bucket is exhausted).
#[derive(Debug, Clone, serde::Serialize)]
pub struct BucketPage {
    pub cards: Vec<AssetCard>,
    pub next_cursor: Option<AssetCursor>,
}

#[derive(Debug, Clone, Default)]
pub struct MetadataInput {
    pub make: Option<String>,
    pub model: Option<String>,
    pub focal_length: Option<f32>,
    pub iso: Option<i32>,
    pub aperture: Option<f32>,
    pub shutter_speed: Option<f32>,
    pub lens: Option<String>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub orientation: Option<i32>,
    pub exposure_compensation: Option<f32>,
    pub flash: Option<bool>,
    pub metering_mode: Option<String>,
    pub white_balance: Option<String>,
    pub software: Option<String>,
    pub raw_format: Option<String>,
}

/// Typed store over the catalog schema. Runtime `query_as` only (no
/// compile-time `query!`), so the crate builds without a live database.
pub struct Store {
    pub(crate) pool: PgPool,
    /// When set, every collection mutation write-throughs the canonical file
    /// into this directory (collection-as-file). `None` = index-only store
    /// (tests, query-only callers): the mutation still hits PG, just no file.
    pub(crate) collections_dir: Option<std::path::PathBuf>,
    /// Where the per-photo `.redlnx` sidecars this store writes are placed,
    /// from the user's privacy setting; the default is beside the photos.
    pub(crate) collateral: crate::collateral_path::CollateralPlacement,
    /// Collection and workspace writes also leave their copies in the photo
    /// folders (`folder_work`). Off unless the app passes the placement.
    pub(crate) carry_work: bool,
    /// Workers of the pool an lrcat sync parses develops in; 0 sizes it to
    /// the machine.
    pub(crate) parse_threads: usize,
}

impl Store {
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            collections_dir: None,
            collateral: crate::collateral_path::CollateralPlacement::default(),
            carry_work: false,
            parse_threads: 0,
        }
    }

    /// Builder: point collection write-through at `dir` (or clear it with
    /// `None`). The dir is created lazily on the first file write.
    pub fn with_collections_dir(mut self, dir: Option<std::path::PathBuf>) -> Self {
        self.collections_dir = dir;
        self
    }

    /// Builder: the lrcat sync parses develops in a pool of `threads`
    /// workers, the caller's CPU share.
    pub fn with_parse_threads(mut self, threads: usize) -> Self {
        self.parse_threads = threads;
        self
    }

    /// Builder: choose where the per-photo collateral this store writes lands.
    pub fn with_collateral_placement(
        mut self,
        placement: crate::collateral_path::CollateralPlacement,
    ) -> Self {
        self.collateral = placement;
        self
    }

    /// Builder: the user's collateral placement, for collection and workspace
    /// writes that also leave copies in the photo folders (only when the
    /// collateral lives beside the photos).
    pub fn with_folder_work(
        mut self,
        placement: crate::collateral_path::CollateralPlacement,
    ) -> Self {
        self.carry_work = true;
        self.with_collateral_placement(placement)
    }

    pub async fn insert_asset(&self, capture_ts: Option<DateTime<Utc>>) -> Result<Uuid> {
        let id = Uuid::now_v7();
        sqlx::query("INSERT INTO asset (id, capture_ts) VALUES ($1, $2)")
            .bind(id)
            .bind(capture_ts)
            .execute(&self.pool)
            .await?;
        Ok(id)
    }

    pub async fn set_primary_file(&self, asset_id: Uuid, file_id: Uuid) -> Result<()> {
        sqlx::query("UPDATE asset SET primary_file_id = $1 WHERE id = $2")
            .bind(file_id)
            .bind(asset_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn insert_file(
        &self,
        asset_id: Uuid,
        kind: &str,
        path: &str,
        content_fingerprint: &[u8],
        bytes: i64,
        mtime: Option<DateTime<Utc>>,
    ) -> Result<Uuid> {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO file (id, asset_id, kind, path, content_fingerprint, bytes, mtime) \
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(id)
        .bind(asset_id)
        .bind(kind)
        .bind(canonical_path_text(path))
        .bind(content_fingerprint)
        .bind(bytes)
        .bind(mtime)
        .execute(&self.pool)
        .await?;
        Ok(id)
    }

    pub async fn insert_variant(
        &self,
        asset_id: Uuid,
        kind: &str,
        label: Option<&str>,
    ) -> Result<Uuid> {
        let id = Uuid::now_v7();
        sqlx::query("INSERT INTO variant (id, asset_id, kind, label) VALUES ($1, $2, $3, $4)")
            .bind(id)
            .bind(asset_id)
            .bind(kind)
            .bind(label)
            .execute(&self.pool)
            .await?;
        Ok(id)
    }

    pub async fn insert_metadata(&self, asset_id: Uuid, meta: &MetadataInput) -> Result<()> {
        sqlx::query(
            "INSERT INTO metadata \
             (asset_id, make, model, focal_length, iso, aperture, shutter_speed, lens, width, height, orientation, \
              exposure_compensation, flash, metering_mode, white_balance, software, raw_format) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17)",
        )
        .bind(asset_id)
        .bind(meta.make.as_deref())
        .bind(meta.model.as_deref())
        .bind(meta.focal_length)
        .bind(meta.iso)
        .bind(meta.aperture)
        .bind(meta.shutter_speed)
        .bind(meta.lens.as_deref())
        .bind(meta.width)
        .bind(meta.height)
        .bind(meta.orientation)
        .bind(meta.exposure_compensation)
        .bind(meta.flash)
        .bind(meta.metering_mode.as_deref())
        .bind(meta.white_balance.as_deref())
        .bind(meta.software.as_deref())
        .bind(meta.raw_format.as_deref())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// k-nearest neighbors (cosine, pgvector `<=>`, the model's partial HNSW
    /// index) of an asset's own embedding, excluding the asset, ascending
    /// distance. `None`: the source has no embedding for `model_id`;
    /// `Some(empty)`: indexed but no neighbors.
    ///
    /// The source vector comes from an uncorrelated sub-select (evaluated once)
    /// so the HNSW index stays eligible; an existence probe first avoids a NULL
    /// distance ranking arbitrary rows. Whether the planner actually picks the
    /// index depends on `embedding` statistics, hence the ANALYZE in
    /// [`Self::ensure_hnsw_index_until`].
    pub async fn similar_by_asset(
        &self,
        model_id: &str,
        asset_id: Uuid,
        k: i64,
    ) -> Result<Option<Vec<(Uuid, f64)>>> {
        let mut tx = self.pool.begin().await?;
        let Some(dims) = source_dims(&mut tx, model_id, asset_id).await? else {
            tx.commit().await?;
            return Ok(None);
        };
        // The viewer checks that HNSW exists before entering here. Disabling
        // sequential scans in this transaction protects the shared pool when a
        // paused bulk pass has left planner statistics stale.
        sqlx::query("SET LOCAL enable_seqscan = off")
            .execute(&mut *tx)
            .await?;
        let rows: Vec<(Uuid, f64)> =
            sqlx::query_as(sqlx::AssertSqlSafe(similar_by_asset_sql(model_id, dims)))
                .bind(asset_id)
                .bind(k)
                .fetch_all(&mut *tx)
                .await?;
        tx.commit().await?;
        Ok(Some(rows))
    }

    /// Whether Similar can use its HNSW index without a catalog-wide fallback
    /// scan. An index can exist by name while its build is invalid or
    /// incomplete, so readiness comes from `pg_index` (`indisvalid` +
    /// `indisready`).
    pub async fn similar_index_ready(&self, model_id: &str) -> Result<bool> {
        let (ready,): (bool,) = sqlx::query_as(
            "SELECT EXISTS (SELECT 1 FROM pg_index i \
             JOIN pg_class c ON c.oid = i.indexrelid \
             JOIN pg_class t ON t.oid = i.indrelid \
             WHERE c.relname = $1 AND t.relname = 'embedding' \
               AND c.relnamespace = current_schema()::regnamespace \
               AND i.indisvalid AND i.indisready)",
        )
        .bind(hnsw_index_name(model_id))
        .fetch_one(&self.pool)
        .await?;
        Ok(ready)
    }

    /// One cheap catalog probe, plus an existence probe for this model. No
    /// library-wide count on every Status refresh.
    pub async fn similar_index_state(&self, model_id: &str) -> Result<SimilarIndexState> {
        let (has_vectors, ready, valid): (bool, Option<bool>, Option<bool>) = sqlx::query_as(
            "SELECT EXISTS (SELECT 1 FROM embedding WHERE model_id = $2 LIMIT 1), \
                    (SELECT i.indisready FROM pg_index i JOIN pg_class c ON c.oid = i.indexrelid \
                     JOIN pg_class t ON t.oid = i.indrelid \
                     WHERE c.relname = $1 AND t.relname = 'embedding' \
                       AND c.relnamespace = current_schema()::regnamespace), \
                    (SELECT i.indisvalid FROM pg_index i JOIN pg_class c ON c.oid = i.indexrelid \
                     JOIN pg_class t ON t.oid = i.indrelid \
                     WHERE c.relname = $1 AND t.relname = 'embedding' \
                       AND c.relnamespace = current_schema()::regnamespace)",
        )
        .bind(hnsw_index_name(model_id))
        .bind(model_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(match (has_vectors, ready, valid) {
            (_, _, Some(false)) => SimilarIndexState::Invalid,
            (_, Some(false), _) => SimilarIndexState::Building,
            (false, _, _) => SimilarIndexState::NoVectors,
            (true, None, _) => SimilarIndexState::Absent,
            (true, Some(true), Some(true)) => SimilarIndexState::Ready,
            _ => SimilarIndexState::Invalid,
        })
    }

    /// Cosine-nearest neighbors of an asset's own embedding, excluding the
    /// source and every asset sharing a collection with it (the source's
    /// collections and their descendants). Backs the "Elsewhere" retrieval.
    /// `None` = the source has no embedding for `model_id`; `Some(empty)` =
    /// indexed but nothing lives outside its collections.
    pub async fn similar_by_asset_outside_collections(
        &self,
        model_id: &str,
        asset_id: Uuid,
        k: i64,
    ) -> Result<Option<Vec<(Uuid, f64)>>> {
        let mut tx = self.pool.begin().await?;
        let Some(dims) = source_dims(&mut tx, model_id, asset_id).await? else {
            tx.commit().await?;
            return Ok(None);
        };
        sqlx::query("SET LOCAL enable_seqscan = off")
            .execute(&mut *tx)
            .await?;
        // An unsupported optional setting must not abort the search transaction.
        sqlx::query("SAVEPOINT hnsw_iterative")
            .execute(&mut *tx)
            .await?;
        let iterative = sqlx::query("SET LOCAL hnsw.iterative_scan = 'strict_order'")
            .execute(&mut *tx)
            .await;
        if iterative.is_err() {
            sqlx::query("ROLLBACK TO SAVEPOINT hnsw_iterative")
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query("RELEASE SAVEPOINT hnsw_iterative")
            .execute(&mut *tx)
            .await?;
        let vector = model_vector("", dims);
        let model = model_literal(model_id);
        let rows: Vec<(Uuid, f64)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT asset_id, \
                    ({vector} <=> (SELECT {vector} FROM embedding \
                                   WHERE asset_id = $1 AND model_id = {model})) AS distance \
             FROM embedding \
             WHERE model_id = {model} AND asset_id <> $1 \
               AND asset_id NOT IN (\
                   SELECT cm.asset_id FROM collection_member cm \
                   WHERE cm.collection_id IN (\
                       SELECT collection_id FROM collection_member WHERE asset_id = $1 \
                       UNION \
                       SELECT cc.descendant FROM collection_closure cc \
                       WHERE cc.ancestor IN (\
                           SELECT collection_id FROM collection_member WHERE asset_id = $1 \
                       )\
                   )\
               ) \
             ORDER BY distance LIMIT $2",
        )))
        .bind(asset_id)
        .bind(k)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(Some(rows))
    }

    pub async fn count_assets(&self) -> Result<i64> {
        let (count,): (i64,) = sqlx::query_as("SELECT count(*) FROM asset")
            .fetch_one(&self.pool)
            .await?;
        Ok(count)
    }

    /// Display-only asset-count estimate from planner statistics
    /// (`pg_class.reltuples`) — O(1), avoids a full `count(*)` on every boot.
    /// Returns 0 before the first ANALYZE/autovacuum (reltuples = -1); callers
    /// that must distinguish empty from unanalyzed fall back to `count_assets`.
    pub async fn estimate_asset_count(&self) -> Result<i64> {
        let (estimate,): (i64,) = sqlx::query_as(
            "SELECT GREATEST(reltuples, 0)::bigint FROM pg_class WHERE relname = 'asset'",
        )
        .fetch_one(&self.pool)
        .await?;
        Ok(estimate)
    }

    /// Photos whose `metadata` row has no pixel dimensions, with the path to
    /// read them from. Assets with no metadata row at all are included: the
    /// backfill has to create one for them.
    pub async fn assets_missing_dimensions(&self) -> Result<Vec<(Uuid, String)>> {
        Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT a.id, f.path FROM asset a \
             JOIN file f ON f.id = a.primary_file_id \
             LEFT JOIN metadata m ON m.asset_id = a.id \
             WHERE f.kind IN {PHOTO_KINDS_SQL} \
               AND (m.width IS NULL OR m.height IS NULL) \
             ORDER BY f.path",
        )))
        .fetch_all(&self.pool)
        .await?)
    }

    /// Write measured dimensions onto existing rows, one transaction. Upserts:
    /// a photo registered before the probe read EXIF may have no metadata row
    /// yet, and the dimensions are still worth keeping.
    pub async fn apply_dimensions(&self, updates: &[(Uuid, i32, i32)]) -> Result<u64> {
        let mut transaction = self.pool.begin().await?;
        let mut changed = 0;
        for (asset_id, width, height) in updates {
            changed += sqlx::query(
                "INSERT INTO metadata (asset_id, width, height) VALUES ($1, $2, $3) \
                 ON CONFLICT (asset_id) DO UPDATE SET width = EXCLUDED.width, \
                     height = EXCLUDED.height \
                 WHERE metadata.width IS NULL OR metadata.height IS NULL",
            )
            .bind(asset_id)
            .bind(width)
            .bind(height)
            .execute(&mut *transaction)
            .await?
            .rows_affected();
        }
        transaction.commit().await?;
        Ok(changed)
    }

    /// Re-analyse `asset` so [`Self::estimate_asset_count`] is current after a
    /// registration batch: autovacuum analyses only after ~10% of rows change,
    /// which a shoot added to a large catalog never reaches. Every batch that
    /// registers assets calls this before reporting done.
    pub async fn refresh_asset_estimate(&self) -> Result<()> {
        sqlx::query("ANALYZE asset").execute(&self.pool).await?;
        Ok(())
    }

    pub async fn count_embeddings(&self, model_id: &str) -> Result<i64> {
        let (count,): (i64,) = sqlx::query_as("SELECT count(*) FROM embedding WHERE model_id = $1")
            .bind(model_id)
            .fetch_one(&self.pool)
            .await?;
        Ok(count)
    }

    /// Path of the asset's primary file, else of one of its files, for
    /// thumbnail and viewer resolution: the file the asset's card names.
    pub async fn primary_path(&self, asset_id: Uuid) -> Result<Option<String>> {
        let row: Option<(String,)> = sqlx::query_as(
            "SELECT f.path FROM asset a JOIN file f ON f.asset_id = a.id WHERE a.id = $1 \
             ORDER BY (f.id = a.primary_file_id) DESC, f.kind LIMIT 1",
        )
        .bind(asset_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|(path,)| path))
    }

    /// Asset id per requested path, keyed by the string the caller passed, not
    /// the canonical one the store holds: on Windows the caller's path may use
    /// either separator.
    pub async fn asset_ids_for_paths(&self, paths: &[String]) -> Result<HashMap<String, Uuid>> {
        let canonical: Vec<String> = paths.iter().map(|path| canonical_path_text(path)).collect();
        let rows: Vec<(String, Uuid)> =
            sqlx::query_as("SELECT path, asset_id FROM file WHERE path = ANY($1)")
                .bind(&canonical)
                .fetch_all(&self.pool)
                .await?;
        let by_canonical: HashMap<String, Uuid> = rows.into_iter().collect();
        Ok(paths
            .iter()
            .zip(canonical)
            .filter_map(|(requested, canonical)| {
                by_canonical
                    .get(&canonical)
                    .map(|asset_id| (requested.clone(), *asset_id))
            })
            .collect())
    }

    pub async fn matching_fingerprints(
        &self,
        fingerprints: &[Vec<u8>],
    ) -> Result<HashMap<Vec<u8>, Uuid>> {
        let mut matches = HashMap::new();
        for chunk in fingerprints.chunks(200) {
            let mut query = sqlx::QueryBuilder::new(
                "SELECT DISTINCT ON (content_fingerprint) content_fingerprint, asset_id FROM file WHERE content_fingerprint IN (",
            );
            let mut separated = query.separated(", ");
            for fingerprint in chunk {
                separated.push_bind(fingerprint);
            }
            separated.push_unseparated(")");
            let rows: Vec<(Vec<u8>, Uuid)> = query.build_query_as().fetch_all(&self.pool).await?;
            matches.extend(rows);
        }
        Ok(matches)
    }

    /// Full-file identity is paid only for import candidates whose byte size
    /// already exists in the catalog; unequal sizes cannot share an identity.
    pub async fn existing_file_sizes(&self, sizes: &[i64]) -> Result<HashSet<i64>> {
        let mut existing = HashSet::new();
        for chunk in sizes.chunks(200) {
            let mut query = QueryBuilder::new("SELECT DISTINCT bytes FROM file WHERE bytes IN (");
            let mut separated = query.separated(", ");
            for size in chunk {
                separated.push_bind(size);
            }
            separated.push_unseparated(")");
            let rows: Vec<(i64,)> = query.build_query_as().fetch_all(&self.pool).await?;
            existing.extend(rows.into_iter().map(|(bytes,)| bytes));
        }
        Ok(existing)
    }

    /// Counts and pages share the search facets, including collection subtrees
    /// and literal directory boundaries. Counts describe displayed rows (copies included).
    ///
    /// `capture_ts` holds the EXIF wall-clock time stored as UTC, so reading it
    /// `AT TIME ZONE 'UTC'` recovers the wall-clock month, matching the
    /// half-open ranges `assets_for_time_bucket` walks.
    pub async fn list_time_buckets(
        &self,
        facets: &FacetFilter,
        granularity: BucketGranularity,
        direction: SortDir,
    ) -> Result<Vec<MonthBucket>> {
        let mut qb = QueryBuilder::<Postgres>::new(
            "SELECT COALESCE(to_char(a.capture_ts AT TIME ZONE 'UTC', ",
        );
        qb.push_bind(granularity.format());
        qb.push("), 'unknown') AS year_month, count(*) AS count FROM asset a JOIN file f ON f.id = a.primary_file_id JOIN variant v ON v.asset_id = a.id AND v.deleted_ts IS NULL");
        push_bucket_facet_joins(&mut qb, facets);
        qb.push(" WHERE f.kind IN ").push(PHOTO_KINDS_SQL);
        push_facet_conditions(&mut qb, facets, "a.id");
        push_stacked_exclusion(&mut qb, facets, "a.id", None);
        qb.push(" GROUP BY 1 ORDER BY (min(a.capture_ts) IS NULL), 1 ");
        qb.push(if direction == SortDir::Asc {
            "ASC"
        } else {
            "DESC"
        });
        Ok(qb.build_query_as().fetch_all(&self.pool).await?)
    }

    /// One keyset page of a time bucket in `direction`. The dated bucket is a
    /// sargable half-open range on `capture_ts` (uses `asset_capture_ts_id_idx`,
    /// no seq scan / sort); the unknown bucket is `capture_ts IS NULL`. `cursor`
    /// is the last card of the previous page; `limit` is clamped to
    /// `QUERY_LIMIT_CAP`. One extra row is fetched to derive `next_cursor`.
    pub async fn assets_for_time_bucket(
        &self,
        bucket: &str,
        cursor: Option<AssetCursor>,
        limit: i64,
        facets: &FacetFilter,
        direction: SortDir,
    ) -> Result<BucketPage> {
        let ascending = direction == SortDir::Asc;
        let page_size = clamp_query_limit(limit);

        let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(
            "WITH page AS (SELECT a.id, a.capture_ts FROM asset a JOIN file f ON f.id = a.primary_file_id",
        );
        push_bucket_facet_joins(&mut qb, facets);
        qb.push(" WHERE f.kind IN ").push(PHOTO_KINDS_SQL);
        push_facet_conditions(&mut qb, facets, "a.id");
        push_stacked_exclusion(&mut qb, facets, "a.id", None);

        match time_bucket_bounds_utc(bucket) {
            Some((start, end)) => {
                qb.push(" AND a.capture_ts >= ").push_bind(start);
                qb.push(" AND a.capture_ts < ").push_bind(end);
                if let Some(cur) = &cursor {
                    match cur.capture_ts {
                        Some(cts) => {
                            qb.push(if ascending {
                                " AND (a.capture_ts, a.id) > ("
                            } else {
                                " AND (a.capture_ts, a.id) < ("
                            })
                            .push_bind(cts)
                            .push(", ")
                            .push_bind(cur.asset_id)
                            .push(")");
                        }
                        None => {
                            qb.push(if ascending {
                                " AND a.id > "
                            } else {
                                " AND a.id < "
                            })
                            .push_bind(cur.asset_id);
                        }
                    }
                }
            }
            None => {
                qb.push(" AND a.capture_ts IS NULL ");
                if let Some(cur) = &cursor {
                    qb.push(if ascending {
                        " AND a.id > "
                    } else {
                        " AND a.id < "
                    })
                    .push_bind(cur.asset_id);
                }
            }
        }

        qb.push(if ascending {
            " ORDER BY a.capture_ts ASC NULLS LAST, a.id ASC LIMIT "
        } else {
            " ORDER BY a.capture_ts DESC NULLS LAST, a.id DESC LIMIT "
        })
        .push_bind(page_size + 1);
        qb.push("),");
        qb.push(CARD_SOURCES_CTE);
        qb.push(" WHERE cas.asset_id IN (SELECT id FROM page) GROUP BY cas.asset_id) SELECT ");
        qb.push(card_columns());
        qb.push(" FROM page JOIN asset a ON a.id = page.id");
        qb.push(CARD_JOINS);
        qb.push(if ascending {
            " ORDER BY a.capture_ts ASC NULLS LAST, a.id ASC,"
        } else {
            " ORDER BY a.capture_ts DESC NULLS LAST, a.id DESC,"
        });
        qb.push(CARD_VARIANT_ORDER);

        let mut cards: Vec<AssetCard> = qb.build_query_as().fetch_all(&self.pool).await?;
        let mut assets: Vec<Uuid> = Vec::new();
        for card in &cards {
            if assets.last() != Some(&card.asset_id) {
                assets.push(card.asset_id);
            }
        }
        let next_cursor = if assets.len() as i64 > page_size {
            let overflow = assets[page_size as usize];
            cards.retain(|card| card.asset_id != overflow);
            cards.last().map(|card| AssetCursor {
                capture_ts: card.capture_ts,
                asset_id: card.asset_id,
            })
        } else {
            None
        };
        Ok(BucketPage { cards, next_cursor })
    }

    /// Per-directory photo counts, derived from `file.path` (there is no
    /// folder table): the dir is the path minus its last segment, either
    /// separator. Flat list; the UI builds the tree.
    ///
    /// The `asset` join (1:1 on the primary key, counts unaffected) adds
    /// recency, so the app's single catalog-wide folder scan (warmup step
    /// `folders`) needs no second pass.
    pub async fn folder_summary(&self) -> Result<Vec<FolderCount>> {
        let source = folder_count_source("");
        let rows = sqlx::query_as::<_, FolderCount>(sqlx::AssertSqlSafe(format!(
            "{source} ORDER BY dir",
        )))
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    /// Flat collection list with per-node DIRECT photo counts, the photos its
    /// own grid shows: the members, less what the grid leaves out of them. The
    /// UI builds the tree and subtree sums. Ordered by the manual `sort_index`
    /// with the name as tie-break, so a catalog whose indexes are all 0 is
    /// alphabetical.
    pub async fn collection_tree(&self) -> Result<Vec<CollectionNode>> {
        let mut rows = sqlx::query_as::<_, CollectionNode>(sqlx::AssertSqlSafe(format!(
            "WITH {not_photos}, hidden AS (\
                 SELECT cm.collection_id, cm.asset_id FROM not_photo n \
                 JOIN collection_member cm ON cm.asset_id = n.id \
                 UNION \
                 SELECT m.collection_id, m.asset_id FROM stack s \
                 JOIN stack_member sm ON sm.stack_id = s.id AND sm.asset_id <> s.pick_asset_id \
                 JOIN collection_member m ON m.asset_id = sm.asset_id \
                 JOIN collection_member top ON top.asset_id = s.pick_asset_id \
                      AND top.collection_id = m.collection_id \
                 WHERE s.pick_asset_id NOT IN (SELECT id FROM not_photo)\
             ) \
             SELECT c.id, c.parent_id, c.name, c.origin, c.train_include, \
                    c.sort_index, c.pinned, c.color, c.icon, c.kind, c.query, \
                    COALESCE(m.count, 0) - COALESCE(h.count, 0) AS direct_count \
             FROM collection c \
             LEFT JOIN (SELECT collection_id, count(*) AS count FROM collection_member \
                  GROUP BY collection_id) m ON m.collection_id = c.id \
             LEFT JOIN (SELECT collection_id, count(*) AS count FROM hidden \
                  GROUP BY collection_id) h ON h.collection_id = c.id \
             ORDER BY c.sort_index, c.name",
            not_photos = not_photos_cte()
        )))
        .fetch_all(&self.pool)
        .await?;
        for row in rows.iter_mut().filter(|row| row.kind == "smart") {
            (row.direct_count, row.query_error) = self.smart_count(row.id).await?;
        }
        Ok(rows)
    }

    /// Smart cards take count, newest capture and automatic cover from their
    /// saved query instead of from members they do not have.
    async fn with_smart_cards(
        &self,
        mut cards: Vec<CollectionCard>,
    ) -> Result<Vec<CollectionCard>> {
        for card in cards.iter_mut().filter(|card| card.kind == "smart") {
            let summary = self.smart_summary(card.id).await?;
            card.count = summary.count;
            card.latest_capture_ts = summary.latest_capture_ts;
            card.cover_asset_id = card
                .cover_asset_id
                .or_else(|| summary.preview_asset_ids.first().copied());
            card.preview_asset_ids = summary.preview_asset_ids;
            card.preview_paths = summary.preview_paths;
            card.query_error = summary.query_error;
        }
        Ok(cards)
    }

    /// Cards for the collections view: per collection the subtree photo count,
    /// newest capture and a cover (`cover_asset_id` when set, else the newest
    /// photo in the subtree). Name order is a default; the UI re-sorts.
    pub async fn collection_cards(&self) -> Result<Vec<CollectionCard>> {
        let source = collection_card_source();
        let rows = sqlx::query_as::<_, CollectionCard>(sqlx::AssertSqlSafe(format!(
            "{source} ORDER BY c.name",
        )))
        .fetch_all(&self.pool)
        .await?;
        self.with_smart_cards(rows).await
    }

    /// Cards for an explicit id set (search results); caller re-orders.
    pub async fn asset_cards_by_ids(&self, ids: &[Uuid]) -> Result<Vec<AssetCard>> {
        self.asset_cards_by_ids_restricted(ids, false).await
    }

    /// Geographic markers identify logical assets, with their master as the
    /// viewer entry point. Do not fetch every alternative just to discard it.
    pub async fn asset_master_cards_by_ids(&self, ids: &[Uuid]) -> Result<Vec<AssetCard>> {
        self.asset_cards_by_ids_restricted(ids, true).await
    }

    async fn asset_cards_by_ids_restricted(
        &self,
        ids: &[Uuid],
        master_only: bool,
    ) -> Result<Vec<AssetCard>> {
        let cards = sqlx::query_as::<_, AssetCard>(sqlx::AssertSqlSafe(format!(
            "WITH{CARD_SOURCES_CTE} WHERE cas.asset_id = ANY($1) GROUP BY cas.asset_id)              SELECT {} FROM asset a{CARD_JOINS} WHERE a.id = ANY($1) AND (NOT $2 OR v.kind = 'master') ORDER BY a.id,{CARD_VARIANT_ORDER}",
            card_columns()
        )))
        .bind(ids)
        .bind(master_only)
        .fetch_all(&self.pool)
        .await?;
        Ok(cards)
    }

    /// Hybrid IR query: facets restrict (relational WHERE), the embedding
    /// distance orders within the filtered set. Flags/asset joins are added
    /// only when a facet needs them.
    ///
    /// Rows already returned must keep their order when the limit grows, so
    /// every call materializes the same 1000 candidates (`hnsw.ef_search =
    /// 1000`), tie-breaks on asset id, then truncates. On pgvector >= 0.8
    /// `hnsw.iterative_scan = strict_order` keeps scanning past filtered
    /// candidates; it is set behind a savepoint so older pgvector still works.
    ///
    /// The photos `facets.iptc_matches` names come before the nearest ones.
    pub async fn hybrid_nearest(
        &self,
        facets: &FacetFilter,
        model_id: &str,
        query: &[f32],
        limit: i64,
    ) -> Result<Vec<(Uuid, f64)>> {
        self.hybrid_nearest_restricted(facets, model_id, query, limit, None)
            .await
    }

    pub async fn hybrid_nearest_for_assets(
        &self,
        facets: &FacetFilter,
        model_id: &str,
        query: &[f32],
        limit: i64,
        asset_ids: &[Uuid],
    ) -> Result<Vec<(Uuid, f64)>> {
        if asset_ids.is_empty() {
            return Ok(Vec::new());
        }
        self.hybrid_nearest_restricted(facets, model_id, query, limit, Some(asset_ids))
            .await
    }

    async fn hybrid_nearest_restricted(
        &self,
        facets: &FacetFilter,
        model_id: &str,
        query: &[f32],
        limit: i64,
        asset_ids: Option<&[Uuid]>,
    ) -> Result<Vec<(Uuid, f64)>> {
        let limit = limit.clamp(1, STABLE_SEMANTIC_PAGE_CAP);

        let mut tx = self.pool.begin().await?;
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "SET LOCAL hnsw.ef_search = {STABLE_SEMANTIC_PAGE_CAP}"
        )))
        .execute(&mut *tx)
        .await?;
        sqlx::query("SAVEPOINT hnsw_iterative")
            .execute(&mut *tx)
            .await?;
        let iterative = sqlx::query("SET LOCAL hnsw.iterative_scan = 'strict_order'")
            .execute(&mut *tx)
            .await;
        if iterative.is_err() {
            sqlx::query("ROLLBACK TO SAVEPOINT hnsw_iterative")
                .execute(&mut *tx)
                .await?;
        }

        let dims = query.len();
        let mut builder: QueryBuilder<Postgres> = QueryBuilder::new(format!(
            "WITH candidates AS MATERIALIZED (SELECT e.asset_id, ({} <=> ",
            model_vector("e.", dims)
        ));
        builder.push_bind(vector_literal(query));
        builder.push(format!(
            "::vector({dims})) AS distance FROM embedding e \
             LEFT JOIN metadata m ON m.asset_id = e.asset_id",
        ));
        if facets.needs_flags() {
            builder.push(" LEFT JOIN ratings_flags rf ON rf.asset_id = e.asset_id");
        }
        if facets.needs_capture() {
            builder.push(" JOIN asset a ON a.id = e.asset_id");
        }
        builder.push(" WHERE e.model_id = ");
        builder.push(model_literal(model_id));
        push_facet_conditions(&mut builder, facets, "e.asset_id");
        // Same photos as the relational executor: a stack shows its top only.
        push_stacked_exclusion(&mut builder, facets, "e.asset_id", asset_ids);
        if let Some(asset_ids) = asset_ids {
            builder.push(" AND e.asset_id = ANY(").push_bind(asset_ids);
            builder.push(")");
        }
        builder
            .push(" ORDER BY distance LIMIT ")
            .push_bind(STABLE_SEMANTIC_PAGE_CAP);
        builder.push(
            ") SELECT asset_id, distance FROM candidates \
             ORDER BY distance, asset_id LIMIT ",
        );
        builder.push_bind(limit);

        let rows: Vec<(Uuid, f64)> = builder.build_query_as().fetch_all(&mut *tx).await?;
        tx.commit().await?;
        if facets.iptc_matches.is_empty() {
            return Ok(rows);
        }
        let leading = self.iptc_page(facets, limit, asset_ids).await?;
        let shown: HashSet<Uuid> = leading.iter().copied().collect();
        Ok(leading
            .into_iter()
            .map(|id| (id, 0.0))
            .chain(rows.into_iter().filter(|(id, _)| !shown.contains(id)))
            .take(limit as usize)
            .collect())
    }

    /// Relational-only executor (empty semantic residual). Not driven by the
    /// `embedding` table, which would restrict results to the embedded subset
    /// while ingest is partial. `sort = None` is newest first; see
    /// [`push_relational_order`].
    pub async fn relational_query_page(
        &self,
        facets: &FacetFilter,
        limit: i64,
        offset: i64,
        sort: Option<&SortSpec>,
    ) -> Result<Vec<Uuid>> {
        self.relational_query_page_restricted(facets, limit, offset, sort, None)
            .await
    }

    pub async fn relational_query_page_for_assets(
        &self,
        facets: &FacetFilter,
        limit: i64,
        offset: i64,
        sort: Option<&SortSpec>,
        asset_ids: &[Uuid],
    ) -> Result<Vec<Uuid>> {
        if asset_ids.is_empty() {
            return Ok(Vec::new());
        }
        self.relational_query_page_restricted(facets, limit, offset, sort, Some(asset_ids))
            .await
    }

    async fn relational_query_page_restricted(
        &self,
        facets: &FacetFilter,
        limit: i64,
        offset: i64,
        sort: Option<&SortSpec>,
        asset_ids: Option<&[Uuid]>,
    ) -> Result<Vec<Uuid>> {
        let mut builder: QueryBuilder<Postgres> = QueryBuilder::new(
            "SELECT a.id FROM asset a \
             JOIN file f ON f.id = a.primary_file_id \
             LEFT JOIN metadata m ON m.asset_id = a.id",
        );
        if facets.needs_flags() {
            builder.push(" LEFT JOIN ratings_flags rf ON rf.asset_id = a.id");
        } else if matches!(sort, Some(spec) if spec.key == SortKey::Rating) {
            // Rating is the sort key but no flag facet forced the join: LEFT
            // JOIN so unrated photos stay in the result (COALESCE orders them).
            builder.push(" LEFT JOIN ratings_flags rf ON rf.asset_id = a.id");
        }
        builder.push(" WHERE f.kind IN ");
        builder.push(PHOTO_KINDS_SQL);
        push_facet_conditions(&mut builder, facets, "a.id");
        push_stacked_exclusion(&mut builder, facets, "a.id", asset_ids);
        if let Some(asset_ids) = asset_ids {
            builder.push(" AND a.id = ANY(").push_bind(asset_ids);
            builder.push(")");
        }
        push_relational_order(&mut builder, sort);
        builder.push(" LIMIT ").push_bind(clamp_query_limit(limit));
        builder.push(" OFFSET ").push_bind(offset.max(0));

        let rows: Vec<(Uuid,)> = builder.build_query_as().fetch_all(&self.pool).await?;
        Ok(rows.into_iter().map(|(id,)| id).collect())
    }

    /// Where the photo at `path` sits in a relational scope under `sort`: the
    /// photo offset `relational_query_page` reaches it at, built from the same
    /// joins, conditions and order. `None` when the scope leaves it out.
    pub async fn relational_position(
        &self,
        facets: &FacetFilter,
        sort: Option<&SortSpec>,
        path: &std::path::Path,
    ) -> Result<Option<i64>> {
        let mut builder: QueryBuilder<Postgres> =
            QueryBuilder::new("SELECT n FROM (SELECT a.id, row_number() OVER (");
        push_relational_order(&mut builder, sort);
        builder.push(
            ") - 1 AS n FROM asset a \
             JOIN file f ON f.id = a.primary_file_id \
             LEFT JOIN metadata m ON m.asset_id = a.id",
        );
        if facets.needs_flags() || matches!(sort, Some(spec) if spec.key == SortKey::Rating) {
            builder.push(" LEFT JOIN ratings_flags rf ON rf.asset_id = a.id");
        }
        builder.push(" WHERE f.kind IN ");
        builder.push(PHOTO_KINDS_SQL);
        push_facet_conditions(&mut builder, facets, "a.id");
        push_stacked_exclusion(&mut builder, facets, "a.id", None);
        builder.push(") ranked WHERE id = (SELECT asset_id FROM file WHERE path = ");
        builder.push_bind(crate::path_text::canonical_path_of(path));
        builder.push(" LIMIT 1)");
        let row: Option<(i64,)> = builder.build_query_as().fetch_optional(&self.pool).await?;
        Ok(row.map(|(n,)| n))
    }

    pub async fn relational_count(&self, facets: &FacetFilter) -> Result<i64> {
        self.relational_count_restricted(facets, None).await
    }

    pub async fn relational_count_for_assets(
        &self,
        facets: &FacetFilter,
        asset_ids: &[Uuid],
    ) -> Result<i64> {
        if asset_ids.is_empty() {
            return Ok(0);
        }
        self.relational_count_restricted(facets, Some(asset_ids))
            .await
    }

    async fn relational_count_restricted(
        &self,
        facets: &FacetFilter,
        asset_ids: Option<&[Uuid]>,
    ) -> Result<i64> {
        let mut builder: QueryBuilder<Postgres> = QueryBuilder::new(
            "SELECT count(DISTINCT a.id) FROM asset a \
             JOIN file f ON f.id = a.primary_file_id \
             LEFT JOIN metadata m ON m.asset_id = a.id",
        );
        if facets.needs_flags() {
            builder.push(" LEFT JOIN ratings_flags rf ON rf.asset_id = a.id");
        }
        builder.push(" WHERE f.kind IN ");
        builder.push(PHOTO_KINDS_SQL);
        push_facet_conditions(&mut builder, facets, "a.id");
        push_stacked_exclusion(&mut builder, facets, "a.id", asset_ids);
        if let Some(asset_ids) = asset_ids {
            builder.push(" AND a.id = ANY(").push_bind(asset_ids);
            builder.push(")");
        }
        let (count,): (i64,) = builder.build_query_as().fetch_one(&self.pool).await?;
        Ok(count)
    }

    pub async fn search_folder_counts(&self, needle: &str, limit: i64) -> Result<Vec<FolderCount>> {
        let Some((escaped, exact)) = escaped_search_needle(needle) else {
            return Ok(Vec::new());
        };
        // A folder whose name holds the needle puts it in every path below it,
        // so the prefilter keeps all of its photos and the counts stay whole.
        let source = folder_count_source(" AND LOWER(f.path) LIKE '%' || $1 || '%' ESCAPE '#'");
        let rows = sqlx::query_as::<_, FolderCount>(sqlx::AssertSqlSafe(format!(
            "SELECT folders.dir, folders.count, folders.train_include, folders.last_import_ts \
             FROM ({source}) folders \
             WHERE LOWER(regexp_replace(folders.dir, '^.*[/\\\\]', '')) ~ $4 \
             ORDER BY (LOWER(regexp_replace(folders.dir, '^.*[/\\\\]', '')) = $2) DESC, \
                      (LOWER(regexp_replace(folders.dir, '^.*[/\\\\]', '')) \
                       LIKE $1 || '%' ESCAPE '#') DESC, \
                      folders.dir \
             LIMIT $3",
        )))
        .bind(&escaped)
        .bind(&exact)
        .bind(limit.clamp(1, 50))
        .bind(word_start_pattern(&exact))
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    /// The stored spelling of folder `dir` matched without case, or `None`
    /// when no photo lives under it: a typed `m:\foto\2021` finds the folder
    /// the catalog holds as `M:/Foto/2021`, which the folder facet matches.
    pub async fn folder_spelling(&self, dir: &str) -> Result<Option<String>> {
        let dir = canonical_path_text(dir);
        let row: Option<(String,)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT path FROM file WHERE kind IN {PHOTO_KINDS_SQL} \
             AND LOWER(path) LIKE $1 ESCAPE '#' LIMIT 1"
        )))
        .bind(format!("{}/%", like_escaped_dir(&dir).to_lowercase()))
        .fetch_optional(&self.pool)
        .await?;
        let depth = dir.matches('/').count();
        Ok(row.and_then(|(path,)| {
            let (end, _) = path.match_indices('/').nth(depth)?;
            Some(path[..end].to_string())
        }))
    }

    pub async fn search_keyword_counts(
        &self,
        needle: &str,
        limit: i64,
    ) -> Result<Vec<KeywordCount>> {
        let Some((escaped, exact)) = escaped_search_needle(needle) else {
            return Ok(Vec::new());
        };
        // One suggestion per name, as the keyword filter goes by name. Its photos
        // are those of the subtrees, and a name that finds none is not suggested.
        let rows = sqlx::query_as::<_, KeywordCount>(sqlx::AssertSqlSafe(format!(
            "WITH RECURSIVE named AS ( \
                 SELECT id, name, LOWER(name) AS key FROM keyword WHERE LOWER(name) ~ $4), \
             subtree (key, id) AS ( \
                 SELECT key, id FROM named \
                 UNION SELECT s.key, c.id FROM subtree s JOIN keyword c ON c.parent_id = s.id) \
             SELECT k.name, count(DISTINCT f.asset_id) AS count \
             FROM subtree s \
             JOIN (SELECT key, min(name) AS name FROM named GROUP BY key) k ON k.key = s.key \
             JOIN asset_keyword ak ON ak.keyword_id = s.id \
             JOIN asset a ON a.id = ak.asset_id \
             JOIN file f ON f.id = a.primary_file_id AND f.kind IN {PHOTO_KINDS_SQL} \
             GROUP BY k.name \
             ORDER BY (LOWER(k.name) = $2) DESC, \
                      (LOWER(k.name) LIKE $1 || '%' ESCAPE '#') DESC, \
                      k.name \
             LIMIT $3",
        )))
        .bind(&escaped)
        .bind(&exact)
        .bind(limit.clamp(1, 50))
        .bind(word_start_pattern(&exact))
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }
}

impl Store {
    /// Grading of one variant. Absent means "inherit the photo's", which is why
    /// this is a row that appears on first use instead of a column defaulted for
    /// everybody.
    pub async fn set_variant_ratings_flags(&self, variant_id: Uuid, flags: i32) -> Result<()> {
        sqlx::query(
            "INSERT INTO variant_ratings_flags (variant_id, flags) VALUES ($1, $2)              ON CONFLICT (variant_id) DO UPDATE SET flags = EXCLUDED.flags",
        )
        .bind(variant_id)
        .bind(flags)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// One statement for every `(asset, flags)` row; an asset appears once.
    pub async fn set_ratings_flags(&self, rows: &[(Uuid, i32)]) -> Result<()> {
        if rows.is_empty() {
            return Ok(());
        }
        let (asset_ids, flags): (Vec<Uuid>, Vec<i32>) = rows.iter().copied().unzip();
        sqlx::query(
            "INSERT INTO ratings_flags (asset_id, flags) \
             SELECT * FROM unnest($1::uuid[], $2::int[]) \
             ON CONFLICT (asset_id) DO UPDATE SET flags = EXCLUDED.flags",
        )
        .bind(&asset_ids)
        .bind(&flags)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Reconcile only axes present in canonical XMP; absent axes keep their
    /// index values, including pick/reject. One SQL statement avoids lost bits.
    pub async fn patch_ratings_flags(&self, asset_id: Uuid, mask: i32, flags: i32) -> Result<()> {
        sqlx::query(
            "INSERT INTO ratings_flags (asset_id, flags) VALUES ($1, $2 & $3) \
             ON CONFLICT (asset_id) DO UPDATE SET flags = \
             (ratings_flags.flags & ~$3) | (EXCLUDED.flags & $3)",
        )
        .bind(asset_id)
        .bind(flags)
        .bind(mask)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

/// Hard result cap from the IR contract.
pub const QUERY_LIMIT_CAP: i64 = 5000;

fn clamp_query_limit(limit: i64) -> i64 {
    limit.clamp(1, QUERY_LIMIT_CAP)
}

pub(crate) fn push_bucket_facet_joins(builder: &mut QueryBuilder<Postgres>, facets: &FacetFilter) {
    if !facets.is_empty() {
        builder.push(" LEFT JOIN metadata m ON m.asset_id = a.id");
    }
    if facets.needs_flags() {
        builder.push(" LEFT JOIN ratings_flags rf ON rf.asset_id = a.id");
    }
}

fn time_bucket_bounds_utc(key: &str) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
    if key.len() == 4 {
        let year: i32 = key.parse().ok()?;
        let start = chrono::NaiveDate::from_ymd_opt(year, 1, 1)?
            .and_hms_opt(0, 0, 0)?
            .and_utc();
        let end = chrono::NaiveDate::from_ymd_opt(year + 1, 1, 1)?
            .and_hms_opt(0, 0, 0)?
            .and_utc();
        return Some((start, end));
    }
    if key.len() == 10 {
        let start = chrono::NaiveDate::parse_from_str(key, "%Y-%m-%d")
            .ok()?
            .and_hms_opt(0, 0, 0)?
            .and_utc();
        return Some((start, start + chrono::Duration::days(1)));
    }
    if key.len() == 13 {
        let start =
            chrono::NaiveDateTime::parse_from_str(&format!("{key}:00:00"), "%Y-%m-%d %H:%M:%S")
                .ok()?
                .and_utc();
        return Some((start, start + chrono::Duration::hours(1)));
    }
    month_bounds_utc(key)
}

/// Half-open UTC instant range `[start, end)` for a `YYYY-MM` bucket key.
/// `capture_ts` stores the EXIF wall-clock as UTC, so a wall-clock month maps to
/// a plain range on the raw column. `None` for the unknown bucket or a malformed
/// key — the caller then filters `capture_ts IS NULL`.
fn month_bounds_utc(year_month: &str) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
    let (year, month) = year_month.split_once('-')?;
    let year: i32 = year.parse().ok()?;
    let month: u32 = month.parse().ok()?;
    if !(1..=12).contains(&month) {
        return None;
    }
    let start = chrono::NaiveDate::from_ymd_opt(year, month, 1)?
        .and_hms_opt(0, 0, 0)?
        .and_utc();
    let (next_year, next_month) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    let end = chrono::NaiveDate::from_ymd_opt(next_year, next_month, 1)?
        .and_hms_opt(0, 0, 0)?
        .and_utc();
    Some((start, end))
}

/// A grading filter matches a photo when the photo OR any of its live copies
/// matches: the search selects assets, and dropping a photo because only its
/// copy is flagged would hide the copy from every filtered view.
fn push_flag_condition(
    builder: &mut QueryBuilder<Postgres>,
    asset_id_expr: &str,
    condition: impl FnOnce(&mut QueryBuilder<Postgres>),
) {
    builder.push(
        " AND EXISTS (SELECT 1 FROM (SELECT COALESCE(rf.flags, 0) AS flags \
         UNION ALL SELECT vrf.flags FROM variant v2 \
         JOIN variant_ratings_flags vrf ON vrf.variant_id = v2.id \
         WHERE v2.deleted_ts IS NULL AND v2.asset_id = ",
    );
    builder.push(asset_id_expr);
    builder.push(") ef WHERE ");
    condition(builder);
    builder.push(")");
}

/// A stacked photo is left out of a view that also shows the photo on top of
/// its stack (a merge result, an lrcat stack's top, a stack made here): the
/// top stands for the stack, and its badge lists the rest. Unstacked, they
/// show as any photo. A view restricted to `shown` ids shows a top only when
/// it is one of them.
///
/// Probed per candidate through `stack_member_asset_idx`: an uncorrelated
/// `NOT IN` builds the whole catalog's stacked set on every query.
pub(crate) fn push_stacked_exclusion(
    builder: &mut QueryBuilder<Postgres>,
    facets: &FacetFilter,
    asset_id_expr: &str,
    shown: Option<&[Uuid]>,
) {
    builder.push(" AND NOT EXISTS (SELECT 1 FROM stack_member sm WHERE sm.asset_id = ");
    builder.push(asset_id_expr);
    builder.push(
        " AND EXISTS (SELECT 1 FROM stack s \
         JOIN asset a ON a.id = s.pick_asset_id \
         JOIN file f ON f.id = a.primary_file_id",
    );
    push_bucket_facet_joins(builder, facets);
    builder.push(" WHERE s.id = sm.stack_id AND s.pick_asset_id <> sm.asset_id AND f.kind IN ");
    builder.push(PHOTO_KINDS_SQL);
    push_facet_conditions(builder, facets, "a.id");
    if let Some(shown) = shown {
        builder.push(" AND a.id = ANY(").push_bind(shown);
        builder.push(")");
    }
    builder.push("))");
}

/// The shared WHERE tail of both executors. `asset_id_expr` is the asset-id
/// column of the driving table (`e.asset_id` hybrid, `a.id` relational);
/// capture conditions rely on the `a` join being present whenever
/// `needs_capture()` is true, flag conditions on `rf` via `needs_flags()`.
pub(crate) fn push_facet_conditions(
    builder: &mut QueryBuilder<Postgres>,
    facets: &FacetFilter,
    asset_id_expr: &str,
) {
    for (column, value, spellings) in [
        ("m.make", &facets.make, &facets.make_spellings),
        ("m.model", &facets.model, &facets.model_spellings),
        ("m.lens", &facets.lens, &facets.lens_spellings),
    ] {
        // Equality on stored values keeps the metadata index usable.
        if !spellings.is_empty() {
            builder.push(" AND ").push(column).push(" = ANY(");
            builder.push_bind(spellings.clone()).push(")");
        } else if let Some(value) = value {
            builder.push(" AND ").push(column).push(" = ");
            builder.push_bind(value.clone());
        }
    }
    if let Some(focal_min) = facets.focal_min {
        builder.push(" AND m.focal_length >= ").push_bind(focal_min);
    }
    if let Some(focal_max) = facets.focal_max {
        builder.push(" AND m.focal_length <= ").push_bind(focal_max);
    }
    if let Some(iso_min) = facets.iso_min {
        builder.push(" AND m.iso >= ").push_bind(iso_min);
    }
    if let Some(iso_max) = facets.iso_max {
        builder.push(" AND m.iso <= ").push_bind(iso_max);
    }
    if let Some(aperture_min) = facets.aperture_min {
        builder.push(" AND m.aperture >= ").push_bind(aperture_min);
    }
    if let Some(aperture_max) = facets.aperture_max {
        builder.push(" AND m.aperture <= ").push_bind(aperture_max);
    }
    if let Some(capture_from) = facets.capture_from {
        builder
            .push(" AND a.capture_ts >= ")
            .push_bind(capture_from);
    }
    if let Some(capture_to) = facets.capture_to {
        builder.push(" AND a.capture_ts < ").push_bind(capture_to);
    }
    if facets.rating_min.is_some() || facets.rating_max.is_some() {
        push_flag_condition(builder, asset_id_expr, |builder| {
            if let Some(rating_min) = facets.rating_min {
                builder
                    .push("(ef.flags & ")
                    .push_bind(crate::import::flags::RATING_MASK)
                    .push(") >= ")
                    .push_bind(rating_min);
            }
            if let Some(rating_max) = facets.rating_max {
                if facets.rating_min.is_some() {
                    builder.push(" AND ");
                }
                builder
                    .push("(ef.flags & ")
                    .push_bind(crate::import::flags::RATING_MASK)
                    .push(") <= ")
                    .push_bind(rating_max);
            }
        });
    }
    if let Some(pick) = facets.pick {
        push_flag_condition(builder, asset_id_expr, |builder| {
            builder
                .push("(ef.flags & ")
                .push_bind(crate::import::flags::PICK_BIT)
                .push(if pick { ") <> 0" } else { ") = 0" });
        });
    }
    if let Some(reject) = facets.reject {
        push_flag_condition(builder, asset_id_expr, |builder| {
            builder
                .push("(ef.flags & ")
                .push_bind(crate::import::flags::REJECT_BIT)
                .push(if reject { ") <> 0" } else { ") = 0" });
        });
    }
    if let Some(color_label) = facets.color_label {
        push_flag_condition(builder, asset_id_expr, |builder| {
            builder
                .push("((ef.flags >> ")
                .push_bind(crate::import::flags::COLOR_LABEL_SHIFT as i32)
                .push(") & 7) = ")
                .push_bind(color_label);
        });
    }
    if let Some(keyword) = &facets.keyword {
        // A keyword stands for its whole subtree, read once as an array: the
        // photos then come from the keyword index, not from every tag.
        builder.push(" AND EXISTS (SELECT 1 FROM asset_keyword ak WHERE ak.asset_id = ");
        builder.push(asset_id_expr);
        builder.push(
            " AND ak.keyword_id = ANY(ARRAY(WITH RECURSIVE subtree AS (\
             SELECT id FROM keyword WHERE LOWER(name) = ",
        );
        builder.push_bind(keyword.to_lowercase());
        builder.push(
            " UNION SELECT k.id FROM keyword k JOIN subtree s ON k.parent_id = s.id) \
             SELECT id FROM subtree)))",
        );
    }
    if let Some(person_id) = facets.person_id {
        builder.push(
            " AND EXISTS (SELECT 1 FROM face_assignment fp \
             JOIN face_detection dp ON dp.id = fp.detection_id WHERE dp.asset_id = ",
        );
        builder.push(asset_id_expr);
        builder.push(" AND fp.person_id = ");
        builder.push_bind(person_id);
        builder.push(")");
    }
    if let Some(collection_id) = facets.collection_exact {
        builder.push(" AND EXISTS (SELECT 1 FROM collection_member cm WHERE cm.asset_id = ");
        builder.push(asset_id_expr);
        builder
            .push(" AND cm.collection_id = ")
            .push_bind(collection_id)
            .push(")");
    }
    if let Some(collection_id) = facets.collection_id {
        builder.push(
            " AND EXISTS (SELECT 1 FROM collection_member cm \
             JOIN collection_closure cc ON cc.descendant = cm.collection_id \
             WHERE cm.asset_id = ",
        );
        builder.push(asset_id_expr);
        builder.push(" AND cc.ancestor = ");
        builder.push_bind(collection_id);
        builder.push(")");
    }
    if let Some(source_id) = facets.source_id {
        builder.push(" AND EXISTS (SELECT 1 FROM catalog_asset_source cas WHERE cas.asset_id = ");
        builder.push(asset_id_expr);
        builder.push(" AND cas.source_id = ");
        builder.push_bind(source_id);
        builder.push(")");
    }
    if let Some(folder) = &facets.folder {
        let escaped = like_escaped_dir(folder);
        builder.push(" AND EXISTS (SELECT 1 FROM file ff WHERE ff.asset_id = ");
        builder.push(asset_id_expr);
        builder.push(" AND ff.kind IN ");
        builder.push(PHOTO_KINDS_SQL);
        builder.push(" AND (ff.path LIKE ");
        builder.push_bind(format!("{escaped}/%"));
        builder.push(" ESCAPE '#' OR ff.path LIKE ");
        builder.push_bind(format!("{escaped}\\%"));
        builder.push(" ESCAPE '#'))");
    }
    if let Some(folder) = &facets.folder_exact {
        builder.push(" AND EXISTS (SELECT 1 FROM file fx WHERE fx.asset_id = ");
        builder.push(asset_id_expr);
        builder.push(" AND fx.kind IN ");
        builder.push(PHOTO_KINDS_SQL);
        builder.push(" AND regexp_replace(fx.path, '[/\\\\][^/\\\\]*$', '') = ");
        builder.push_bind(canonical_path_text(folder));
        builder.push(")");
    }
    if let Some(filename) = &facets.filename {
        // Substring match on the lowercased basename, so `2345` finds
        // `DSC_2345.NEF`. A leading wildcard cannot use `file_basename_idx`;
        // one scan of the basenames stays cheap at catalog size.
        let escaped = filename
            .to_lowercase()
            .replace('#', "##")
            .replace('%', "#%")
            .replace('_', "#_");
        let matches = &facets.filename_matches;
        let has_iptc_word = facets
            .filename_iptc
            .as_deref()
            .is_some_and(|word| !crate::iptc::query_words(word).is_empty());
        let has_or = !matches.is_empty() || has_iptc_word;
        builder.push(if has_or {
            " AND (EXISTS"
        } else {
            " AND EXISTS"
        });
        builder.push(" (SELECT 1 FROM file fb WHERE fb.asset_id = ");
        builder.push(asset_id_expr);
        builder.push(" AND fb.kind IN ");
        builder.push(PHOTO_KINDS_SQL);
        builder.push(" AND LOWER(regexp_replace(fb.path, '.*[/\\\\]', '')) LIKE ");
        builder.push_bind(format!("%{escaped}%"));
        builder.push(" ESCAPE '#')");
        if let Some(word) = facets.filename_iptc.as_deref()
            && has_iptc_word
        {
            crate::iptc::push_iptc_filename_or(builder, asset_id_expr, word);
        }
        if !matches.is_empty() {
            builder.push(" OR ").push(asset_id_expr).push(" = ANY(");
            builder.push_bind(matches.clone()).push(")");
        }
        if has_or {
            builder.push(")");
        }
    }
    for (column, needle) in [
        ("creator", &facets.creator),
        ("city", &facets.city),
        ("caption", &facets.caption),
        ("copyright", &facets.copyright),
    ] {
        if let Some(needle) = needle {
            crate::iptc::push_iptc_field_condition(builder, asset_id_expr, column, needle);
        }
    }
    if let Some(span) = facets.captured_within {
        let unit = match span.unit {
            SpanUnit::Days => "days",
            SpanUnit::Weeks => "weeks",
            SpanUnit::Months => "months",
            SpanUnit::Years => "years",
        };
        builder.push(format!(
            " AND a.capture_ts >= now() - make_interval({unit} => "
        ));
        builder.push_bind(span.amount.max(0));
        builder.push(")");
    }
    if let Some(developed) = facets.developed {
        builder.push(if developed {
            " AND EXISTS"
        } else {
            " AND NOT EXISTS"
        });
        builder.push(
            " (SELECT 1 FROM variant vd JOIN develop d ON d.variant_id = vd.id \
             WHERE vd.deleted_ts IS NULL AND NOT d.lr_untouched AND vd.asset_id = ",
        );
        builder.push(asset_id_expr);
        builder.push(")");
    }
    if let Some(located) = facets.located {
        builder.push(if located {
            " AND EXISTS"
        } else {
            " AND NOT EXISTS"
        });
        builder.push(" (SELECT 1 FROM gps lg WHERE lg.asset_id = ");
        builder.push(asset_id_expr);
        builder.push(")");
    }
    if !facets.lens_folders.is_empty() || !facets.lens_collections.is_empty() {
        builder.push(" AND (FALSE");
        if !facets.lens_collections.is_empty() {
            builder.push(
                " OR EXISTS (SELECT 1 FROM collection_member cm \
                 JOIN collection_closure cc ON cc.descendant = cm.collection_id \
                 WHERE cm.asset_id = ",
            );
            builder.push(asset_id_expr);
            builder.push(" AND cc.ancestor = ANY(");
            builder.push_bind(facets.lens_collections.clone());
            builder.push("))");
        }
        if !facets.lens_folders.is_empty() {
            // The `folder` facet's strict directory boundary, both separators.
            let patterns: Vec<String> = facets
                .lens_folders
                .iter()
                .flat_map(|folder| {
                    let escaped = like_escaped_dir(folder);
                    [format!("{escaped}/%"), format!("{escaped}\\%")]
                })
                .collect();
            builder.push(" OR EXISTS (SELECT 1 FROM file ff JOIN unnest(");
            builder.push_bind(patterns);
            builder.push(
                "::text[]) AS lens(pattern) ON ff.path LIKE lens.pattern ESCAPE '#' \
                 WHERE ff.asset_id = ",
            );
            builder.push(asset_id_expr);
            builder.push(" AND ff.kind IN ");
            builder.push(PHOTO_KINDS_SQL);
            builder.push(")");
        }
        builder.push(")");
    }
    // Each group entry is `TRUE` plus its own `AND` conditions. A photo
    // missing the field a "none" rule tests (no lens recorded) matches none
    // of it, so the group is negated with IS NOT TRUE, never with NOT.
    for (entries, open, close) in [
        (&facets.any, " AND (FALSE", ")"),
        (&facets.none, " AND (FALSE", ") IS NOT TRUE"),
    ] {
        if entries.is_empty() {
            continue;
        }
        builder.push(open);
        for entry in entries {
            builder.push(" OR (TRUE");
            push_facet_conditions(builder, entry, asset_id_expr);
            builder.push(")");
        }
        builder.push(close);
    }
}

/// A directory as a LIKE prefix. The caller may spell the dir either way (a
/// folder picked in the tree, a path typed into a query); `file.path` holds
/// one spelling, so it is canonicalised first. '#' is the LIKE escape char
/// (the default '\' collides with Windows path separators), so literal '#',
/// '%' and '_' in the dir are escaped.
fn like_escaped_dir(folder: &str) -> String {
    canonical_path_text(folder)
        .replace('#', "##")
        .replace('%', "#%")
        .replace('_', "#_")
}

/// ORDER BY tail for [`Store::relational_query_page`]: a view ordering over the
/// same filtered set, `None` = newest first. Every branch ends with an `a.id`
/// tie-break so grow-on-scroll pagination never reshuffles equal keys.
fn push_relational_order(builder: &mut QueryBuilder<Postgres>, sort: Option<&SortSpec>) {
    let Some(sort) = sort else {
        builder.push(" ORDER BY a.capture_ts DESC NULLS LAST, a.id DESC");
        return;
    };
    let dir = match sort.dir {
        SortDir::Asc => "ASC",
        SortDir::Desc => "DESC",
    };
    match sort.key {
        SortKey::Date => {
            builder.push(format!(
                " ORDER BY a.capture_ts {dir} NULLS LAST, a.id {dir}"
            ));
        }
        SortKey::Name => {
            builder.push(format!(
                " ORDER BY LOWER(regexp_replace(f.path, '.*[/\\\\]', '')) {dir}, a.id {dir}"
            ));
        }
        SortKey::Rating => {
            builder.push(format!(
                " ORDER BY (COALESCE(rf.flags, 0) & {}) {dir}, a.id {dir}",
                crate::import::flags::RATING_MASK
            ));
        }
        SortKey::Random => {
            // Deterministic per-seed permutation: same seed → same order, so
            // pagination inside one shuffle is stable (re-shuffle = new seed).
            builder.push(" ORDER BY md5(");
            builder.push_bind(sort.seed.to_string());
            builder.push(" || a.id::text), a.id");
        }
    }
}

/// Width of `asset_id`'s embedding for `model_id`, `None` when it has none: the
/// source of a kNN, whose width selects the model's partial HNSW index.
pub(crate) async fn source_dims(
    conn: &mut sqlx::PgConnection,
    model_id: &str,
    asset_id: Uuid,
) -> Result<Option<usize>> {
    let dims: Option<(i32,)> = sqlx::query_as(
        "SELECT vector_dims(embedding) FROM embedding WHERE asset_id = $1 AND model_id = $2",
    )
    .bind(asset_id)
    .bind(model_id)
    .fetch_optional(conn)
    .await?;
    Ok(dims.map(|(dims,)| dims as usize))
}

pub(crate) fn vector_literal(values: &[f32]) -> String {
    let mut literal = String::with_capacity(values.len() * 8 + 2);
    literal.push('[');
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            literal.push(',');
        }
        literal.push_str(&value.to_string());
    }
    literal.push(']');
    literal
}

pub(crate) fn parse_vector(value: &str) -> Result<Vec<f32>> {
    let body = value
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .ok_or_else(|| {
            crate::error::CatalogError::Invalid("pgvector text is not bracketed".to_string())
        })?;
    if body.is_empty() {
        return Ok(Vec::new());
    }
    body.split(',')
        .map(|part| {
            part.parse::<f32>().map_err(|error| {
                crate::error::CatalogError::Invalid(format!(
                    "invalid pgvector component `{part}`: {error}"
                ))
            })
        })
        .collect()
}
