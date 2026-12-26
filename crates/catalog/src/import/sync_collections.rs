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

//! Collection-specific three-way projection for lrcat sync.

use std::collections::{HashMap, HashSet};

use chrono::Utc;
use redlnx_interop::lrcat::{LrcatImageRecord, LrcatSnapshot};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::collection_file::{
    COLLECTION_SCHEMA_VERSION, CollectionFile, CollectionKind, CollectionMember,
    CollectionSourceRef, write_collection_file,
};
use crate::error::{CatalogError, Result};
use crate::store::Store;

use super::sync::{
    FileBackups, LrcatSyncConflict, LrcatSyncSelection, SyncCategory, backup_file_once,
};

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CollectionState {
    name: String,
    parent_external_id: Option<i64>,
    member_external_ids: Vec<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct CollectionChange {
    pub external_collection_id: i64,
    pub collection_id: Uuid,
    pub base: Option<CollectionState>,
    pub local: Option<CollectionState>,
    pub incoming: Option<CollectionState>,
    pub conflict: bool,
    pub adopt_only: bool,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct CollectionUndo {
    external_collection_id: i64,
    collection_id: Uuid,
    prior_header: Option<CollectionHeader>,
    prior_members: Vec<Uuid>,
    prior_link: Option<CollectionLinkSnapshot>,
    prior_source_members: Vec<SourceMemberSnapshot>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct CollectionHeader {
    parent_id: Option<Uuid>,
    name: String,
    origin: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct CollectionLinkSnapshot {
    collection_id: Option<Uuid>,
    baseline_name: Option<String>,
    baseline_parent_external_id: Option<i64>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct SourceMemberSnapshot {
    external_image_global_id: String,
    asset_id: Uuid,
}

#[derive(sqlx::FromRow)]
struct CollectionLinkRow {
    external_collection_id: i64,
    collection_id: Option<Uuid>,
    baseline_name: Option<String>,
    baseline_parent_external_id: Option<i64>,
}

struct DesiredCollectionFile<'a> {
    source_id: Uuid,
    change: &'a CollectionChange,
    state: &'a CollectionState,
    parent_id: Option<Uuid>,
    member_ids: &'a [Uuid],
}

pub(super) async fn prepare(
    store: &Store,
    source_id: Uuid,
    snapshot: &LrcatSnapshot,
) -> Result<(Vec<CollectionChange>, Vec<LrcatSyncConflict>)> {
    let links = sqlx::query_as::<_, CollectionLinkRow>(
        "SELECT external_collection_id, collection_id, baseline_name, \
                baseline_parent_external_id \
         FROM catalog_collection_source WHERE source_id = $1 \
         ORDER BY external_collection_id",
    )
    .bind(source_id)
    .fetch_all(&store.pool)
    .await?;
    let link_by_external: HashMap<i64, &CollectionLinkRow> = links
        .iter()
        .map(|link| (link.external_collection_id, link))
        .collect();
    let baseline_members = load_baseline_members(&store.pool, source_id).await?;
    let local_states = load_local_states(&store.pool, source_id, &links).await?;
    let incoming_states = incoming_states(snapshot);

    let mut changes = Vec::new();
    let mut conflicts = Vec::new();
    let mut seen = HashSet::new();
    for (external_id, incoming) in incoming_states {
        seen.insert(external_id);
        match link_by_external.get(&external_id).copied() {
            None => changes.push(CollectionChange {
                external_collection_id: external_id,
                collection_id: Uuid::now_v7(),
                base: None,
                local: None,
                incoming: Some(incoming),
                conflict: false,
                adopt_only: false,
            }),
            Some(link) => {
                let Some(collection_id) = link.collection_id else {
                    changes.push(CollectionChange {
                        external_collection_id: external_id,
                        collection_id: Uuid::now_v7(),
                        base: None,
                        local: None,
                        incoming: Some(incoming),
                        conflict: false,
                        adopt_only: false,
                    });
                    continue;
                };
                let local = local_states.get(&external_id).cloned();
                let base = link.baseline_name.as_ref().map(|name| CollectionState {
                    name: name.clone(),
                    parent_external_id: link.baseline_parent_external_id,
                    member_external_ids: baseline_members
                        .get(&external_id)
                        .cloned()
                        .unwrap_or_default(),
                });
                if base.is_none() {
                    changes.push(CollectionChange {
                        external_collection_id: external_id,
                        collection_id,
                        base: None,
                        local,
                        incoming: Some(incoming),
                        conflict: false,
                        adopt_only: true,
                    });
                    continue;
                }
                let base_value = base.clone().expect("checked above");
                if incoming == base_value {
                    continue;
                }
                let is_conflict = local
                    .as_ref()
                    .is_some_and(|local| local != &base_value && local != &incoming);
                let change = CollectionChange {
                    external_collection_id: external_id,
                    collection_id,
                    base,
                    local: local.clone(),
                    incoming: Some(incoming.clone()),
                    conflict: is_conflict,
                    adopt_only: false,
                };
                if is_conflict {
                    conflicts.push(conflict(&change));
                }
                changes.push(change);
            }
        }
    }

    for link in links {
        if seen.contains(&link.external_collection_id) {
            continue;
        }
        let (Some(collection_id), Some(name)) = (link.collection_id, link.baseline_name.clone())
        else {
            continue;
        };
        let base = CollectionState {
            name,
            parent_external_id: link.baseline_parent_external_id,
            member_external_ids: baseline_members
                .get(&link.external_collection_id)
                .cloned()
                .unwrap_or_default(),
        };
        let local = local_states.get(&link.external_collection_id).cloned();
        let is_conflict = local.as_ref().is_some_and(|local| local != &base);
        let change = CollectionChange {
            external_collection_id: link.external_collection_id,
            collection_id,
            base: Some(base),
            local,
            incoming: None,
            conflict: is_conflict,
            adopt_only: false,
        };
        if is_conflict {
            conflicts.push(conflict(&change));
        }
        changes.push(change);
    }
    Ok((changes, conflicts))
}

fn incoming_states(snapshot: &LrcatSnapshot) -> HashMap<i64, CollectionState> {
    let image_by_local: HashMap<i64, &LrcatImageRecord> = snapshot
        .images
        .iter()
        .map(|image| (image.image_id, image))
        .collect();
    let mut members = HashMap::<i64, HashSet<String>>::new();
    for (collection_id, image_id) in &snapshot.collection_tree.memberships {
        let Some(image) = image_by_local.get(image_id).copied() else {
            continue;
        };
        let master = image
            .master_image
            .and_then(|master| image_by_local.get(&master).copied())
            .unwrap_or(image);
        members
            .entry(*collection_id)
            .or_default()
            .insert(master.external_id.clone());
    }
    snapshot
        .collection_tree
        .collections
        .iter()
        .map(|(id, parent, name)| {
            let mut member_external_ids: Vec<String> =
                members.remove(id).unwrap_or_default().into_iter().collect();
            member_external_ids.sort();
            (
                *id,
                CollectionState {
                    name: name.clone(),
                    parent_external_id: *parent,
                    member_external_ids,
                },
            )
        })
        .collect()
}

async fn load_baseline_members(
    pool: &sqlx::PgPool,
    source_id: Uuid,
) -> Result<HashMap<i64, Vec<String>>> {
    let rows: Vec<(i64, String)> = sqlx::query_as(
        "SELECT external_collection_id, external_image_global_id \
         FROM catalog_collection_member_source WHERE source_id = $1 \
         ORDER BY external_collection_id, external_image_global_id",
    )
    .bind(source_id)
    .fetch_all(pool)
    .await?;
    let mut result = HashMap::<i64, Vec<String>>::new();
    for (collection, image) in rows {
        result.entry(collection).or_default().push(image);
    }
    Ok(result)
}

async fn load_local_states(
    pool: &sqlx::PgPool,
    source_id: Uuid,
    links: &[CollectionLinkRow],
) -> Result<HashMap<i64, CollectionState>> {
    let parent_external: HashMap<Uuid, i64> = links
        .iter()
        .filter_map(|link| {
            link.collection_id
                .map(|id| (id, link.external_collection_id))
        })
        .collect();
    let collection_ids: Vec<Uuid> = parent_external.keys().copied().collect();
    let headers: HashMap<Uuid, (String, Option<Uuid>)> =
        sqlx::query_as::<_, (Uuid, String, Option<Uuid>)>(
            "SELECT id, name, parent_id FROM collection WHERE id = ANY($1)",
        )
        .bind(&collection_ids)
        .fetch_all(pool)
        .await?
        .into_iter()
        .map(|(id, name, parent_id)| (id, (name, parent_id)))
        .collect();
    let rows: Vec<(Uuid, Uuid, Option<String>)> = sqlx::query_as(
        "SELECT cm.collection_id, cm.asset_id, ( \
             SELECT cas.external_global_id FROM catalog_asset_source cas \
             LEFT JOIN variant v ON v.id = cas.variant_id \
             WHERE cas.source_id = $2 AND cas.asset_id = cm.asset_id \
               AND cas.external_global_id IS NOT NULL \
             ORDER BY (v.kind = 'master') DESC, cas.external_image_id LIMIT 1 \
         ) \
         FROM collection_member cm WHERE cm.collection_id = ANY($1)",
    )
    .bind(&collection_ids)
    .bind(source_id)
    .fetch_all(pool)
    .await?;
    let mut members_by_collection = HashMap::<Uuid, Vec<String>>::new();
    for (collection_id, asset_id, external) in rows {
        members_by_collection
            .entry(collection_id)
            .or_default()
            .push(external.unwrap_or_else(|| format!("asset:{asset_id}")));
    }
    let mut states = HashMap::new();
    for link in links {
        let Some(collection_id) = link.collection_id else {
            continue;
        };
        let Some((name, parent_id)) = headers.get(&collection_id).cloned() else {
            continue;
        };
        let mut members = members_by_collection
            .get(&collection_id)
            .cloned()
            .unwrap_or_default();
        members.sort();
        members.dedup();
        states.insert(
            link.external_collection_id,
            CollectionState {
                name,
                parent_external_id: parent_id.and_then(|id| parent_external.get(&id).copied()),
                member_external_ids: members,
            },
        );
    }
    Ok(states)
}

fn conflict(change: &CollectionChange) -> LrcatSyncConflict {
    LrcatSyncConflict {
        id: conflict_id(change.external_collection_id),
        asset_id: None,
        path: None,
        category: SyncCategory::Collections,
        base: serde_json::to_value(&change.base).unwrap_or(serde_json::Value::Null),
        local: serde_json::to_value(&change.local).unwrap_or(serde_json::Value::Null),
        incoming: serde_json::to_value(&change.incoming).unwrap_or(serde_json::Value::Null),
    }
}

fn conflict_id(external_collection_id: i64) -> String {
    format!("collection:{external_collection_id}:collections")
}

fn use_lrcat(selection: &LrcatSyncSelection, change: &CollectionChange) -> bool {
    selection
        .use_lrcat_categories
        .contains(&SyncCategory::Collections)
        || selection
            .use_lrcat_conflicts
            .iter()
            .any(|id| id == &conflict_id(change.external_collection_id))
}

pub(super) async fn ensure_fresh(
    pool: &sqlx::PgPool,
    source_id: Uuid,
    changes: &[CollectionChange],
    selection: &LrcatSyncSelection,
) -> Result<()> {
    if !selection.collections {
        return Ok(());
    }
    let links = sqlx::query_as::<_, CollectionLinkRow>(
        "SELECT external_collection_id, collection_id, baseline_name, \
                baseline_parent_external_id \
         FROM catalog_collection_source WHERE source_id = $1 \
         ORDER BY external_collection_id",
    )
    .bind(source_id)
    .fetch_all(pool)
    .await?;
    let local_states = load_local_states(pool, source_id, &links).await?;
    for change in changes {
        let will_replace = !change.adopt_only && (!change.conflict || use_lrcat(selection, change));
        if will_replace && local_states.get(&change.external_collection_id).cloned() != change.local
        {
            return Err(CatalogError::Invalid(
                "a RedLnx collection changed after the sync review; prepare the sync again"
                    .to_string(),
            ));
        }
    }
    Ok(())
}

pub(super) async fn apply(
    store: &Store,
    tx: &mut PgConnection,
    source_id: Uuid,
    changes: &[CollectionChange],
    selection: &LrcatSyncSelection,
    backups: &mut FileBackups,
) -> Result<(usize, usize, Vec<CollectionUndo>)> {
    let mut applied = 0usize;
    let mut kept = 0usize;
    let mut undo = Vec::new();
    let parent_ids: HashMap<i64, Uuid> = changes
        .iter()
        .map(|change| (change.external_collection_id, change.collection_id))
        .chain(
            sqlx::query_as::<_, (i64, Option<Uuid>)>(
                "SELECT external_collection_id, collection_id \
                 FROM catalog_collection_source WHERE source_id = $1",
            )
            .bind(source_id)
            .fetch_all(&mut *tx)
            .await?
            .into_iter()
            .filter_map(|(external, id)| id.map(|id| (external, id))),
        )
        .collect();
    let snapshot = load_undo_snapshot(
        tx,
        source_id,
        changes
            .iter()
            .filter(|change| change.adopt_only || selection.collections),
    )
    .await?;
    let mut incoming_assets = load_incoming_assets(
        tx,
        source_id,
        changes.iter().filter(|change| {
            !change.adopt_only
                && selection.collections
                && (!change.conflict || use_lrcat(selection, change))
        }),
    )
    .await?;
    // Collections deleted so far: their children's parent is already NULL
    // when a later change snapshots its undo.
    let mut deleted = HashSet::new();

    for change in changes {
        if change.adopt_only {
            undo.push(snapshot.undo(change, &deleted));
            update_baseline(tx, source_id, change, change.incoming.as_ref()).await?;
            continue;
        }
        if !selection.collections {
            continue;
        }
        undo.push(snapshot.undo(change, &deleted));
        if change.conflict && !use_lrcat(selection, change) {
            update_baseline(tx, source_id, change, change.incoming.as_ref()).await?;
            kept += 1;
            continue;
        }

        match &change.incoming {
            Some(incoming) => {
                let desired_members = snapshot.desired_members(
                    change,
                    incoming_assets
                        .remove(&change.external_collection_id)
                        .unwrap_or_default(),
                );
                let parent_id = incoming
                    .parent_external_id
                    .and_then(|external| parent_ids.get(&external).copied());
                write_desired_file(
                    store,
                    tx,
                    &DesiredCollectionFile {
                        source_id,
                        change,
                        state: incoming,
                        parent_id,
                        member_ids: &desired_members,
                    },
                    backups,
                )
                .await?;
                sqlx::query(
                    "INSERT INTO collection (id, parent_id, name, origin) \
                     VALUES ($1, NULL, $2, 'lrcat') \
                     ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name",
                )
                .bind(change.collection_id)
                .bind(&incoming.name)
                .execute(&mut *tx)
                .await?;
                sqlx::query("DELETE FROM collection_member WHERE collection_id = $1")
                    .bind(change.collection_id)
                    .execute(&mut *tx)
                    .await?;
                if !desired_members.is_empty() {
                    sqlx::query(
                        "INSERT INTO collection_member (collection_id, asset_id) \
                         SELECT $1, unnest($2::uuid[]) ON CONFLICT DO NOTHING",
                    )
                    .bind(change.collection_id)
                    .bind(&desired_members)
                    .execute(&mut *tx)
                    .await?;
                }
                sqlx::query("UPDATE collection SET parent_id = $2 WHERE id = $1")
                    .bind(change.collection_id)
                    .bind(parent_id)
                    .execute(&mut *tx)
                    .await?;
                update_baseline(tx, source_id, change, Some(incoming)).await?;
                applied += 1;
            }
            None => {
                if let Some(dir) = &store.collections_dir {
                    let path = dir.join(format!(
                        "{}.{}",
                        change.collection_id,
                        crate::collection_file::COLLECTION_FILE_EXT
                    ));
                    backup_file_once(backups, &path)?;
                    match std::fs::remove_file(&path) {
                        Ok(()) => {}
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                        Err(error) => return Err(error.into()),
                    }
                    backups.wrote(&path)?;
                }
                sqlx::query("UPDATE collection SET parent_id = NULL WHERE parent_id = $1")
                    .bind(change.collection_id)
                    .execute(&mut *tx)
                    .await?;
                sqlx::query("DELETE FROM collection WHERE id = $1")
                    .bind(change.collection_id)
                    .execute(&mut *tx)
                    .await?;
                deleted.insert(change.collection_id);
                update_baseline(tx, source_id, change, None).await?;
                applied += 1;
            }
        }
    }
    rebuild_closure(tx).await?;
    Ok((applied, kept, undo))
}

/// Assets of each change's lrcat members, by external collection id.
async fn load_incoming_assets<'a>(
    tx: &mut PgConnection,
    source_id: Uuid,
    changes: impl Iterator<Item = &'a CollectionChange>,
) -> Result<HashMap<i64, Vec<Uuid>>> {
    let (collections, globals): (Vec<i64>, Vec<&str>) = changes
        .filter_map(|change| {
            change
                .incoming
                .as_ref()
                .map(|incoming| (change.external_collection_id, incoming))
        })
        .flat_map(|(external, incoming)| {
            incoming
                .member_external_ids
                .iter()
                .map(move |global| (external, global.as_str()))
        })
        .unzip();
    let mut assets = HashMap::<i64, Vec<Uuid>>::new();
    if collections.is_empty() {
        return Ok(assets);
    }
    let rows: Vec<(i64, Uuid)> = sqlx::query_as(
        "SELECT DISTINCT m.external_collection_id, cas.asset_id \
         FROM unnest($2::bigint[], $3::text[]) AS m(external_collection_id, global_id) \
         JOIN catalog_asset_source cas \
           ON cas.source_id = $1 AND cas.external_global_id = m.global_id",
    )
    .bind(source_id)
    .bind(&collections)
    .bind(&globals)
    .fetch_all(&mut *tx)
    .await?;
    for (external, asset_id) in rows {
        assets.entry(external).or_default().push(asset_id);
    }
    Ok(assets)
}

async fn write_desired_file(
    store: &Store,
    tx: &mut PgConnection,
    desired: &DesiredCollectionFile<'_>,
    backups: &mut FileBackups,
) -> Result<()> {
    let Some(dir) = &store.collections_dir else {
        return Ok(());
    };
    let path = dir.join(format!(
        "{}.{}",
        desired.change.collection_id,
        crate::collection_file::COLLECTION_FILE_EXT
    ));
    backup_file_once(backups, &path)?;
    let members = members_for_assets(tx, desired.member_ids).await?;
    let mut source_refs: Vec<CollectionSourceRef> = sqlx::query_as::<_, (Uuid, i64)>(
        "SELECT source_id, external_collection_id FROM catalog_collection_source \
         WHERE collection_id = $1 AND source_id != $2",
    )
    .bind(desired.change.collection_id)
    .bind(desired.source_id)
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .map(|(source_id, external_id)| CollectionSourceRef {
        source_id,
        external_id,
    })
    .collect();
    source_refs.push(CollectionSourceRef {
        source_id: desired.source_id,
        external_id: desired.change.external_collection_id,
    });
    source_refs.sort_by_key(|source| (source.source_id, source.external_id));
    source_refs.dedup();
    // The lrcat catalog owns name, hierarchy and membership; everything the
    // photographer chose here (cover, order, pin/colour/icon) is carried over
    // from the file a sync must not overwrite.
    let previous = path
        .exists()
        .then(|| crate::collection_file::read_collection_file(&path).ok())
        .flatten();
    write_collection_file(
        dir,
        &CollectionFile {
            schema_version: COLLECTION_SCHEMA_VERSION,
            id: desired.change.collection_id,
            name: desired.state.name.clone(),
            parent_id: desired.parent_id,
            origin: "lrcat".to_string(),
            source_refs,
            kind: CollectionKind::Manual,
            updated_ts: Utc::now(),
            members,
            query: None,
            cover: previous.as_ref().and_then(|file| file.cover.clone()),
            sort_index: previous.as_ref().map_or(0, |file| file.sort_index),
            style: previous.map(|file| file.style).unwrap_or_default(),
        },
    )?;
    backups.wrote(&path)
}

async fn members_for_assets(
    tx: &mut PgConnection,
    asset_ids: &[Uuid],
) -> Result<Vec<CollectionMember>> {
    if asset_ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows: Vec<(Option<Vec<u8>>, String)> = sqlx::query_as(
        "SELECT f.content_fingerprint, f.path FROM asset a \
         JOIN file f ON f.id = COALESCE(a.primary_file_id, \
             (SELECT id FROM file WHERE asset_id = a.id ORDER BY kind, id LIMIT 1)) \
         WHERE a.id = ANY($1) ORDER BY f.path",
    )
    .bind(asset_ids)
    .fetch_all(&mut *tx)
    .await?;
    Ok(rows
        .into_iter()
        .map(crate::collection_file::member_from_row)
        .collect())
}

async fn update_baseline(
    tx: &mut PgConnection,
    source_id: Uuid,
    change: &CollectionChange,
    incoming: Option<&CollectionState>,
) -> Result<()> {
    match incoming {
        Some(incoming) => {
            sqlx::query(
                "INSERT INTO catalog_collection_source \
                 (source_id, external_collection_id, collection_id, baseline_name, \
                  baseline_parent_external_id, last_seen_ts) \
                 VALUES ($1, $2, $3, $4, $5, now()) \
                 ON CONFLICT (source_id, external_collection_id) DO UPDATE SET \
                   collection_id = EXCLUDED.collection_id, baseline_name = EXCLUDED.baseline_name, \
                   baseline_parent_external_id = EXCLUDED.baseline_parent_external_id, \
                   last_seen_ts = now()",
            )
            .bind(source_id)
            .bind(change.external_collection_id)
            .bind(change.collection_id)
            .bind(&incoming.name)
            .bind(incoming.parent_external_id)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "DELETE FROM catalog_collection_member_source \
                 WHERE source_id = $1 AND external_collection_id = $2",
            )
            .bind(source_id)
            .bind(change.external_collection_id)
            .execute(&mut *tx)
            .await?;
            if !incoming.member_external_ids.is_empty() {
                sqlx::query(
                    "INSERT INTO catalog_collection_member_source \
                     (source_id, external_collection_id, external_image_global_id, asset_id, last_seen_ts) \
                     SELECT $1, $2, cas.external_global_id, cas.asset_id, now() \
                     FROM catalog_asset_source cas \
                     WHERE cas.source_id = $1 AND cas.external_global_id = ANY($3) \
                     ON CONFLICT (source_id, external_collection_id, external_image_global_id) \
                     DO UPDATE SET asset_id = EXCLUDED.asset_id, last_seen_ts = now()",
                )
                .bind(source_id)
                .bind(change.external_collection_id)
                .bind(&incoming.member_external_ids)
                .execute(&mut *tx)
                .await?;
            }
        }
        None => {
            sqlx::query(
                "UPDATE catalog_collection_source SET collection_id = NULL, last_seen_ts = now() \
                 WHERE source_id = $1 AND external_collection_id = $2",
            )
            .bind(source_id)
            .bind(change.external_collection_id)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "DELETE FROM catalog_collection_member_source \
                 WHERE source_id = $1 AND external_collection_id = $2",
            )
            .bind(source_id)
            .bind(change.external_collection_id)
            .execute(&mut *tx)
            .await?;
        }
    }
    Ok(())
}

/// The prior state of every change's collection, read once before any is
/// applied. A change writes only its own collection and links (the ids are one
/// per lrcat collection), so this is what each would read just before it
/// applies, except a parent deleted earlier in the loop (see `undo`).
#[derive(Default)]
struct UndoSnapshot {
    headers: HashMap<Uuid, CollectionHeader>,
    members: HashMap<Uuid, Vec<Uuid>>,
    links: HashMap<i64, CollectionLinkSnapshot>,
    source_members: HashMap<i64, Vec<SourceMemberSnapshot>>,
}

impl UndoSnapshot {
    fn undo(&self, change: &CollectionChange, deleted: &HashSet<Uuid>) -> CollectionUndo {
        let prior_header = self
            .headers
            .get(&change.collection_id)
            .cloned()
            .map(|mut header| {
                header.parent_id = header.parent_id.filter(|parent| !deleted.contains(parent));
                header
            });
        CollectionUndo {
            external_collection_id: change.external_collection_id,
            collection_id: change.collection_id,
            prior_header,
            prior_members: self
                .members
                .get(&change.collection_id)
                .cloned()
                .unwrap_or_default(),
            prior_link: self.links.get(&change.external_collection_id).cloned(),
            prior_source_members: self
                .source_members
                .get(&change.external_collection_id)
                .cloned()
                .unwrap_or_default(),
        }
    }

    /// The lrcat members plus the ones the photographer added here: current
    /// members this source never put in.
    fn desired_members(&self, change: &CollectionChange, incoming_assets: Vec<Uuid>) -> Vec<Uuid> {
        let prior_source_assets: HashSet<Uuid> = self
            .source_members
            .get(&change.external_collection_id)
            .into_iter()
            .flatten()
            .map(|member| member.asset_id)
            .collect();
        let mut desired: HashSet<Uuid> = incoming_assets.into_iter().collect();
        desired.extend(
            self.members
                .get(&change.collection_id)
                .into_iter()
                .flatten()
                .copied()
                .filter(|id| !prior_source_assets.contains(id)),
        );
        let mut desired: Vec<Uuid> = desired.into_iter().collect();
        desired.sort();
        desired
    }
}

async fn load_undo_snapshot<'a>(
    tx: &mut PgConnection,
    source_id: Uuid,
    changes: impl Iterator<Item = &'a CollectionChange>,
) -> Result<UndoSnapshot> {
    let (collection_ids, external_ids): (Vec<Uuid>, Vec<i64>) = changes
        .map(|change| (change.collection_id, change.external_collection_id))
        .unzip();
    let mut snapshot = UndoSnapshot::default();
    if collection_ids.is_empty() {
        return Ok(snapshot);
    }
    snapshot.headers = sqlx::query_as::<_, (Uuid, Option<Uuid>, String, String)>(
        "SELECT id, parent_id, name, origin FROM collection WHERE id = ANY($1)",
    )
    .bind(&collection_ids)
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .map(|(id, parent_id, name, origin)| {
        (
            id,
            CollectionHeader {
                parent_id,
                name,
                origin,
            },
        )
    })
    .collect();
    let members: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT collection_id, asset_id FROM collection_member \
         WHERE collection_id = ANY($1) ORDER BY collection_id, asset_id",
    )
    .bind(&collection_ids)
    .fetch_all(&mut *tx)
    .await?;
    for (collection_id, asset_id) in members {
        snapshot
            .members
            .entry(collection_id)
            .or_default()
            .push(asset_id);
    }
    snapshot.links = sqlx::query_as::<_, (i64, Option<Uuid>, Option<String>, Option<i64>)>(
        "SELECT external_collection_id, collection_id, baseline_name, \
                baseline_parent_external_id \
         FROM catalog_collection_source \
         WHERE source_id = $1 AND external_collection_id = ANY($2)",
    )
    .bind(source_id)
    .bind(&external_ids)
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .map(
        |(external, collection_id, baseline_name, baseline_parent_external_id)| {
            (
                external,
                CollectionLinkSnapshot {
                    collection_id,
                    baseline_name,
                    baseline_parent_external_id,
                },
            )
        },
    )
    .collect();
    let source_members: Vec<(i64, String, Uuid)> = sqlx::query_as(
        "SELECT external_collection_id, external_image_global_id, asset_id \
         FROM catalog_collection_member_source \
         WHERE source_id = $1 AND external_collection_id = ANY($2)",
    )
    .bind(source_id)
    .bind(&external_ids)
    .fetch_all(&mut *tx)
    .await?;
    for (external, external_image_global_id, asset_id) in source_members {
        snapshot
            .source_members
            .entry(external)
            .or_default()
            .push(SourceMemberSnapshot {
                external_image_global_id,
                asset_id,
            });
    }
    Ok(snapshot)
}

