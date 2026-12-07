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

//! Keyword hierarchy + per-image memberships from `AgLibraryKeyword` /
//! `AgLibraryKeywordImage`, for the catalog import. Older catalogs may lack
//! the tables — both degrade to an empty tree.

use rusqlite::Connection;
use std::collections::HashSet;
use std::path::Path;

use crate::lrcat::catalog::{
    has_table, normalize_optional_text, open_catalog, pick_column, quote_ident, table_columns,
    value_ref_to_i64, value_ref_to_string,
};
use crate::lrcat::types::LrcatKeywordTree;

pub fn load_keyword_tree(catalog_path: &Path) -> Result<LrcatKeywordTree, String> {
    let conn = open_catalog(catalog_path)?;
    load_keyword_tree_from_connection(&conn)
}

pub(crate) fn load_keyword_tree_from_connection(
    conn: &Connection,
) -> Result<LrcatKeywordTree, String> {
    const KEYWORD_TABLE: &str = "AgLibraryKeyword";
    const MEMBERSHIP_TABLE: &str = "AgLibraryKeywordImage";
    if !has_table(conn, KEYWORD_TABLE)? {
        return Ok(LrcatKeywordTree::default());
    }

    let columns = table_columns(conn, KEYWORD_TABLE)?;
    let (Some(id_col), Some(name_col)) = (
        pick_column(&columns, &["id_local", "id"]),
        pick_column(&columns, &["name", "keyword", "lc_name"]),
    ) else {
        return Ok(LrcatKeywordTree::default());
    };
    let parent_expr = pick_column(&columns, &["parent", "parentId", "parent_id"])
        .map(|column| quote_ident(&column))
        .unwrap_or_else(|| "NULL".to_string());

    let query = format!(
        "SELECT {id}, {parent_expr}, {name} FROM {table}",
        id = quote_ident(&id_col),
        name = quote_ident(&name_col),
        table = quote_ident(KEYWORD_TABLE),
    );
    // The lrcat keyword root row has a NULL name: it is dropped, and any
    // keyword whose parent was dropped becomes a root itself.
    let keywords = load_id_parent_name_rows(conn, &query)?;

    let mut memberships = Vec::new();
    if has_table(conn, MEMBERSHIP_TABLE)? {
        let membership_columns = table_columns(conn, MEMBERSHIP_TABLE)?;
        if let (Some(image_col), Some(tag_col)) = (
            pick_column(&membership_columns, &["image", "imageId", "image_id"]),
            pick_column(&membership_columns, &["tag", "keyword", "keywordId"]),
        ) {
            let query = format!(
                "SELECT {image}, {tag} FROM {table}",
                image = quote_ident(&image_col),
                tag = quote_ident(&tag_col),
                table = quote_ident(MEMBERSHIP_TABLE),
            );
            memberships = load_id_pair_rows(conn, &query)?;
        }
    }

    let known: HashSet<i64> = keywords.iter().map(|(id, _, _)| *id).collect();
    memberships.retain(|(_, keyword_id)| known.contains(keyword_id));

    Ok(LrcatKeywordTree {
        keywords,
        memberships,
    })
}

/// Read `(id, parent, name)` rows, dropping unnamed rows and re-rooting
/// children of dropped parents. Shared with the collections reader.
pub(crate) fn load_id_parent_name_rows(
    conn: &Connection,
    query: &str,
) -> Result<Vec<(i64, Option<i64>, String)>, String> {
    let mut stmt = conn
        .prepare(query)
        .map_err(|e| format!("Failed preparing hierarchy query: {}", e))?;
    let mut rows = stmt
        .query([])
        .map_err(|e| format!("Failed executing hierarchy query: {}", e))?;

    let mut nodes = Vec::new();
    while let Some(row) = rows
        .next()
        .map_err(|e| format!("Failed reading hierarchy row: {}", e))?
    {
        let Some(id) = row.get_ref(0).ok().and_then(value_ref_to_i64) else {
            continue;
        };
        let parent = row.get_ref(1).ok().and_then(value_ref_to_i64);
        let Some(name) = row
            .get_ref(2)
            .ok()
            .and_then(value_ref_to_string)
            .and_then(normalize_optional_text)
        else {
            continue;
        };
        nodes.push((id, parent, name));
    }

    let kept: HashSet<i64> = nodes.iter().map(|(id, _, _)| *id).collect();
    for (_, parent, _) in nodes.iter_mut() {
        if parent.is_some_and(|id| !kept.contains(&id)) {
            *parent = None;
        }
    }

    Ok(nodes)
}

pub(crate) fn load_id_pair_rows(conn: &Connection, query: &str) -> Result<Vec<(i64, i64)>, String> {
    let mut stmt = conn
        .prepare(query)
        .map_err(|e| format!("Failed preparing membership query: {}", e))?;
    let mut rows = stmt
        .query([])
        .map_err(|e| format!("Failed executing membership query: {}", e))?;

    let mut pairs = Vec::new();
    while let Some(row) = rows
        .next()
        .map_err(|e| format!("Failed reading membership row: {}", e))?
    {
        if let (Some(first), Some(second)) = (
            row.get_ref(0).ok().and_then(value_ref_to_i64),
            row.get_ref(1).ok().and_then(value_ref_to_i64),
        ) {
            pairs.push((first, second));
        }
    }

    Ok(pairs)
}
