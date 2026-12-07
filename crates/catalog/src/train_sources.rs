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

//! Train-include flags: the
//! library sets the flag, Train reads the flagged sources. This module persists
//! the flag and resolves flagged sources to pre-flight counts and member
//! develop/XMP data; eligibility (provenance hygiene) is the train engine's call.

use chrono::{DateTime, Utc};
use redlnx_common::DevelopSettings;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{FromRow, PgConnection};
use std::collections::HashMap;
use uuid::Uuid;

use crate::error::Result;
use crate::face_grouping::EVENT_GAP_HOURS;
use crate::fileops_repoint::{dir_prefix, prefix_upper};
use crate::store::{PHOTO_KINDS_SQL, Store};

pub const TRAIN_SOURCE_COLLECTION: &str = "collection";
pub const TRAIN_SOURCE_FOLDER: &str = "folder";
pub const NATIVE_DEVELOP_SCHEMA: &str = "redlnx-native-develop-v1";
pub const NATIVE_DEVELOP_SOURCE: &str = "native-redlnx";
const NATIVE_DEVELOP_ROLE: &str = "current-develop";
const NATIVE_DEVELOP_VARIANT_KIND: &str = "master";

/// User-owned RedLnx develop state persisted independently from the XMP
/// projection. The envelope is versioned so imported lrcat rows and native
/// revisions stay distinguishable in the shared `develop.adjustments` column.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NativeDevelopEnvelope {
    pub schema: String,
    pub source: String,
    pub role: String,
    pub variant_kind: String,
    pub saved_at: DateTime<Utc>,
    /// The [`redlnx_common::RENDER_VERSION`] the develop was saved under;
    /// `None` for a develop saved before saves recorded it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub render_version: Option<u32>,
    pub adjustments: DevelopSettings,
}

impl NativeDevelopEnvelope {
    pub fn new(adjustments: DevelopSettings, saved_at: DateTime<Utc>) -> Self {
        Self {
            schema: NATIVE_DEVELOP_SCHEMA.to_string(),
            source: NATIVE_DEVELOP_SOURCE.to_string(),
            role: NATIVE_DEVELOP_ROLE.to_string(),
            variant_kind: NATIVE_DEVELOP_VARIANT_KIND.to_string(),
            saved_at,
            render_version: Some(redlnx_common::RENDER_VERSION),
            adjustments,
        }
    }

    pub fn from_value(value: Value) -> Option<Self> {
        let envelope: Self = serde_json::from_value(value).ok()?;
        (envelope.schema == NATIVE_DEVELOP_SCHEMA
            && envelope.source == NATIVE_DEVELOP_SOURCE
            && envelope.role == NATIVE_DEVELOP_ROLE
            && envelope.variant_kind == NATIVE_DEVELOP_VARIANT_KIND)
            .then_some(envelope)
    }
}

/// One flagged library source with the raw counts the catalog can answer
/// (totals and develop presence). Hygiene-eligible counts are layered on top
/// by the caller via the engine's provenance classifier.
#[derive(Debug, Clone, FromRow, serde::Serialize)]
pub struct TrainSourceRow {
    pub kind: String,
    pub key: String,
    pub name: String,
    pub total: i64,
    pub with_develop: i64,
}

/// One source ticked for training, by identity only: what the Train page lists
/// as picked, and what clearing it unticks.
#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct TrainFlagRow {
    pub kind: String,
    pub key: String,
    pub name: String,
}

/// One deduplicated training candidate resolved from the catalog. This is raw
/// persistence data only; the app/engine owns freshness and provenance policy.
#[derive(Debug, Clone, FromRow, serde::Serialize)]
pub struct TrainSourceDevelop {
    pub asset_id: Uuid,
    pub raw_path: String,
    pub content_fingerprint: Option<String>,
    pub xmp_path: Option<String>,
    pub adjustments: Option<Value>,
    /// The lrcat catalog's last touch of the photo, for an imported develop.
    #[sqlx(rename = "lightroom_touched_unix")]
    #[serde(rename = "lightroom_touched_unix")]
    pub lrcat_touched_unix: Option<i64>,
}

