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

//! Atomic registration of a derived RAW and its ordered source stack.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde::Serialize;
use uuid::Uuid;

use crate::{AssetCard, CatalogError, PhotoMeta, Result, Store};

#[derive(Debug, Serialize)]
pub struct MergeStack {
    pub derived_asset_id: Uuid,
    pub role: String,
    pub sources: Vec<AssetCard>,
    /// The sources still sit behind the result; unstacked, every view shows them.
    pub stacked: bool,
}

impl Store {
    pub async fn register_merge(
        &self,
        output: &Path,
        meta: PhotoMeta,
        sources: &[AssetCard],
        recipe: &serde_json::Value,
        engine_version: &str,
        role: &str,
    ) -> Result<Uuid> {
        if !matches!(role, "hdr" | "panorama") {
            return Err(CatalogError::Invalid("Unknown photo merge role".into()));
        }
        let ids: Vec<Uuid> = sources.iter().map(|card| card.asset_id).collect();
        if ids.len() < 2 || ids.iter().collect::<HashSet<_>>().len() != ids.len() {
            return Err(CatalogError::Invalid(
                "Photo merge requires distinct source assets".into(),
            ));
        }
        let path = crate::path_text::canonical_path_of(output);
        let mut tx = self.pool.begin().await?;
        let locked: Vec<(Uuid,)> =
            sqlx::query_as("SELECT id FROM asset WHERE id = ANY($1) ORDER BY id FOR KEY SHARE")
                .bind(&ids)
                .fetch_all(&mut *tx)
                .await?;
        if locked.len() != ids.len() {
            return Err(CatalogError::Invalid(
                "A merge source was removed from the catalog".into(),
            ));
        }
        let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM file WHERE path = $1)")
            .bind(&path)
            .fetch_one(&mut *tx)
            .await?;
        if exists {
            return Err(CatalogError::Invalid(
                "Merge output is already registered".into(),
            ));
        }
        let derived = crate::ingress::register_photo(
            &mut tx,
            &path,
            "dng",
            meta,
            crate::ingress::file_stat(output),
        )
        .await?;
        for (ordinal, source) in sources.iter().enumerate() {
            sqlx::query(
                "INSERT INTO asset_lineage \
                 (derived_asset_id, source_asset_id, source_path, ordinal, role, recipe, engine_version) \
                 VALUES ($1, $2, $3, $4, $7, $5, $6)",
            ).bind(derived).bind(source.asset_id).bind(&source.path).bind(ordinal as i32)
                .bind(recipe).bind(engine_version).bind(role).execute(&mut *tx).await?;
        }
        insert_stack(&mut tx, derived, &ids).await?;
        tx.commit().await?;
        Ok(derived)
    }

    /// The stacks the given photos head: a merge lists its sources in merge
    /// order, stacked or not; any other stack (an imported lrcat one, or one made here)
    /// its members in capture order, and a RAW over its own JPEG or HEIC reads
    /// as that pair ([`crate::raw_pairs::pair_role`]). Page-bounded; master cards
    /// keep virtual copies out of a stack.
    pub async fn merge_stacks(&self, top_ids: &[Uuid]) -> Result<Vec<MergeStack>> {
        if top_ids.len() > 2000 {
            return Err(CatalogError::Invalid("Too many stack ids".into()));
        }
        let merges: Vec<(Uuid, Uuid, String)> = sqlx::query_as(
            "SELECT derived_asset_id, source_asset_id, role FROM asset_lineage \
             WHERE derived_asset_id = ANY($1) AND source_asset_id IS NOT NULL \
             ORDER BY derived_asset_id, ordinal",
        )
        .bind(top_ids)
        .fetch_all(&self.pool)
        .await?;
        let members: Vec<(Uuid, Uuid)> = sqlx::query_as(
            "SELECT s.pick_asset_id, sm.asset_id FROM stack s \
             JOIN stack_member sm ON sm.stack_id = s.id AND sm.asset_id <> s.pick_asset_id \
             JOIN asset a ON a.id = sm.asset_id \
             WHERE s.pick_asset_id = ANY($1) \
             ORDER BY s.pick_asset_id, a.capture_ts NULLS LAST, a.id",
        )
        .bind(top_ids)
        .fetch_all(&self.pool)
        .await?;
        let ids: Vec<Uuid> = merges
            .iter()
            .map(|(_, source, _)| *source)
            .chain(members.iter().flat_map(|(top, member)| [*top, *member]))
            .collect();
        let cards: HashMap<_, _> = self
            .asset_master_cards_by_ids(&ids)
            .await?
            .into_iter()
            .map(|card| (card.asset_id, card))
            .collect();
        let stacked: HashSet<Uuid> = members.iter().map(|(top, _)| *top).collect();
        let mut stacks: Vec<MergeStack> = Vec::new();
        let rows = merges.into_iter().chain(
            members
                .into_iter()
                .map(|(top, member)| (top, member, "stack".to_string())),
        );
        let mut merged = HashSet::new();
        for (top, member, role) in rows {
            if role != "stack" {
                merged.insert(top);
            } else if merged.contains(&top) {
                continue;
            }
            if stacks
                .last()
                .is_none_or(|stack| stack.derived_asset_id != top)
            {
                stacks.push(MergeStack {
                    derived_asset_id: top,
                    role,
                    sources: Vec::new(),
                    stacked: stacked.contains(&top),
                });
            }
            if let Some(card) = cards.get(&member) {
                stacks.last_mut().unwrap().sources.push(card.clone());
            }
        }
        for stack in &mut stacks {
            if stack.role == "stack"
                && let ([member], Some(top)) =
                    (stack.sources.as_slice(), cards.get(&stack.derived_asset_id))
                && let Some(role) = crate::raw_pairs::pair_role(&top.path, &member.path)
            {
                stack.role = role.to_string();
            }
        }
        Ok(stacks)
    }

    /// Unstacking dissolves the stack a photo heads, so every view shows the
    /// rest again. Only a merge can be stacked again: its lineage remembers
    /// the sources. A RAW + JPEG or HEIC pair unstacked here stays two photos
    /// at every rescan.
    pub async fn set_merge_stacked(&self, top_id: Uuid, stacked: bool) -> Result<()> {
        let pairs = self.raw_pairs(&[top_id]).await?;
        let mut tx = self.pool.begin().await?;
        if !stacked {
            for pair in pairs.iter().filter(|pair| pair.raw == top_id) {
                sqlx::query(
                    "INSERT INTO raw_pair_separated (raw_asset_id, image_asset_id) \
                     VALUES ($1, $2) ON CONFLICT DO NOTHING",
                )
                .bind(pair.raw)
                .bind(pair.image)
                .execute(&mut *tx)
                .await?;
            }
        }
        sqlx::query("DELETE FROM stack WHERE pick_asset_id = $1")
            .bind(top_id)
            .execute(&mut *tx)
            .await?;
        if stacked {
            let sources: Vec<Uuid> = sqlx::query_scalar(
                "SELECT source_asset_id FROM asset_lineage \
                 WHERE derived_asset_id = $1 AND source_asset_id IS NOT NULL ORDER BY ordinal",
            )
            .bind(top_id)
            .fetch_all(&mut *tx)
            .await?;
            if sources.is_empty() {
                return Err(CatalogError::Invalid(
                    "Only a merge result can be stacked again".into(),
                ));
            }
            insert_stack(&mut tx, top_id, &sources).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Groups photos into one stack headed by `top`: a stack one of them
    /// headed joins it, and they leave the stacks
    /// they sat in elsewhere. A stack left with nothing under its top goes, and
    /// a RAW pair unstacked by hand and stacked again here is a pair again.
    pub async fn create_stack(&self, top: Uuid, asset_ids: &[Uuid]) -> Result<()> {
        let mut ids: Vec<Uuid> = asset_ids.iter().copied().chain([top]).collect();
        ids.sort_unstable();
        ids.dedup();
        if ids.len() < 2 {
            return Err(CatalogError::Invalid("A stack needs two photos".into()));
        }
        let mut tx = self.pool.begin().await?;
        let mut members: Vec<Uuid> = sqlx::query_scalar(
            "SELECT DISTINCT sm.asset_id FROM stack s \
             JOIN stack_member sm ON sm.stack_id = s.id WHERE s.pick_asset_id = ANY($1)",
        )
        .bind(&ids)
        .fetch_all(&mut *tx)
        .await?;
        members.extend(&ids);
        members.sort_unstable();
        members.dedup();
        sqlx::query("DELETE FROM stack WHERE pick_asset_id = ANY($1)")
            .bind(&ids)
            .execute(&mut *tx)
            .await?;
        let left: Vec<Uuid> = sqlx::query_scalar(
            "DELETE FROM stack_member WHERE asset_id = ANY($1) RETURNING stack_id",
        )
        .bind(&members)
        .fetch_all(&mut *tx)
        .await?;
        sqlx::query(
            "DELETE FROM stack s WHERE s.id = ANY($1) AND NOT EXISTS \
             (SELECT 1 FROM stack_member sm WHERE sm.stack_id = s.id \
              AND sm.asset_id IS DISTINCT FROM s.pick_asset_id)",
        )
        .bind(&left)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "DELETE FROM raw_pair_separated \
             WHERE raw_asset_id = ANY($1) AND image_asset_id = ANY($1)",
        )
        .bind(&members)
        .execute(&mut *tx)
        .await?;
        members.retain(|id| *id != top);
        insert_stack(&mut tx, top, &members).await?;
        tx.commit().await?;
        Ok(())
    }
}

pub(crate) async fn insert_stack(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    top: Uuid,
    members: &[Uuid],
) -> Result<()> {
    let stack = Uuid::now_v7();
    sqlx::query("INSERT INTO stack (id, pick_asset_id) VALUES ($1, $2)")
        .bind(stack)
        .bind(top)
        .execute(&mut **tx)
        .await?;
    sqlx::query("INSERT INTO stack_member (stack_id, asset_id) SELECT $1, unnest($2::uuid[])")
        .bind(stack)
        .bind([vec![top], members.to_vec()].concat())
        .execute(&mut **tx)
        .await?;
    Ok(())
}
