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

// SPDX-License-Identifier: AGPL-3.0-only
//! Semantic-stage ingest queue over `ingest_status`: an asset's cull evidence,
//! computed once and persisted in `semantic`. Same claim/mark pattern as
//! [`crate::ingest`], failures through `crate::retry`. The stage runs only on
//! photos a gesture names; the cull session reads these rows and writes the
//! ones it measures.

use sqlx::FromRow;
use uuid::Uuid;

use crate::error::Result;
use crate::path_text::canonical_path_text;
use crate::store::{PHOTO_KINDS_SQL, Store};

/// Stage key in `ingest_status` / `job_policy`. Versioned like the embedding
/// stage: a scoring-contract change is a new stage.
pub const SEMANTIC_STAGE: &str = "semantic:v1";

/// Schema of the `cull_evidence` record the stage writes (mirrors
/// `redlnx_engine::cull::CULL_EVIDENCE_SCHEMA`; the app asserts they agree). A
/// done row carrying an older record is not terminal: the stage re-elects it
/// instead of a bump that would restart the whole catalog.
pub const CULL_EVIDENCE_SCHEMA: i32 = 5;

const STATE_DONE: &str = "done";
const FAILED_PREFIX: &str = "failed:";

/// One photo's scene-model scores, `(axis, value, score)` as
/// `ImageFeatures::axis_scores` holds them.
type AxisScores = Vec<(String, String, f32)>;

/// A `semantic` row whose cull evidence is current, for `m` joined on the asset.
fn current_evidence_sql() -> String {
    format!("COALESCE((m.cull_evidence->>'schema')::int, 0) >= {CULL_EVIDENCE_SCHEMA}")
}

/// Terminal for the stage: failed, or done with current evidence. Everything
/// else (never seen, transient retry, done under an older evidence schema) is
/// claimable. `a` is the asset alias of the enclosing query.
fn terminal_semantic_sql() -> String {
    format!(
        "EXISTS (SELECT 1 FROM ingest_status s \
                 LEFT JOIN semantic m ON m.asset_id = s.asset_id \
                 WHERE s.asset_id = a.id AND s.stage = '{SEMANTIC_STAGE}' \
                   AND (s.state LIKE '{FAILED_PREFIX}%' \
                        OR (s.state = '{STATE_DONE}' AND {})))",
        current_evidence_sql()
    )
}

/// One unit of semantic work.
#[derive(Debug, Clone, FromRow, serde::Serialize)]
pub struct SemanticWork {
    pub asset_id: Uuid,
    pub path: String,
    pub kind: String,
    /// Frame size the catalog read at import: sizes the decode admission
    /// without parsing the RAW again.
    pub width: Option<i32>,
    pub height: Option<i32>,
}

/// Persisted evidence read back for the cull (path-keyed for the session flow).
#[derive(Debug, Clone, FromRow)]
pub struct PersistedSemantic {
    pub path: String,
    pub cull_evidence: Option<serde_json::Value>,
    pub computed_at: Option<chrono::DateTime<chrono::Utc>>,
}

impl Store {
    /// Next batch of the given file paths with no terminal semantic row,
    /// within a volume newest capture first, NULL capture last.
    pub async fn next_semantic_batch_scoped(
        &self,
        limit: i64,
        paths: &[String],
    ) -> Result<Vec<SemanticWork>> {
        let batch =
            sqlx::query_as::<_, SemanticWork>(sqlx::AssertSqlSafe(crate::ingest::volume_pages(
                "a.id AS asset_id, f.path, f.kind, md.width, md.height",
                "LEFT JOIN metadata md ON md.asset_id = a.id",
                &format!("f.path = ANY($2) AND NOT {}", terminal_semantic_sql()),
                "a.capture_ts DESC NULLS LAST, a.id",
                "$1",
            )))
            .bind(limit)
            .bind(paths)
            .fetch_all(&self.pool)
            .await?;
        Ok(batch)
    }

