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

//! The kept answer of the missing-files check (`folder_check`, `file_missing`,
//! migration 0036). The check itself lives with the app, which owns volume
//! probing and timeouts; this is its memory between runs.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use sqlx::FromRow;
use uuid::Uuid;

use crate::error::Result;
use crate::store::Store;

/// One folder the check listed, or found gone, in this run.
#[derive(Debug, Clone)]
pub struct FolderChecked {
    pub dir: String,
    /// The folder's own modification time when it was listed. `None` lists it
    /// again next run: the folder was gone, or its volume does not keep folder
    /// times.
    pub dir_mtime: Option<DateTime<Utc>>,
    /// Primary files the listing did not hold.
    pub missing: Vec<Uuid>,
    /// Primary files the listing held.
    pub present: Vec<Uuid>,
}

#[derive(Debug, Clone, FromRow)]
pub struct MissingFile {
    pub asset_id: Uuid,
    pub path: String,
}

#[derive(FromRow)]
struct FolderTime {
    dir: String,
    dir_mtime: DateTime<Utc>,
}

impl Store {
    /// The folder times the last runs listed, for the folders whose times are
    /// trusted. A folder whose time still matches holds the same entries.
    pub async fn folder_check_times(&self) -> Result<HashMap<String, DateTime<Utc>>> {
        let rows: Vec<FolderTime> =
            sqlx::query_as("SELECT dir, dir_mtime FROM folder_check WHERE dir_mtime IS NOT NULL")
                .fetch_all(&self.pool)
                .await?;
        Ok(rows
            .into_iter()
            .map(|row| (row.dir, row.dir_mtime))
            .collect())
    }

    /// Record one run. Listed folders replace their answer (a file already
    /// missing keeps the time it went missing); folders not listed keep the
    /// answer they had. With `catalog_dirs`, a complete run also forgets the
    /// folders the catalog no longer holds; a stopped run passes `None`.
    pub async fn record_missing_check(
        &self,
        checked: &[FolderChecked],
        catalog_dirs: Option<&[String]>,
    ) -> Result<()> {
        let now = Utc::now();
        let present: Vec<Uuid> = checked
            .iter()
            .flat_map(|folder| folder.present.iter().copied())
            .collect();
        let missing: Vec<Uuid> = checked
            .iter()
            .flat_map(|folder| folder.missing.iter().copied())
            .collect();
        let (timed, untimed): (Vec<&FolderChecked>, Vec<&FolderChecked>) = checked
            .iter()
            .partition(|folder| folder.dir_mtime.is_some());
        let timed_dirs: Vec<&str> = timed.iter().map(|folder| folder.dir.as_str()).collect();
        let timed_mtimes: Vec<DateTime<Utc>> =
            timed.iter().filter_map(|folder| folder.dir_mtime).collect();
        let untimed_dirs: Vec<&str> = untimed.iter().map(|folder| folder.dir.as_str()).collect();

        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM file_missing WHERE file_id = ANY($1)")
            .bind(&present)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "INSERT INTO file_missing (file_id, since) \
             SELECT t.id, $2 FROM unnest($1::uuid[]) AS t(id) \
             JOIN file f ON f.id = t.id \
             ON CONFLICT (file_id) DO NOTHING",
        )
        .bind(&missing)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO folder_check (dir, dir_mtime, checked_at) \
             SELECT dir, dir_mtime, $3 FROM unnest($1::text[], $2::timestamptz[]) AS t(dir, dir_mtime) \
             ON CONFLICT (dir) DO UPDATE SET dir_mtime = EXCLUDED.dir_mtime, checked_at = EXCLUDED.checked_at",
        )
        .bind(&timed_dirs)
        .bind(&timed_mtimes)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO folder_check (dir, dir_mtime, checked_at) \
             SELECT dir, NULL, $2 FROM unnest($1::text[]) AS t(dir) \
             ON CONFLICT (dir) DO UPDATE SET dir_mtime = NULL, checked_at = EXCLUDED.checked_at",
        )
        .bind(&untimed_dirs)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        if let Some(dirs) = catalog_dirs {
            sqlx::query("DELETE FROM folder_check WHERE NOT (dir = ANY($1))")
                .bind(dirs)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Every primary file the kept answer holds as missing.
    pub async fn missing_files(&self) -> Result<Vec<MissingFile>> {
        let rows = sqlx::query_as(
            "SELECT a.id AS asset_id, f.path \
             FROM file_missing m \
             JOIN file f ON f.id = m.file_id \
             JOIN asset a ON a.primary_file_id = f.id",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    /// When the check last ran, if it ever has.
    pub async fn last_missing_check(&self) -> Result<Option<DateTime<Utc>>> {
        let last: Option<DateTime<Utc>> =
            sqlx::query_scalar("SELECT max(checked_at) FROM folder_check")
                .fetch_one(&self.pool)
                .await?;
        Ok(last)
    }

    /// Photos seen in place since the check: no longer missing.
    pub async fn clear_missing_assets(&self, asset_ids: &[Uuid]) -> Result<()> {
        sqlx::query(
            "DELETE FROM file_missing m USING asset a \
             WHERE a.id = ANY($1) AND m.file_id = a.primary_file_id",
        )
        .bind(asset_ids)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}
