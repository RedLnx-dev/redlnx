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
//! Failure classes and the single re-queue helper every `ingest_status` stage
//! runner uses (embedding, previews, fingerprint, ...).
//!
//! A transient failure (I/O, GPU busy, timeout) parks the row in the
//! non-terminal `retry:<reason>` state, which the NOT-EXISTS claims re-elect at
//! most [`TRANSIENT_RETRY_CAP`] times (counter in the table); then it becomes
//! terminal `failed:<reason>`. A permanent failure (corrupt file, unsupported
//! format) goes terminal at once. Legacy `failed:*` rows with
//! `failure_class NULL` are never re-elected.

use uuid::Uuid;

use crate::error::Result;
use crate::store::Store;

/// How a per-item failure should be treated by the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureClass {
    /// Worth re-electing: the next run may succeed (I/O, GPU busy, timeout).
    Transient,
    /// Never re-elect: retrying cannot change the outcome (corrupt file,
    /// unsupported format).
    Permanent,
}

impl FailureClass {
    pub fn as_str(self) -> &'static str {
        match self {
            FailureClass::Transient => "transient",
            FailureClass::Permanent => "permanent",
        }
    }
}

/// Times a transient item is re-elected before its failure goes terminal.
pub const TRANSIENT_RETRY_CAP: i32 = 3;

/// Classification of the short reason tokens the runners emit. Unknown tokens
/// are permanent, so an unclassified error never makes a queue spin.
pub fn classify_failure(reason: &str) -> FailureClass {
    match reason {
        // I/O family: unmounted volume, NAS offline, transient read/write.
        "missing" | "read" | "write" | "io" => FailureClass::Transient,
        // Resource family: GPU busy/lost, timeouts.
        "gpu" | "busy" | "timeout" => FailureClass::Transient,
        // Content family: the file itself cannot be processed.
        "decode" | "unsupported" | "corrupt" => FailureClass::Permanent,
        // Online-only placeholder: out of this pass at once, put back in the
        // queue when the next pass starts (`requeue_stage_failures`).
        "cloud" => FailureClass::Permanent,
        _ => FailureClass::Permanent,
    }
}

/// Per-stage retry counters for the jobs panel.
#[derive(Debug, Clone, Copy, Default, serde::Serialize)]
pub struct RetryCounters {
    /// Rows currently parked in `retry:*` (will be re-elected).
    pub retrying: i64,
    /// Terminal failures that can never be re-elected: permanent class plus
    /// legacy rows (`failure_class NULL`).
    pub failed_permanent: i64,
    /// Transient failures that exhausted the cap.
    pub failed_exhausted: i64,
}

impl Store {
    /// Record a per-item failure for any `ingest_status` stage, classifying the
    /// reason and applying the capped retry. Returns the class applied.
    pub async fn mark_stage_failure(
        &self,
        asset_id: Uuid,
        stage: &str,
        reason: &str,
    ) -> Result<FailureClass> {
        let class = classify_failure(reason);
        let failed_state = format!("failed:{reason}");
        let retry_state = format!("retry:{reason}");
        let first_state = if class == FailureClass::Permanent {
            &failed_state
        } else {
            &retry_state
        };
        // One upsert: the CASE re-derives the state on every subsequent
        // failure from the in-table counter, so the cap lives in PG and a
        // crashed run never loses attempts.
        sqlx::query(
            "INSERT INTO ingest_status (asset_id, stage, state, failure_class, retry_count) \
             VALUES ($1, $2, $3, $4, 1) \
             ON CONFLICT (asset_id, stage) DO UPDATE SET \
               retry_count = ingest_status.retry_count + 1, \
               failure_class = EXCLUDED.failure_class, \
               state = CASE \
                 WHEN $4 = 'permanent' THEN $5 \
                 WHEN ingest_status.retry_count + 1 > $6 THEN $5 \
                 ELSE $7 \
               END, \
               updated_ts = now()",
        )
        .bind(asset_id)
        .bind(stage)
        .bind(first_state)
        .bind(class.as_str())
        .bind(&failed_state)
        .bind(TRANSIENT_RETRY_CAP)
        .bind(&retry_state)
        .execute(&self.pool)
        .await?;
        Ok(class)
    }

    /// Puts `stage`'s items that failed for `reason` back in its queue.
    /// Returns how many.
    pub async fn requeue_stage_failures(&self, stage: &str, reason: &str) -> Result<u64> {
        let requeued = sqlx::query("DELETE FROM ingest_status WHERE stage = $1 AND state = $2")
            .bind(stage)
            .bind(format!("failed:{reason}"))
            .execute(&self.pool)
            .await?
            .rows_affected();
        Ok(requeued)
    }

    /// One photo path per volume among the photos whose `stage` gave up on
    /// them as missing: what to ask whether the volume came back.
    pub async fn missing_failure_volumes(&self, stage: &str) -> Result<Vec<String>> {
        let volume = crate::ingest::VOLUME_SQL;
        // The grouping key is lower case and ends in a separator: it names the
        // volume to SQL, not to the file system.
        let paths: Vec<(String,)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT DISTINCT ON ({volume}) f.path FROM ingest_status s \
             JOIN asset a ON a.id = s.asset_id JOIN file f ON f.id = a.primary_file_id \
             WHERE s.stage = $1 AND s.state = 'failed:missing'"
        )))
        .bind(stage)
        .fetch_all(&self.pool)
        .await?;
        Ok(paths.into_iter().map(|(path,)| path).collect())
    }

    /// Puts back in `stage`'s queue the photos it gave up on as missing that
    /// share a volume with one of the `paths`. Returns how many.
    pub async fn requeue_missing_on_volumes(&self, stage: &str, paths: &[String]) -> Result<u64> {
        if paths.is_empty() {
            return Ok(0);
        }
        let volume = crate::ingest::VOLUME_SQL;
        let requeued = sqlx::query(sqlx::AssertSqlSafe(format!(
            "DELETE FROM ingest_status s USING asset a, file f \
             WHERE a.id = s.asset_id AND f.id = a.primary_file_id \
               AND s.stage = $1 AND s.state = 'failed:missing' \
               AND {volume} IN (SELECT {volume} FROM unnest($2::text[]) AS f(path))"
        )))
        .bind(stage)
        .bind(paths)
        .execute(&self.pool)
        .await?
        .rows_affected();
        Ok(requeued)
    }

    /// Counters for one stage: in-retry, permanent (legacy NULL-class rows
    /// included) and cap-exhausted failures.
    pub async fn stage_retry_counters(&self, stage: &str) -> Result<RetryCounters> {
        let (retrying, failed_permanent, failed_exhausted): (i64, i64, i64) = sqlx::query_as(
            "SELECT count(*) FILTER (WHERE state LIKE 'retry:%'), \
                    count(*) FILTER (WHERE state LIKE 'failed:%' \
                                       AND (failure_class IS NULL OR failure_class = 'permanent')), \
                    count(*) FILTER (WHERE state LIKE 'failed:%' AND failure_class = 'transient') \
             FROM ingest_status WHERE stage = $1",
        )
        .bind(stage)
        .fetch_one(&self.pool)
        .await?;
        Ok(RetryCounters {
            retrying,
            failed_permanent,
            failed_exhausted,
        })
    }
}
