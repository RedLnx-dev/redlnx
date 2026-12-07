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

//! Catalog optimize: rewrite the tables whose dead space is worth giving back
//! to the disk. An lrcat sync rewrites every baseline, a reindex or a mass
//! delete leaves old row versions behind; autovacuum reuses that space for new
//! rows but never returns it (on the real catalog, 2.3 GB of 6.1 GB).

use serde::Serialize;

use crate::{Result, Store};

/// Below this a table is not worth an exclusive rewrite.
const MIN_RECLAIMABLE_BYTES: i64 = 64 << 20;

/// Dead tuples and free space of the heap and of its TOAST table, read from
/// the visibility map where it can (`pgstattuple_approx`).
const MEASURED_SQL: &str = "SELECT c.relname::text, pg_total_relation_size(c.oid), \
       (SELECT (s.dead_tuple_len + s.approx_free_space)::bigint FROM pgstattuple_approx(c.oid) s) \
       + CASE WHEN c.reltoastrelid <> 0 THEN \
           (SELECT (s.dead_tuple_len + s.approx_free_space)::bigint \
            FROM pgstattuple_approx(c.reltoastrelid::regclass) s) \
         ELSE 0 END \
     FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
     WHERE n.nspname = 'public' AND c.relkind = 'r' AND pg_total_relation_size(c.oid) >= $1";

/// Without pgstattuple: the dead share the statistics count, over heap and
/// TOAST. It misses space a plain vacuum already freed, so it only undercounts.
const STATS_SQL: &str = "SELECT c.relname::text, pg_total_relation_size(c.oid), \
       ((pg_relation_size(c.oid) \
         + CASE WHEN c.reltoastrelid <> 0 THEN pg_relation_size(c.reltoastrelid) ELSE 0 END) \
        * COALESCE(s.n_dead_tup::float8 / NULLIF(s.n_live_tup + s.n_dead_tup, 0), 0))::bigint \
     FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
     JOIN pg_stat_user_tables s ON s.relid = c.oid \
     WHERE n.nspname = 'public' AND c.relkind = 'r' AND pg_total_relation_size(c.oid) >= $1";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactTable {
    pub table: String,
    pub total_bytes: i64,
    pub reclaimable_bytes: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactEstimate {
    pub database_bytes: i64,
    pub reclaimable_bytes: i64,
    /// Worth rewriting, most reclaimable first.
    pub tables: Vec<CompactTable>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactReport {
    pub before_bytes: i64,
    pub after_bytes: i64,
    pub tables: usize,
}

impl Store {
    pub async fn compact_estimate(&self) -> Result<CompactEstimate> {
        let measured: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pgstattuple')",
        )
        .fetch_one(&self.pool)
        .await?;
        let rows: Vec<(String, i64, Option<i64>)> =
            sqlx::query_as(if measured { MEASURED_SQL } else { STATS_SQL })
                .bind(MIN_RECLAIMABLE_BYTES)
                .fetch_all(&self.pool)
                .await?;
        let mut tables: Vec<CompactTable> = rows
            .into_iter()
            .map(|(table, total_bytes, reclaimable)| CompactTable {
                table,
                total_bytes,
                reclaimable_bytes: reclaimable.unwrap_or(0).clamp(0, total_bytes),
            })
            .filter(|table| table.reclaimable_bytes >= MIN_RECLAIMABLE_BYTES)
            .collect();
        tables.sort_by_key(|table| std::cmp::Reverse(table.reclaimable_bytes));
        Ok(CompactEstimate {
            database_bytes: self.database_bytes().await?,
            reclaimable_bytes: tables.iter().map(|table| table.reclaimable_bytes).sum(),
            tables,
        })
    }

    /// `VACUUM (FULL, ANALYZE)` of each named public table, in order. Each
    /// rewrite locks its table until it ends and needs room for its copy.
    /// Names the catalog does not hold are skipped.
    pub async fn compact(
        &self,
        tables: &[String],
        mut progress: impl FnMut(usize, &str),
    ) -> Result<CompactReport> {
        let before_bytes = self.database_bytes().await?;
        let known: Vec<String> = sqlx::query_scalar(
            "SELECT c.relname::text FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
             WHERE n.nspname = 'public' AND c.relkind = 'r' AND c.relname = ANY($1)",
        )
        .bind(tables)
        .fetch_all(&self.pool)
        .await?;
        let embedding_rows: i64 = sqlx::query_scalar("SELECT count(*) FROM embedding")
            .fetch_one(&self.pool)
            .await?;
        // A connection of its own, closed at the end: the memory setting the
        // HNSW rebuild needs never goes back to the pool.
        let mut connection = self.pool.acquire().await?.detach();
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "SET maintenance_work_mem = '{}MB'",
            crate::ingest::hnsw_build_memory_mb(embedding_rows, 1024)
        )))
        .execute(&mut connection)
        .await?;
        let mut done = 0;
        for table in tables.iter().filter(|table| known.contains(table)) {
            progress(done, table);
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "VACUUM (FULL, ANALYZE) \"{}\"",
                table.replace('"', "\"\"")
            )))
            .execute(&mut connection)
            .await?;
            done += 1;
        }
        drop(connection);
        Ok(CompactReport {
            before_bytes,
            after_bytes: self.database_bytes().await?,
            tables: done,
        })
    }

    async fn database_bytes(&self) -> Result<i64> {
        Ok(
            sqlx::query_scalar("SELECT pg_database_size(current_database())")
                .fetch_one(&self.pool)
                .await?,
        )
    }
}
