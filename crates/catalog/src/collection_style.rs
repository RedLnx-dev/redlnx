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

//! How a collection looks in the sidebar (pin, colour, icon, manual order),
//! written canonical first like the rest of collection CRUD (`collections.rs`).
//!
//! Order is a property of a sibling set, not of one collection: the caller
//! sends the whole ordered run and each position becomes a `sort_index`.
//! Reordering never reparents — that is closure surgery, out of v1.

use std::collections::HashMap;

use uuid::Uuid;

use crate::collection_file::CollectionStyle;
use crate::error::Result;
use crate::store::Store;

impl Store {
    /// Replace the whole presentation triple of one collection.
    pub async fn collection_set_style(
        &self,
        collection_id: Uuid,
        style: &CollectionStyle,
    ) -> Result<()> {
        if let Some(dir) = self.collections_dir.clone()
            && let Some(mut file) = self.build_collection_file(collection_id).await?
        {
            file.style = style.clone();
            self.write_collection(&dir, &file).await?;
        }
        sqlx::query("UPDATE collection SET pinned = $2, color = $3, icon = $4 WHERE id = $1")
            .bind(collection_id)
            .bind(style.pinned)
            .bind(style.color.as_deref())
            .bind(style.icon.as_deref())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Persist a manual order: each id takes its position in `ordered_ids` as
    /// `sort_index`. Ids the store does not know, and the ones already at their
    /// position, are skipped; the canonical files of the others are rewritten
    /// first.
    pub async fn collection_reorder(&self, ordered_ids: &[Uuid]) -> Result<()> {
        if ordered_ids.is_empty() {
            return Ok(());
        }
        let current: Vec<(Uuid, i32)> =
            sqlx::query_as("SELECT id, sort_index FROM collection WHERE id = ANY($1)")
                .bind(ordered_ids)
                .fetch_all(&self.pool)
                .await?;
        let current: HashMap<Uuid, i32> = current.into_iter().collect();
        let (moved, positions): (Vec<Uuid>, Vec<i32>) = ordered_ids
            .iter()
            .copied()
            .zip(0..)
            .filter(|(id, position)| current.get(id).is_some_and(|index| index != position))
            .unzip();
        if moved.is_empty() {
            return Ok(());
        }
        if let Some(dir) = self.collections_dir.clone() {
            for (position, id) in positions.iter().zip(&moved) {
                if let Some(mut file) = self.build_collection_file(*id).await? {
                    file.sort_index = *position;
                    self.write_collection(&dir, &file).await?;
                }
            }
        }
        sqlx::query(
            "UPDATE collection SET sort_index = ordered.position \
             FROM (SELECT unnest($1::uuid[]) AS id, unnest($2::int[]) AS position) ordered \
             WHERE collection.id = ordered.id",
        )
        .bind(&moved)
        .bind(&positions)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}
