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

//! User stacks from `AgLibraryFolderStackImage`: members ordered by position,
//! representative = position 1. Older catalogs may lack the table — degrades
//! to an empty list.

use std::collections::BTreeMap;
use std::path::Path;

use rusqlite::Connection;

use crate::lrcat::catalog::{
    has_table, open_catalog, pick_column, quote_ident, table_columns, value_ref_to_i64,
};
use crate::lrcat::types::LrcatStack;

pub fn load_stacks(catalog_path: &Path) -> Result<Vec<LrcatStack>, String> {
    let conn = open_catalog(catalog_path)?;
    load_stacks_from_connection(&conn)
}

pub(crate) fn load_stacks_from_connection(conn: &Connection) -> Result<Vec<LrcatStack>, String> {
    const STACK_TABLE: &str = "AgLibraryFolderStackImage";
    if !has_table(conn, STACK_TABLE)? {
        return Ok(Vec::new());
    }

    let columns = table_columns(conn, STACK_TABLE)?;
    let (Some(image_col), Some(stack_col), Some(position_col)) = (
        pick_column(&columns, &["image", "imageId", "image_id"]),
        pick_column(&columns, &["stack", "stackId", "stack_id"]),
        pick_column(&columns, &["position", "stackPosition", "order"]),
    ) else {
        return Ok(Vec::new());
    };

    let query = format!(
        "SELECT {stack}, {image}, {position} FROM {table} ORDER BY {stack}, {position}",
        stack = quote_ident(&stack_col),
        image = quote_ident(&image_col),
        position = quote_ident(&position_col),
        table = quote_ident(STACK_TABLE),
    );
    let mut stmt = conn
        .prepare(&query)
        .map_err(|e| format!("Failed preparing stack query: {}", e))?;
    let mut rows = stmt
        .query([])
        .map_err(|e| format!("Failed executing stack query: {}", e))?;

    let mut members_by_stack: BTreeMap<i64, Vec<(i64, i64)>> = BTreeMap::new();
    while let Some(row) = rows
        .next()
        .map_err(|e| format!("Failed reading stack row: {}", e))?
    {
        if let (Some(stack_id), Some(image_id), Some(position)) = (
            row.get_ref(0).ok().and_then(value_ref_to_i64),
            row.get_ref(1).ok().and_then(value_ref_to_i64),
            row.get_ref(2).ok().and_then(value_ref_to_i64),
        ) {
            members_by_stack
                .entry(stack_id)
                .or_default()
                .push((image_id, position));
        }
    }

    Ok(members_by_stack
        .into_iter()
        .map(|(id, members)| LrcatStack { id, members })
        .collect())
}
