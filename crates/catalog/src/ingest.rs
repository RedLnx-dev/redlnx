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

//! Embedding-stage ingest queue over the frozen `ingest_status` table.
//!
//! Idempotent and resumable: enumeration selects photo assets with no terminal
//! row for the stage, and each processed asset is marked `done` or
//! `failed:<reason>`. A crash between fetch and mark re-enumerates the same
//! assets; upserts make re-processing harmless.
//!
//! The stage key is `embedding:<model_id>`: a model upgrade is a new stage, and
//! the old model's rows serve search until the new pass completes.

use std::time::Instant;

use sqlx::FromRow;
use uuid::Uuid;

use crate::error::Result;
use crate::store::{PHOTO_KINDS_SQL, Store};

/// Stage key for the embedding stage of one model.
pub fn embedding_stage(model_id: &str) -> String {
    format!("embedding:{model_id}")
}

const STATE_DONE: &str = "done";
const FAILED_PREFIX: &str = "failed:";

/// One unit of embedding work: the asset plus its primary file on disk.
#[derive(Debug, Clone, FromRow, serde::Serialize)]
pub struct EmbeddingWork {
    pub asset_id: Uuid,
    pub path: String,
    pub kind: String,
    /// Frame size the catalog read at import: sizes the decode admission
    /// without parsing the RAW again.
    pub width: Option<i32>,
    pub height: Option<i32>,
}

/// One persisted terminal failure reason and its frequency.
#[derive(Debug, Clone, PartialEq, Eq, FromRow, serde::Serialize, serde::Deserialize)]
pub struct FailureReasonCount {
    pub reason: String,
    pub count: i64,
}

/// Stage coverage counters for one model.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct EmbeddingProgress {
    pub done: i64,
    pub failed: i64,
    pub pending: i64,
    pub total: i64,
    #[serde(default)]
    pub failure_reasons: Vec<FailureReasonCount>,
}

/// Name of a model's HNSW index ([`Store::ensure_hnsw_index_until`]). Models of
/// different widths share `embedding`, so each one has a partial index over its
/// own rows; the name is a stable hash of the model id.
pub fn hnsw_index_name(model_id: &str) -> String {
    let hash = model_id
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
    format!("embedding_hnsw_{hash:016x}")
}

/// A partial HNSW index on one model's rows: the table, the index's name,
/// the indexed expression and its operator class.
struct HnswTarget<'a> {
    table: &'static str,
    index: String,
    column: String,
    ops: &'static str,
    model_id: &'a str,
    dims: usize,
}

/// A model's face vectors as their partial HNSW index sees them, cast to the
/// model's width: a query reaches the index only through the same cast.
pub(crate) fn face_vector(alias: &str, dims: usize) -> String {
    format!("({alias}embedding::halfvec({dims}))")
}

/// A model's vectors as its partial HNSW index sees them, `embedding` cast to
/// the model's width: a query reaches the index only through the same cast.
pub(crate) fn model_vector(alias: &str, dims: usize) -> String {
    format!("({alias}embedding::vector({dims}))")
}

/// The model filter as a SQL literal: the planner can prove a partial index's
/// `model_id = '…'` predicate from a literal, never from a bound parameter
/// under a generic plan.
pub(crate) fn model_literal(model_id: &str) -> String {
    format!("'{}'", model_id.replace('\'', "''"))
}

/// The volume photo `f` sits on, read off its path: a drive letter, a network
/// share or a mount under the usual roots, in lower case with forward slashes;
/// anything else is the system disk. The index `file_volume_asset_idx` holds
/// this expression: the two are spelled alike.
pub(crate) const VOLUME_SQL: &str = r"coalesce(substring(replace(lower(f.path), '\', '/') from '^(//[^/]+/[^/]+/|[a-z]:/|/volumes/[^/]+/|/media/[^/]+/[^/]+/|/run/media/[^/]+/[^/]+/|/mnt/[^/]+/)'), '/')";

