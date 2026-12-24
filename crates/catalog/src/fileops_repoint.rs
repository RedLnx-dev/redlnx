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

//! Every path the catalog holds, repointed in one transaction.
//!
//! Besides `file.path`, three columns hold a path a move invalidates silently:
//! `train_folder.dir` (a renamed shoot stops being a training source),
//! `batch_apply_journal.xmp_path` (a rollback would write to the old path), and
//! the `file` row of an XMP registered by an lrcat import (not reached by the
//! per-id relocation of the photo). All commit together: a half-applied repoint
//! describes a filesystem that no longer exists.
//!
//! Matching is by prefix on the stored text, never `LIKE`: a shoot called
//! `100% keepers` is a wildcard to `LIKE` and an ordinary folder to `left()`.
//! On the large tables the prefix is a byte-wise range (`~>=~`/`~<~`, see
//! [`prefix_upper`]), which a `text_pattern_ops` index can serve; never
//! `>=`/`<`, because under the catalog's linguistic collation (initdb takes
//! the OS locale) a path outside the folder can sort inside that range.

use std::path::Path;

use sqlx::PgConnection;

use crate::availability::{CatalogRelocation, relocate_files};
use crate::error::Result;
use crate::path_text::canonical_path_of;
use crate::store::Store;

/// A path the catalog holds, before and after, in the catalog's own spelling.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathChange {
    pub from: String,
    pub to: String,
}

impl PathChange {
    pub fn of(from: &Path, to: &Path) -> Self {
        Self {
            from: canonical_path_of(from),
            to: canonical_path_of(to),
        }
    }

    /// The same change addressed as a directory: the trailing separator is what
    /// keeps `…/Shoot` from matching its sibling `…/Shoot 2`.
    fn as_prefix(&self) -> Self {
        Self {
            from: dir_prefix(&self.from),
            to: dir_prefix(&self.to),
        }
    }
}

pub(crate) fn dir_prefix(path: &str) -> String {
    format!("{}/", path.trim_end_matches('/'))
}

/// The byte-wise bound below which every path under `prefix` (a
/// [`dir_prefix`]) sorts: its closing `/` (0x2F) raised to `0` (0x30).
pub(crate) fn prefix_upper(prefix: &str) -> String {
    format!("{}0", prefix.trim_end_matches('/'))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepointCounts {
    pub files: u64,
    pub batch_journal: u64,
    pub train_folders: u64,
}

/// What a photo-level move changes: the photo rows by id, because the move
/// knows their new size and mtime, and every other carried file by path.
#[derive(Debug, Clone, Default)]
pub struct MoveRepoint {
    pub files: Vec<CatalogRelocation>,
    /// Each XMP the move carried.
    pub sidecars: Vec<PathChange>,
}

impl Store {
    /// How many registered files live under `dir`, by the same prefix match a
    /// folder move repoints.
    pub async fn files_under_folder(&self, dir: &Path) -> Result<i64> {
        let prefix = dir_prefix(&canonical_path_of(dir));
        let (count,): (i64,) =
            sqlx::query_as("SELECT count(*) FROM file WHERE path ~>=~ $1 AND path ~<~ $2")
                .bind(&prefix)
                .bind(prefix_upper(&prefix))
                .fetch_one(&self.pool)
                .await?;
        Ok(count)
    }

    pub async fn repoint_move(&self, repoint: &MoveRepoint) -> Result<RepointCounts> {
        let mut tx = self.pool.begin().await?;
        let mut counts = RepointCounts {
            files: relocate_files(&mut tx, &repoint.files).await?,
            ..RepointCounts::default()
        };
        if !repoint.sidecars.is_empty() {
            let (from, to): (Vec<&str>, Vec<&str>) = repoint
                .sidecars
                .iter()
                .map(|change| (change.from.as_str(), change.to.as_str()))
                .unzip();
            counts.files += repoint_exact(&mut tx, "file", "path", &from, &to).await?;
            counts.batch_journal +=
                repoint_exact(&mut tx, "batch_apply_journal", "xmp_path", &from, &to).await?;
        }
        tx.commit().await?;
        Ok(counts)
    }

    /// A folder that moved or was renamed: everything under it follows by
    /// prefix, photos included, so no per-file list. `bytes`/`mtime` stay: the
    /// bytes did not change.
    pub async fn repoint_folder_move(&self, folders: &[PathChange]) -> Result<RepointCounts> {
        let mut tx = self.pool.begin().await?;
        let mut counts = RepointCounts::default();
        for folder in folders {
            let prefix = folder.as_prefix();
            counts.files += repoint_prefix(&mut tx, "file", "path", &prefix).await?;
            counts.batch_journal +=
                repoint_prefix(&mut tx, "batch_apply_journal", "xmp_path", &prefix).await?;
            counts.train_folders += repoint_train_folder(&mut tx, folder).await?;
        }
        tx.commit().await?;
        Ok(counts)
    }
}

/// Every `from` path becomes its `to` in one statement, each row matched
/// against the paths as they were. `table` and `column` are literals from this
/// module, never caller input.
async fn repoint_exact(
    tx: &mut PgConnection,
    table: &str,
    column: &str,
    from: &[&str],
    to: &[&str],
) -> Result<u64> {
    let statement = format!(
        "UPDATE {table} t SET {column} = c.to_path \
         FROM unnest($1::text[], $2::text[]) AS c(from_path, to_path) \
         WHERE t.{column} = c.from_path"
    );
    Ok(sqlx::query(sqlx::AssertSqlSafe(statement))
        .bind(from)
        .bind(to)
        .execute(&mut *tx)
        .await?
        .rows_affected())
}

/// `table` and `column` are literals from this module, never caller input.
async fn repoint_prefix(
    tx: &mut PgConnection,
    table: &str,
    column: &str,
    prefix: &PathChange,
) -> Result<u64> {
    let statement = format!(
        "UPDATE {table} SET {column} = $2 || substring({column} from char_length($1) + 1) \
         WHERE {column} ~>=~ $1 AND {column} ~<~ $3"
    );
    Ok(sqlx::query(sqlx::AssertSqlSafe(statement))
        .bind(&prefix.from)
        .bind(&prefix.to)
        .bind(prefix_upper(&prefix.from))
        .execute(&mut *tx)
        .await?
        .rows_affected())
}

/// The training flag is keyed by directory, so the moved folder and every shoot
/// nested under it move. Destination rows are dropped first: `dir` is the
/// primary key, and a folder moved onto a flagged one stays one flagged folder.
///
/// The folder's own row is matched and rewritten whole, without the trailing
/// separator: the join against `file.path`'s parent never matches one with it.
async fn repoint_train_folder(tx: &mut PgConnection, folder: &PathChange) -> Result<u64> {
    let prefix = folder.as_prefix();
    let (from, to) = (
        folder.from.trim_end_matches('/'),
        folder.to.trim_end_matches('/'),
    );
    sqlx::query("DELETE FROM train_folder WHERE dir = $1 OR left(dir, char_length($2)) = $2")
        .bind(to)
        .bind(&prefix.to)
        .execute(&mut *tx)
        .await?;

    let moved = sqlx::query("UPDATE train_folder SET dir = $2 WHERE dir = $1")
        .bind(from)
        .bind(to)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    let nested = sqlx::query(
        "UPDATE train_folder SET dir = $2 || substring(dir from char_length($1) + 1) \
         WHERE left(dir, char_length($1)) = $1",
    )
    .bind(&prefix.from)
    .bind(&prefix.to)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    Ok(moved + nested)
}
