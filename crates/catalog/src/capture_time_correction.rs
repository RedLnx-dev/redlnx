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

//! Reversible capture-time corrections. The corrected value stays in
//! `asset.capture_ts`, so every existing timeline/query/cull consumer observes it.

use chrono::{DateTime, Duration, Utc};
use sqlx::FromRow;
use uuid::Uuid;

use crate::{CatalogError, Result, Store};

#[derive(Debug, Clone, FromRow, serde::Serialize)]
pub struct CaptureTimeTarget {
    pub asset_id: Uuid,
    pub path: String,
    pub capture_ts: Option<DateTime<Utc>>,
    pub total_shift_seconds: i64,
    pub timezone_offset_minutes: i32,
}

#[derive(Debug, Clone)]
pub struct CaptureTimeCorrection {
    pub asset_id: Uuid,
    pub before: DateTime<Utc>,
    pub after: DateTime<Utc>,
    pub applied_shift_seconds: i64,
    pub timezone_offset_minutes: i32,
}

impl Store {
    pub async fn capture_time_targets(&self, asset_ids: &[Uuid]) -> Result<Vec<CaptureTimeTarget>> {
        if asset_ids.is_empty() {
            return Ok(Vec::new());
        }
        let rows = sqlx::query_as::<_, CaptureTimeTarget>(
            "SELECT a.id AS asset_id, f.path, a.capture_ts, \
                    COALESCE(c.total_shift_seconds, 0) AS total_shift_seconds, \
                    COALESCE(c.timezone_offset_minutes, 0) AS timezone_offset_minutes \
             FROM asset a JOIN file f ON f.id = a.primary_file_id \
             LEFT JOIN capture_time_correction c ON c.asset_id = a.id \
             WHERE a.id = ANY($1)",
        )
        .bind(asset_ids)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    /// Apply precomputed exact instants transactionally. Optimistic comparison
    /// prevents stale dialogs from overwriting a correction made elsewhere.
    pub async fn apply_capture_time_corrections(
        &self,
        corrections: &[CaptureTimeCorrection],
    ) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        for item in corrections {
            if !(-840..=840).contains(&item.timezone_offset_minutes) {
                return Err(CatalogError::Invalid(
                    "timezone offset must be within ±14 hours".into(),
                ));
            }
            let changed =
                sqlx::query("UPDATE asset SET capture_ts = $2 WHERE id = $1 AND capture_ts = $3")
                    .bind(item.asset_id)
                    .bind(item.after)
                    .bind(item.before)
                    .execute(&mut *tx)
                    .await?
                    .rows_affected();
            if changed != 1 {
                return Err(CatalogError::Invalid(format!(
                    "capture time changed concurrently for asset {}",
                    item.asset_id
                )));
            }
            sqlx::query(
                "INSERT INTO capture_time_correction (asset_id, original_capture_ts, corrected_capture_ts, total_shift_seconds, timezone_offset_minutes) \
                 VALUES ($1, $2, $3, $4, $5) \
                 ON CONFLICT (asset_id) DO UPDATE SET \
                   corrected_capture_ts = EXCLUDED.corrected_capture_ts, \
                   total_shift_seconds = capture_time_correction.total_shift_seconds + EXCLUDED.total_shift_seconds, \
                   timezone_offset_minutes = EXCLUDED.timezone_offset_minutes, updated_ts = now()",
            )
            .bind(item.asset_id)
            .bind(item.before)
            .bind(item.after)
            .bind(item.applied_shift_seconds)
            .bind(item.timezone_offset_minutes)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "INSERT INTO capture_time_correction_history \
                 (asset_id, before_capture_ts, after_capture_ts, applied_shift_seconds, timezone_offset_minutes) \
                 VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(item.asset_id)
            .bind(item.before)
            .bind(item.after)
            .bind(item.applied_shift_seconds)
            .bind(item.timezone_offset_minutes)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }
}

pub fn shifted_time(value: DateTime<Utc>, seconds: i64) -> Result<DateTime<Utc>> {
    value
        .checked_add_signed(Duration::seconds(seconds))
        .ok_or_else(|| CatalogError::Invalid("capture-time shift is out of range".into()))
}
