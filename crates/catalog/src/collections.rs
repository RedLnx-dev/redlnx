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

//! Native-collection CRUD, canonical first: every mutation computes the
//! collection's new file in memory, writes it atomically, and only then updates
//! the PG index. PG is rebuildable from the files, not the reverse, so a partial
//! failure leaves "file ahead, index behind" and a rebuild converges. Delete is
//! file-first too: a crash leaves PG orphan rows the next rebuild prunes, never
//! a file that resurrects a deleted collection.
//!
//! The closure table is kept consistent on create with the same self-row +
//! ancestor-chain semantics the lrcat import materializes
//! (`import::map::closure_rows`), expressed as one INSERT..SELECT against the
//! parent's chain; deletes cascade via the schema FKs. Reparenting carries the
//! whole subtree: see `collection_move`.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, SubsecRound, Utc};
use uuid::Uuid;

use crate::collection_file::{
    COLLECTION_SCHEMA_VERSION, CollectionFile, CollectionKind, CollectionStyle,
};
use crate::error::{CatalogError, Result};
use crate::store::Store;

/// A collection file is rebuilt whole before PG moves, so two concurrent
/// writers would drop a member from the file: each holds its collection's
/// stripe until its PG statement is done. Process-wide suffices (one app
/// instance owns the cluster). Never hold two stripes at once.
static COLLECTION_WRITE: [tokio::sync::Mutex<()>; 64] =
    [const { tokio::sync::Mutex::const_new(()) }; 64];

pub(crate) fn collection_write(id: Uuid) -> &'static tokio::sync::Mutex<()> {
    &COLLECTION_WRITE[(id.as_u128() % 64) as usize]
}

impl Store {
    /// Create a native collection; the closure gains the depth-0 self row plus
    /// one row per ancestor of `parent_id` (transactional with the insert).
    pub async fn collection_create(&self, name: &str, parent_id: Option<Uuid>) -> Result<Uuid> {
        if let Some(parent_id) = parent_id {
            self.ensure_manual_collection(parent_id).await?;
        }
        let id = Uuid::now_v7();
        // Canonical first: the empty-member file is the mutation; a PG failure
        // below leaves the file ahead, which a rebuild converges.
        if let Some(dir) = self.collections_dir.clone() {
            let file = CollectionFile {
                schema_version: COLLECTION_SCHEMA_VERSION,
                id,
                name: name.to_string(),
                parent_id,
                origin: "native".to_string(),
                source_refs: Vec::new(),
                kind: CollectionKind::Manual,
                updated_ts: Utc::now(),
                members: Vec::new(),
                query: None,
                cover: None,
                sort_index: 0,
                style: CollectionStyle::default(),
            };
            self.write_collection(&dir, &file).await?;
        }
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "INSERT INTO collection (id, parent_id, name, origin) VALUES ($1, $2, $3, 'native')",
        )
        .bind(id)
        .bind(parent_id)
        .bind(name)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO collection_closure (ancestor, descendant, depth) VALUES ($1, $1, 0)",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
        if let Some(parent_id) = parent_id {
            sqlx::query(
                "INSERT INTO collection_closure (ancestor, descendant, depth) \
                 SELECT ancestor, $1, depth + 1 FROM collection_closure WHERE descendant = $2",
            )
            .bind(id)
            .bind(parent_id)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(id)
    }

