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

//! Near-duplicate candidates: pairs of embedded photos whose image-embedding
//! cosine is at least [`NEARDUP_MIN_COSINE`], i.e. quasi-identical copies
//! (re-exports, format twins, minor crops), never creative variants (derived
//! versions sit around p50 0.966).
//!
//! Review-only: the sweep persists candidate pairs (`near_dup_pair`, migration
//! `0016`, rebuildable), the review shows the groups, and the only action is
//! the exact-duplicate keeper merge after explicit per-group confirmation.
//! Excluded: same-fingerprint pairs (`crate::dedup`) and burst neighbours
//! (captures within [`NEARDUP_BURST_GAP_SECS`]).
//!
//! The sweep is a resumable stage queue (`ingest_status`, stage
//! `neardup:<model_id>`); pairs upsert idempotently. It runs as a Governor job,
//! never in the interactive path.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use sqlx::FromRow;
use uuid::Uuid;

use crate::dedup::DuplicateCopy;
use crate::error::Result;
use crate::store::{PHOTO_KINDS_SQL, Store};

/// Similarity floor for a near-dup candidate (cosine), calibrated for SigLIP 2
/// L/16 to keep the share of photos whose nearest neighbour clears it (measured
/// 4.2% of 4571) at the former 0.99 bar's level.
pub const NEARDUP_MIN_COSINE: f64 = 0.994;
/// pgvector `<=>` is cosine DISTANCE: candidates sit at or below this.
pub const NEARDUP_MAX_DISTANCE: f64 = 1.0 - NEARDUP_MIN_COSINE;
/// Captures closer than this are burst territory, never duplication (the
/// cull burst builder's default temporal gap).
pub const NEARDUP_BURST_GAP_SECS: f64 = 2.0;
/// kNN fan-out per source asset in the sweep.
pub const NEARDUP_KNN: i64 = 16;

/// Stage key of the sweep in `ingest_status` (model in the key, as with
/// `embedding:<model_id>`).
pub fn neardup_stage(model_id: &str) -> String {
    format!("neardup:{model_id}")
}

const STATE_DONE: &str = "done";

/// Queue coverage over the embedded photo assets.
#[derive(Debug, Clone, Copy, Default, serde::Serialize)]
pub struct NearDupProgress {
    pub done: i64,
    pub pending: i64,
    pub total: i64,
}

/// Live snapshot for the UI status bus.
#[derive(Debug, Clone, serde::Serialize)]
pub struct NearDupPassProgress {
    /// `neardup` while running, `done` on exhaustion, `paused` on pause.
    pub phase: String,
    pub done: i64,
    pub total: i64,
    pub pairs: i64,
    pub img_per_s: f64,
}

/// End-of-pass accounting.
#[derive(Debug, Clone, serde::Serialize)]
pub struct NearDupPassSummary {
    pub scanned: usize,
    pub pairs_found: usize,
    pub paused: bool,
    pub elapsed_s: f64,
}

/// One near-dup group for the review: same copy shape as exact duplicates,
/// plus the group's lowest similarity.
#[derive(Debug, Clone, serde::Serialize)]
pub struct NearDupGroup {
    pub copies: Vec<DuplicateCopy>,
    pub default_keeper_asset_id: Uuid,
    pub reclaimable_bytes: i64,
    pub cross_volume: bool,
    /// Minimum cosine similarity across the group's detected pairs.
    pub min_cosine: f64,
}

/// The review payload. Review-only: the view never batch-merges these.
#[derive(Debug, Clone, serde::Serialize)]
pub struct NearDupReport {
    pub groups: Vec<NearDupGroup>,
    pub skipped_offline_groups: i64,
    /// Groups with a copy gone from a volume that is there (see
    /// [`crate::dedup::DuplicateReport::missing_copy_groups`]).
    pub missing_copy_groups: i64,
    pub model_id: String,
}

#[derive(FromRow)]
struct PairRow {
    asset_a: Uuid,
    asset_b: Uuid,
    distance: f32,
}

