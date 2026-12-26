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

//! The EXIF/keyword and IPTC resync, end to end on a real PostgreSQL: what both
//! doors can carry, what only one can, and what a sync is allowed to overwrite.

use redlnx_catalog::store::MetadataInput;
use redlnx_catalog::{
    Catalog, CollateralPlacement, LrcatSyncSelection, PhotoMeta, Store, SyncCategory, import_lrcat,
    register_paths,
};
use rusqlite::{Connection, params};
use std::path::Path;
use uuid::Uuid;
fn build_lrcat(path: &Path, root: &str) {
    let conn = Connection::open(path).expect("create lrcat");
    conn.execute_batch(
        r#"
        CREATE TABLE Adobe_ImageDevelopSettings (
            id_local INTEGER PRIMARY KEY, image INTEGER NOT NULL, text TEXT NOT NULL
        );
        CREATE TABLE Adobe_images (
            id_local INTEGER PRIMARY KEY, rootFile INTEGER, rating REAL,
            colorLabels TEXT, pick REAL, captureTime TEXT, touchTime REAL,
            masterImage INTEGER, copyName TEXT, fileFormat TEXT, orientation TEXT,
            fileWidth INTEGER, fileHeight INTEGER
        );
        CREATE TABLE AgLibraryRootFolder (
            id_local INTEGER PRIMARY KEY, absolutePath TEXT NOT NULL, name TEXT NOT NULL
        );
        CREATE TABLE AgLibraryFolder (
            id_local INTEGER PRIMARY KEY, parentId INTEGER,
            pathFromRoot TEXT NOT NULL, rootFolder INTEGER NOT NULL
        );
        CREATE TABLE AgLibraryFile (
            id_local INTEGER PRIMARY KEY, baseName TEXT NOT NULL,
            extension TEXT NOT NULL, folder INTEGER NOT NULL
        );
        CREATE TABLE AgLibraryKeyword (id_local INTEGER PRIMARY KEY, parent INTEGER, name TEXT);
        CREATE TABLE AgLibraryKeywordImage (
            id_local INTEGER PRIMARY KEY, image INTEGER NOT NULL, tag INTEGER NOT NULL
        );
        CREATE TABLE AgHarvestedExifMetadata (
            image INTEGER PRIMARY KEY, cameraMake TEXT, cameraModel TEXT,
            isoSpeedRating REAL, focalLength REAL, aperture REAL, shutterSpeed REAL,
            hasGPS INTEGER, gpsLatitude REAL, gpsLongitude REAL, gpsAltitude REAL,
            flashFired REAL, lensRef INTEGER
        );
        CREATE TABLE AgLibraryIPTC (image INTEGER PRIMARY KEY, caption TEXT);
        CREATE TABLE AgInternedExifLens (id_local INTEGER PRIMARY KEY, value TEXT);
        CREATE TABLE AgLibraryCollection (
            id_local INTEGER PRIMARY KEY, name TEXT NOT NULL, parent INTEGER
        );
        CREATE TABLE AgLibraryCollectionImage (collection INTEGER NOT NULL, image INTEGER NOT NULL);
        CREATE TABLE AgLibraryFolderStackImage (
            id_local INTEGER PRIMARY KEY, collapsed INTEGER NOT NULL DEFAULT 0,
            image INTEGER NOT NULL, position INTEGER NOT NULL, stack INTEGER NOT NULL
        );

        INSERT INTO AgLibraryFolder (id_local, parentId, pathFromRoot, rootFolder)
            VALUES (10, NULL, '', 1);
        INSERT INTO AgLibraryCollection (id_local, name, parent) VALUES
            (1, 'Clienti', NULL), (2, 'Wedding', 1);
        INSERT INTO AgLibraryCollectionImage (collection, image) VALUES (2, 1);
        INSERT INTO AgLibraryKeyword (id_local, parent, name) VALUES
            (1, NULL, NULL), (2, 1, 'Places'), (3, 2, 'Milan');
        INSERT INTO AgLibraryKeywordImage (id_local, image, tag) VALUES (1, 1, 3);
        INSERT INTO AgLibraryFolderStackImage (id_local, collapsed, image, position, stack)
            VALUES (1, 0, 1, 1, 1), (2, 0, 2, 2, 1);
        INSERT INTO AgInternedExifLens (id_local, value) VALUES (1, 'XF 35mmF1.4 R');
        "#,
    )
    .expect("seed lrcat schema");
    conn.execute(
        "INSERT INTO AgLibraryRootFolder (id_local, absolutePath, name) VALUES (1, ?1, 'photos')",
        [root],
    )
    .expect("root folder");
    for (image_id, base_name) in [(1i64, "lr_one"), (2i64, "lr_two")] {
        let file_id = 100 + image_id;
        conn.execute(
            "INSERT INTO Adobe_images (id_local, rootFile, captureTime, fileFormat, orientation, \
                 fileWidth, fileHeight) VALUES (?1, ?2, '2026-05-04T10:20:30', 'RAW', 'AB', 7008, 4672)",
            params![image_id, file_id],
        )
        .expect("image row");
        conn.execute(
            "INSERT INTO AgLibraryFile (id_local, baseName, extension, folder) \
             VALUES (?1, ?2, 'RAF', 10)",
            params![file_id, base_name],
        )
        .expect("file row");
        conn.execute(
            "INSERT INTO Adobe_ImageDevelopSettings (id_local, image, text) \
             VALUES (?1, ?1, 's = { Exposure2012 = 0.5 }')",
            params![image_id],
        )
        .expect("develop row");
        conn.execute(
            "INSERT INTO AgHarvestedExifMetadata (image, cameraMake, cameraModel, isoSpeedRating, \
                 focalLength, aperture, shutterSpeed, hasGPS, gpsLatitude, gpsLongitude, \
                 gpsAltitude, flashFired, lensRef) \
             VALUES (?1, 'FUJIFILM', 'X-T5', 400, 35, 2.0, 0.008, 1, 45.5, 9.2, 122.5, 1, 1)",
            params![image_id],
        )
        .expect("exif row");
    }
}

