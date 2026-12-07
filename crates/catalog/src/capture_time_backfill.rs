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

use chrono::{DateTime, Utc};
use sqlx::{FromRow, Postgres, QueryBuilder};
use uuid::Uuid;

use crate::error::Result;
use crate::store::Store;

const UPDATE_CHUNK: usize = 1000;

#[derive(Debug, Clone, PartialEq, FromRow)]
pub struct CaptureTimeBackfillCandidate {
    pub asset_id: Uuid,
    pub capture_ts: Option<DateTime<Utc>>,
    pub path: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CaptureTimeUpdate {
    pub asset_id: Uuid,
    pub capture_ts: DateTime<Utc>,
}

impl Store {
    pub async fn capture_time_backfill_candidates(
        &self,
    ) -> Result<Vec<CaptureTimeBackfillCandidate>> {
        Ok(sqlx::query_as(
            "SELECT a.id AS asset_id, a.capture_ts, f.path \
             FROM asset a JOIN file f ON f.id = a.primary_file_id \
             ORDER BY f.path, a.id",
        )
        .fetch_all(&self.pool)
        .await?)
    }

    pub async fn apply_capture_time_updates(&self, updates: &[CaptureTimeUpdate]) -> Result<u64> {
        let mut transaction = self.pool.begin().await?;
        let mut changed = 0;
        for chunk in updates.chunks(UPDATE_CHUNK) {
            let mut query: QueryBuilder<Postgres> =
                QueryBuilder::new("UPDATE asset AS a SET capture_ts = updates.capture_ts FROM (");
            query.push_values(chunk, |mut row, update| {
                row.push_bind(update.asset_id).push_bind(update.capture_ts);
            });
            query.push(
                ") AS updates(id, capture_ts) WHERE a.id = updates.id \
                 AND a.capture_ts IS DISTINCT FROM updates.capture_ts",
            );
            changed += query
                .build()
                .execute(&mut *transaction)
                .await?
                .rows_affected();
        }
        transaction.commit().await?;
        Ok(changed)
    }
}
