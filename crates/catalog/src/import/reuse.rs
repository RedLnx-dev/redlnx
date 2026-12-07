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

//! Natural-key identity for the trees an import carries: without it `map_import`
//! mints fresh uuids, the `ON CONFLICT DO NOTHING` primary keys never fire, and
//! re-importing a catalog the store already holds doubles collections, keywords
//! and stacks in silence. Keys: the root→leaf name path for collection (origin
//! `lrcat` only) and keyword, the member-asset set for stack. Ties go to the
//! oldest node — the tie-break `keywords::resolve_path` applies segment by segment.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::Hash;

use sqlx::PgPool;
use uuid::Uuid;

use crate::error::Result;

#[derive(Debug, Clone, Default)]
pub(crate) struct ExistingTrees {
    pub collections: HashMap<Vec<String>, Uuid>,
    pub keywords: HashMap<Vec<String>, Uuid>,
    pub stacks: HashMap<BTreeSet<Uuid>, Uuid>,
}

pub(crate) async fn load_existing_trees(pool: &PgPool) -> Result<ExistingTrees> {
    let collections: Vec<(Uuid, Option<Uuid>, String)> = sqlx::query_as(
        "SELECT id, parent_id, name FROM collection \
         WHERE origin = 'lrcat' AND kind = 'manual' ORDER BY id",
    )
    .fetch_all(pool)
    .await?;
    let keywords: Vec<(Uuid, Option<Uuid>, String)> =
        sqlx::query_as("SELECT id, parent_id, name FROM keyword ORDER BY id")
            .fetch_all(pool)
            .await?;
    let stack_members: Vec<(Uuid, Uuid)> =
        sqlx::query_as("SELECT stack_id, asset_id FROM stack_member ORDER BY stack_id")
            .fetch_all(pool)
            .await?;
    Ok(ExistingTrees {
        collections: nodes_by_path(&collections),
        keywords: nodes_by_path(&keywords),
        stacks: stacks_by_members(&stack_members),
    })
}

/// Root→leaf name path of every node. A node whose parent is absent from
/// `nodes` — a scoped import, a collection hanging off a native one — or that
/// sits on a parent cycle has no path and is omitted.
pub(crate) fn paths_by_node<K: Copy + Eq + Hash>(
    nodes: &[(K, Option<K>, String)],
) -> HashMap<K, Vec<String>> {
    let by_id: HashMap<K, (Option<K>, &str)> = nodes
        .iter()
        .map(|(id, parent, name)| (*id, (*parent, name.as_str())))
        .collect();
    nodes
        .iter()
        .filter_map(|(id, _, _)| Some((*id, path_of(*id, &by_id)?)))
        .collect()
}

fn path_of<K: Copy + Eq + Hash>(
    id: K,
    by_id: &HashMap<K, (Option<K>, &str)>,
) -> Option<Vec<String>> {
    let mut path = Vec::new();
    let mut at = Some(id);
    while let Some(current) = at {
        if path.len() > by_id.len() {
            return None;
        }
        let (parent, name) = by_id.get(&current)?;
        path.push((*name).to_string());
        at = *parent;
    }
    path.reverse();
    Some(path)
}

/// `rows` must arrive oldest-first: the first node reaching a path keeps it, so
/// a store already holding sibling duplicates converges instead of forking.
fn nodes_by_path(rows: &[(Uuid, Option<Uuid>, String)]) -> HashMap<Vec<String>, Uuid> {
    let paths = paths_by_node(rows);
    let mut by_path: HashMap<Vec<String>, Uuid> = HashMap::new();
    for (id, _, _) in rows {
        if let Some(path) = paths.get(id) {
            by_path.entry(path.clone()).or_insert(*id);
        }
    }
    by_path
}

fn stacks_by_members(rows: &[(Uuid, Uuid)]) -> HashMap<BTreeSet<Uuid>, Uuid> {
    let mut members: BTreeMap<Uuid, BTreeSet<Uuid>> = BTreeMap::new();
    for (stack_id, asset_id) in rows {
        members.entry(*stack_id).or_default().insert(*asset_id);
    }
    let mut by_members = HashMap::new();
    for (stack_id, set) in members {
        by_members.entry(set).or_insert(stack_id);
    }
    by_members
}
