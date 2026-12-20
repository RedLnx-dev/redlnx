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

//! Previews-stage ingest queue over the frozen `ingest_status` table — WebP
//! preview generation, mirroring [`crate::ingest`]. One namespace: the stage
//! key is the constant `previews` (no model axis). Same idempotent/resumable
//! construction — pending = no terminal row, every asset marked terminal.

use sqlx::FromRow;
use uuid::Uuid;

use crate::error::Result;
use crate::ingest::EmbeddingProgress;
use crate::store::{PHOTO_KINDS_SQL, Store};

pub const PREVIEWS_STAGE: &str = "previews";
/// Assets whose stored previews were written from their develop rather than
/// the camera rendition. A purge keeps them: they are the photographer's edit,
/// not a cache the camera JPEG can rebuild.
pub const DEVELOP_PREVIEW_STAGE: &str = "develop_preview";

const STATE_DONE: &str = "done";
const FAILED_PREFIX: &str = "failed:";

/// One unit of preview work: the asset plus its primary file on disk.
#[derive(Debug, Clone, FromRow, serde::Serialize)]
pub struct PreviewWork {
    pub asset_id: Uuid,
    pub path: String,
    pub kind: String,
    /// Frame size the catalog read at import: sizes the decode admission
    /// without parsing the RAW again.
    pub width: Option<i32>,
    pub height: Option<i32>,
}

/// Folder-prefix filter on `f.path` via `starts_with` (LIKE-escaping is
/// fragile with Windows `\` separators); `$n` is the bound folder path.
fn scope_clause(param: usize) -> String {
    format!(" AND (starts_with(f.path, ${param} || '/') OR starts_with(f.path, ${param} || '\\'))")
}

/// The scope folder as `f.path` spells it: callers hand in whatever the UI or
/// the filesystem gave them, and a prefix in the other spelling matches nothing.
pub(crate) fn normalize_scope(scope: Option<&str>) -> Option<String> {
    scope
        .map(|folder| folder.trim_end_matches(['/', '\\']))
        .filter(|folder| !folder.is_empty())
        .map(crate::path_text::canonical_path_text)
}

impl Store {
    /// Next batch of photo assets with no terminal row for the previews stage,
    /// the volumes taken in turn, optionally restricted to one folder subtree.
    pub async fn next_previews_batch(
        &self,
        limit: i64,
        scope: Option<&str>,
    ) -> Result<Vec<PreviewWork>> {
        let scope = normalize_scope(scope);
        let scope_sql = scope.as_ref().map(|_| scope_clause(3)).unwrap_or_default();
        let mut query =
            sqlx::query_as::<_, PreviewWork>(sqlx::AssertSqlSafe(crate::ingest::volume_pages(
                "a.id AS asset_id, f.path, f.kind, m.width, m.height",
                "LEFT JOIN metadata m ON m.asset_id = a.id",
                &format!(
                    "NOT EXISTS (\
                         SELECT 1 FROM ingest_status s \
                         WHERE s.asset_id = a.id AND s.stage = $1 \
                           AND (s.state = '{STATE_DONE}' OR s.state LIKE '{FAILED_PREFIX}%'))\
                     {scope_sql}"
                ),
                "f.asset_id",
                "$2",
            )))
            .bind(PREVIEWS_STAGE)
            .bind(limit);
        if let Some(folder) = scope {
            query = query.bind(folder);
        }
        let batch = query.fetch_all(&self.pool).await?;
        Ok(batch)
    }