async fn asset_by_base_name(pool: &sqlx::PgPool, needle: &str) -> Uuid {
    let (asset_id,): (Uuid,) =
        sqlx::query_as("SELECT asset_id FROM file WHERE path LIKE $1 ORDER BY path LIMIT 1")
            .bind(format!("%{needle}%"))
            .fetch_one(pool)
            .await
            .expect("asset by name");
    asset_id
}

type SharedColumns = (
    Option<String>,
    Option<bool>,
    Option<i32>,
    Option<i32>,
    Option<f64>,
);

async fn shared_columns(pool: &sqlx::PgPool, asset_id: Uuid) -> SharedColumns {
    sqlx::query_as(
        "SELECT m.raw_format, m.flash, m.width, m.height, g.altitude_meters \
         FROM metadata m LEFT JOIN gps g ON g.asset_id = m.asset_id WHERE m.asset_id = $1",
    )
    .bind(asset_id)
    .fetch_one(pool)
    .await
    .expect("shared columns")
}

async fn keyword_names(pool: &sqlx::PgPool, asset_id: Uuid) -> Vec<String> {
    let mut names: Vec<String> = sqlx::query_as::<_, (String,)>(
        "SELECT k.name FROM asset_keyword ak JOIN keyword k ON k.id = ak.keyword_id \
         WHERE ak.asset_id = $1",
    )
    .bind(asset_id)
    .fetch_all(pool)
    .await
    .expect("keywords")
    .into_iter()
    .map(|(name,)| name)
    .collect();
    names.sort();
    names
}