/// Tuning knobs for one sweep pass.
pub struct NearDupOptions {
    pub db_batch: i64,
    /// Bounded slice for proofs (`None` = run to queue exhaustion).
    pub max_assets: Option<usize>,
}

impl Default for NearDupOptions {
    fn default() -> Self {
        Self {
            db_batch: 256,
            max_assets: None,
        }
    }
}

impl Store {
    /// Next batch of embedded photo assets not yet swept for this model.
    pub async fn next_neardup_batch(&self, model_id: &str, limit: i64) -> Result<Vec<Uuid>> {
        let rows: Vec<(Uuid,)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT e.asset_id FROM embedding e \
             JOIN asset a ON a.id = e.asset_id \
             JOIN file f ON f.id = a.primary_file_id \
             WHERE e.model_id = $1 AND f.kind IN {PHOTO_KINDS_SQL} \
               AND NOT EXISTS (\
                   SELECT 1 FROM ingest_status s \
                   WHERE s.asset_id = e.asset_id AND s.stage = $2 \
                     AND s.state = '{STATE_DONE}') \
             ORDER BY e.asset_id LIMIT $3",
        )))
        .bind(model_id)
        .bind(neardup_stage(model_id))
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(|(id,)| id).collect())
    }

    /// Sweep one asset: kNN over the HNSW index, distance cut, same-fingerprint
    /// and burst exclusions in SQL, surviving pairs upserted as
    /// `(least, greatest)`. Returns the number of pairs recorded.
    pub async fn neardup_scan_asset(&self, model_id: &str, asset_id: Uuid) -> Result<usize> {
        let mut conn = self.pool.acquire().await?;
        let Some(dims) = crate::store::source_dims(&mut conn, model_id, asset_id).await? else {
            return Ok(0);
        };
        drop(conn);
        let vector = crate::ingest::model_vector("e.", dims);
        let model = crate::ingest::model_literal(model_id);
        let neighbours: Vec<(Uuid, f64)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "WITH src AS (\
                 SELECT {vector} AS embedding, f.content_fingerprint, a.capture_ts \
                 FROM embedding e \
                 JOIN asset a ON a.id = e.asset_id \
                 JOIN file f ON f.id = a.primary_file_id \
                 WHERE e.asset_id = $1 AND e.model_id = $2), \
             knn AS (\
                 SELECT e.asset_id, \
                        ({vector} <=> (SELECT embedding FROM src)) AS distance \
                 FROM embedding e \
                 WHERE e.model_id = {model} AND e.asset_id <> $1 \
                 ORDER BY distance LIMIT $3) \
             SELECT k.asset_id, k.distance FROM knn k \
             JOIN asset na ON na.id = k.asset_id \
             JOIN file nf ON nf.id = na.primary_file_id, src \
             WHERE k.distance <= $4 \
               AND nf.kind IN {PHOTO_KINDS_SQL} \
               AND (src.content_fingerprint IS NULL \
                    OR nf.content_fingerprint IS NULL \
                    OR nf.content_fingerprint <> src.content_fingerprint) \
               AND (src.capture_ts IS NULL OR na.capture_ts IS NULL \
                    OR abs(extract(epoch FROM (na.capture_ts - src.capture_ts))) > $5)",
        )))
        .bind(asset_id)
        .bind(model_id)
        .bind(NEARDUP_KNN)
        .bind(NEARDUP_MAX_DISTANCE)
        .bind(NEARDUP_BURST_GAP_SECS)
        .fetch_all(&self.pool)
        .await?;

        let mut recorded = 0usize;
        for (neighbour, distance) in neighbours {
            let (a, b) = if asset_id < neighbour {
                (asset_id, neighbour)
            } else {
                (neighbour, asset_id)
            };
            let inserted = sqlx::query(
                "INSERT INTO near_dup_pair (asset_a, asset_b, model_id, distance) \
                 VALUES ($1, $2, $3, $4) ON CONFLICT DO NOTHING",
            )
            .bind(a)
            .bind(b)
            .bind(model_id)
            .bind(distance as f32)
            .execute(&self.pool)
            .await?;
            recorded += inserted.rows_affected() as usize;
        }
        Ok(recorded)
    }

    /// Queue coverage for one model's sweep.
    pub async fn neardup_progress(&self, model_id: &str) -> Result<NearDupProgress> {
        let (done, total): (i64, i64) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FILTER (WHERE s.state = '{STATE_DONE}'), count(*) \
             FROM embedding e \
             JOIN asset a ON a.id = e.asset_id \
             JOIN file f ON f.id = a.primary_file_id \
             LEFT JOIN ingest_status s ON s.asset_id = e.asset_id AND s.stage = $2 \
             WHERE e.model_id = $1 AND f.kind IN {PHOTO_KINDS_SQL}",
        )))
        .bind(model_id)
        .bind(neardup_stage(model_id))
        .fetch_one(&self.pool)
        .await?;
        Ok(NearDupProgress {
            done,
            pending: total - done,
            total,
        })
    }

    /// One resumable sweep pass, one asset at a time, pausable between assets.
    pub async fn run_neardup_sweep(
        &self,
        model_id: &str,
        options: &NearDupOptions,
        pause: &AtomicBool,
        mut progress: impl FnMut(NearDupPassProgress),
    ) -> Result<NearDupPassSummary> {
        let baseline = self.neardup_progress(model_id).await?;
        let started = Instant::now();
        let mut scanned = 0usize;
        let mut pairs_found = 0usize;
        let mut paused = false;

        'pass: loop {
            if pause.load(Ordering::SeqCst) {
                paused = true;
                break;
            }
            let mut limit = options.db_batch;
            if let Some(max_assets) = options.max_assets {
                let remaining = max_assets.saturating_sub(scanned);
                if remaining == 0 {
                    break;
                }
                limit = limit.min(remaining as i64);
            }
            let batch = self.next_neardup_batch(model_id, limit).await?;
            if batch.is_empty() {
                break;
            }
            for asset_id in batch {
                if pause.load(Ordering::SeqCst) {
                    paused = true;
                    break 'pass;
                }
                pairs_found += self.neardup_scan_asset(model_id, asset_id).await?;
                self.mark_ingest_state(asset_id, &neardup_stage(model_id), STATE_DONE)
                    .await?;
                scanned += 1;
                if scanned.is_multiple_of(32) {
                    progress(snapshot(
                        "neardup",
                        &baseline,
                        scanned,
                        pairs_found,
                        started.elapsed().as_secs_f64(),
                    ));
                }
            }
        }

        let elapsed_s = started.elapsed().as_secs_f64();
        progress(snapshot(
            if paused { "paused" } else { "done" },
            &baseline,
            scanned,
            pairs_found,
            elapsed_s,
        ));
        Ok(NearDupPassSummary {
            scanned,
            pairs_found,
            paused,
            elapsed_s,
        })
    }

    /// Review groups from the persisted pairs: connected components over the
    /// pair graph, live copies only (a group touching an offline path is
    /// hidden and counted, as in `crate::dedup`), oldest asset = default keeper.
    pub async fn neardup_groups(&self, model_id: &str) -> Result<NearDupReport> {
        let pairs: Vec<PairRow> = sqlx::query_as(
            "SELECT asset_a, asset_b, distance FROM near_dup_pair WHERE model_id = $1",
        )
        .bind(model_id)
        .fetch_all(&self.pool)
        .await?;

        let mut parent: BTreeMap<Uuid, Uuid> = BTreeMap::new();
        fn find(parent: &mut BTreeMap<Uuid, Uuid>, id: Uuid) -> Uuid {
            let up = *parent.entry(id).or_insert(id);
            if up == id {
                return id;
            }
            let root = find(parent, up);
            parent.insert(id, root);
            root
        }
        for pair in &pairs {
            let ra = find(&mut parent, pair.asset_a);
            let rb = find(&mut parent, pair.asset_b);
            if ra != rb {
                parent.insert(ra.max(rb), ra.min(rb));
            }
        }
        let mut members: BTreeMap<Uuid, BTreeSet<Uuid>> = BTreeMap::new();
        let ids: Vec<Uuid> = parent.keys().copied().collect();
        for id in ids {
            let root = find(&mut parent, id);
            members.entry(root).or_default().insert(id);
        }
        let mut worst: BTreeMap<Uuid, f64> = BTreeMap::new();
        for pair in &pairs {
            let root = find(&mut parent, pair.asset_a);
            let entry = worst.entry(root).or_insert(0.0);
            *entry = entry.max(pair.distance as f64);
        }

        let all_assets: Vec<Uuid> = members.values().flatten().copied().collect();
        let mut copies_by_asset: BTreeMap<Uuid, Vec<DuplicateCopy>> = BTreeMap::new();
        for chunk in all_assets.chunks(500) {
            let rows: Vec<DuplicateCopy> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
                "SELECT f.asset_id, f.id AS file_id, f.path, f.bytes, a.capture_ts, \
                        {} \
                 FROM file f JOIN asset a ON a.id = f.asset_id AND f.id = a.primary_file_id \
                 WHERE f.kind IN {PHOTO_KINDS_SQL} AND f.asset_id = ANY($1)",
                crate::dedup::WORK_SIGNALS_SQL,
            )))
            .bind(chunk)
            .fetch_all(&self.pool)
            .await?;
            for copy in rows {
                copies_by_asset.entry(copy.asset_id).or_default().push(copy);
            }
        }

        let mut report = NearDupReport {
            groups: Vec::new(),
            skipped_offline_groups: 0,
            missing_copy_groups: 0,
            model_id: model_id.to_string(),
        };
        let components: Vec<_> = members
            .into_iter()
            .map(|(root, assets)| {
                let copies: Vec<DuplicateCopy> = assets
                    .iter()
                    .filter_map(|id| copies_by_asset.get(id))
                    .flatten()
                    .cloned()
                    .collect();
                (root, assets, copies)
            })
            .filter(|(_, _, copies)| copies.len() >= 2)
            .collect();
        let liveness = crate::dedup::groups_liveness(
            components
                .iter()
                .map(|(_, _, copies)| copies.iter().map(|copy| copy.path.clone()).collect())
                .collect(),
        )
        .await?;
        for ((root, assets, copies), liveness) in components.into_iter().zip(liveness) {
            match liveness {
                crate::dedup::GroupLiveness::Live => {}
                crate::dedup::GroupLiveness::Unavailable => {
                    report.skipped_offline_groups += 1;
                    continue;
                }
                crate::dedup::GroupLiveness::MissingCopy => {
                    report.missing_copy_groups += 1;
                    continue;
                }
            }
            let default_keeper = *assets.first().expect("non-empty component");
            let reclaimable = copies
                .iter()
                .filter(|copy| copy.asset_id != default_keeper)
                .map(|copy| copy.bytes.unwrap_or(0))
                .sum();
            report.groups.push(NearDupGroup {
                cross_volume: crate::dedup::spans_volumes(&copies),
                min_cosine: 1.0 - worst.get(&root).copied().unwrap_or(0.0),
                copies,
                default_keeper_asset_id: default_keeper,
                reclaimable_bytes: reclaimable,
            });
        }
        Ok(report)
    }

    /// Detected near-dup partners of one asset (either pair side) — the
    /// server-side validation set for the explicit per-group merge.
    pub async fn neardup_partners(&self, model_id: &str, asset_id: Uuid) -> Result<Vec<Uuid>> {
        let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(
            "SELECT asset_a, asset_b FROM near_dup_pair \
             WHERE model_id = $1 AND (asset_a = $2 OR asset_b = $2)",
        )
        .bind(model_id)
        .bind(asset_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(a, b)| if a == asset_id { b } else { a })
            .collect())
    }
}

fn snapshot(
    phase: &str,
    baseline: &NearDupProgress,
    scanned: usize,
    pairs: usize,
    elapsed_s: f64,
) -> NearDupPassProgress {
    NearDupPassProgress {
        phase: phase.to_string(),
        done: baseline.done + scanned as i64,
        total: baseline.total,
        pairs: pairs as i64,
        img_per_s: scanned as f64 / elapsed_s.max(0.001),
    }
}
