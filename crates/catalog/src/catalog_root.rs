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

//! Where the catalog folder was when the store was last opened, and what
//! follows the folder when it moves.
//!
//! A catalog moves whole: by hand with the app closed, or through "Move
//! catalog". At the next open the part of the path that changed (drive letter,
//! mount point, the folders above the catalog) is applied to every path the
//! store holds that shares it, and kept only where the file or folder is found
//! at the new place: photos inside the catalog, or beside it on a disk that
//! moved with it, come back without a relink; the rest stays as it was, for the
//! missing-photos review and the fingerprint relink. No path is stored relative
//! to the catalog.

use std::path::Path;

use sqlx::PgConnection;
use uuid::Uuid;

use crate::error::Result;
use crate::path_text::canonical_path_of;
use crate::store::Store;

/// Columns that hold a path in the catalog's spelling. Literals, never input.
const PATH_COLUMNS: &[(&str, &str)] = &[
    ("file", "path"),
    ("batch_apply_journal", "xmp_path"),
    ("ai_denoise_plane", "path"),
    ("cull_choice", "path"),
    ("train_folder", "dir"),
    ("folder_check", "dir"),
    ("workspace_folder", "dir"),
    ("workspace", "import_dir"),
    ("export_destination", "dir"),
    ("removed_file", "path"),
    ("auto_import_dir", "root"),
    ("auto_import_dir", "dir"),
];

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RootMove {
    /// The folder the store was opened from before, when it was another one.
    pub from: Option<String>,
    /// Photo files whose path followed the catalog.
    pub files: u64,
    /// Other paths that followed: sidecars, folders, lrcat catalogs.
    pub paths: u64,
}

impl Store {
    /// Record `root` as the catalog's folder; when the store was opened from
    /// another one, carry the paths that moved with it (module docs).
    pub async fn adopt_catalog_root(&self, root: &Path) -> Result<RootMove> {
        let root_text = canonical_path_of(root);
        let stored: Option<(String,)> = sqlx::query_as("SELECT root FROM catalog_root")
            .fetch_optional(&self.pool)
            .await?;
        let mut moved = RootMove::default();
        match stored {
            Some((from,)) if from == root_text => return Ok(moved),
            Some((from,)) => {
                if let Some((old, new)) = changed_prefix(&from, &root_text) {
                    let mut tx = self.pool.begin().await?;
                    for (table, column) in PATH_COLUMNS {
                        let count = follow(&mut tx, table, column, &old, &new).await?;
                        if *table == "file" {
                            moved.files += count;
                        } else {
                            moved.paths += count;
                        }
                    }
                    let sources = follow_sources(&mut tx, &old, &new).await?;
                    moved.paths += sources;
                    tx.commit().await?;
                    self.workspaces_follow_root(&old, &new).await?;
                    if sources > 0
                        && let Some(dir) = &self.collections_dir
                    {
                        self.emit_all_catalog_source_files(dir).await?;
                    }
                }
                moved.from = Some(from);
            }
            None => {}
        }
        sqlx::query(
            "INSERT INTO catalog_root (only_row, root) VALUES (true, $1) \
             ON CONFLICT (only_row) DO UPDATE SET root = EXCLUDED.root",
        )
        .bind(&root_text)
        .execute(&self.pool)
        .await?;
        Ok(moved)
    }
}

/// The parts of `from` and `to` before the components they end with in
/// common: `D:/Photos/My.redlnxcatalog` → `E:/My.redlnxcatalog` changed
/// `D:/Photos` into `E:`. `None` when nothing above the catalog changed.
fn changed_prefix(from: &str, to: &str) -> Option<(String, String)> {
    let from: Vec<&str> = from.trim_end_matches('/').split('/').collect();
    let to: Vec<&str> = to.trim_end_matches('/').split('/').collect();
    let common = from
        .iter()
        .rev()
        .zip(to.iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let old = from[..from.len() - common].join("/");
    let new = to[..to.len() - common].join("/");
    (old != new).then_some((old, new))
}

/// `path` rewritten from under `old` onto `new`, when what it names exists
/// there; `None` when it is not under `old` or is not found at the new place.
pub(crate) fn followed(path: &str, old: &str, new: &str) -> Option<String> {
    let rest = path.strip_prefix(old)?;
    if !(rest.is_empty() || rest.starts_with('/')) {
        return None;
    }
    let moved = format!("{new}{rest}");
    Path::new(&moved).exists().then_some(moved)
}

/// `table.column` values equal to `old` or under it, rewritten onto `new`
/// where what they name exists there.
async fn follow(
    tx: &mut PgConnection,
    table: &str,
    column: &str,
    old: &str,
    new: &str,
) -> Result<u64> {
    let under = format!("{old}/");
    let select = format!(
        "SELECT DISTINCT {column} FROM {table} \
         WHERE {column} = $1 OR left({column}, char_length($2)) = $2"
    );
    let rows: Vec<(String,)> = sqlx::query_as(sqlx::AssertSqlSafe(select))
        .bind(old)
        .bind(&under)
        .fetch_all(&mut *tx)
        .await?;
    let found: Vec<String> = rows
        .into_iter()
        .map(|(path,)| path)
        .filter(|path| followed(path, old, new).is_some())
        .collect();
    if found.is_empty() {
        return Ok(0);
    }
    let update = format!(
        "UPDATE {table} SET {column} = $2 || substring({column} from char_length($1) + 1) \
         WHERE {column} = ANY($3)"
    );
    Ok(sqlx::query(sqlx::AssertSqlSafe(update))
        .bind(old)
        .bind(new)
        .bind(&found)
        .execute(&mut *tx)
        .await?
        .rows_affected())
}

/// The lrcat catalogs, whose path is kept in their own spelling
/// (`import::source::normalize_source_path`: lowercase with `\` on Windows).
async fn follow_sources(tx: &mut PgConnection, old: &str, new: &str) -> Result<u64> {
    let spell = |path: &str| {
        if cfg!(windows) {
            path.replace('/', "\\").to_lowercase()
        } else {
            path.to_string()
        }
    };
    let (old, new) = (spell(old), spell(new));
    let separator = if cfg!(windows) { '\\' } else { '/' };
    let under = format!("{old}{separator}");
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, normalized_path FROM catalog_source \
         WHERE left(normalized_path, char_length($1)) = $1",
    )
    .bind(&under)
    .fetch_all(&mut *tx)
    .await?;
    let mut count = 0;
    for (id, path) in rows {
        let moved = format!("{new}{}", &path[old.len()..]);
        if !Path::new(&moved).is_file() {
            continue;
        }
        count += sqlx::query("UPDATE catalog_source SET normalized_path = $2 WHERE id = $1")
            .bind(id)
            .bind(&moved)
            .execute(&mut *tx)
            .await?
            .rows_affected();
    }
    Ok(count)
}