#[tokio::test]
#[ignore = "heavy-catalog"]
async fn heavy_catalog_lrcat_resync_backfills_without_overwriting_native_work() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let media_root = tmp.path().join("photos");
    std::fs::create_dir_all(&media_root).expect("media root");
    let lrcat = tmp.path().join("resync.lrcat");
    build_lrcat(&lrcat, media_root.to_string_lossy().as_ref());

    let catalog = Catalog::open(None).await.expect("boot embedded catalog");
    let pool = catalog.pool().clone();
    let store = Store::new(pool.clone());

    let report = import_lrcat(&pool, &lrcat, &CollateralPlacement::BesidePhotos)
        .await
        .expect("import lrcat");
    let source_id = report.source_id.expect("source registered");
    let lr_asset = asset_by_base_name(&pool, "lr_one").await;

    // ---- door parity, on the fields both doors can carry ----
    //
    // The perimeter is the lrcat format's, not a choice made here: see
    // `redlnx_interop::lrcat::camera_metadata`. The rest of the full take is
    // single-door by construction and no parity assert can cover it.
    let probe_photo = media_root.join("probe_one.raf");
    std::fs::write(&probe_photo, [0u8; 8]).expect("probe photo");
    let probe = |_: &Path| PhotoMeta {
        metadata: Some(MetadataInput {
            make: Some("FUJIFILM".into()),
            model: Some("X-T5".into()),
            lens: Some("XF 35mmF1.4 R".into()),
            focal_length: Some(35.0),
            iso: Some(400),
            aperture: Some(2.0),
            shutter_speed: Some(0.008),
            width: Some(7008),
            height: Some(4672),
            orientation: Some(1),
            raw_format: Some("RAW".into()),
            flash: Some(true),
            ..MetadataInput::default()
        }),
        gps: Some([45.5, 9.2]),
        gps_altitude_meters: Some(122.5),
        keywords: vec![vec!["Places".into(), "Milan".into()]],
        ..PhotoMeta::default()
    };
    register_paths(&pool, std::slice::from_ref(&probe_photo), probe, |_, _| {})
        .await
        .expect("register through the probe door");
    let probe_asset = asset_by_base_name(&pool, "probe_one").await;

    assert_eq!(
        shared_columns(&pool, lr_asset).await,
        shared_columns(&pool, probe_asset).await,
        "the same photo must land identically through either door"
    );
    assert_eq!(
        shared_columns(&pool, probe_asset).await,
        (
            Some("RAW".to_string()),
            Some(true),
            Some(7008),
            Some(4672),
            Some(122.5)
        ),
    );
    assert_eq!(
        keyword_names(&pool, probe_asset).await,
        vec!["Milan".to_string()],
        "the sidecar door tags the leaf of the hierarchy, like the lrcat door"
    );
    let (milan_parent,): (Option<Uuid>,) = sqlx::query_as(
        "SELECT parent_id FROM keyword WHERE id = \
         (SELECT keyword_id FROM asset_keyword WHERE asset_id = $1)",
    )
    .bind(probe_asset)
    .fetch_one(&pool)
    .await
    .expect("keyword parent");
    assert!(
        milan_parent.is_some(),
        "hierarchy is preserved as parent links, not flattened text"
    );

    // ---- the resync: a hole to fill, a keyword to restore, native work to keep ----
    sqlx::query("UPDATE metadata SET lens = NULL, model = 'X-H2' WHERE asset_id = $1")
        .bind(lr_asset)
        .execute(&pool)
        .await
        .expect("open a hole and diverge from Lightroom");
    sqlx::query("DELETE FROM asset_keyword WHERE asset_id = $1")
        .bind(lr_asset)
        .execute(&pool)
        .await
        .expect("drop the keyword");

    let plan = store
        .prepare_lrcat_sync(source_id)
        .await
        .expect("prepare resync");
    assert_eq!(plan.counts.exif_changes, 1);
    assert!(
        plan.conflicts
            .iter()
            .any(|conflict| conflict.category == SyncCategory::Exif),
        "a field the photographer changed is a conflict, never a silent overwrite"
    );

    let applied = store
        .apply_lrcat_sync(
            plan.run_id,
            &LrcatSyncSelection {
                exif: true,
                ..Default::default()
            },
            &std::sync::atomic::AtomicBool::new(false),
        )
        .await
        .expect("apply resync");
    assert_eq!(applied.exif_applied, 1);
    assert_eq!(applied.conflicts_kept, 1);
    // A kept conflict names the field it kept, so the photographer can tell
    // why this photo did not follow the `.lrcat`.
    assert_eq!(
        applied
            .exif_conflicts_kept
            .iter()
            .map(|kept| kept.fields.clone())
            .collect::<Vec<_>>(),
        vec![vec!["model".to_string()]]
    );

    let (lens, model): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT lens, model FROM metadata WHERE asset_id = $1")
            .bind(lr_asset)
            .fetch_one(&pool)
            .await
            .expect("resynced row");
    assert_eq!(
        lens.as_deref(),
        Some("XF 35mmF1.4 R"),
        "the hole is filled from Lightroom"
    );
    assert_eq!(
        model.as_deref(),
        Some("X-H2"),
        "the field RedLnx owns survives the resync"
    );
    assert_eq!(
        keyword_names(&pool, lr_asset).await,
        vec!["Milan".to_string()]
    );

    // ---- idempotence: a store already in sync plans nothing ----
    let again = store
        .prepare_lrcat_sync(source_id)
        .await
        .expect("prepare again");
    assert_eq!(
        again.counts.exif_changes, 0,
        "the second run has nothing left to do"
    );

    // ---- undo puts the row and the tags back exactly ----
    store
        .undo_last_lrcat_sync(source_id)
        .await
        .expect("undo the resync");
    let (lens_after,): (Option<String>,) =
        sqlx::query_as("SELECT lens FROM metadata WHERE asset_id = $1")
            .bind(lr_asset)
            .fetch_one(&pool)
            .await
            .expect("row after undo");
    assert_eq!(lens_after, None, "undo restores the hole it filled");
    assert!(
        keyword_names(&pool, lr_asset).await.is_empty(),
        "undo restores the tag set it changed"
    );
}