/// A page of a queue whose work reads the photos from their disks: the
/// volumes taken in turn, `order` within each, so a page spans every disk
/// that still holds work and a pass reads them at once instead of one after
/// the other at the pace of the slowest. Each volume gives its first `limit`
/// photos off the index, so a page costs what it returns, not what waits.
///
/// `columns` of photo `a` and its primary file `f`, `joins` after them,
/// `filter` the photos that wait; `f.asset_id` as `order` reads the index in
/// place. The rows carry their `turn` in the volume.
pub(crate) fn volume_pages(
    columns: &str,
    joins: &str,
    filter: &str,
    order: &str,
    limit: &str,
) -> String {
    format!(
        "WITH RECURSIVE volume(root) AS ( \
             (SELECT {VOLUME_SQL} AS root FROM file f ORDER BY 1 LIMIT 1) \
             UNION ALL \
             SELECT (SELECT {VOLUME_SQL} FROM file f WHERE {VOLUME_SQL} > volume.root \
                     ORDER BY 1 LIMIT 1) \
             FROM volume WHERE volume.root IS NOT NULL) \
         SELECT page.* FROM volume CROSS JOIN LATERAL ( \
             SELECT head.*, row_number() OVER () AS turn \
             FROM (SELECT {columns} \
                   FROM file f JOIN asset a ON a.primary_file_id = f.id {joins} \
                   WHERE {VOLUME_SQL} = volume.root AND f.kind IN {PHOTO_KINDS_SQL} \
                     AND {filter} \
                   ORDER BY {order} LIMIT {limit}) head) page \
         WHERE volume.root IS NOT NULL \
         ORDER BY page.turn, volume.root LIMIT {limit}"
    )
}

impl Store {
    /// Next batch of photo assets with no terminal (`done`/`failed:*`) row for
    /// this model's embedding stage, the volumes taken in turn. Callers loop
    /// until the batch comes back empty.
    pub async fn next_embedding_batch(
        &self,
        model_id: &str,
        limit: i64,
    ) -> Result<Vec<EmbeddingWork>> {
        let batch = sqlx::query_as::<_, EmbeddingWork>(sqlx::AssertSqlSafe(volume_pages(
            "a.id AS asset_id, f.path, f.kind, m.width, m.height",
            "LEFT JOIN metadata m ON m.asset_id = a.id",
            &format!(
                "NOT EXISTS (\
                     SELECT 1 FROM ingest_status s \
                     WHERE s.asset_id = a.id AND s.stage = $1 \
                       AND (s.state = '{STATE_DONE}' OR s.state LIKE '{FAILED_PREFIX}%'))"
            ),
            "f.asset_id",
            "$2",
        )))
        .bind(embedding_stage(model_id))
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        Ok(batch)
    }

    /// Mark one asset's embedding as failed with a short reason token
    /// (`missing`, `decode`, `embed`). Through `crate::retry`: transient reasons
    /// park in `retry:*` (re-elected up to the cap), permanent ones go terminal.
    pub async fn mark_embedding_failed(
        &self,
        asset_id: Uuid,
        model_id: &str,
        reason: &str,
    ) -> Result<()> {
        self.mark_stage_failure(asset_id, &embedding_stage(model_id), reason)
            .await?;
        Ok(())
    }

    /// Upsert one `ingest_status` row (shared by every stage queue: embedding,
    /// fingerprint backfill). Re-marking after a resumed batch is a no-op
    /// state-wise, only `updated_ts` moves.
    pub(crate) async fn mark_ingest_state(
        &self,
        asset_id: Uuid,
        stage: &str,
        state: &str,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO ingest_status (asset_id, stage, state) VALUES ($1, $2, $3) \
             ON CONFLICT (asset_id, stage) \
             DO UPDATE SET state = EXCLUDED.state, updated_ts = now()",
        )
        .bind(asset_id)
        .bind(stage)
        .bind(state)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub(crate) async fn stage_failure_reasons(
        &self,
        stage: &str,
        paths: Option<&[String]>,
    ) -> Result<Vec<FailureReasonCount>> {
        let paths = paths.map(<[String]>::to_vec);
        let reasons = sqlx::query_as::<_, FailureReasonCount>(sqlx::AssertSqlSafe(format!(
            "SELECT substring(s.state FROM 8) AS reason, count(*) AS count \
             FROM ingest_status s \
             JOIN asset a ON a.id = s.asset_id \
             JOIN file f ON f.id = a.primary_file_id \
             WHERE s.stage = $1 \
               AND s.state LIKE '{FAILED_PREFIX}%' \
               AND f.kind IN {PHOTO_KINDS_SQL} \
               AND ($2::text[] IS NULL OR f.path = ANY($2)) \
             GROUP BY substring(s.state FROM 8) \
             ORDER BY count(*) DESC, substring(s.state FROM 8) \
             LIMIT 3",
        )))
        .bind(stage)
        .bind(paths)
        .fetch_all(&self.pool)
        .await?;
        Ok(reasons)
    }

