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

//! `export_run` row ops (migration `0050`): the ledger that lets an export cut
//! by a crash or a restart resume from the files it has not written. Dumb
//! persistence: which file to skip, claim or write again is decided by the
//! export loop; this module only moves rows.

use sqlx::FromRow;
use uuid::Uuid;

use crate::error::Result;
use crate::store::Store;

/// Where a run stands. A `Running` run that no process is running is an
/// interrupted one: the app died under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportRunState {
    Running,
    /// Paused by the user: it waits for a resume, also across a restart.
    Paused,
    /// Stopped by the user: never resumed.
    Stopped,
    /// Every file was attempted.
    Done,
}

impl ExportRunState {
    fn from_db(value: &str) -> ExportRunState {
        match value {
            "paused" => ExportRunState::Paused,
            "stopped" => ExportRunState::Stopped,
            "done" => ExportRunState::Done,
            _ => ExportRunState::Running,
        }
    }

    fn as_db(self) -> &'static str {
        match self {
            ExportRunState::Running => "running",
            ExportRunState::Paused => "paused",
            ExportRunState::Stopped => "stopped",
            ExportRunState::Done => "done",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ExportRun {
    pub id: Uuid,
    pub state: ExportRunState,
    pub request: serde_json::Value,
    pub error: Option<String>,
    pub total: i64,
    pub written: i64,
    pub failed: i64,
}

/// One (photo, target) file of a run. `fingerprint` is set once the file is
/// written.
#[derive(Debug, Clone)]
pub struct ExportRunItem {
    pub photo_index: usize,
    pub target_slot: usize,
    pub output_path: Option<String>,
    pub fingerprint: Option<String>,
}

#[derive(FromRow)]
struct RunRow {
    id: Uuid,
    state: String,
    request: serde_json::Value,
    error: Option<String>,
    total: i64,
    written: i64,
    failed: i64,
}

impl From<RunRow> for ExportRun {
    fn from(row: RunRow) -> ExportRun {
        ExportRun {
            id: row.id,
            state: ExportRunState::from_db(&row.state),
            request: row.request,
            error: row.error,
            total: row.total,
            written: row.written,
            failed: row.failed,
        }
    }
}

/// A run with its file counts, under the caller's `WHERE ... GROUP BY r.id ...`.
macro_rules! run_sql {
    ($tail:literal) => {
        concat!(
            "SELECT r.id, r.state, r.request, r.error, \
             count(i.run_id) AS total, \
             count(*) FILTER (WHERE i.state = 'done') AS written, \
             count(*) FILTER (WHERE i.state = 'failed') AS failed \
             FROM export_run r LEFT JOIN export_run_item i ON i.run_id = r.id ",
            $tail
        )
    };
}

impl Store {
    /// A new run of `photos` x `targets` files, all pending. Finished runs are
    /// dropped first: only an open run and the last one are worth a row.
    pub async fn export_run_begin(
        &self,
        id: Uuid,
        request: &serde_json::Value,
        photos: usize,
        targets: usize,
    ) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM export_run WHERE state IN ('stopped', 'done')")
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO export_run (id, state, request) VALUES ($1, 'running', $2)")
            .bind(id)
            .bind(request)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "INSERT INTO export_run_item (run_id, photo_index, target_slot) \
             SELECT $1, p, t FROM generate_series(0, $2 - 1) p, generate_series(0, $3 - 1) t",
        )
        .bind(id)
        .bind(photos as i32)
        .bind(targets as i32)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Runs still to finish (running or paused), oldest first.
    pub async fn export_runs_open(&self) -> Result<Vec<ExportRun>> {
        let rows: Vec<RunRow> = sqlx::query_as(run_sql!(
            "WHERE r.state IN ('running', 'paused') GROUP BY r.id ORDER BY r.created_at"
        ))
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(ExportRun::from).collect())
    }

    /// The newest run the user did not stop.
    pub async fn export_run_latest(&self) -> Result<Option<ExportRun>> {
        let row: Option<RunRow> = sqlx::query_as(run_sql!(
            "WHERE r.state <> 'stopped' GROUP BY r.id ORDER BY r.created_at DESC LIMIT 1"
        ))
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(ExportRun::from))
    }

    pub async fn export_run_items(&self, id: Uuid) -> Result<Vec<ExportRunItem>> {
        let rows: Vec<(i32, i32, Option<String>, Option<String>)> = sqlx::query_as(
            "SELECT photo_index, target_slot, output_path, fingerprint \
             FROM export_run_item WHERE run_id = $1",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(
                |(photo_index, target_slot, output_path, fingerprint)| ExportRunItem {
                    photo_index: photo_index as usize,
                    target_slot: target_slot as usize,
                    output_path,
                    fingerprint,
                },
            )
            .collect())
    }

    /// The name the file is written under, recorded before the write.
    pub async fn export_run_claim(
        &self,
        id: Uuid,
        photo_index: usize,
        target_slot: usize,
        output_path: &str,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE export_run_item SET output_path = $4 \
             WHERE run_id = $1 AND photo_index = $2 AND target_slot = $3",
        )
        .bind(id)
        .bind(photo_index as i32)
        .bind(target_slot as i32)
        .bind(output_path)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// The file is written (`Ok(fingerprint)`) or failed (`Err(reason)`).
    pub async fn export_run_finish_item(
        &self,
        id: Uuid,
        photo_index: usize,
        target_slot: usize,
        outcome: std::result::Result<&str, &str>,
    ) -> Result<()> {
        let (state, fingerprint, error) = match outcome {
            Ok(fingerprint) => ("done", Some(fingerprint), None),
            Err(error) => ("failed", None, Some(error)),
        };
        sqlx::query(
            "UPDATE export_run_item SET state = $4, fingerprint = $5, error = $6 \
             WHERE run_id = $1 AND photo_index = $2 AND target_slot = $3",
        )
        .bind(id)
        .bind(photo_index as i32)
        .bind(target_slot as i32)
        .bind(state)
        .bind(fingerprint)
        .bind(error)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// `error` replaces the run's last one; `None` clears it.
    pub async fn export_run_set_state(
        &self,
        id: Uuid,
        state: ExportRunState,
        error: Option<&str>,
    ) -> Result<()> {
        sqlx::query("UPDATE export_run SET state = $2, error = $3 WHERE id = $1")
            .bind(id)
            .bind(state.as_db())
            .bind(error)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn export_run_delete(&self, id: Uuid) -> Result<()> {
        sqlx::query("DELETE FROM export_run WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}