fn caption_in_lightroom(lrcat: &Path, caption: &str) {
    Connection::open(lrcat)
        .expect("lrcat")
        .execute(
            "INSERT OR REPLACE INTO AgLibraryIPTC (image, caption) VALUES (1, ?1)",
            [caption],
        )
        .expect("caption");
}

#[tokio::test]
#[ignore = "heavy-catalog"]
async fn heavy_catalog_a_sync_never_writes_over_a_caption_edited_after_its_review() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let lrcat = tmp.path().join("iptc.lrcat");
    build_lrcat(&lrcat, tmp.path().to_string_lossy().as_ref());
    caption_in_lightroom(&lrcat, "Lake");
    let catalog = Catalog::open(None).await.expect("catalog");
    let store = Store::new(catalog.pool().clone());
    let source_id = import_lrcat(catalog.pool(), &lrcat, &CollateralPlacement::BesidePhotos)
        .await
        .expect("import lrcat")
        .source_id
        .expect("source registered");
    let photo = asset_by_base_name(catalog.pool(), "lr_one").await;
    let caption = async || {
        let stored = store.stored_iptc(&[photo]).await.expect("iptc");
        stored[&photo].fields["caption"].clone()
    };
    let apply = async |run_id| {
        let selection = LrcatSyncSelection {
            metadata: true,
            ..Default::default()
        };
        let cancel = std::sync::atomic::AtomicBool::new(false);
        store.apply_lrcat_sync(run_id, &selection, &cancel).await
    };

    caption_in_lightroom(&lrcat, "Lake at dusk");
    let plan = store.prepare_lrcat_sync(source_id).await.expect("review");
    apply(plan.run_id).await.expect("apply");
    assert_eq!(caption().await, "Lake at dusk");

    caption_in_lightroom(&lrcat, "Lake at dawn");
    let plan = store.prepare_lrcat_sync(source_id).await.expect("review");
    let edited = std::collections::BTreeMap::from([("caption".to_string(), "Mine".to_string())]);
    store.index_iptc(photo, &edited).await.expect("edit");

    assert!(apply(plan.run_id).await.is_err());
    assert_eq!(caption().await, "Mine");
}
