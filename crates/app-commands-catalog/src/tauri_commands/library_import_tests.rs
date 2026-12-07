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

use super::*;

#[test]
fn import_target_never_overwrites_an_existing_file() {
    let dir = tempfile::tempdir().unwrap();
    let existing = dir.path().join("source.jpg");
    std::fs::write(&existing, b"already here").unwrap();
    let mut used = HashSet::new();

    let target = unique_target(dir.path(), Path::new("source.jpg"), &mut used);

    assert_eq!(target, dir.path().join("source_2.jpg"));
    assert!(!target.exists());
    std::fs::write(dir.path().join("orphan.XMP"), b"canonical orphan").unwrap();
    let orphan_target = unique_target(dir.path(), Path::new("orphan.jpg"), &mut used);
    assert_eq!(orphan_target, dir.path().join("orphan_2.jpg"));
    assert_eq!(
        std::fs::read(dir.path().join("orphan.XMP")).unwrap(),
        b"canonical orphan"
    );
    let paired = unique_target(dir.path(), Path::new("source_2.raf"), &mut used);
    assert_eq!(
        paired,
        dir.path().join("source_2_2.raf"),
        "reserved XMP stem cannot be shared by different sources"
    );
}
#[tokio::test(flavor = "current_thread")]
#[ignore = "heavy-catalog"]
async fn heavy_catalog_both_ingresses_write_the_same_metadata_row() {
    let dir = tempfile::tempdir().unwrap();
    let sidecar = r#"<?xml version="1.0"?>
<x:xmpmeta><rdf:RDF><rdf:Description xmp:Rating="3" xmp:Label="Blue">
</rdf:Description></rdf:RDF></x:xmpmeta>"#;
    let mut photos = Vec::new();
    for door in ["in_place", "import"] {
        let folder = dir.path().join(door);
        std::fs::create_dir_all(&folder).unwrap();
        let photo = folder.join("shot.jpg");
        image::RgbImage::new(160, 90).save(&photo).unwrap();
        std::fs::write(photo.with_extension("xmp"), sidecar).unwrap();
        photos.push(photo);
    }

    let catalog = redlnx_catalog::Catalog::open(None).await.unwrap();
    let pool = catalog.pool().clone();

    redlnx_catalog::register_paths(
        &pool,
        std::slice::from_ref(&photos[0]),
        super::super::library::exif_probe,
        |_, _| {},
    )
    .await
    .unwrap();

    let fingerprint = redlnx_core::content_identity::fingerprint_file(&photos[1]).unwrap();
    let item = ImportManifestItem {
        source_removed: false,
        collaterals: Vec::new(),
        source: photos[1].to_string_lossy().to_string(),
        grading: ImportGrading::default(),
        target: photos[1].to_string_lossy().to_string(),
        fingerprint: Some(tag_fingerprint(&fingerprint)),
        bytes: 1,
        existing_asset_id: None,
        state: ImportItemState::Pending,
        error: None,
    };
    let workers = redlnx_app::job_runner::build_worker_pool("import-test", 2).unwrap();
    for outcome in register_batch(&pool, &workers, &[(&item, Some(fingerprint.as_slice()))]).await {
        outcome.unwrap();
    }
    type ParityRow = (Option<i32>, Option<i32>, Option<String>, Option<i32>);
    let rows: Vec<ParityRow> = sqlx::query_as(
        "SELECT m.width, m.height, m.make, r.flags FROM asset a \
             JOIN metadata m ON m.asset_id = a.id \
             LEFT JOIN ratings_flags r ON r.asset_id = a.id \
             JOIN file f ON f.id = a.primary_file_id ORDER BY f.path",
    )
    .fetch_all(&pool)
    .await
    .unwrap();

    assert_eq!(rows.len(), 2, "one row per door");
    assert_eq!(rows[0], rows[1], "the two doors must agree on the row");
    assert_eq!((rows[0].0, rows[0].1), (Some(160), Some(90)));
    let decoded = redlnx_catalog::import::flags::decode(rows[0].3.expect("sidecar rating indexed"));
    assert_eq!(decoded.rating, 3);
    assert_eq!(
        decoded.color_label,
        redlnx_catalog::import::flags::COLOR_BLUE
    );
}
