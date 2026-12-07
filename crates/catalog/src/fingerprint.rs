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

//! Content-fingerprint backfill queue: fills `file.content_fingerprint` for
//! rows registered without one (the scan and the lrcat import leave it NULL).
//!
//! Same resumable pattern as the embedding queue (`ingest.rs`). The terminal
//! "done" is the fingerprint value itself (NULL = pending); only failures get an
//! `ingest_status` row (stage [`FINGERPRINT_STAGE`], `failed:<reason>`), so an
//! unreadable file leaves the queue; deleting its status rows re-queues it.
//!
//! Order: the volumes in turn, in each the latest import first. The pass hashes
//! one file at a time so the UI keeps priority. The hash function is injected
//! (`redlnx-core` owns `content_identity`; this crate stays hasher-free).

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use sqlx::FromRow;
use uuid::Uuid;

use crate::error::Result;
use crate::store::{PHOTO_KINDS_SQL, Store};

/// Stage key of the backfill in `ingest_status` (failure rows only). The
/// algorithm is in the key, so a new algorithm is a new stage, as with
/// `embedding:<model_id>`.
pub const FINGERPRINT_STAGE: &str = "fingerprint:blake3";

const FAILED_PREFIX: &str = "failed:";

/// One unit of backfill work: the asset's primary photo file on disk.
#[derive(Debug, Clone, FromRow, serde::Serialize)]
pub struct FingerprintWork {
    pub asset_id: Uuid,
    pub file_id: Uuid,
    pub path: String,
    /// Set on the signature queue: the file has its fingerprint, only its end
    /// signature is read, against the stat the row recorded.
    #[sqlx(default)]
    #[serde(skip)]
    pub fingerprinted: bool,
    #[sqlx(default)]
    #[serde(skip)]
    pub bytes: Option<i64>,
    #[sqlx(default)]
    #[serde(skip)]
    pub mtime: Option<chrono::DateTime<chrono::Utc>>,
}

/// A catalog file with the stat its row recorded.
#[derive(Debug, Clone, FromRow)]
pub struct FileRecord {
    pub file_id: Uuid,
    pub asset_id: Uuid,
    pub path: String,
    pub bytes: Option<i64>,
    pub mtime: Option<chrono::DateTime<chrono::Utc>>,
}

impl FileRecord {
    /// Whether the file on disk moved away from the stat the row recorded.
    pub fn drifted(&self, now: (Option<i64>, Option<chrono::DateTime<chrono::Utc>>)) -> bool {
        crate::ingress::stat_drifted((self.bytes, self.mtime), now)
    }
}

/// Queue coverage over the photo library (primary files).
#[derive(Debug, Clone, Copy, Default, serde::Serialize)]
pub struct FingerprintProgress {
    pub done: i64,
    pub failed: i64,
    pub pending: i64,
    pub total: i64,
}

/// Live snapshot for the UI status bus, emitted at least once per batch.
#[derive(Debug, Clone, serde::Serialize)]
pub struct FingerprintPassProgress {
    /// `fingerprint` while running, `done` on completion, `paused` when the
    /// pause flag stopped the pass.
    pub phase: String,
    pub done: i64,
    pub total: i64,
    pub failed: i64,
    pub img_per_s: f64,
    pub eta_s: f64,
}

/// End-of-pass accounting (the proof numbers).
#[derive(Debug, Clone, serde::Serialize)]
pub struct FingerprintPassSummary {
    pub processed: usize,
    pub hashed: usize,
    pub failed: usize,
    pub paused: bool,
    pub elapsed_s: f64,
    pub img_per_s: f64,
    /// Collection files re-emitted at end of job because members gained
    /// identity (batched, never per row).
    pub collections_reemitted: usize,
    pub variant_carrier_events: usize,
    pub variant_carrier_deferred: usize,
}

/// Tuning knobs for one pass.
pub struct FingerprintOptions {
    /// Queue enumeration size per round trip.
    pub db_batch: i64,
    /// Bounded slice for proofs/smokes (`None` = run to queue exhaustion).
    pub max_assets: Option<usize>,
}

impl Default for FingerprintOptions {
    fn default() -> Self {
        Self {
            db_batch: 1000,
            max_assets: None,
        }
    }
}