    /// Persist one asset's cull evidence and mark the stage done (the terminal
    /// write). The row's scene-attribute and NIMA columns have no reader and
    /// are cleared so they never sit stale beside the evidence; the scene
    /// scores ([`Store::save_axis_scores`]) are left as they are.
    pub async fn upsert_cull_evidence(
        &self,
        asset_id: Uuid,
        cull_evidence: &serde_json::Value,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO semantic (asset_id, cull_evidence, computed_at) \
             VALUES ($1, $2, now()) \
             ON CONFLICT (asset_id) DO UPDATE SET \
               scene_attributes = NULL, cull_score = NULL, \
               nima_aesthetic = NULL, nima_technical = NULL, model_hash = NULL, \
               cull_evidence = EXCLUDED.cull_evidence, computed_at = now()",
        )
        .bind(asset_id)
        .bind(cull_evidence)
        .execute(&self.pool)
        .await?;
        self.mark_ingest_state(asset_id, SEMANTIC_STAGE, STATE_DONE)
            .await
    }

    /// Keep the scene model's scores of photos
    /// (`ImageFeatures::axis_scores`, by the caller's path) in
    /// `semantic.axis_scores`, in one statement: what tells the kind of a job
    /// on the Train page without reading a photo. A path outside the catalog
    /// is skipped, a row that holds these scores already is not written
    /// again, and the rest of the row is left alone.
    pub async fn save_axis_scores(&self, scores: &[(String, AxisScores)]) -> Result<()> {
        if scores.is_empty() {
            return Ok(());
        }
        let mut paths = Vec::with_capacity(scores.len());
        let mut values = Vec::with_capacity(scores.len());
        for (path, axis_scores) in scores {
            paths.push(canonical_path_text(path));
            values.push(serde_json::to_value(axis_scores)?);
        }
        // Two files of one photo (a RAW and its JPEG) name one asset: a
        // statement may touch each row once.
        sqlx::query(
            "INSERT INTO semantic (asset_id, axis_scores) \
             SELECT DISTINCT ON (f.asset_id) f.asset_id, s.scores \
             FROM unnest($1::text[], $2::jsonb[]) AS s(path, scores) \
             JOIN file f ON f.path = s.path \
             ORDER BY f.asset_id \
             ON CONFLICT (asset_id) DO UPDATE SET axis_scores = EXCLUDED.axis_scores \
             WHERE semantic.axis_scores IS DISTINCT FROM EXCLUDED.axis_scores",
        )
        .bind(&paths)
        .bind(&values)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// The scene model's scores kept for the photos at `paths`
    /// ([`Store::save_axis_scores`]); a photo without them is absent.
    pub async fn axis_scores_by_paths(&self, paths: &[String]) -> Result<Vec<AxisScores>> {
        let canonical: Vec<String> = paths.iter().map(|path| canonical_path_text(path)).collect();
        let rows: Vec<sqlx::types::Json<AxisScores>> = sqlx::query_scalar(
            "SELECT m.axis_scores FROM semantic m \
             JOIN asset a ON a.id = m.asset_id \
             JOIN file f ON f.id = a.primary_file_id \
             WHERE f.path = ANY($1) AND jsonb_typeof(m.axis_scores) = 'array'",
        )
        .bind(&canonical)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(|scores| scores.0).collect())
    }

    /// Per-item failure through `crate::retry` (transient re-elected up to the
    /// cap, permanent terminal).
    pub async fn mark_semantic_failed(&self, asset_id: Uuid, reason: &str) -> Result<()> {
        self.mark_stage_failure(asset_id, SEMANTIC_STAGE, reason)
            .await?;
        Ok(())
    }

    /// Stage coverage of the given file paths (same counter shape as the
    /// embedding stage). A done row with outdated cull evidence counts as
    /// pending: the stage will redo it.
    pub async fn semantic_progress_scoped(
        &self,
        paths: &[String],
    ) -> Result<crate::EmbeddingProgress> {
        let (done, failed, total): (i64, i64, i64) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FILTER (WHERE s.state = '{STATE_DONE}' AND {}), \
                    count(*) FILTER (WHERE s.state LIKE '{FAILED_PREFIX}%'), \
                    count(*) \
             FROM asset a JOIN file f ON f.id = a.primary_file_id \
             LEFT JOIN ingest_status s ON s.asset_id = a.id AND s.stage = '{SEMANTIC_STAGE}' \
             LEFT JOIN semantic m ON m.asset_id = a.id \
             WHERE f.kind IN {PHOTO_KINDS_SQL} AND f.path = ANY($1)",
            current_evidence_sql()
        )))
        .bind(paths)
        .fetch_one(&self.pool)
        .await?;
        let failure_reasons = self
            .stage_failure_reasons(SEMANTIC_STAGE, Some(paths))
            .await?;
        Ok(crate::EmbeddingProgress {
            done,
            failed,
            pending: total - done - failed,
            total,
            failure_reasons,
        })
    }

    /// Read interface for the cull front: persisted evidence for a set of file
    /// paths (the cull session works path-first). Assets never processed are
    /// simply absent; the caller validates `cull_evidence` before reusing it.
    pub async fn semantic_scores_by_paths(
        &self,
        paths: &[String],
    ) -> Result<Vec<PersistedSemantic>> {
        // The catalog keeps one canonical spelling; answer in the caller's.
        let canonical: Vec<String> = paths.iter().map(|path| canonical_path_text(path)).collect();
        let requested: std::collections::HashMap<&str, &String> =
            canonical.iter().map(String::as_str).zip(paths).collect();
        let rows = sqlx::query_as::<_, PersistedSemantic>(
            "SELECT f.path, m.cull_evidence, m.computed_at \
             FROM semantic m \
             JOIN asset a ON a.id = m.asset_id \
             JOIN file f ON f.id = a.primary_file_id \
             WHERE f.path = ANY($1)",
        )
        .bind(&canonical)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .filter_map(|row| {
                let path = (*requested.get(row.path.as_str())?).clone();
                Some(PersistedSemantic { path, ..row })
            })
            .collect())
    }
}
