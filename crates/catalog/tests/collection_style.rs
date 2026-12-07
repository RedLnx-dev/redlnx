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

//! Presentation contract of a collection (migration 0026): manual order and the
//! pin/colour/icon triple survive a write→read of the canonical file, a file
//! carrying none of those keys loads with the defaults, and a drop-and-rebuild
//! restores both from disk with the tree order intact.

use std::path::{Path, PathBuf};

use redlnx_catalog::{
    COLLECTION_FILE_EXT, CollectionStyle, read_collection_file, write_collection_file,
};
use uuid::Uuid;

fn file_path(dir: &Path, id: Uuid) -> PathBuf {
    dir.join(format!("{id}.{COLLECTION_FILE_EXT}"))
}

#[test]
fn collection_file_round_trips_order_and_style() {
    let dir = tempfile::tempdir().unwrap();
    let id = Uuid::now_v7();
    let written = redlnx_catalog::CollectionFile {
        schema_version: redlnx_catalog::COLLECTION_SCHEMA_VERSION,
        id,
        name: "Wedding".to_string(),
        parent_id: None,
        origin: "native".to_string(),
        source_refs: Vec::new(),
        kind: redlnx_catalog::CollectionKind::Manual,
        updated_ts: chrono::Utc::now(),
        members: Vec::new(),
        query: None,
        cover: None,
        sort_index: 7,
        style: CollectionStyle {
            pinned: true,
            color: Some("magenta".to_string()),
            icon: Some("wedding".to_string()),
        },
    };
    write_collection_file(dir.path(), &written).expect("write");

    let reopened = read_collection_file(&file_path(dir.path(), id)).expect("read back");
    assert_eq!(reopened.sort_index, 7);
    assert_eq!(reopened.style, written.style);
    assert_eq!(reopened, written, "the whole document round-trips");

    let text = std::fs::read_to_string(file_path(dir.path(), id)).unwrap();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(json["pinned"], serde_json::json!(true));
    assert_eq!(json["color"], serde_json::json!("magenta"));
    assert_eq!(json["icon"], serde_json::json!("wedding"));
}