impl Store {
    /// Next batch of photo assets whose primary file has no fingerprint and
    /// no terminal failure, the volumes taken in turn: within one the latest
    /// import first, read off the index.
    pub async fn next_fingerprint_batch(&self, limit: i64) -> Result<Vec<FingerprintWork>> {
        let batch =
            sqlx::query_as::<_, FingerprintWork>(sqlx::AssertSqlSafe(crate::ingest::volume_pages(
                "a.id AS asset_id, f.id AS file_id, f.path",
                "",
                &format!(
                    "f.content_fingerprint IS NULL \
                     AND NOT EXISTS (\
                         SELECT 1 FROM ingest_status s \
                         WHERE s.asset_id = a.id AND s.stage = '{FINGERPRINT_STAGE}' \
                           AND s.state LIKE '{FAILED_PREFIX}%')"
                ),
                "f.asset_id DESC",
                "$1",
            )))
            .bind(limit)
            .fetch_all(&self.pool)
            .await?;
        Ok(batch)
    }

    /// Photo files still waiting for the backfill whose size is one of
    /// `sizes`: the rows an incoming photo could duplicate unseen by the
    /// duplicate check.
    pub async fn unfingerprinted_files_of_sizes(
        &self,
        sizes: &[i64],
    ) -> Result<Vec<FingerprintWork>> {
        let work = sqlx::query_as::<_, FingerprintWork>(sqlx::AssertSqlSafe(format!(
            "SELECT f.asset_id, f.id AS file_id, f.path FROM file f \
             WHERE f.kind IN {PHOTO_KINDS_SQL} \
               AND f.content_fingerprint IS NULL \
               AND f.bytes = ANY($1)",
        )))
        .bind(sizes)
        .fetch_all(&self.pool)
        .await?;
        Ok(work)
    }

    /// Next batch of photo files that hold a fingerprint but no end signature,
    /// the volumes taken in turn as in the fingerprint queue, which goes first.
    pub async fn next_signature_batch(&self, limit: i64) -> Result<Vec<FingerprintWork>> {
        let batch =
            sqlx::query_as::<_, FingerprintWork>(sqlx::AssertSqlSafe(crate::ingest::volume_pages(
                "a.id AS asset_id, f.id AS file_id, f.path, true AS fingerprinted, f.bytes, f.mtime",
                "",
                &format!(
                    "f.content_fingerprint IS NOT NULL AND f.ends_signature IS NULL \
                     AND NOT EXISTS (\
                         SELECT 1 FROM ingest_status s \
                         WHERE s.asset_id = a.id AND s.stage = '{FINGERPRINT_STAGE}' \
                           AND s.state LIKE '{FAILED_PREFIX}%')"
                ),
                "f.asset_id DESC",
                "$1",
            )))
            .bind(limit)
            .fetch_all(&self.pool)
            .await?;
        Ok(batch)
    }

    /// Photo files of these sizes still without an end signature: the ones an
    /// incoming photo of the same size could repeat unseen.
    pub async fn unsigned_files_of_sizes(&self, sizes: &[i64]) -> Result<Vec<FileRecord>> {
        let files = sqlx::query_as::<_, FileRecord>(sqlx::AssertSqlSafe(format!(
            "SELECT f.id AS file_id, f.asset_id, f.path, f.bytes, f.mtime FROM file f \
             WHERE f.kind IN {PHOTO_KINDS_SQL} \
               AND f.ends_signature IS NULL \
               AND f.bytes = ANY($1)",
        )))
        .bind(sizes)
        .fetch_all(&self.pool)
        .await?;
        Ok(files)
    }

