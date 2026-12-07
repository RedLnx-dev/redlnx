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

//! Membership tombstones: a photo deleted from disk stays on record in its
//! collections, marked with the time of the delete. Deleting the photo and
//! removing it from the catalog are two gestures: only the first marks, the
//! second is a real removal ([`Store::remove_catalog_assets`]). The mark cannot
//! hang off `asset_id` — the membership cascades away with the asset row — so
//! it is keyed like a file member: fingerprint first, path as the anchor.

use chrono::{DateTime, Utc};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::collection_file::{CollectionMember, PRIMARY_FILE_JOIN, member_from_row};
use crate::error::Result;
use crate::store::Store;

pub(crate) async fn insert_tombstone(
    tx: &mut PgConnection,
    collection_id: Uuid,
    member: &CollectionMember,
) -> Result<()> {
    let fingerprint = member
        .fingerprint
        .as_deref()
        .and_then(redlnx_common::fingerprint::parse_fingerprint);
    sqlx::query(
        "INSERT INTO collection_member_tombstone \
             (collection_id, path_hint, fingerprint, deleted_ts) \
         VALUES ($1, $2, $3, COALESCE($4, now())) \
         ON CONFLICT (collection_id, path_hint) DO UPDATE \
             SET fingerprint = EXCLUDED.fingerprint, deleted_ts = EXCLUDED.deleted_ts",
    )
    .bind(collection_id)
    .bind(&member.path_hint)
    .bind(fingerprint)
    .bind(member.deleted_ts)
    .execute(tx)
    .await?;
    Ok(())
}

impl Store {
    /// Append this collection's tombstoned members to its live ones, ordered by
    /// path like the live list. The file carries both: absence would be the
    /// delete, and absence does not survive a merge.
    pub(crate) async fn with_tombstoned_members(
        &self,
        collection_id: Uuid,
        mut members: Vec<CollectionMember>,
    ) -> Result<Vec<CollectionMember>> {
        let rows: Vec<(Option<Vec<u8>>, String, DateTime<Utc>)> = sqlx::query_as(
            "SELECT fingerprint, path_hint, deleted_ts \
             FROM collection_member_tombstone WHERE collection_id = $1",
        )
        .bind(collection_id)
        .fetch_all(&self.pool)
        .await?;
        for (fingerprint, path_hint, deleted_ts) in rows {
            let mut member = member_from_row((fingerprint, path_hint));
            member.deleted_ts = Some(deleted_ts);
            members.push(member);
        }
        members.sort_by(|left, right| left.path_hint.cmp(&right.path_hint));
        Ok(members)
    }

    /// Retire assets whose files left the disk: mark every membership, then
    /// drop the asset rows. One transaction: the mark is read from the rows the
    /// delete destroys, so a crash between the two would lose the record.
    pub async fn retire_deleted_assets(&self, asset_ids: &[Uuid]) -> Result<u64> {
        if asset_ids.is_empty() {
            return Ok(0);
        }
        let mut tx = self.pool.begin().await?;
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO collection_member_tombstone \
                 (collection_id, path_hint, fingerprint, deleted_ts) \
             SELECT cm.collection_id, f.path, f.content_fingerprint, now() \
             FROM collection_member cm \
             JOIN asset a ON a.id = cm.asset_id {PRIMARY_FILE_JOIN} \
             WHERE cm.asset_id = ANY($1) \
             ON CONFLICT (collection_id, path_hint) DO UPDATE \
                 SET fingerprint = EXCLUDED.fingerprint, deleted_ts = EXCLUDED.deleted_ts"
        )))
        .bind(asset_ids)
        .execute(&mut *tx)
        .await?;
        let removed = sqlx::query("DELETE FROM asset WHERE id = ANY($1)")
            .bind(asset_ids)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        tx.commit().await?;
        Ok(removed)
    }

    /// Give restored assets their memberships back. A restore mints a new asset
    /// row, so the match runs on content: the tombstone's fingerprint when it
    /// has one, its path otherwise. The fresh `added_ts` outranks the delete.
    pub async fn revive_tombstoned_memberships(&self, asset_ids: &[Uuid]) -> Result<u64> {
        if asset_ids.is_empty() {
            return Ok(0);
        }
        let matched = "SELECT t.collection_id, a.id AS asset_id, t.path_hint \
             FROM collection_member_tombstone t \
             JOIN file f ON CASE WHEN t.fingerprint IS NOT NULL \
                 THEN f.content_fingerprint = t.fingerprint \
                 ELSE f.path = t.path_hint END \
             JOIN asset a ON a.id = f.asset_id \
             WHERE a.id = ANY($1)";
        let mut tx = self.pool.begin().await?;
        let revived = sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO collection_member (collection_id, asset_id, added_ts) \
             SELECT m.collection_id, m.asset_id, now() FROM ({matched}) m \
             ON CONFLICT (collection_id, asset_id) DO UPDATE SET added_ts = EXCLUDED.added_ts"
        )))
        .bind(asset_ids)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DELETE FROM collection_member_tombstone t \
             USING ({matched}) m \
             WHERE t.collection_id = m.collection_id AND t.path_hint = m.path_hint"
        )))
        .bind(asset_ids)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(revived)
    }
}