/// A photo with stored scene scores ([`Store::save_axis_scores`]), or one in
/// the folder of such a photo, with the jobs it belongs to and its develop as
/// a training source reads it.
#[derive(Debug, Clone, FromRow)]
pub struct ScoredJobPhoto {
    #[sqlx(flatten)]
    pub develop: TrainSourceDevelop,
    /// `ImageFeatures::axis_scores` as stored; `None` for a photo without.
    pub axis_scores: Option<sqlx::types::Json<Vec<(String, String, f32)>>>,
    /// The folder of its file, spelled as a folder source's key.
    pub folder: String,
    /// `(id, name)` of each collection it is a direct member of.
    pub collections: sqlx::types::Json<Vec<(String, String)>>,
}

/// A photo as the sampling of scene scores on a saved develop reads it
/// ([`Store::scene_sample_photo`]).
#[derive(Debug, Clone, FromRow)]
pub struct SceneSamplePhoto {
    pub asset_id: Uuid,
    /// The folder of its primary file, spelled as [`ScoredJobPhoto::folder`].
    pub folder: String,
    /// It has scene scores stored ([`Store::save_axis_scores`]).
    pub scored: bool,
}

/// The photos the photographer declares as one job.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum JobScope {
    /// A folder with its subfolders, as a flagged folder source.
    Folder { dir: String },
    /// A collection's direct members, as a flagged collection source.
    Collection { id: Uuid },
    /// These photos, by path.
    Photos { paths: Vec<String> },
}

/// One photo of a [`JobScope`]: the photo file its asset opens on (as a
/// training source reads it), that file's folder and the capture time.
#[derive(Debug, Clone, FromRow)]
pub struct ScopePhoto {
    pub path: String,
    /// Spelled as a folder source's key.
    pub folder: String,
    /// The camera's wall-clock time stored as UTC, as the capture-time
    /// correction left it.
    pub capture_ts: Option<DateTime<Utc>>,
}

const FOLDER_DIR_SQL: &str = r"regexp_replace(f.path, '[/\\][^/\\]*$', '')";

/// A collection's direct members: the flag is per node, a flagged child lists
/// itself.
const COLLECTION_MEMBERS_SQL: &str =
    "SELECT DISTINCT cm.asset_id FROM collection_member cm WHERE cm.collection_id = $1";

/// A folder's photos and those of its subfolders.
fn folder_members_sql() -> String {
    format!(
        "SELECT DISTINCT f.asset_id FROM file f \
         WHERE f.kind IN {PHOTO_KINDS_SQL} \
         AND left(f.path, length($1::text) + 1) = $1::text || '/'"
    )
}

fn train_asset_query(member_sql: &str) -> String {
    format!(
        "SELECT a.id AS asset_id, raw.path AS raw_path, \
                encode(raw.content_fingerprint, 'hex') AS content_fingerprint, \
                xmp.path AS xmp_path, d.adjustments, \
                (SELECT max(cas.observed_touch_seconds) FROM catalog_asset_source cas \
                 WHERE cas.variant_id = v.id) AS lightroom_touched_unix \
         FROM ({member_sql}) member \
         JOIN asset a ON a.id = member.asset_id \
         JOIN LATERAL (SELECT f.path, f.content_fingerprint FROM file f \
              WHERE f.asset_id = a.id AND f.kind IN {PHOTO_KINDS_SQL} \
              ORDER BY (f.id = a.primary_file_id) DESC, \
                       CASE f.kind WHEN 'raw' THEN 0 WHEN 'dng' THEN 1 ELSE 2 END, f.path \
              LIMIT 1) raw ON true \
         LEFT JOIN LATERAL (SELECT f.path FROM file f \
              WHERE f.asset_id = a.id AND f.kind = 'xmp' ORDER BY f.path LIMIT 1) xmp ON true \
         LEFT JOIN LATERAL (SELECT id FROM variant WHERE asset_id = a.id AND kind = 'master' \
              ORDER BY id LIMIT 1) v ON true \
         LEFT JOIN develop d ON d.variant_id = v.id \
         ORDER BY raw.path"
    )
}

/// A develop a style wrote, saved in RedLnx, with its job
/// ([`Store::style_develops_since`]).
#[derive(Debug, Clone, FromRow)]
pub struct StyleDevelop {
    /// `develop.adjustments` as stored: a [`NativeDevelopEnvelope`].
    pub adjustments: Value,
    /// Photos of one job share it: the style's photos in capture order, a new
    /// job after a gap of more than `EVENT_GAP_HOURS`, the gap of
    /// [`Store::job_neighbours`]; a photo without a capture time, its folder.
    pub job: String,
}

