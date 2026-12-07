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

//! `batch_apply_journal` row ops: the PG side of the apply-by-pack undo. The
//! commit/rollback/resume order lives in `redlnx-engine::batch_commit` (its
//! `BatchJournal` port); this module only moves rows. The journal is
//! operational, never canonical: the XMP stays the truth.
//!
//! It also answers what the automatic choice of a style reads: how much each
//! style was applied by hand, and the photos of the job a photo belongs to.

use std::collections::HashMap;

use sqlx::FromRow;

use crate::error::Result;
use crate::face_grouping::{EVENT_GAP_HOURS, FOLDER_SQL};
use crate::fileops_repoint::{dir_prefix, prefix_upper};
use crate::path_text::canonical_path_text;
use crate::store::{PHOTO_KINDS_SQL, Store};

/// The one batch every style prediction made in Develop and Smart lands in,
/// one row per photo, overwritten by its next prediction. Nothing to undo:
/// the develop was never written by a batch (`prior_xmp` stays empty), so it
/// is kept out of the recent operations.
pub const PREDICTION_BATCH_ID: &str = "style-prediction";

/// [`PREDICTION_BATCH_ID`] for the predictions of a style the automatic
/// develop chose itself, kept apart so they do not count as the
/// photographer's choice of that style ([`Store::style_hand_uses`]). A photo
/// can hold a row of each: the photographer's choice, then the automatic
/// develop's after it.
pub const SMART_PREDICTION_BATCH_ID: &str = "style-prediction-smart";

const PREDICTION_BATCH_IDS: [&str; 2] = [PREDICTION_BATCH_ID, SMART_PREDICTION_BATCH_ID];

/// The batch a prediction is journaled under: `smart` when the automatic
/// develop chose the style.
pub fn prediction_batch_id(smart: bool) -> &'static str {
    if smart {
        SMART_PREDICTION_BATCH_ID
    } else {
        PREDICTION_BATCH_ID
    }
}

/// Committed rows not rolled back joined to the files they name (the photo by
/// path, or its sidecar), open for the caller's conditions on `jr` and `fr`.
pub(crate) const JOURNAL_PHOTOS_SQL: &str = "SELECT fr.asset_id FROM batch_apply_journal jr \
     JOIN file fr ON fr.path = jr.asset_id OR fr.path = jr.xmp_path \
     WHERE jr.status = 'committed' AND jr.rolled_back_at IS NULL";

/// Commit-protocol state of one journal row (migration `0008`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JournalStatus {
    /// Snapshot journaled, sidecar write in flight.
    Pending,
    /// Sidecar written and row finalized.
    Committed,
    /// Crash before the sidecar write; the canonical was never touched.
    Aborted,
}

impl JournalStatus {
    fn from_db(value: &str) -> JournalStatus {
        match value {
            "committed" => JournalStatus::Committed,
            "aborted" => JournalStatus::Aborted,
            _ => JournalStatus::Pending,
        }
    }

    fn as_db(self) -> &'static str {
        match self {
            JournalStatus::Pending => "pending",
            JournalStatus::Committed => "committed",
            JournalStatus::Aborted => "aborted",
        }
    }
}

/// One journal row: the provenance tuple of the apply, whose batch the
/// sidecar's record names too.
#[derive(Debug, Clone, PartialEq)]
pub struct BatchJournalRow {
    pub batch_id: String,
    pub asset_id: String,
    pub xmp_path: String,
    /// Full pre-write sidecar bytes; `None` = no sidecar existed (rollback
    /// removes the file instead of rewriting it).
    pub prior_xmp: Option<Vec<u8>>,
    pub prior_state: Option<serde_json::Value>,
    pub applied_state: serde_json::Value,
    pub pack_id: String,
    pub pack_hash: String,
    pub model_id: String,
    pub seam_version: String,
    pub confidence: f32,
    pub ts: String,
    pub status: JournalStatus,
    pub rolled_back_at: Option<String>,
}

