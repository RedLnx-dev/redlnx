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

//! Raw collection tree + memberships from `AgLibraryCollection` /
//! `AgLibraryCollectionImage`, for the catalog import. This is the raw
//! hierarchy (ids + parents), unlike the develop-scoped flat
//! `collection_names` on each record. Missing tables degrade to empty.

use std::collections::HashSet;
use std::path::Path;

use rusqlite::Connection;

use crate::lrcat::blob_parse::{
    extract_named_table_block, lua_table_entries_to_attrs, split_top_level_table_entries,
};
use crate::lrcat::catalog::{has_table, open_catalog, pick_column, quote_ident, table_columns};
use crate::lrcat::keywords::{load_id_pair_rows, load_id_parent_name_rows};
use crate::lrcat::types::{LrcatCollectionTree, LrcatSmartCollection, LrcatSmartRule};

const SMART_CREATION_ID: &str = "com.adobe.ag.library.smart_collection";

pub fn load_collection_tree(catalog_path: &Path) -> Result<LrcatCollectionTree, String> {
    let conn = open_catalog(catalog_path)?;
    load_collection_tree_from_connection(&conn)
}

pub(crate) fn load_collection_tree_from_connection(
    conn: &Connection,
) -> Result<LrcatCollectionTree, String> {
    const COLLECTION_TABLE: &str = "AgLibraryCollection";
    const MEMBERSHIP_TABLE: &str = "AgLibraryCollectionImage";
    if !has_table(conn, COLLECTION_TABLE)? {
        return Ok(LrcatCollectionTree::default());
    }

    let columns = table_columns(conn, COLLECTION_TABLE)?;
    let (Some(id_col), Some(name_col)) = (
        pick_column(&columns, &["id_local", "id"]),
        pick_column(&columns, &["name"]),
    ) else {
        return Ok(LrcatCollectionTree::default());
    };
    let parent_expr = pick_column(&columns, &["parent", "parentId", "parent_id"])
        .map(|column| quote_ident(&column))
        .unwrap_or_else(|| "NULL".to_string());

    let creation_col = pick_column(&columns, &["creationId"]).map(|column| quote_ident(&column));
    let query = format!(
        "SELECT {id}, {parent_expr}, {name} FROM {table}{filter}",
        id = quote_ident(&id_col),
        name = quote_ident(&name_col),
        table = quote_ident(COLLECTION_TABLE),
        filter = creation_col
            .as_ref()
            .map(|column| format!(" WHERE COALESCE({column}, '') <> '{SMART_CREATION_ID}'"))
            .unwrap_or_default(),
    );
    let collections = load_id_parent_name_rows(conn, &query)?;
    let smart_collections = match creation_col {
        Some(creation_col) if has_table(conn, "AgLibraryCollectionContent")? => {
            load_smart_collections(conn, &id_col, &parent_expr, &name_col, &creation_col)?
        }
        _ => Vec::new(),
    };

    let mut memberships = Vec::new();
    if has_table(conn, MEMBERSHIP_TABLE)? {
        let membership_columns = table_columns(conn, MEMBERSHIP_TABLE)?;
        if let (Some(collection_col), Some(image_col)) = (
            pick_column(&membership_columns, &["collection", "collectionId"]),
            pick_column(&membership_columns, &["image", "imageId", "image_id"]),
        ) {
            let query = format!(
                "SELECT {collection}, {image} FROM {table}",
                collection = quote_ident(&collection_col),
                image = quote_ident(&image_col),
                table = quote_ident(MEMBERSHIP_TABLE),
            );
            memberships = load_id_pair_rows(conn, &query)?;
        }
    }

    let known: HashSet<i64> = collections.iter().map(|(id, _, _)| *id).collect();
    memberships.retain(|(collection_id, _)| known.contains(collection_id));

    Ok(LrcatCollectionTree {
        collections,
        memberships,
        smart_collections,
    })
}

fn load_smart_collections(
    conn: &Connection,
    id_col: &str,
    parent_expr: &str,
    name_col: &str,
    creation_col: &str,
) -> Result<Vec<LrcatSmartCollection>, String> {
    let query = format!(
        "SELECT c.{id}, {parent}, c.{name}, cc.content FROM AgLibraryCollection c \
         JOIN AgLibraryCollectionContent cc ON cc.collection = c.{id} \
         AND cc.owningModule = 'ag.library.smart_collection' \
         WHERE c.{creation_col} = '{SMART_CREATION_ID}'",
        id = quote_ident(id_col),
        name = quote_ident(name_col),
        parent = if parent_expr == "NULL" {
            "NULL".to_string()
        } else {
            format!("c.{parent_expr}")
        },
    );
    let mut stmt = conn
        .prepare(&query)
        .map_err(|e| format!("Failed preparing smart collection query: {e}"))?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, Option<i64>>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })
        .map_err(|e| format!("Failed executing smart collection query: {e}"))?;
    let mut smart = Vec::new();
    for row in rows {
        let (id, parent, name, content) =
            row.map_err(|e| format!("Failed reading smart collection row: {e}"))?;
        let Some(name) = name.filter(|name| !name.trim().is_empty()) else {
            continue;
        };
        let body = content
            .as_deref()
            .and_then(|content| extract_named_table_block(content, "s"))
            .unwrap_or_default();
        let combine = lua_table_entries_to_attrs(&body)
            .remove("crs:combine")
            .unwrap_or_else(|| "intersect".to_string());
        let rules = split_top_level_table_entries(&body)
            .iter()
            .map(|rule| {
                let mut attrs = lua_table_entries_to_attrs(rule);
                Some(LrcatSmartRule {
                    criteria: attrs
                        .remove("crs:criteria")
                        .filter(|_| !rule.contains('{'))?,
                    operation: attrs.remove("crs:operation").unwrap_or_default(),
                    value: attrs.remove("crs:value"),
                    value_units: attrs.remove("crs:value_units"),
                })
            })
            .collect();
        smart.push(LrcatSmartCollection {
            id,
            parent,
            name,
            combine,
            rules,
        });
    }
    Ok(smart)
}