/// The develop saved in RedLnx of each photo the journal says `$1` developed
/// and, with `$3`, of each photo an Auto click put in its history, `$2`
/// naming the native source: `id`, `capture_ts`, `folder` and `adjustments`
/// per photo.
fn style_develops_sql() -> String {
    format!(
        "SELECT a.id, a.capture_ts, {FOLDER_DIR_SQL} AS folder, d.adjustments \
         FROM (SELECT jp.asset_id FROM ({} AND jr.pack_id = $1) jp \
               UNION SELECT h.asset_id FROM develop_history_step h \
               WHERE $3 AND h.source = '{}') photo \
         JOIN asset a ON a.id = photo.asset_id \
         JOIN file f ON f.id = a.primary_file_id \
         JOIN LATERAL (SELECT id FROM variant WHERE asset_id = a.id AND kind = 'master' \
              ORDER BY id LIMIT 1) v ON true \
         JOIN develop d ON d.variant_id = v.id \
         WHERE d.adjustments->>'source' = $2",
        crate::batch_journal::JOURNAL_PHOTOS_SQL,
        crate::history_file::HistorySource::Auto.as_str()
    )
}

impl Store {
    /// Persist a RedLnx-authored manual develop for the asset containing
    /// `photo_path`. Returns `false` when no row changed: the file/master is
    /// missing or a newer native save already won. Callers must not
    /// manufacture catalog identity.
    pub async fn save_native_develop(
        &self,
        photo_path: &str,
        adjustments: DevelopSettings,
        saved_at: DateTime<Utc>,
    ) -> Result<bool> {
        let mut connection = self.pool.acquire().await?;
        Self::save_native_develop_projection(&mut connection, photo_path, adjustments, saved_at)
            .await
    }