    /// Stage coverage for one model over the photo library.
    pub async fn embedding_progress(&self, model_id: &str) -> Result<EmbeddingProgress> {
        let stage = embedding_stage(model_id);
        let (done, failed, total): (i64, i64, i64) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FILTER (WHERE s.state = '{STATE_DONE}'), \
                        count(*) FILTER (WHERE s.state LIKE '{FAILED_PREFIX}%'), \
                        count(*) \
                 FROM asset a JOIN file f ON f.id = a.primary_file_id \
                 LEFT JOIN ingest_status s ON s.asset_id = a.id AND s.stage = $1 \
                 WHERE f.kind IN {PHOTO_KINDS_SQL}",
        )))
        .bind(&stage)
        .fetch_one(&self.pool)
        .await?;
        let failure_reasons = self.stage_failure_reasons(&stage, None).await?;
        Ok(EmbeddingProgress {
            done,
            failed,
            pending: total - done - failed,
            total,
            failure_reasons,
        })
    }

    /// Apply one GPU batch in a single transaction: every embedding upsert and
    /// its terminal `done` land together or not at all, so a DB failure leaves
    /// the batch re-enumerable. The caller must have validated that
    /// `items.len()` matches the model output it zipped.
    pub async fn apply_embedding_batch(
        &self,
        model_id: &str,
        items: &[(Uuid, &[f32])],
    ) -> Result<()> {
        let stage = embedding_stage(model_id);
        let mut tx = self.pool.begin().await?;
        for (asset_id, embedding) in items {
            sqlx::query(
                "INSERT INTO embedding (asset_id, model_id, embedding) VALUES ($1, $2, $3::vector) \
                 ON CONFLICT (asset_id, model_id) DO UPDATE SET embedding = EXCLUDED.embedding",
            )
            .bind(asset_id)
            .bind(model_id)
            .bind(crate::store::vector_literal(embedding))
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "INSERT INTO ingest_status (asset_id, stage, state) VALUES ($1, $2, $3) \
                 ON CONFLICT (asset_id, stage) \
                 DO UPDATE SET state = EXCLUDED.state, updated_ts = now()",
            )
            .bind(asset_id)
            .bind(&stage)
            .bind(STATE_DONE)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Create the cosine HNSW index if absent and ANALYZE the table behind it. Idempotent;
    /// returns the elapsed seconds (~0 when the index already exists).
    ///
    /// The ANALYZE makes the index reachable: after a bulk pass `embedding` has
    /// no statistics, the planner guesses 100 rows for `model_id = $1` and
    /// picks `Seq Scan + Sort`. Measured on 20 000 embeddings: 123 ms p50
    /// without it, 10 ms with it. See [`Store::refresh_asset_estimate`].
    ///
    /// The index covers `model_id`'s rows, cast to its `dims`. `stop` can
    /// abandon it while the index is being built or waits for another builder:
    /// the build statement is cancelled server-side, leaving at most an INVALID
    /// index that the next call drops before it starts over. `None` = stopped.
    ///
    /// The build is CONCURRENTLY: a plain build holds a ShareLock on
    /// `embedding`, which every `DELETE FROM asset` cascades into.
    pub async fn ensure_hnsw_index_until(
        &self,
        model_id: &str,
        dims: usize,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<Option<f64>> {
        self.ensure_partial_hnsw_until(
            HnswTarget {
                table: "embedding",
                index: hnsw_index_name(model_id),
                column: model_vector("", dims),
                ops: "vector_cosine_ops",
                model_id,
                dims,
            },
            stop,
            &|_, _| {},
        )
        .await
    }

    /// The face vectors of `model_id`, like [`Store::ensure_hnsw_index_until`]
    /// for the photo vectors: a partial HNSW index on the model's rows cast to
    /// their width, which the people's likeness queries go through. `None`
    /// when `stop` ended it, or with no vector of the model yet. `progress`
    /// hears the build's blocks read of the table's.
    pub async fn ensure_face_hnsw_index_until(
        &self,
        model_id: &str,
        stop: &(dyn Fn() -> bool + Sync),
        progress: &(dyn Fn(i64, i64) + Sync),
    ) -> Result<Option<f64>> {
        let Some(dims) = self.face_vector_dims(model_id).await? else {
            return Ok(None);
        };
        let index = format!("face_{}", hnsw_index_name(model_id));
        // Built already: new vectors enter it as they are written, and the
        // table's statistics need no gathering at the end of every pass.
        let (built,): (bool,) = sqlx::query_as(
            "SELECT EXISTS (SELECT 1 FROM pg_index i JOIN pg_class c ON c.oid = i.indexrelid \
             WHERE c.relname = $1 AND c.relnamespace = current_schema()::regnamespace \
               AND i.indisvalid AND i.indisready)",
        )
        .bind(&index)
        .fetch_one(&self.pool)
        .await?;
        if built {
            return Ok(None);
        }
        self.ensure_partial_hnsw_until(
            HnswTarget {
                table: "face_embedding",
                index,
                column: face_vector("", dims),
                ops: "halfvec_cosine_ops",
                model_id,
                dims,
            },
            stop,
            progress,
        )
        .await
    }

    /// The width of `model_id`'s face vectors; `None` before the first one.
    pub async fn face_vector_dims(&self, model_id: &str) -> Result<Option<usize>> {
        let row: Option<(i32,)> = sqlx::query_as(
            "SELECT vector_dims(embedding) FROM face_embedding WHERE model_id = $1 LIMIT 1",
        )
        .bind(model_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.and_then(|(dims,)| usize::try_from(dims).ok()))
    }

    async fn ensure_partial_hnsw_until(
        &self,
        target: HnswTarget<'_>,
        stop: &(dyn Fn() -> bool + Sync),
        progress: &(dyn Fn(i64, i64) + Sync),
    ) -> Result<Option<f64>> {
        let HnswTarget {
            table,
            index,
            column,
            ops,
            model_id,
            dims,
        } = target;
        let started = Instant::now();
        // CONCURRENTLY refuses a transaction block, so the lock and the build
        // settings below are session-level, on a connection that is closed
        // instead of returned to the pool: neither outlives this call.
        let mut conn = self.pool.acquire().await?;
        conn.close_on_drop();
        let stopped: sqlx::Result<bool> = async {
            // Serialize constructors on this database, including a second app
            // process: a build in progress is itself an INVALID index, which
            // the cleanup below would drop under its builder. Polled, never
            // awaited: a backend blocked in pg_advisory_lock holds a snapshot,
            // and a concurrent build waits out every older snapshot.
            loop {
                let (locked,): (bool,) =
                    sqlx::query_as("SELECT pg_try_advisory_lock(651234, 24817)")
                        .fetch_one(&mut *conn)
                        .await?;
                if locked {
                    break;
                }
                if stop() {
                    return Ok(true);
                }
                tokio::time::sleep(HNSW_STOP_POLL).await;
            }
            // A cancelled or failed concurrent build leaves its named INVALID
            // index; IF NOT EXISTS alone would keep that unusable row forever.
            let invalid: (bool,) = sqlx::query_as(
                "SELECT EXISTS (SELECT 1 FROM pg_index i \
                 JOIN pg_class c ON c.oid = i.indexrelid \
                 JOIN pg_class t ON t.oid = i.indrelid \
                 WHERE c.relname = $1 AND t.relname = $2 \
                   AND c.relnamespace = current_schema()::regnamespace \
                   AND (NOT i.indisvalid OR NOT i.indisready))",
            )
            .bind(&index)
            .bind(table)
            .fetch_one(&mut *conn)
            .await?;
            if invalid.0 {
                sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
                    "DROP INDEX CONCURRENTLY IF EXISTS {index}"
                )))
                .execute(&mut *conn)
                .await?;
            }
            let present: (bool,) = sqlx::query_as("SELECT to_regclass($1) IS NOT NULL")
                .bind(&index)
                .fetch_one(&mut *conn)
                .await?;
            if present.0 {
                return Ok(false);
            }
            // The graph spills out of the 64 MB default on a populated table.
            // Measured: 278 445 rows took 431 s, 53 s with the graph in memory
            // and parallel workers.
            let (rows,): (i64,) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
                "SELECT count(*) FROM {table} WHERE model_id = $1"
            )))
            .bind(model_id)
            .fetch_one(&mut *conn)
            .await?;
            let workers = std::thread::available_parallelism()
                .map_or(1, |cores| cores.get())
                .saturating_sub(1)
                .min(7);
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "SET maintenance_work_mem = '{}MB'",
                hnsw_build_memory_mb(rows, dims)
            )))
            .execute(&mut *conn)
            .await?;
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "SET max_parallel_maintenance_workers = {workers}"
            )))
            .execute(&mut *conn)
            .await?;
            let (backend,): (i32,) = sqlx::query_as("SELECT pg_backend_pid()")
                .fetch_one(&mut *conn)
                .await?;
            let create = sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
                "CREATE INDEX CONCURRENTLY IF NOT EXISTS {index} \
                 ON {table} USING hnsw ({column} {ops}) \
                 WHERE model_id = {}",
                model_literal(model_id),
            )))
            .execute(&mut *conn);
            tokio::pin!(create);
            loop {
                tokio::select! {
                    result = &mut create => {
                        result?;
                        return Ok(false);
                    }
                    () = tokio::time::sleep(HNSW_STOP_POLL) => {
                        if stop() {
                            sqlx::query("SELECT pg_cancel_backend($1)")
                                .bind(backend)
                                .execute(&self.pool)
                                .await?;
                            // Cancelled, or just finished and valid: either
                            // way the next call takes it from here.
                            let _ = (&mut create).await;
                            return Ok(true);
                        }
                        // The server counts the table's blocks while it
                        // loads the vectors; before and after, no row.
                        let built: Option<(Option<i64>, Option<i64>)> = sqlx::query_as(
                            "SELECT blocks_done, blocks_total \
                             FROM pg_stat_progress_create_index WHERE pid = $1",
                        )
                        .bind(backend)
                        .fetch_optional(&self.pool)
                        .await?;
                        if let Some((Some(done), Some(total))) = built
                            && total > 0
                        {
                            progress(done, total);
                        }
                    }
                }
            }
        }
        .await;
        // Closing ends the session: the advisory lock and the settings with it.
        let closed = conn.close().await;
        if stopped? {
            return Ok(None);
        }
        closed?;
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("ANALYZE {table}")))
            .execute(&self.pool)
            .await?;
        Ok(Some(started.elapsed().as_secs_f64()))
    }
}

/// How often a running index build looks at its stop probe.
const HNSW_STOP_POLL: std::time::Duration = std::time::Duration::from_millis(100);

/// Memory that holds an HNSW graph of `rows` `dims`-wide embeddings: the
/// vector plus about 2 KiB of graph a row as built (4 KiB at 512-d), a
/// quarter on top, from PostgreSQL's 64 MB default up to the 2 GB a Windows
/// server accepts for one setting.
pub(crate) fn hnsw_build_memory_mb(rows: i64, dims: usize) -> i64 {
    let row_bytes = dims as i64 * 4 + 2048;
    (rows.max(0) * row_bytes * 5 / 4 / (1 << 20)).clamp(64, 2000)
}