    /// Store an end signature read while the file showed `stat`; a row that
    /// recorded no stat takes this one. A row that recorded another stat
    /// meanwhile keeps none.
    pub async fn set_file_ends_signature(
        &self,
        file_id: Uuid,
        signature: &[u8],
        stat: (Option<i64>, Option<chrono::DateTime<chrono::Utc>>),
    ) -> Result<()> {
        sqlx::query(
            "UPDATE file SET ends_signature = $2, bytes = COALESCE(bytes, $3), \
                             mtime = COALESCE(mtime, $4) \
             WHERE id = $1 AND (bytes IS NULL OR bytes = $3) AND (mtime IS NULL OR mtime = $4)",
        )
        .bind(file_id)
        .bind(signature)
        .bind(stat.0)
        .bind(stat.1)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// A file that changed under its row (RT-1): the digest is cleared for the
    /// backfill and the row takes the new stat, which also voids its end
    /// signature (`file_ends_signature_void`).
    pub async fn requeue_drifted_file(
        &self,
        file_id: Uuid,
        stat: (Option<i64>, Option<chrono::DateTime<chrono::Utc>>),
    ) -> Result<()> {
        sqlx::query(
            "UPDATE file SET content_fingerprint = NULL, bytes = $2, mtime = $3 WHERE id = $1",
        )
        .bind(file_id)
        .bind(stat.0)
        .bind(stat.1)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// The catalog files carrying each signature, oldest asset first.
    pub async fn files_with_ends_signatures(
        &self,
        signatures: &[Vec<u8>],
    ) -> Result<std::collections::HashMap<Vec<u8>, Vec<FileRecord>>> {
        type Row = (
            Vec<u8>,
            Uuid,
            Uuid,
            String,
            Option<i64>,
            Option<chrono::DateTime<chrono::Utc>>,
        );
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT ends_signature, id, asset_id, path, bytes, mtime FROM file \
             WHERE ends_signature = ANY($1) ORDER BY ends_signature, asset_id",
        )
        .bind(signatures)
        .fetch_all(&self.pool)
        .await?;
        let mut files: std::collections::HashMap<Vec<u8>, Vec<FileRecord>> =
            std::collections::HashMap::new();
        for (signature, file_id, asset_id, path, bytes, mtime) in rows {
            files.entry(signature).or_default().push(FileRecord {
                file_id,
                asset_id,
                path,
                bytes,
                mtime,
            });
        }
        Ok(files)
    }

    /// Persist one computed fingerprint (the queue's terminal "done") with the
    /// file's size + mtime captured at hash time, which the scan's stat check
    /// (`ingress::refresh_stat_or_requeue`) compares against.
    pub async fn set_file_fingerprint(
        &self,
        file_id: Uuid,
        digest: &[u8],
        stat: (Option<i64>, Option<chrono::DateTime<chrono::Utc>>),
    ) -> Result<()> {
        sqlx::query(
            "UPDATE file SET content_fingerprint = $2, bytes = COALESCE($3, bytes), \
             mtime = COALESCE($4, mtime) WHERE id = $1",
        )
        .bind(file_id)
        .bind(digest)
        .bind(stat.0)
        .bind(stat.1)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Mark one asset's fingerprint as failed with a short reason token
    /// (`missing`, `read`). Through `crate::retry`: transient reasons park in
    /// `retry:*` (re-elected up to the cap), permanent ones go terminal.
    pub async fn mark_fingerprint_failed(&self, asset_id: Uuid, reason: &str) -> Result<()> {
        self.mark_stage_failure(asset_id, FINGERPRINT_STAGE, reason)
            .await?;
        Ok(())
    }

    /// Queue coverage over the photo library.
    pub async fn fingerprint_progress(&self) -> Result<FingerprintProgress> {
        let (done, failed, total): (i64, i64, i64) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FILTER (WHERE f.content_fingerprint IS NOT NULL \
                                       AND f.ends_signature IS NOT NULL), \
                    count(*) FILTER (WHERE (f.content_fingerprint IS NULL \
                                            OR f.ends_signature IS NULL) \
                                       AND s.state LIKE '{FAILED_PREFIX}%'), \
                    count(*) \
             FROM asset a JOIN file f ON f.id = a.primary_file_id \
             LEFT JOIN ingest_status s ON s.asset_id = a.id \
                 AND s.stage = '{FINGERPRINT_STAGE}' \
             WHERE f.kind IN {PHOTO_KINDS_SQL}",
        )))
        .fetch_one(&self.pool)
        .await?;
        Ok(FingerprintProgress {
            done,
            failed,
            pending: total - done - failed,
            total,
        })
    }

    /// End-of-job hook: rewrite the canonical collection files whose members
    /// are among `updated_assets` (they just gained identity). Returns the
    /// number of collections re-emitted.
    pub async fn reemit_collections_for_assets(
        &self,
        dir: &std::path::Path,
        updated_assets: &[Uuid],
    ) -> Result<usize> {
        if updated_assets.is_empty() {
            return Ok(0);
        }
        let mut count = 0usize;
        for collection_id in self.collections_containing_assets(updated_assets).await? {
            self.emit_collection_file(dir, collection_id).await?;
            count += 1;
        }
        Ok(count)
    }

    /// Distinct collections holding any of `asset_ids` (chunked; feeds the
    /// end-of-job re-emit hook).
    pub async fn collections_containing_assets(&self, asset_ids: &[Uuid]) -> Result<Vec<Uuid>> {
        let mut out = std::collections::BTreeSet::new();
        for chunk in asset_ids.chunks(500) {
            let rows: Vec<(Uuid,)> = sqlx::query_as(
                "SELECT DISTINCT collection_id FROM collection_member WHERE asset_id = ANY($1)",
            )
            .bind(chunk)
            .fetch_all(&self.pool)
            .await?;
            out.extend(rows.into_iter().map(|(id,)| id));
        }
        Ok(out.into_iter().collect())
    }

    /// Run one resumable backfill pass over the queue. `hash` is the injected
    /// content hash (`redlnx_core::content_identity::fingerprint_file`);
    /// `pause` stops the pass between files (everything already hashed is in
    /// the DB); `progress` fires throttled (~4/s). At end of job the collection
    /// files whose members gained identity are re-emitted when write-through is
    /// configured.
    pub async fn run_fingerprint_backfill(
        &self,
        hash: impl Fn(&Path) -> std::io::Result<Vec<u8>>,
        options: &FingerprintOptions,
        pause: &AtomicBool,
        mut progress: impl FnMut(FingerprintPassProgress),
    ) -> Result<FingerprintPassSummary> {
        let baseline = self.fingerprint_progress().await?;
        let started = Instant::now();
        let mut hashed = 0usize;
        let mut failed = 0usize;
        let mut paused = false;
        let mut updated_assets: Vec<Uuid> = Vec::new();
        let mut last_emit = Instant::now() - Duration::from_secs(1);

        'pass: loop {
            if pause.load(Ordering::SeqCst) {
                paused = true;
                break;
            }
            let mut limit = options.db_batch;
            if let Some(max_assets) = options.max_assets {
                let remaining = max_assets.saturating_sub(hashed + failed);
                if remaining == 0 {
                    break;
                }
                limit = limit.min(remaining as i64);
            }
            let batch = self.next_fingerprint_batch(limit).await?;
            if batch.is_empty() {
                break;
            }
            for work in &batch {
                if pause.load(Ordering::SeqCst) {
                    paused = true;
                    break 'pass;
                }
                let path = Path::new(&work.path);
                if !path.exists() {
                    self.mark_fingerprint_failed(work.asset_id, "missing")
                        .await?;
                    failed += 1;
                } else {
                    // Stat before the hash: a file that mutates while hashed
                    // then fails the next scan's stat check and is re-hashed.
                    let stat = crate::ingress::file_stat(path);
                    match hash(path) {
                        Ok(digest) => {
                            self.set_file_fingerprint(work.file_id, &digest, stat)
                                .await?;
                            updated_assets.push(work.asset_id);
                            hashed += 1;
                        }
                        Err(_) => {
                            self.mark_fingerprint_failed(work.asset_id, "read").await?;
                            failed += 1;
                        }
                    }
                }
                if last_emit.elapsed() >= Duration::from_millis(250) {
                    last_emit = Instant::now();
                    progress(snapshot(
                        "fingerprint",
                        &baseline,
                        hashed,
                        failed,
                        started.elapsed(),
                    ));
                }
            }
        }

        // Canonical collection files pick up the new member identities.
        let mut collections_reemitted = 0usize;
        if let Some(dir) = self.collections_dir.clone() {
            collections_reemitted = self
                .reemit_collections_for_assets(&dir, &updated_assets)
                .await?;
        }
        let (variant_carrier_events, variant_carrier_deferred) = self
            .reemit_photo_variants_for_assets(&updated_assets)
            .await?;

        let elapsed = started.elapsed();
        progress(snapshot(
            if paused { "paused" } else { "done" },
            &baseline,
            hashed,
            failed,
            elapsed,
        ));
        let processed = hashed + failed;
        Ok(FingerprintPassSummary {
            processed,
            hashed,
            failed,
            paused,
            elapsed_s: elapsed.as_secs_f64(),
            img_per_s: processed as f64 / elapsed.as_secs_f64().max(0.001),
            collections_reemitted,
            variant_carrier_events,
            variant_carrier_deferred,
        })
    }
}

fn snapshot(
    phase: &str,
    baseline: &FingerprintProgress,
    hashed: usize,
    failed: usize,
    elapsed: Duration,
) -> FingerprintPassProgress {
    let done = baseline.done + hashed as i64;
    let failed_total = baseline.failed + failed as i64;
    let pending = (baseline.total - done - failed_total).max(0);
    let img_per_s = (hashed + failed) as f64 / elapsed.as_secs_f64().max(0.001);
    FingerprintPassProgress {
        phase: phase.to_string(),
        done,
        total: baseline.total,
        failed: failed_total,
        img_per_s,
        eta_s: if img_per_s > 0.0 {
            pending as f64 / img_per_s
        } else {
            0.0
        },
    }
}
