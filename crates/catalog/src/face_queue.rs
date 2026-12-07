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

//! The faces job's two queues over `ingest_status`: detection by one
//! detector (`faces-detect:<detector_id>`) and recognition by one recognizer
//! (`faces-embed:<model_id>`). Same claim/mark pattern as [`crate::ingest`],
//! failures through `crate::retry`. A photo is done for either stage only
//! while that detector's scan of it exists, so a new detector or a dropped
//! scan puts it back in both queues.

use sqlx::FromRow;
use uuid::Uuid;

use crate::error::Result;
use crate::ingest::EmbeddingProgress;
use crate::store::{PHOTO_KINDS_SQL, Store};

/// What every faces stage key starts with.
pub const FACES_STAGE_PREFIX: &str = "faces-";

const STATE_DONE: &str = "done";
const FAILED_PREFIX: &str = "failed:";

/// Stage key of one detector's scans.
pub fn faces_detect_stage(detector_id: &str) -> String {
    format!("{FACES_STAGE_PREFIX}detect:{detector_id}")
}

/// Stage key of one recognizer's vectors.
pub fn faces_embed_stage(model_id: &str) -> String {
    format!("{FACES_STAGE_PREFIX}embed:{model_id}")
}

/// Stage key of the grouping of one recognizer's vectors: done for a photo
/// whose vectors have been grouped since they were written.
pub fn faces_group_stage(model_id: &str) -> String {
    format!("{FACES_STAGE_PREFIX}group:{model_id}")
}

/// The photos a pass covers: those under one of `folders` or in one of
/// `collections` (their sub-collections included). Both empty is the whole
/// catalog.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FacesScope {
    pub folders: Vec<String>,
    pub collections: Vec<Uuid>,
}

/// One photo for a faces pass.
#[derive(Debug, Clone, FromRow)]
pub struct FacesWork {
    pub asset_id: Uuid,
    pub path: String,
    /// Frame size the catalog read at import: sizes the decode admission
    /// without parsing the RAW again.
    pub width: Option<i32>,
    pub height: Option<i32>,
    /// The detector has scanned the photo.
    pub scanned: bool,
    /// The faces of that scan with their five points, the ones a recognizer
    /// reads.
    pub faces: i64,
}

/// `$2` the detector: its scan of photo `a` exists.
const SCANNED_SQL: &str =
    "EXISTS (SELECT 1 FROM face_scan fs WHERE fs.asset_id = a.id AND fs.detector_id = $2)";

/// `$first` the folders, the next parameter the collections of a
/// [`FacesScope`]; `a` and `f` the photo and its primary file.
pub(crate) fn scope_sql(first: usize) -> String {
    let (folders, collections) = (first, first + 1);
    format!(
        "((cardinality(${folders}::text[]) = 0 AND cardinality(${collections}::uuid[]) = 0) \
         OR EXISTS (SELECT 1 FROM unnest(${folders}::text[]) AS scope(folder) \
                    WHERE starts_with(f.path, scope.folder || '/') \
                       OR starts_with(f.path, scope.folder || '\\')) \
         OR EXISTS (SELECT 1 FROM collection_closure cc \
                    JOIN collection_member cm ON cm.collection_id = cc.descendant \
                    WHERE cc.ancestor = ANY(${collections}::uuid[]) AND cm.asset_id = a.id))"
    )
}

/// The scope's folders as `f.path` spells them.
pub(crate) fn scope_folders(scope: &FacesScope) -> Vec<String> {
    scope
        .folders
        .iter()
        .filter_map(|folder| crate::previews::normalize_scope(Some(folder)))
        .collect()
}

impl Store {
    /// Next photos in `scope` that `stage` has not finished: never seen,
    /// in retry, or done without `detector_id`'s scan; the volumes taken in
    /// turn ([`crate::ingest::volume_turns`]).
    pub async fn next_faces_batch(
        &self,
        stage: &str,
        detector_id: &str,
        scope: &FacesScope,
        limit: i64,
    ) -> Result<Vec<FacesWork>> {
        let scope_condition = scope_sql(3);
        let batch = sqlx::query_as::<_, FacesWork>(sqlx::AssertSqlSafe(format!(
            "SELECT a.id AS asset_id, a.path, a.width, a.height, \
                    {SCANNED_SQL} AS scanned, \
                    (SELECT count(*) FROM face_detection d \
                     WHERE d.asset_id = a.id AND d.detector_id = $2 \
                       AND d.landmarks_norm IS NOT NULL) AS faces \
             FROM ({page}) a \
             ORDER BY a.turn, a.id",
            page = crate::ingest::volume_pages(
                "a.id, f.path, m.width, m.height",
                "LEFT JOIN metadata m ON m.asset_id = a.id",
                &format!(
                    "{scope_condition} \
                     AND NOT EXISTS (SELECT 1 FROM ingest_status s \
                         WHERE s.asset_id = a.id AND s.stage = $1 \
                           AND (s.state LIKE '{FAILED_PREFIX}%' \
                                OR (s.state = '{STATE_DONE}' AND {SCANNED_SQL})))"
                ),
                "f.asset_id",
                "$5",
            )
        )))
        .bind(stage)
        .bind(detector_id)
        .bind(scope_folders(scope))
        .bind(&scope.collections)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        Ok(batch)
    }

    /// Mark the photos done for `stage`.
    pub async fn mark_faces_done(&self, stage: &str, asset_ids: &[Uuid]) -> Result<()> {
        if asset_ids.is_empty() {
            return Ok(());
        }
        sqlx::query(
            "INSERT INTO ingest_status (asset_id, stage, state) \
             SELECT id, $2, $3 FROM unnest($1::uuid[]) AS id \
             ON CONFLICT (asset_id, stage) \
             DO UPDATE SET state = EXCLUDED.state, updated_ts = now()",
        )
        .bind(asset_ids)
        .bind(stage)
        .bind(STATE_DONE)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Per-photo failure through `crate::retry`.
    pub async fn mark_faces_failed(&self, asset_id: Uuid, stage: &str, reason: &str) -> Result<()> {
        self.mark_stage_failure(asset_id, stage, reason).await?;
        Ok(())
    }

    /// Coverage of `stage` over the photos in `scope`, counted as
    /// [`Store::next_faces_batch`] claims them.
    pub async fn faces_progress(
        &self,
        stage: &str,
        detector_id: &str,
        scope: &FacesScope,
    ) -> Result<EmbeddingProgress> {
        let scope_condition = scope_sql(3);
        let (done, failed, total): (i64, i64, i64) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FILTER (WHERE s.state = '{STATE_DONE}' AND {SCANNED_SQL}), \
                    count(*) FILTER (WHERE s.state LIKE '{FAILED_PREFIX}%'), \
                    count(*) \
             FROM asset a JOIN file f ON f.id = a.primary_file_id \
             LEFT JOIN ingest_status s ON s.asset_id = a.id AND s.stage = $1 \
             WHERE f.kind IN {PHOTO_KINDS_SQL} AND {scope_condition}"
        )))
        .bind(stage)
        .bind(detector_id)
        .bind(scope_folders(scope))
        .bind(&scope.collections)
        .fetch_one(&self.pool)
        .await?;
        let failure_reasons = self.stage_failure_reasons(stage, None).await?;
        Ok(EmbeddingProgress {
            done,
            failed,
            pending: total - done - failed,
            total,
            failure_reasons,
        })
    }
}
