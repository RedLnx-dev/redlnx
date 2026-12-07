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

//! Migrations edited after catalogs had run them, in their comments only: the
//! checksum such a catalog recorded for the earlier text becomes the current
//! one before the migrations are checked. Any other difference still fails
//! that check.

use sqlx::PgConnection;

use crate::error::{CatalogError, Result};

/// `<version> <earlier SHA-384>` per line, `#` lines aside.
const COMMENT_ONLY_EDITS: &str = include_str!("comment_only_migration_edits.txt");

/// Brings the recorded checksums of comment-only edits up to date and returns
/// the highest migration the database has applied, 0 when it has none.
pub(super) async fn adopt_comment_only_edits(connection: &mut PgConnection) -> Result<i64> {
    let recorded: bool = sqlx::query_scalar("SELECT to_regclass('_sqlx_migrations') IS NOT NULL")
        .fetch_one(&mut *connection)
        .await?;
    if !recorded {
        return Ok(0);
    }
    for line in COMMENT_ONLY_EDITS
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        let edit = || CatalogError::Invalid(format!("comment-only migration edit: {line}"));
        let (version, earlier) = line.split_once(' ').ok_or_else(edit)?;
        let version: i64 = version.parse().map_err(|_| edit())?;
        let earlier = hex::decode(earlier).map_err(|_| edit())?;
        let current = super::MIGRATOR
            .iter()
            .find(|migration| migration.version == version)
            .ok_or_else(edit)?;
        sqlx::query(
            "UPDATE _sqlx_migrations SET checksum = $1 WHERE version = $2 AND checksum = $3",
        )
        .bind(current.checksum.to_vec())
        .bind(version)
        .bind(earlier)
        .execute(&mut *connection)
        .await?;
    }
    Ok(
        sqlx::query_scalar("SELECT COALESCE(MAX(version), 0) FROM _sqlx_migrations")
            .fetch_one(&mut *connection)
            .await?,
    )
}