    /// Drop every previews-stage mark so the next pass regenerates from scratch
    /// (the purge counterpart: store files + DB marks together).
    pub async fn clear_previews_marks(&self) -> Result<u64> {
        let result = sqlx::query("DELETE FROM ingest_status WHERE stage = $1")
            .bind(PREVIEWS_STAGE)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected())
    }

    /// Drop the terminal failures of the previews stage so the next pass
    /// tries those assets again (the System status "retry" action).
    pub async fn clear_previews_failures(&self) -> Result<u64> {
        let result = sqlx::query(sqlx::AssertSqlSafe(format!(
            "DELETE FROM ingest_status WHERE stage = $1 AND state LIKE '{FAILED_PREFIX}%'"
        )))
        .bind(PREVIEWS_STAGE)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected())
    }

    pub async fn mark_previews_done(&self, asset_id: Uuid) -> Result<()> {
        self.mark_previews_state(asset_id, STATE_DONE).await
    }

    /// Through `crate::retry`: transient reasons park in `retry:*` (re-elected
    /// up to the cap), permanent ones go terminal.
    pub async fn mark_previews_failed(&self, asset_id: Uuid, reason: &str) -> Result<()> {
        self.mark_stage_failure(asset_id, PREVIEWS_STAGE, reason)
            .await?;
        Ok(())
    }

    async fn mark_previews_state(&self, asset_id: Uuid, state: &str) -> Result<()> {
        sqlx::query(
            "INSERT INTO ingest_status (asset_id, stage, state) VALUES ($1, $2, $3) \
             ON CONFLICT (asset_id, stage) \
             DO UPDATE SET state = EXCLUDED.state, updated_ts = now()",
        )
        .bind(asset_id)
        .bind(PREVIEWS_STAGE)
        .bind(state)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Previews-stage coverage over the photo library (counters reused from the
    /// embedding stage — done/failed/pending/total).
    pub async fn previews_progress(&self, scope: Option<&str>) -> Result<EmbeddingProgress> {
        let scope = normalize_scope(scope);
        let scope_sql = scope.as_ref().map(|_| scope_clause(2)).unwrap_or_default();
        let mut query = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FILTER (WHERE s.state = '{STATE_DONE}'), \
                        count(*) FILTER (WHERE s.state LIKE '{FAILED_PREFIX}%'), \
                        count(*) \
                 FROM asset a JOIN file f ON f.id = a.primary_file_id \
                 LEFT JOIN ingest_status s ON s.asset_id = a.id AND s.stage = $1 \
                 WHERE f.kind IN {PHOTO_KINDS_SQL}{scope_sql}",
        )))
        .bind(PREVIEWS_STAGE);
        if let Some(folder) = scope {
            query = query.bind(folder);
        }
        let (done, failed, total): (i64, i64, i64) = query.fetch_one(&self.pool).await?;
        Ok(EmbeddingProgress {
            done,
            failed,
            pending: total - done - failed,
            total,
            failure_reasons: Vec::new(),
        })
    }

    pub async fn mark_develop_preview_done(&self, asset_id: Uuid) -> Result<()> {
        sqlx::query(
            "INSERT INTO ingest_status (asset_id, stage, state) VALUES ($1, $2, $3)              ON CONFLICT (asset_id, stage)              DO UPDATE SET state = EXCLUDED.state, updated_ts = now()",
        )
        .bind(asset_id)
        .bind(DEVELOP_PREVIEW_STAGE)
        .bind(STATE_DONE)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn develop_preview_done(&self, asset_id: Uuid) -> Result<bool> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM ingest_status WHERE asset_id = $1 AND stage = $2 AND state = $3)",
        )
        .bind(asset_id)
        .bind(DEVELOP_PREVIEW_STAGE)
        .bind(STATE_DONE)
        .fetch_one(&self.pool)
        .await?)
    }

    pub async fn develop_preview_asset_ids(&self) -> Result<Vec<Uuid>> {
        Ok(
            sqlx::query_scalar(
                "SELECT asset_id FROM ingest_status WHERE stage = $1 AND state = $2",
            )
            .bind(DEVELOP_PREVIEW_STAGE)
            .bind(STATE_DONE)
            .fetch_all(&self.pool)
            .await?,
        )
    }

    pub async fn live_virtual_copy_ids(&self) -> Result<Vec<Uuid>> {
        Ok(sqlx::query_scalar(
            "SELECT id FROM variant WHERE kind <> 'master' AND deleted_ts IS NULL",
        )
        .fetch_all(&self.pool)
        .await?)
    }
}