    pub(crate) async fn save_native_develop_projection(
        connection: &mut PgConnection,
        photo_path: &str,
        adjustments: DevelopSettings,
        saved_at: DateTime<Utc>,
    ) -> Result<bool> {
        let photo_path = crate::path_text::canonical_path_text(photo_path);
        let envelope = serde_json::to_value(NativeDevelopEnvelope::new(adjustments, saved_at))?;
        let result = sqlx::query(
            "INSERT INTO develop (variant_id, adjustments) \
             SELECT v.id, $2 FROM file f \
             JOIN LATERAL (SELECT id FROM variant \
                  WHERE asset_id = f.asset_id AND kind = 'master' ORDER BY id LIMIT 1) v ON true \
             WHERE f.path = $1 \
             ON CONFLICT (variant_id) DO UPDATE SET adjustments = EXCLUDED.adjustments \
             WHERE (EXCLUDED.adjustments->>'saved_at')::timestamptz >= \
                   COALESCE((develop.adjustments->>'saved_at')::timestamptz, '-infinity'::timestamptz)",
        )
        .bind(&photo_path)
        .bind(envelope)
        .execute(connection)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    pub async fn collection_set_train_include(
        &self,
        collection_id: Uuid,
        included: bool,
    ) -> Result<()> {
        sqlx::query("UPDATE collection SET train_include = $2 WHERE id = $1")
            .bind(collection_id)
            .bind(included)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// `train_folder.dir` is matched as a leading segment of `file.path`: a
    /// flagged folder holds its photos and those of its subfolders, the count
    /// the folder tree shows. It must use the same canonical spelling.
    pub async fn folder_set_train_include(&self, dir: &str, included: bool) -> Result<()> {
        let dir = crate::path_text::canonical_path_text(dir);
        if included {
            sqlx::query("INSERT INTO train_folder (dir) VALUES ($1) ON CONFLICT DO NOTHING")
                .bind(&dir)
                .execute(&self.pool)
                .await?;
        } else {
            sqlx::query("DELETE FROM train_folder WHERE dir = $1")
                .bind(&dir)
                .execute(&self.pool)
                .await?;
        }
        Ok(())
    }

    /// Every ticked source without counting anything: the flagged collections
    /// and every `train_folder` row, also a folder with no photo of its own,
    /// which the folder listing never shows.
    pub async fn list_train_flags(&self) -> Result<Vec<TrainFlagRow>> {
        let mut rows: Vec<TrainFlagRow> = sqlx::query_as(
            "SELECT 'collection' AS kind, id::text AS key, name FROM collection \
             WHERE train_include ORDER BY name",
        )
        .fetch_all(&self.pool)
        .await?;
        let folders: Vec<TrainFlagRow> = sqlx::query_as(
            "SELECT 'folder' AS kind, dir AS key, dir AS name FROM train_folder ORDER BY dir",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.extend(folders);
        Ok(rows)
    }

    /// All flagged sources with their member counts and develop presence
    /// (any variant with a develop row). Collections count DIRECT members —
    /// the flag is per-node, a flagged child lists itself. A folder counts its
    /// photos and those of its subfolders.
    pub async fn list_train_sources(&self) -> Result<Vec<TrainSourceRow>> {
        let mut rows: Vec<TrainSourceRow> = sqlx::query_as(
            "SELECT 'collection' AS kind, c.id::text AS key, c.name, \
                    count(cm.asset_id) AS total, \
                    count(cm.asset_id) FILTER (WHERE EXISTS (\
                        SELECT 1 FROM variant v JOIN develop d ON d.variant_id = v.id \
                        WHERE v.asset_id = cm.asset_id)) AS with_develop \
             FROM collection c \
             LEFT JOIN collection_member cm ON cm.collection_id = c.id \
             WHERE c.train_include \
             GROUP BY c.id, c.name ORDER BY c.name",
        )
        .fetch_all(&self.pool)
        .await?;

        let folder_rows: Vec<TrainSourceRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT 'folder' AS kind, tf.dir AS key, tf.dir AS name, \
                    count(DISTINCT f.asset_id) AS total, \
                    count(DISTINCT f.asset_id) FILTER (WHERE EXISTS (\
                        SELECT 1 FROM variant v JOIN develop d ON d.variant_id = v.id \
                        WHERE v.asset_id = f.asset_id)) AS with_develop \
             FROM train_folder tf \
             LEFT JOIN file f ON f.kind IN {PHOTO_KINDS_SQL} \
                  AND left(f.path, length(tf.dir) + 1) = tf.dir || '/' \
             GROUP BY tf.dir ORDER BY tf.dir",
        )))
        .fetch_all(&self.pool)
        .await?;

        rows.extend(folder_rows);
        Ok(rows)
    }

    /// Resolve one flagged source through the per-asset projection ingestion
    /// uses, so pre-flight counts match what Train consumes.
    pub async fn train_source_develops(
        &self,
        kind: &str,
        key: &str,
    ) -> Result<Vec<TrainSourceDevelop>> {
        let rows = match kind {
            TRAIN_SOURCE_COLLECTION => {
                let id: Uuid = key
                    .parse()
                    .map_err(|e| crate::error::CatalogError::Invalid(format!("bad id: {e}")))?;
                sqlx::query_as(sqlx::AssertSqlSafe(train_asset_query(
                    COLLECTION_MEMBERS_SQL,
                )))
                .bind(id)
                .fetch_all(&self.pool)
                .await?
            }
            TRAIN_SOURCE_FOLDER => {
                sqlx::query_as(sqlx::AssertSqlSafe(
                    train_asset_query(&folder_members_sql()),
                ))
                .bind(key)
                .fetch_all(&self.pool)
                .await?
            }
            other => {
                return Err(crate::error::CatalogError::Invalid(format!(
                    "unknown train source kind '{other}'"
                )));
            }
        };
        Ok(rows)
    }

