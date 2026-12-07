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

//! Keyword paths ↔ the `keyword` tree.
//!
//! The catalog stores keywords as a hierarchy (`keyword.parent_id`); the lrcat
//! keyword tree, the sidecar's `lr:hierarchicalSubject` and the resync backfill
//! carry root→leaf paths. This module is the single translation, so one path
//! maps to one node chain whatever the source.
//!
//! Find-or-create matches on `(parent_id, name)` without a unique index: stores
//! may already hold sibling duplicates, which would fail that migration. The
//! oldest sibling wins, so repeated ingests converge (the same tie-break
//! `import::reuse` applies in bulk).

use std::collections::HashMap;

use sqlx::PgConnection;
use uuid::Uuid;

use crate::Store;
use crate::error::Result;

impl Store {
    /// Replace this asset's derived keyword membership in one transaction.
    /// The caller publishes the authoritative sidecar before invoking this.
    pub async fn reindex_keyword_paths(&self, asset_id: Uuid, paths: &[Vec<String>]) -> Result<()> {
        let paths = redlnx_xmp::XmpKeywords {
            paths: paths.to_vec(),
        }
        .normalized()
        .paths;
        let mut tx = self.pool.begin().await?;
        let present: Option<(Uuid,)> =
            sqlx::query_as("SELECT id FROM asset WHERE id = $1 FOR UPDATE")
                .bind(asset_id)
                .fetch_optional(&mut *tx)
                .await?;
        if present.is_none() {
            return Err(crate::error::CatalogError::Invalid(
                "asset not found".into(),
            ));
        }
        // Existing stores can contain sibling duplicates. Serialize creation
        // against other keyword inserts without introducing a unique migration.
        sqlx::query("LOCK TABLE keyword IN SHARE ROW EXCLUSIVE MODE")
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM asset_keyword WHERE asset_id = $1")
            .bind(asset_id)
            .execute(&mut *tx)
            .await?;
        tag_asset_with_paths(&mut tx, asset_id, &paths, &HashMap::new()).await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn keyword_paths(&self, asset_id: Uuid) -> Result<Vec<Vec<String>>> {
        let mut conn = self.pool.acquire().await?;
        Ok(paths_by_asset(&mut conn, &[asset_id])
            .await?
            .remove(&asset_id)
            .unwrap_or_default())
    }
}

/// Resolve `path` to its leaf keyword, creating the nodes that are missing.
/// An empty path has no leaf. `conn` must be inside a transaction.
pub(crate) async fn resolve_path(conn: &mut PgConnection, path: &[String]) -> Result<Option<Uuid>> {
    let mut parent: Option<Uuid> = None;
    let mut locked = false;
    for name in path {
        let mut existing = child(conn, parent, name).await?;
        if existing.is_none() && !locked {
            // A missing node is created only under the lock
            // `reindex_keyword_paths` takes, and looked up again after it: a
            // concurrent resolver may have created it meanwhile. Held to the
            // caller's commit; readers and FK checks do not conflict with it.
            sqlx::query("LOCK TABLE keyword IN SHARE ROW EXCLUSIVE MODE")
                .execute(&mut *conn)
                .await?;
            locked = true;
            existing = child(conn, parent, name).await?;
        }
        parent = Some(match existing {
            Some(id) => id,
            None => {
                let id = Uuid::now_v7();
                sqlx::query("INSERT INTO keyword (id, parent_id, name) VALUES ($1, $2, $3)")
                    .bind(id)
                    .bind(parent)
                    .bind(name)
                    .execute(&mut *conn)
                    .await?;
                id
            }
        });
    }
    Ok(parent)
}

/// Resolve `path` without creating anything: `None` as soon as a segment is
/// missing (for untagging).
pub(crate) async fn resolve_existing_path(
    conn: &mut PgConnection,
    path: &[String],
) -> Result<Option<Uuid>> {
    let mut parent: Option<Uuid> = None;
    for name in path {
        match child(conn, parent, name).await? {
            Some(id) => parent = Some(id),
            None => return Ok(None),
        }
    }
    Ok(parent)
}

/// The oldest node named `name` under `parent`. Two statements, because
/// `IS NOT DISTINCT FROM` cannot use `keyword_parent_name_idx`.
async fn child(conn: &mut PgConnection, parent: Option<Uuid>, name: &str) -> Result<Option<Uuid>> {
    let existing: Option<(Uuid,)> = match parent {
        Some(parent) => sqlx::query_as(
            "SELECT id FROM keyword WHERE parent_id = $1 AND name = $2 \
                 ORDER BY id LIMIT 1",
        )
        .bind(parent),
        None => sqlx::query_as(
            "SELECT id FROM keyword WHERE parent_id IS NULL AND name = $1 ORDER BY id LIMIT 1",
        ),
    }
    .bind(name)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(existing.map(|(id,)| id))
}

/// Tag `asset_id` with the leaf of every path, creating nodes as needed.
/// A path in `known` is not walked again: its leaf was resolved by a
/// transaction that committed, and keyword nodes are never deleted. Returns
/// the paths resolved here, for the caller to remember once it commits.
pub(crate) async fn tag_asset_with_paths(
    conn: &mut PgConnection,
    asset_id: Uuid,
    paths: &[Vec<String>],
    known: &HashMap<Vec<String>, Uuid>,
) -> Result<Vec<(Vec<String>, Uuid)>> {
    let mut resolved = Vec::new();
    let mut keyword_ids = Vec::with_capacity(paths.len());
    for path in paths {
        if let Some(id) = known.get(path) {
            keyword_ids.push(*id);
        } else if let Some(id) = resolve_path(&mut *conn, path).await? {
            keyword_ids.push(id);
            resolved.push((path.clone(), id));
        }
    }
    if !keyword_ids.is_empty() {
        sqlx::query(
            "INSERT INTO asset_keyword (asset_id, keyword_id) \
             SELECT $1, unnest($2::uuid[]) ON CONFLICT DO NOTHING",
        )
        .bind(asset_id)
        .bind(&keyword_ids)
        .execute(&mut *conn)
        .await?;
    }
    Ok(resolved)
}

/// The keyword paths currently on each of `asset_ids`, keyed by asset. Assets
/// with no keyword are absent from the map, not present with an empty vector.
pub(crate) async fn paths_by_asset(
    conn: &mut PgConnection,
    asset_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<Vec<String>>>> {
    let rows: Vec<(Uuid, Vec<String>)> = sqlx::query_as(
        "WITH RECURSIVE tree AS ( \
             SELECT id, ARRAY[name] AS path FROM keyword WHERE parent_id IS NULL \
             UNION ALL \
             SELECT k.id, tree.path || k.name FROM keyword k JOIN tree ON k.parent_id = tree.id \
         ) \
         SELECT ak.asset_id, tree.path FROM asset_keyword ak \
         JOIN tree ON tree.id = ak.keyword_id \
         WHERE ak.asset_id = ANY($1)",
    )
    .bind(asset_ids)
    .fetch_all(&mut *conn)
    .await?;
    let mut by_asset: HashMap<Uuid, Vec<Vec<String>>> = HashMap::new();
    for (asset_id, path) in rows {
        by_asset.entry(asset_id).or_default().push(path);
    }
    for paths in by_asset.values_mut() {
        paths.sort();
    }
    Ok(by_asset)
}