#[derive(FromRow)]
struct JournalDbRow {
    batch_id: String,
    asset_id: String,
    xmp_path: String,
    prior_xmp: Option<Vec<u8>>,
    prior_state: Option<serde_json::Value>,
    applied_state: serde_json::Value,
    pack_id: String,
    pack_hash: String,
    model_id: String,
    seam_version: String,
    confidence: f32,
    ts: String,
    status: String,
    rolled_back_at: Option<String>,
}

impl From<JournalDbRow> for BatchJournalRow {
    fn from(row: JournalDbRow) -> BatchJournalRow {
        BatchJournalRow {
            status: JournalStatus::from_db(&row.status),
            batch_id: row.batch_id,
            asset_id: row.asset_id,
            xmp_path: row.xmp_path,
            prior_xmp: row.prior_xmp,
            prior_state: row.prior_state,
            applied_state: row.applied_state,
            pack_id: row.pack_id,
            pack_hash: row.pack_hash,
            model_id: row.model_id,
            seam_version: row.seam_version,
            confidence: row.confidence,
            ts: row.ts,
            rolled_back_at: row.rolled_back_at,
        }
    }
}

/// One applied batch, rolled up for the recent-operations list.
///
/// The journal is per asset; undo is per batch (`bridge::rollback` restores a
/// whole batch or nothing), so the roll-up happens here, not in the UI.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchSummary {
    pub batch_id: String,
    pub pack_id: String,
    /// Rows whose sidecar write finished: the ones a rollback would restore.
    pub committed: i64,
    pub rolled_back: i64,
    pub pending: i64,
    pub ts: String,
}

#[derive(FromRow)]
struct BatchSummaryDbRow {
    batch_id: String,
    pack_id: Option<String>,
    committed: Option<i64>,
    rolled_back: Option<i64>,
    pending: Option<i64>,
    ts: Option<String>,
}

