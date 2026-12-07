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

use sqlx::FromRow;
use uuid::Uuid;

use crate::error::Result;
use crate::store::{PHOTO_KINDS_SQL, Store};

pub const AUTO_CROP_STAGE: &str = "auto_crop:v1";

const STATE_DONE: &str = "done";
const FAILED_PREFIX: &str = "failed:";

#[derive(Debug, Clone, FromRow)]
pub struct PersistedAutoCrop {
    pub asset_id: Uuid,
    pub path: String,
    pub suggestion: serde_json::Value,
    pub model_hash: String,
}

impl Store {
    pub async fn upsert_auto_crop(
        &self,
        asset_id: Uuid,
        suggestion: &serde_json::Value,
        model_hash: &str,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO semantic (asset_id, auto_crop, auto_crop_model_hash, auto_crop_computed_at) \
             VALUES ($1, $2, $3, now()) \
             ON CONFLICT (asset_id) DO UPDATE SET \
               auto_crop = EXCLUDED.auto_crop, \
               auto_crop_model_hash = EXCLUDED.auto_crop_model_hash, \
               auto_crop_computed_at = now()",
        )
        .bind(asset_id)
        .bind(suggestion)
        .bind(model_hash)
        .execute(&self.pool)
        .await?;
        self.mark_ingest_state(asset_id, AUTO_CROP_STAGE, STATE_DONE)
            .await
    }

    pub async fn upsert_auto_crop_by_path(
        &self,
        path: &str,
        suggestion: &serde_json::Value,
        model_hash: &str,
    ) -> Result<bool> {
        let asset_id = sqlx::query_scalar::<_, Uuid>(
            "SELECT a.id FROM asset a JOIN file f ON f.id = a.primary_file_id \
             WHERE f.path = $1 LIMIT 1",
        )
        .bind(path)
        .fetch_optional(&self.pool)
        .await?;
        let Some(asset_id) = asset_id else {
            return Ok(false);
        };
        self.upsert_auto_crop(asset_id, suggestion, model_hash)
            .await?;
        Ok(true)
    }

    pub async fn auto_crop_progress_scoped(
        &self,
        paths: &[String],
    ) -> Result<crate::EmbeddingProgress> {
        let (done, failed, total): (i64, i64, i64) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FILTER (WHERE s.state = '{STATE_DONE}'), \
                    count(*) FILTER (WHERE s.state LIKE '{FAILED_PREFIX}%'), count(*) \
             FROM asset a JOIN file f ON f.id = a.primary_file_id \
             LEFT JOIN ingest_status s ON s.asset_id = a.id AND s.stage = '{AUTO_CROP_STAGE}' \
             WHERE f.kind IN {PHOTO_KINDS_SQL} AND f.path = ANY($1)",
        )))
        .bind(paths)
        .fetch_one(&self.pool)
        .await?;
        Ok(crate::EmbeddingProgress {
            done,
            failed,
            pending: total - done - failed,
            total,
            failure_reasons: Vec::new(),
        })
    }

    pub async fn auto_crops_by_paths(&self, paths: &[String]) -> Result<Vec<PersistedAutoCrop>> {
        let rows = sqlx::query_as::<_, PersistedAutoCrop>(
            "SELECT a.id AS asset_id, f.path, m.auto_crop AS suggestion, \
                    m.auto_crop_model_hash AS model_hash \
             FROM semantic m JOIN asset a ON a.id = m.asset_id \
             JOIN file f ON f.id = a.primary_file_id \
             WHERE f.path = ANY($1) AND m.auto_crop IS NOT NULL \
               AND m.auto_crop_model_hash IS NOT NULL",
        )
        .bind(paths)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }
}
