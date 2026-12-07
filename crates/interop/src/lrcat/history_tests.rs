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

use std::io::Write;

use flate2::{Compression, write::ZlibEncoder};
use rusqlite::params;

use super::*;

fn encoded(settings: &str) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(settings.as_bytes()).unwrap();
    let compressed = encoder.finish().unwrap();
    let mut result = (settings.len() as u32).to_be_bytes().to_vec();
    result.extend(compressed);
    result
}

fn fixture() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("history.lrcat");
    let conn = Connection::open(&path).unwrap();
    conn.execute_batch(
        "CREATE TABLE Adobe_libraryImageDevelopHistoryStep (
                id_local INTEGER PRIMARY KEY,
                id_global TEXT,
                dateCreated REAL,
                digest TEXT,
                hasBigData INTEGER,
                image INTEGER,
                name TEXT,
                text BLOB
            )",
    )
    .unwrap();
    for (id, image, date, settings) in [
        (2, 7, 100.25, "s = { Exposure2012 = 1.0 }"),
        (1, 7, 100.25, "s = { Exposure2012 = 0.5 }"),
        (3, 9, 101.0, "s = { Contrast2012 = 10 }"),
    ] {
        conn.execute(
            "INSERT INTO Adobe_libraryImageDevelopHistoryStep
                 (id_local, id_global, dateCreated, digest, hasBigData, image, name, text)
                 VALUES (?1, ?2, ?3, ?4, 0, ?5, ?6, ?7)",
            params![
                id,
                format!("step-{id}"),
                date,
                format!("digest-{id}"),
                image,
                "Edit",
                encoded(settings)
            ],
        )
        .unwrap();
    }
    drop(conn);
    (dir, path)
}

#[test]
fn inspects_and_scans_selected_history_in_stable_order() {
    let (_dir, path) = fixture();
    let summary = inspect_history_for_images(&path, &[7]).unwrap();
    assert!(summary.available);
    assert_eq!(summary.steps, 2);
    assert_eq!(summary.images, 1);

    let mut ids = Vec::new();
    let scan = scan_history_steps_for_images(&path, &[7], |step| {
        ids.push(step.id_local);
        assert_eq!(step.image_id, 7);
        assert!(step.settings_blob.starts_with("s ="));
        Ok(())
    })
    .unwrap();
    assert_eq!(ids, vec![1, 2]);
    assert_eq!(scan.steps, 2);
    assert!(scan.decoded_bytes > 0);
}