impl Store {
    /// The most recent applied batches, newest first, bounded by `limit`.
    ///
    /// The journal never deletes history, so the read must be bounded.
    pub async fn journal_recent_batches(&self, limit: i64) -> Result<Vec<BatchSummary>> {
        let rows: Vec<BatchSummaryDbRow> = sqlx::query_as(
            "SELECT batch_id,
                    MIN(pack_id) AS pack_id,
                    COUNT(*) FILTER (WHERE status = 'committed') AS committed,
                    COUNT(*) FILTER (WHERE rolled_back_at IS NOT NULL) AS rolled_back,
                    COUNT(*) FILTER (WHERE status = 'pending' AND rolled_back_at IS NULL) AS pending,
                    MAX(ts) AS ts
             FROM batch_apply_journal
             WHERE batch_id <> ALL($2)
             GROUP BY batch_id
             ORDER BY MAX(ts) DESC
             LIMIT $1",
        )
        .bind(limit)
        .bind(&PREDICTION_BATCH_IDS[..])
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|row| BatchSummary {
                batch_id: row.batch_id,
                pack_id: row.pack_id.unwrap_or_default(),
                committed: row.committed.unwrap_or_default(),
                rolled_back: row.rolled_back.unwrap_or_default(),
                pending: row.pending.unwrap_or_default(),
                ts: row.ts.unwrap_or_default(),
            })
            .collect())
    }

    /// Insert the pre-write snapshot as `pending`. The row must be durable
    /// before the sidecar write, so a crash never loses the prior.
    pub async fn journal_record_pending(&self, row: &BatchJournalRow) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        // The catalog's general write policy can be asynchronous. A recovery
        // snapshot must reach WAL before a separately durable sidecar publication.
        sqlx::query("SET LOCAL synchronous_commit = on")
            .execute(&mut *tx)
            .await?;
        // The backup export joins this against `file.path` (`backup::store`) so
        // a restore elsewhere can repoint the journal: both sides must use the
        // canonical spelling.
        let xmp_path = canonical_path_text(&row.xmp_path);
        sqlx::query(
            "INSERT INTO batch_apply_journal (
                batch_id, asset_id, xmp_path, prior_xmp, prior_state,
                applied_state, pack_id, pack_hash, model_id, seam_version,
                confidence, ts, status
            ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, 'pending')",
        )
        .bind(&row.batch_id)
        .bind(&row.asset_id)
        .bind(xmp_path)
        .bind(&row.prior_xmp)
        .bind(&row.prior_state)
        .bind(&row.applied_state)
        .bind(&row.pack_id)
        .bind(&row.pack_hash)
        .bind(&row.model_id)
        .bind(&row.seam_version)
        .bind(row.confidence)
        .bind(&row.ts)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Record what a style predicted for a photo developed outside a batch
    /// (Develop, Smart): committed at once, one row per photo in the
    /// prediction batch of its writer ([`prediction_batch_id`]). Whose the
    /// levers are is on the develop's own record. The photographer's own choice stays when the automatic develop
    /// writes after it: it is still their vote for that style
    /// ([`Store::style_hand_uses`]). Their choice replaces the automatic one.
    pub async fn journal_record_prediction(
        &self,
        row: &BatchJournalRow,
        smart: bool,
    ) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        // `JOURNAL_PHOTOS_SQL` matches the row to `file.path` by `asset_id`.
        let asset_id = canonical_path_text(&row.asset_id);
        let xmp_path = canonical_path_text(&row.xmp_path);
        if !smart {
            sqlx::query("DELETE FROM batch_apply_journal WHERE batch_id = $1 AND asset_id = $2")
                .bind(SMART_PREDICTION_BATCH_ID)
                .bind(&asset_id)
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query(
            "INSERT INTO batch_apply_journal (
                batch_id, asset_id, xmp_path, prior_xmp, prior_state,
                applied_state, pack_id, pack_hash, model_id, seam_version,
                confidence, ts, status
            ) VALUES ($1, $2, $3, NULL, NULL, $4, $5, $6, $7, $8, $9, $10, 'committed')
            ON CONFLICT (batch_id, asset_id) DO UPDATE SET
                xmp_path = EXCLUDED.xmp_path, applied_state = EXCLUDED.applied_state,
                pack_id = EXCLUDED.pack_id, pack_hash = EXCLUDED.pack_hash,
                model_id = EXCLUDED.model_id, seam_version = EXCLUDED.seam_version,
                confidence = EXCLUDED.confidence, ts = EXCLUDED.ts,
                status = 'committed', rolled_back_at = NULL",
        )
        .bind(prediction_batch_id(smart))
        .bind(&asset_id)
        .bind(&xmp_path)
        .bind(&row.applied_state)
        .bind(&row.pack_id)
        .bind(&row.pack_hash)
        .bind(&row.model_id)
        .bind(&row.seam_version)
        .bind(row.confidence)
        .bind(&row.ts)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Photos each style pack developed at the photographer's own choice:
    /// the committed rows not rolled back of every batch but the automatic
    /// develop's own ([`SMART_PREDICTION_BATCH_ID`]), per pack id.
    pub async fn style_hand_uses(&self) -> Result<HashMap<String, i64>> {
        let rows: Vec<(String, i64)> = sqlx::query_as(
            "SELECT pack_id, count(*) FROM batch_apply_journal
             WHERE status = 'committed' AND rolled_back_at IS NULL AND batch_id <> $1
             GROUP BY pack_id",
        )
        .bind(SMART_PREDICTION_BATCH_ID)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().collect())
    }

    /// The job `photo_path` belongs to: up to `limit` other photos of its
    /// folder or of a collection it is in, taken within [`EVENT_GAP_HOURS`]
    /// of it, nearest first: a folder or a collection can hold more jobs than
    /// one. Empty for a photo outside the catalog or with no capture date.
    pub async fn job_neighbours(&self, photo_path: &str, limit: i64) -> Result<Vec<String>> {
        let path = canonical_path_text(photo_path);
        let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
        let prefix = dir_prefix(folder);
        // The folder's files are narrowed by the byte-wise prefix range the
        // path index serves, then to the folder itself.
        Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "WITH me AS (SELECT a.id, a.capture_ts FROM file f \
                         JOIN asset a ON a.id = f.asset_id WHERE f.path = $1), \
             near AS (SELECT f.asset_id FROM file f \
                      WHERE f.path ~>=~ $2 AND f.path ~<~ $3 AND {FOLDER_SQL} = $4 \
                      UNION \
                      SELECT theirs.asset_id FROM me \
                      JOIN collection_member mine ON mine.asset_id = me.id \
                      JOIN collection_member theirs \
                        ON theirs.collection_id = mine.collection_id) \
             SELECT f.path FROM me \
             JOIN near ON near.asset_id <> me.id \
             JOIN asset a ON a.id = near.asset_id \
             JOIN file f ON f.id = a.primary_file_id AND f.kind IN {PHOTO_KINDS_SQL} \
             WHERE a.capture_ts BETWEEN me.capture_ts - interval '{EVENT_GAP_HOURS} hours' \
                                    AND me.capture_ts + interval '{EVENT_GAP_HOURS} hours' \
             ORDER BY abs(extract(epoch FROM (a.capture_ts - me.capture_ts))), f.path \
             LIMIT $5"
        )))
        .bind(&path)
        .bind(&prefix)
        .bind(prefix_upper(&prefix))
        .bind(folder)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?)
    }

    /// Finalize one row after the sidecar write.
    pub async fn journal_mark_committed(&self, batch_id: &str, asset_id: &str) -> Result<()> {
        self.journal_set_status(batch_id, asset_id, JournalStatus::Committed)
            .await
    }

    /// Resolve a pending row whose sidecar write never happened (resume found
    /// no marker in the XMP): the apply did not happen, history says so.
    pub async fn journal_mark_aborted(&self, batch_id: &str, asset_id: &str) -> Result<()> {
        self.journal_set_status(batch_id, asset_id, JournalStatus::Aborted)
            .await
    }

    async fn journal_set_status(
        &self,
        batch_id: &str,
        asset_id: &str,
        status: JournalStatus,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE batch_apply_journal SET status = $3
             WHERE batch_id = $1 AND asset_id = $2",
        )
        .bind(batch_id)
        .bind(asset_id)
        .bind(status.as_db())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Batches still holding a `pending` row outside `except_packs`: commits
    /// that stopped between their journal row and its finalize.
    pub async fn journal_pending_batch_ids(&self, except_packs: &[String]) -> Result<Vec<String>> {
        Ok(sqlx::query_scalar(
            "SELECT DISTINCT batch_id FROM batch_apply_journal
             WHERE status = 'pending' AND pack_id <> ALL($1) ORDER BY batch_id",
        )
        .bind(except_packs)
        .fetch_all(&self.pool)
        .await?)
    }

    /// Route an operation without loading potentially large sidecar snapshots.
    pub async fn journal_batch_pack_id(&self, batch_id: &str) -> Result<Option<String>> {
        let (first, last): (Option<String>, Option<String>) = sqlx::query_as(
            "SELECT MIN(pack_id), MAX(pack_id) FROM batch_apply_journal WHERE batch_id = $1",
        )
        .bind(batch_id)
        .fetch_one(&self.pool)
        .await?;
        if first != last {
            return Err(crate::CatalogError::Invalid(
                "mixed batch journal kinds".into(),
            ));
        }
        Ok(first)
    }

    /// All rows of one batch, in deterministic (asset_id) order.
    pub async fn journal_entries(&self, batch_id: &str) -> Result<Vec<BatchJournalRow>> {
        let rows: Vec<JournalDbRow> = sqlx::query_as(
            "SELECT batch_id, asset_id, xmp_path, prior_xmp, prior_state,
                    applied_state, pack_id, pack_hash, model_id, seam_version,
                    confidence, ts, status, rolled_back_at
             FROM batch_apply_journal WHERE batch_id = $1 ORDER BY asset_id",
        )
        .bind(batch_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(BatchJournalRow::from).collect())
    }

    /// Stamp one row rolled back. History is never deleted: the row stays,
    /// `rolled_back_at` says when.
    pub async fn journal_mark_rolled_back(
        &self,
        batch_id: &str,
        asset_id: &str,
        rolled_back_at: &str,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE batch_apply_journal SET rolled_back_at = $3
             WHERE batch_id = $1 AND asset_id = $2",
        )
        .bind(batch_id)
        .bind(asset_id)
        .bind(rolled_back_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}