    /// Every photo with stored scene scores and every photo with a file in the
    /// folder of one (its primary file's, without the subfolders), in one
    /// read: the Train page's invitation groups them by folder and collection.
    /// The scores are stored as a JSON array of triples; the column also holds
    /// objects of another shape, which are not read.
    pub async fn scored_job_photos(&self) -> Result<Vec<ScoredJobPhoto>> {
        const SCORED: &str = "jsonb_typeof(m.axis_scores) = 'array'";
        // A folder's files are narrowed by the byte-wise range of its
        // `dir_prefix` and `prefix_upper`, which the path index serves.
        let members = format!(
            "SELECT m.asset_id FROM semantic m WHERE {SCORED} \
             UNION \
             SELECT f.asset_id FROM (SELECT DISTINCT {FOLDER_DIR_SQL} AS dir FROM semantic m \
                  JOIN asset a ON a.id = m.asset_id JOIN file f ON f.id = a.primary_file_id \
                  WHERE {SCORED}) d \
             JOIN file f ON f.path ~>=~ (d.dir || '/') AND f.path ~<~ (d.dir || '0') \
             WHERE f.kind IN {PHOTO_KINDS_SQL} AND {FOLDER_DIR_SQL} = d.dir"
        );
        Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT t.*, m.axis_scores, {FOLDER_DIR_SQL} AS folder, \
                    COALESCE((SELECT jsonb_agg(jsonb_build_array(c.id::text, c.name)) \
                              FROM collection_member cm JOIN collection c ON c.id = cm.collection_id \
                              WHERE cm.asset_id = t.asset_id), '[]'::jsonb) AS collections \
             FROM ({}) t \
             LEFT JOIN semantic m ON m.asset_id = t.asset_id AND {SCORED} \
             JOIN file f ON f.path = t.raw_path",
            train_asset_query(&members)
        )))
        .fetch_all(&self.pool)
        .await?)
    }

    /// The photo whose file is `path`, `None` outside the catalog: its folder
    /// and whether it has stored scene scores.
    pub async fn scene_sample_photo(&self, path: &str) -> Result<Option<SceneSamplePhoto>> {
        Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT a.id AS asset_id, {FOLDER_DIR_SQL} AS folder, \
                    EXISTS (SELECT 1 FROM semantic m WHERE m.asset_id = a.id \
                            AND jsonb_typeof(m.axis_scores) = 'array') AS scored \
             FROM file s JOIN asset a ON a.id = s.asset_id \
             JOIN file f ON f.id = a.primary_file_id \
             WHERE s.path = $1"
        )))
        .bind(crate::path_text::canonical_path_text(path))
        .fetch_optional(&self.pool)
        .await?)
    }

    /// How many photos whose primary file is in `folder`, not in its
    /// subfolders, have stored scene scores.
    pub async fn folder_scored_photos(&self, folder: &str) -> Result<i64> {
        let prefix = dir_prefix(folder);
        // The folder's files are narrowed by the byte-wise prefix range the
        // path index serves, then to the folder itself.
        Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM file f \
             JOIN asset a ON a.id = f.asset_id AND a.primary_file_id = f.id \
             JOIN semantic m ON m.asset_id = a.id \
             WHERE f.path ~>=~ $1 AND f.path ~<~ $2 AND {FOLDER_DIR_SQL} = $3 \
               AND jsonb_typeof(m.axis_scores) = 'array'"
        )))
        .bind(&prefix)
        .bind(prefix_upper(&prefix))
        .bind(folder)
        .fetch_one(&self.pool)
        .await?)
    }

    /// When the newest develop saved in RedLnx among the photos the journal
    /// says `pack_id` developed, and with `auto` the photos of an Auto click,
    /// was saved: one value, so a reader of [`Store::style_develops_since`]
    /// tells that nothing changed without reading the develops.
    pub async fn style_develops_saved(
        &self,
        pack_id: &str,
        auto: bool,
    ) -> Result<Option<DateTime<Utc>>> {
        Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT max((w.adjustments->>'saved_at')::timestamptz) FROM ({}) w",
            style_develops_sql()
        )))
        .bind(pack_id)
        .bind(NATIVE_DEVELOP_SOURCE)
        .bind(auto)
        .fetch_one(&self.pool)
        .await?)
    }

    /// The develops saved in RedLnx after `since` of the photos the journal
    /// says `pack_id` developed that still carry a write of that style in
    /// their record and, with `auto`, of the photos of an Auto click that
    /// still carry a write of the Auto, newest save first, each with its job:
    /// what the style learns from. Whose a lever is, is for the record's
    /// reader to tell.
    pub async fn style_develops_since(
        &self,
        pack_id: &str,
        auto: bool,
        since: DateTime<Utc>,
    ) -> Result<Vec<StyleDevelop>> {
        let style = serde_json::json!([{ "by": { "style": { "pack_id": pack_id } } }]);
        let auto_write = serde_json::json!([{ "by": { "auto": {} } }]);
        Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "WITH written AS ({} \
               AND (d.adjustments->>'saved_at')::timestamptz > $4 \
               AND (d.adjustments->'adjustments'->'record'->'writes' @> $5 \
                    OR ($3 AND d.adjustments->'adjustments'->'record'->'writes' @> $6))), \
             stepped AS (SELECT *, CASE WHEN capture_ts - lag(capture_ts) OVER \
                   (ORDER BY capture_ts NULLS LAST, id) > interval '{EVENT_GAP_HOURS} hours' \
                   THEN 1 ELSE 0 END AS step FROM written) \
             SELECT adjustments, CASE WHEN capture_ts IS NULL THEN 'folder:' || folder \
                    ELSE 'run:' || sum(step) OVER (ORDER BY capture_ts NULLS LAST, id) END AS job \
             FROM stepped ORDER BY (adjustments->>'saved_at')::timestamptz DESC, id",
            style_develops_sql()
        )))
        .bind(pack_id)
        .bind(NATIVE_DEVELOP_SOURCE)
        .bind(auto)
        .bind(since)
        .bind(style)
        .bind(auto_write)
        .fetch_all(&self.pool)
        .await?)
    }

    /// The photos of `scope` in capture order, those without a capture time
    /// last. A stack member whose top the scope holds too is left out, as the
    /// grid leaves it out: a RAW and its camera image are one photo, the RAW.
    pub async fn job_photos(&self, scope: &JobScope) -> Result<Vec<ScopePhoto>> {
        let members = match scope {
            JobScope::Folder { .. } => folder_members_sql(),
            JobScope::Collection { .. } => COLLECTION_MEMBERS_SQL.to_string(),
            JobScope::Photos { .. } => format!(
                "SELECT DISTINCT f.asset_id FROM file f \
                 WHERE f.kind IN {PHOTO_KINDS_SQL} AND f.path = ANY($1)"
            ),
        };
        let query = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "WITH scope AS ({members}) \
             SELECT t.raw_path AS path, {FOLDER_DIR_SQL} AS folder, a.capture_ts \
             FROM ({}) t \
             JOIN asset a ON a.id = t.asset_id \
             JOIN file f ON f.path = t.raw_path \
             WHERE NOT EXISTS (SELECT 1 FROM stack_member sm \
                   JOIN stack s ON s.id = sm.stack_id AND s.pick_asset_id <> sm.asset_id \
                   JOIN scope ON scope.asset_id = s.pick_asset_id \
                   WHERE sm.asset_id = t.asset_id) \
             ORDER BY a.capture_ts, t.raw_path",
            train_asset_query("SELECT asset_id FROM scope")
        )));
        let query = match scope {
            JobScope::Folder { dir } => query.bind(crate::path_text::canonical_path_text(dir)),
            JobScope::Collection { id } => query.bind(*id),
            JobScope::Photos { paths } => query.bind(
                paths
                    .iter()
                    .map(|path| crate::path_text::canonical_path_text(path))
                    .collect::<Vec<String>>(),
            ),
        };
        Ok(query.fetch_all(&self.pool).await?)
    }

    /// Resolve already-indexed semantic vectors by catalog path, keyed in the
    /// caller's spelling. Missing assets/embeddings stay missing; this door
    /// never starts inference.
    pub async fn embeddings_for_paths(
        &self,
        paths: &[String],
        model_id: &str,
    ) -> Result<HashMap<String, Vec<f32>>> {
        if paths.is_empty() {
            return Ok(HashMap::new());
        }
        let canonical: Vec<String> = paths
            .iter()
            .map(|path| crate::path_text::canonical_path_text(path))
            .collect();
        let requested: HashMap<&str, &String> =
            canonical.iter().map(String::as_str).zip(paths).collect();
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT f.path, e.embedding::text FROM file f \
             JOIN embedding e ON e.asset_id = f.asset_id AND e.model_id = $2 \
             WHERE f.path = ANY($1)",
        )
        .bind(&canonical)
        .bind(model_id)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .filter_map(|(path, value)| {
                let path = (*requested.get(path.as_str())?).clone();
                Some(crate::store::parse_vector(&value).map(|value| (path, value)))
            })
            .collect()
    }
}