    pub async fn collection_rename(&self, collection_id: Uuid, name: &str) -> Result<()> {
        let _write = collection_write(collection_id).lock().await;
        // Canonical first: current snapshot with the new name.
        if let Some(dir) = self.collections_dir.clone()
            && let Some(mut file) = self.build_collection_file(collection_id).await?
        {
            file.name = name.to_string();
            self.write_collection(&dir, &file).await?;
        }
        sqlx::query("UPDATE collection SET name = $2 WHERE id = $1")
            .bind(collection_id)
            .bind(name)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Reparent a collection, subtree included; canonical file first. A
    /// destination inside the moved subtree (a cycle) is refused before any
    /// write. The old ancestor rows are deleted before the INSERT, which would
    /// collide with them.
    pub async fn collection_move(
        &self,
        collection_id: Uuid,
        new_parent_id: Option<Uuid>,
    ) -> Result<()> {
        if let Some(parent_id) = new_parent_id
            && (parent_id == collection_id || self.is_descendant(collection_id, parent_id).await?)
        {
            return Err(CatalogError::Invalid(
                "a collection cannot be moved inside itself".to_string(),
            ));
        }
        if let Some(parent_id) = new_parent_id {
            self.ensure_manual_collection(parent_id).await?;
        }
        let _write = collection_write(collection_id).lock().await;
        if let Some(dir) = self.collections_dir.clone()
            && let Some(mut file) = self.build_collection_file(collection_id).await?
        {
            file.parent_id = new_parent_id;
            self.write_collection(&dir, &file).await?;
        }
        let mut tx = self.pool.begin().await?;
        sqlx::query("UPDATE collection SET parent_id = $2 WHERE id = $1")
            .bind(collection_id)
            .bind(new_parent_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "DELETE FROM collection_closure WHERE descendant IN \
               (SELECT descendant FROM collection_closure WHERE ancestor = $1) \
             AND ancestor IN \
               (SELECT ancestor FROM collection_closure \
                WHERE descendant = $1 AND ancestor <> descendant)",
        )
        .bind(collection_id)
        .execute(&mut *tx)
        .await?;
        if let Some(parent_id) = new_parent_id {
            sqlx::query(
                "INSERT INTO collection_closure (ancestor, descendant, depth) \
                 SELECT above.ancestor, below.descendant, above.depth + below.depth + 1 \
                 FROM collection_closure above, collection_closure below \
                 WHERE above.descendant = $2 AND below.ancestor = $1",
            )
            .bind(collection_id)
            .bind(parent_id)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    async fn is_descendant(&self, ancestor: Uuid, candidate: Uuid) -> Result<bool> {
        let found: Option<(i32,)> = sqlx::query_as(
            "SELECT depth FROM collection_closure WHERE ancestor = $1 AND descendant = $2",
        )
        .bind(ancestor)
        .bind(candidate)
        .fetch_optional(&self.pool)
        .await?;
        Ok(found.is_some())
    }

    pub async fn collection_ancestor_ids(&self, collection_id: Uuid) -> Result<Vec<Uuid>> {
        let rows: Vec<(Uuid,)> = sqlx::query_as(
            "SELECT ancestor FROM collection_closure WHERE descendant = $1 ORDER BY depth",
        )
        .bind(collection_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(|(id,)| id).collect())
    }

    pub async fn collection_descendant_ids(&self, collection_id: Uuid) -> Result<Vec<Uuid>> {
        let rows: Vec<(Uuid,)> = sqlx::query_as(
            "SELECT descendant FROM collection_closure WHERE ancestor = $1 ORDER BY depth",
        )
        .bind(collection_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(|(id,)| id).collect())
    }

    /// Delete a collection subtree, file first: the subtree's canonical files
    /// (from the closure) go before the PG rows; children, closure rows and
    /// memberships cascade via the FKs.
    pub async fn collection_delete(&self, collection_id: Uuid) -> Result<()> {
        let subtree: Vec<Uuid> = sqlx::query_as::<_, (Uuid,)>(
            "SELECT descendant FROM collection_closure WHERE ancestor = $1",
        )
        .bind(collection_id)
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(|(id,)| id)
        .collect();
        let workspaces = self.workspaces_referencing(&subtree).await?;
        if let Some(dir) = self.collections_dir.clone() {
            for id in &subtree {
                self.delete_collection(&dir, *id).await?;
            }
        }
        sqlx::query("DELETE FROM collection WHERE id = $1")
            .bind(collection_id)
            .execute(&self.pool)
            .await?;
        self.workspaces_forget_collections(&workspaces, &subtree)
            .await?;
        Ok(())
    }

    /// Idempotent membership add; returns how many rows were actually new.
    pub async fn collection_add_assets(
        &self,
        collection_id: Uuid,
        asset_ids: &[Uuid],
    ) -> Result<u64> {
        if asset_ids.is_empty() {
            return Ok(0);
        }
        self.ensure_manual_collection(collection_id).await?;
        let _write = collection_write(collection_id).lock().await;
        // One clock for the carried file and the row: two would make the next
        // write rewrite copies that did not change. Cut to what the column holds.
        let added_ts = Utc::now().trunc_subsecs(6);
        self.emit_member_delta(collection_id, asset_ids, Some(added_ts))
            .await?;
        let result = sqlx::query(
            "INSERT INTO collection_member (collection_id, asset_id, added_ts) \
             SELECT $1, unnest($2::uuid[]), $3 ON CONFLICT DO NOTHING",
        )
        .bind(collection_id)
        .bind(asset_ids)
        .bind(added_ts)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected())
    }

    pub async fn collection_remove_assets(
        &self,
        collection_id: Uuid,
        asset_ids: &[Uuid],
    ) -> Result<u64> {
        if asset_ids.is_empty() {
            return Ok(0);
        }
        let _write = collection_write(collection_id).lock().await;
        self.emit_member_delta(collection_id, asset_ids, None)
            .await?;
        let result = sqlx::query(
            "DELETE FROM collection_member WHERE collection_id = $1 AND asset_id = ANY($2)",
        )
        .bind(collection_id)
        .bind(asset_ids)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected())
    }

    /// The target-collection key: the photos go in, or come out when every
    /// one of them is already a direct member. Returns `(added, removed)`.
    pub async fn collection_toggle_assets(
        &self,
        collection_id: Uuid,
        asset_ids: &[Uuid],
    ) -> Result<(u64, u64)> {
        let (members,): (i64,) = sqlx::query_as(
            "SELECT count(DISTINCT asset_id) FROM collection_member \
             WHERE collection_id = $1 AND asset_id = ANY($2)",
        )
        .bind(collection_id)
        .bind(asset_ids)
        .fetch_one(&self.pool)
        .await?;
        let distinct = asset_ids.iter().collect::<HashSet<_>>().len() as i64;
        if distinct > 0 && members == distinct {
            Ok((
                0,
                self.collection_remove_assets(collection_id, asset_ids)
                    .await?,
            ))
        } else {
            Ok((
                self.collection_add_assets(collection_id, asset_ids).await?,
                0,
            ))
        }
    }

    /// Copy durably before removing memberships from the source scope. A failed
    /// removal can leave an extra membership, but never loses the destination.
    pub async fn collection_transfer_assets(
        &self,
        source_id: Uuid,
        destination_id: Uuid,
        asset_ids: &[Uuid],
        include_nested: bool,
    ) -> Result<()> {
        if source_id == destination_id || asset_ids.is_empty() {
            return Ok(());
        }
        let sources: Vec<(Uuid,)> = sqlx::query_as(
            "SELECT DISTINCT cm.collection_id FROM collection_member cm \
             JOIN collection_closure cc ON cc.descendant = cm.collection_id \
             WHERE cc.ancestor = $1 AND ($4 OR cc.depth = 0) \
             AND cm.collection_id <> $2 AND cm.asset_id = ANY($3) \
             ORDER BY cm.collection_id",
        )
        .bind(source_id)
        .bind(destination_id)
        .bind(asset_ids)
        .bind(include_nested)
        .fetch_all(&self.pool)
        .await?;
        self.collection_add_assets(destination_id, asset_ids)
            .await?;
        for (id,) in sources {
            self.collection_remove_assets(id, asset_ids).await?;
        }
        Ok(())
    }

    /// Canonical-first membership mutation: compute the post-mutation
    /// member list in memory (PG is only read here), write the file, and let
    /// the caller run the index statement afterwards. No-op when write-through
    /// is unconfigured or the collection is unknown (the caller's PG statement
    /// surfaces the error in that case).
    async fn emit_member_delta(
        &self,
        collection_id: Uuid,
        delta_ids: &[Uuid],
        added: Option<DateTime<Utc>>,
    ) -> Result<()> {
        let Some(dir) = self.collections_dir.clone() else {
            return Ok(());
        };
        let Some(mut file) = self.build_collection_file(collection_id).await? else {
            return Ok(());
        };
        let current: Vec<(Uuid, DateTime<Utc>)> = sqlx::query_as(
            "SELECT asset_id, added_ts FROM collection_member WHERE collection_id = $1",
        )
        .bind(collection_id)
        .fetch_all(&self.pool)
        .await?;
        let clocks: HashMap<Uuid, DateTime<Utc>> = current.iter().copied().collect();
        let mut new_ids: Vec<Uuid> = current.into_iter().map(|(id, _)| id).collect();
        if added.is_some() {
            let mut known: HashSet<Uuid> = new_ids.iter().copied().collect();
            for id in delta_ids {
                if known.insert(*id) {
                    new_ids.push(*id);
                }
            }
        } else {
            let removed: HashSet<Uuid> = delta_ids.iter().copied().collect();
            new_ids.retain(|id| !removed.contains(id));
        }
        // A member added by this write takes its clock; the rest keep their row's.
        let live: Vec<_> = self
            .identified_members_for_assets(&new_ids)
            .await?
            .into_iter()
            .map(|(asset_id, mut member)| {
                member.added_ts = clocks.get(&asset_id).copied().or(added);
                member
            })
            .collect();
        file.members = self.with_tombstoned_members(collection_id, live).await?;
        self.write_collection(&dir, &file).await?;
        Ok(())
    }

    /// Set (or clear, with `None`) the user-chosen cover, canonical first.
    pub async fn collection_set_cover(
        &self,
        collection_id: Uuid,
        cover_asset_id: Option<Uuid>,
    ) -> Result<()> {
        let _write = collection_write(collection_id).lock().await;
        if let Some(dir) = self.collections_dir.clone()
            && let Some(mut file) = self.build_collection_file(collection_id).await?
        {
            file.cover = self.cover_member_for(cover_asset_id).await?;
            self.write_collection(&dir, &file).await?;
        }
        sqlx::query("UPDATE collection SET cover_asset_id = $2 WHERE id = $1")
            .bind(collection_id)
            .bind(cover_asset_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}