pub(super) async fn restore(
    tx: &mut PgConnection,
    source_id: Uuid,
    entries: &[CollectionUndo],
) -> Result<()> {
    for entry in entries.iter().rev() {
        match &entry.prior_header {
            Some(header) => {
                sqlx::query(
                    "INSERT INTO collection (id, parent_id, name, origin) \
                     VALUES ($1, NULL, $2, $3) ON CONFLICT (id) DO UPDATE SET \
                       parent_id = NULL, name = EXCLUDED.name, origin = EXCLUDED.origin",
                )
                .bind(entry.collection_id)
                .bind(&header.name)
                .bind(&header.origin)
                .execute(&mut *tx)
                .await?;
                sqlx::query("DELETE FROM collection_member WHERE collection_id = $1")
                    .bind(entry.collection_id)
                    .execute(&mut *tx)
                    .await?;
                if !entry.prior_members.is_empty() {
                    sqlx::query(
                        "INSERT INTO collection_member (collection_id, asset_id) \
                         SELECT $1, unnest($2::uuid[]) ON CONFLICT DO NOTHING",
                    )
                    .bind(entry.collection_id)
                    .bind(&entry.prior_members)
                    .execute(&mut *tx)
                    .await?;
                }
                sqlx::query("UPDATE collection SET parent_id = $2 WHERE id = $1")
                    .bind(entry.collection_id)
                    .bind(header.parent_id)
                    .execute(&mut *tx)
                    .await?;
            }
            None => {
                sqlx::query("UPDATE collection SET parent_id = NULL WHERE parent_id = $1")
                    .bind(entry.collection_id)
                    .execute(&mut *tx)
                    .await?;
                sqlx::query("DELETE FROM collection WHERE id = $1")
                    .bind(entry.collection_id)
                    .execute(&mut *tx)
                    .await?;
            }
        }
        sqlx::query(
            "DELETE FROM catalog_collection_source \
             WHERE source_id = $1 AND external_collection_id = $2",
        )
        .bind(source_id)
        .bind(entry.external_collection_id)
        .execute(&mut *tx)
        .await?;
        if let Some(link) = &entry.prior_link {
            sqlx::query(
                "INSERT INTO catalog_collection_source \
                 (source_id, external_collection_id, collection_id, baseline_name, \
                  baseline_parent_external_id, last_seen_ts) \
                 VALUES ($1, $2, $3, $4, $5, now())",
            )
            .bind(source_id)
            .bind(entry.external_collection_id)
            .bind(link.collection_id)
            .bind(&link.baseline_name)
            .bind(link.baseline_parent_external_id)
            .execute(&mut *tx)
            .await?;
        }
        sqlx::query(
            "DELETE FROM catalog_collection_member_source \
             WHERE source_id = $1 AND external_collection_id = $2",
        )
        .bind(source_id)
        .bind(entry.external_collection_id)
        .execute(&mut *tx)
        .await?;
        for member in &entry.prior_source_members {
            sqlx::query(
                "INSERT INTO catalog_collection_member_source \
                 (source_id, external_collection_id, external_image_global_id, asset_id) \
                 VALUES ($1, $2, $3, $4)",
            )
            .bind(source_id)
            .bind(entry.external_collection_id)
            .bind(&member.external_image_global_id)
            .bind(member.asset_id)
            .execute(&mut *tx)
            .await?;
        }
    }
    rebuild_closure(tx).await
}

async fn rebuild_closure(tx: &mut PgConnection) -> Result<()> {
    sqlx::query("DELETE FROM collection_closure")
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO collection_closure (ancestor, descendant, depth) \
         WITH RECURSIVE up AS ( \
           SELECT id AS descendant, id AS ancestor, 0 AS depth FROM collection \
           UNION ALL \
           SELECT up.descendant, c.parent_id, up.depth + 1 \
           FROM up JOIN collection c ON c.id = up.ancestor \
           WHERE c.parent_id IS NOT NULL) \
         SELECT ancestor, descendant, depth FROM up",
    )
    .execute(&mut *tx)
    .await?;
    Ok(())
}
