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

//! Consistent full-catalog snapshot used by import and one-way sync.

use std::path::Path;

use crate::lrcat::catalog::open_catalog;
use crate::lrcat::collections::load_collection_tree_from_connection;
use crate::lrcat::develop_records::load_develop_records_from_connection;
use crate::lrcat::images::load_image_index_from_connection;
use crate::lrcat::keywords::load_keyword_tree_from_connection;
use crate::lrcat::stacks::load_stacks_from_connection;
use crate::lrcat::types::LrcatSnapshot;

/// Read every import concern from one SQLite snapshot. The catalog stays
/// read-only; a concurrent writer can continue in WAL mode while all returned
/// rows describe the same catalog instant.
pub fn load_catalog_snapshot(catalog_path: &Path) -> Result<LrcatSnapshot, String> {
    let conn = open_catalog(catalog_path)?;
    conn.execute_batch("PRAGMA query_only = ON; BEGIN DEFERRED TRANSACTION")
        .map_err(|error| format!("Failed starting read-only catalog snapshot: {error}"))?;

    let result = (|| {
        let images = load_image_index_from_connection(&conn)?;
        let develop_records = load_develop_records_from_connection(&conn, &[], &[], None)?.records;
        let keyword_tree = load_keyword_tree_from_connection(&conn)?;
        let stacks = load_stacks_from_connection(&conn)?;
        let collection_tree = load_collection_tree_from_connection(&conn)?;
        Ok(LrcatSnapshot {
            images,
            develop_records,
            keyword_tree,
            stacks,
            collection_tree,
        })
    })();

    match result {
        Ok(snapshot) => {
            conn.execute_batch("COMMIT")
                .map_err(|error| format!("Failed closing catalog snapshot: {error}"))?;
            Ok(snapshot)
        }
        Err(error) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(error)
        }
    }
}
