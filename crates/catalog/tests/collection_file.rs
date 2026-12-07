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

//! Collection-as-file round-trips: write-through keeps the on-disk file
//! coherent at every mutation, a drop-and-rebuild reconstructs PG state
//! identically (manual + smart), and the lrcat import emits files.

use std::path::{Path, PathBuf};

use redlnx_catalog::{
    COLLECTION_FILE_EXT, Catalog, CollateralPlacement, CollectionKind, PgPool, Store, import_lrcat,
    read_collection_file,
};
use rusqlite::Connection;
use uuid::Uuid;

fn file_path(dir: &Path, id: Uuid) -> PathBuf {
    dir.join(format!("{id}.{COLLECTION_FILE_EXT}"))
}

async fn insert_photo(store: &Store, path: &str, fingerprint: &[u8]) -> Uuid {
    let asset_id = store.insert_asset(None).await.expect("asset");
    let file_id = store
        .insert_file(asset_id, "raw", path, fingerprint, 1, None)
        .await
        .expect("file");
    store
        .set_primary_file(asset_id, file_id)
        .await
        .expect("primary");
    asset_id
}

async fn member_paths(pool: &PgPool, collection_id: Uuid) -> Vec<String> {
    let mut rows: Vec<String> = sqlx::query_as::<_, (String,)>(
        "SELECT f.path FROM collection_member cm \
         JOIN asset a ON a.id = cm.asset_id \
         JOIN file f ON f.id = a.primary_file_id \
         WHERE cm.collection_id = $1",
    )
    .bind(collection_id)
    .fetch_all(pool)
    .await
    .expect("member paths")
    .into_iter()
    .map(|(path,)| path)
    .collect();
    rows.sort();
    rows
}

#[tokio::test]
#[ignore = "heavy-catalog"]
async fn heavy_catalog_drop_and_rebuild_round_trips_manual_hierarchy() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = Catalog::open(None).await.expect("boot catalog");
    let pool = catalog.pool().clone();
    let store = Store::new(pool.clone()).with_collections_dir(Some(dir.path().to_path_buf()));

    let root = store
        .collection_create("Clients", None)
        .await
        .expect("root");
    let child = store
        .collection_create("Wedding", Some(root))
        .await
        .expect("child");
    let other = store
        .collection_create("Studio", None)
        .await
        .expect("second root");
    let a = insert_photo(&store, "/p/a.arw", &[0x01]).await;
    let b = insert_photo(&store, "/p/b.arw", &[0x02]).await;
    store
        .collection_add_assets(root, &[a])
        .await
        .expect("add root");
    store
        .collection_add_assets(child, &[b])
        .await
        .expect("add child");
    store
        .collection_set_cover(root, Some(a))
        .await
        .expect("cover root");
    // Last write on `child` before the snapshot, and a reparent: the rebuild
    // reads nothing but the files, so a move that lands only in the index comes
    // back flattened.
    store
        .collection_move(child, Some(other))
        .await
        .expect("reparent");

    let before_tree: Vec<(Uuid, Option<Uuid>, String, String)> =
        sqlx::query_as("SELECT id, parent_id, name, origin FROM collection ORDER BY id")
            .fetch_all(&pool)
            .await
            .expect("before tree");
    let before_root_members = member_paths(&pool, root).await;
    let before_child_members = member_paths(&pool, child).await;

    // Drop the collection tables (cascades members + closure) and rebuild.
    sqlx::query("DELETE FROM collection")
        .execute(&pool)
        .await
        .expect("drop collections");
    let (remaining,): (i64,) = sqlx::query_as("SELECT count(*) FROM collection")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(remaining, 0);

    let report = store
        .rebuild_collections_from_dir(dir.path())
        .await
        .expect("rebuild");
    assert_eq!(report.collections, 3);
    assert_eq!(report.members, 2);
    assert_eq!(report.unmatched_members, 0);

    let after_tree: Vec<(Uuid, Option<Uuid>, String, String)> =
        sqlx::query_as("SELECT id, parent_id, name, origin FROM collection ORDER BY id")
            .fetch_all(&pool)
            .await
            .expect("after tree");
    assert_eq!(before_tree, after_tree, "hierarchy identical after rebuild");
    assert_eq!(member_paths(&pool, root).await, before_root_members);
    assert_eq!(member_paths(&pool, child).await, before_child_members);
    let (root_cover,): (Option<Uuid>,) =
        sqlx::query_as("SELECT cover_asset_id FROM collection WHERE id = $1")
            .bind(root)
            .fetch_one(&pool)
            .await
            .expect("root cover");
    assert_eq!(root_cover, Some(a), "chosen cover survives the rebuild");

    // Closure rebuilt: child sees the parent it was moved under, at depth 1.
    let chain: Vec<(Uuid, i32)> = sqlx::query_as(
        "SELECT ancestor, depth FROM collection_closure WHERE descendant = $1 ORDER BY depth",
    )
    .bind(child)
    .fetch_all(&pool)
    .await
    .expect("closure");
    assert_eq!(chain, vec![(child, 0), (other, 1)]);
}

#[tokio::test]
#[ignore = "heavy-catalog"]
async fn heavy_catalog_smart_collection_round_trips_query_ir() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = Catalog::open(None).await.expect("boot catalog");
    let pool = catalog.pool().clone();
    let store = Store::new(pool.clone()).with_collections_dir(Some(dir.path().to_path_buf()));

    let ir = serde_json::json!({ "facets": { "make": "FUJIFILM" }, "semantic": null });
    let id = store
        .save_smart_collection("Fuji shots", &ir)
        .await
        .expect("save smart");

    let file = read_collection_file(&file_path(dir.path(), id)).expect("smart file");
    assert_eq!(file.kind, CollectionKind::Smart);
    assert_eq!(file.query.as_ref(), Some(&ir));
    assert!(file.members.is_empty());

    sqlx::query("DELETE FROM collection WHERE kind = 'smart'")
        .execute(&pool)
        .await
        .expect("drop smart");
    let report = store
        .rebuild_collections_from_dir(dir.path())
        .await
        .expect("rebuild");
    assert_eq!(report.smart_collections, 1);

    let (smart_rows,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM collection WHERE kind = 'smart'")
            .fetch_one(&pool)
            .await
            .expect("count smart");
    assert_eq!(smart_rows, 1);
    let row = store
        .get_smart_collection(id)
        .await
        .expect("get")
        .expect("rebuilt smart row");
    assert_eq!(row.id, id);
    assert_eq!(row.name, "Fuji shots");
    assert_eq!(row.ir, ir);
}

fn build_minimal_lrcat(path: &Path) {
    let conn = Connection::open(path).expect("create synthetic lrcat");
    conn.execute_batch(
        r#"
        CREATE TABLE Adobe_ImageDevelopSettings (
            id_local INTEGER PRIMARY KEY, image INTEGER NOT NULL, text TEXT NOT NULL
        );
        CREATE TABLE Adobe_images (
            id_local INTEGER PRIMARY KEY, rootFile INTEGER, rating REAL,
            colorLabels TEXT, pick REAL, captureTime TEXT, touchTime REAL,
            masterImage INTEGER, copyName TEXT, fileFormat TEXT, orientation TEXT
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
        CREATE TABLE AgLibraryCollection (
            id_local INTEGER PRIMARY KEY, name TEXT NOT NULL, parent INTEGER
        );
        CREATE TABLE AgLibraryCollectionImage (collection INTEGER NOT NULL, image INTEGER NOT NULL);
        CREATE TABLE AgLibraryKeyword (id_local INTEGER PRIMARY KEY, parent INTEGER, name TEXT);
        CREATE TABLE AgLibraryKeywordImage (
            id_local INTEGER PRIMARY KEY, image INTEGER NOT NULL, tag INTEGER NOT NULL
        );
        CREATE TABLE AgLibraryFolderStackImage (
            id_local INTEGER PRIMARY KEY, collapsed INTEGER NOT NULL DEFAULT 0,
            image INTEGER NOT NULL, position INTEGER NOT NULL, stack INTEGER NOT NULL
        );
        CREATE TABLE AgHarvestedExifMetadata (
            image INTEGER PRIMARY KEY, cameraMake TEXT, cameraModel TEXT,
            isoSpeedRating REAL, focalLength REAL, aperture REAL, shutterSpeed REAL,
            hasGPS INTEGER, gpsLatitude REAL, gpsLongitude REAL
        );

        INSERT INTO AgLibraryRootFolder (id_local, absolutePath, name) VALUES (1, '/photos', 'photos');
        INSERT INTO AgLibraryFolder (id_local, parentId, pathFromRoot, rootFolder) VALUES (10, NULL, '2024', 1);
        INSERT INTO Adobe_images (id_local, rootFile, rating, colorLabels, pick, captureTime, masterImage, copyName, orientation)
            VALUES (1, 1000001, 0, '', 0, '2024-05-18T14:22:00', NULL, NULL, 'AB');
        INSERT INTO AgLibraryFile (id_local, baseName, extension, folder) VALUES (1000001, 'img000001', 'ARW', 10);
        INSERT INTO AgLibraryCollection (id_local, name, parent) VALUES (1, 'Imported Clients', NULL);
        INSERT INTO AgLibraryCollectionImage (collection, image) VALUES (1, 1);
        "#,
    )
    .expect("seed minimal lrcat");
}

fn customize_minimal_lrcat(
    path: &Path,
    rating: i64,
    collection_name: &str,
    folder: &str,
    copy_name: &str,
) {
    let conn = Connection::open(path).expect("open synthetic lrcat");
    conn.execute("UPDATE Adobe_images SET rating = ?1", [rating])
        .expect("rating");
    conn.execute(
        "UPDATE AgLibraryCollection SET name = ?1",
        [collection_name],
    )
    .expect("collection name");
    conn.execute("UPDATE AgLibraryFolder SET pathFromRoot = ?1", [folder])
        .expect("folder");
    conn.execute(
        "INSERT INTO Adobe_images \
         (id_local, rootFile, rating, colorLabels, pick, captureTime, masterImage, copyName, orientation) \
         VALUES (2, 1000001, ?1, '', 0, '2024-05-18T14:22:00', 1, ?2, 'AB')",
        rusqlite::params![rating, copy_name],
    )
    .expect("virtual copy");
}

#[tokio::test]
#[ignore = "heavy-catalog"]
async fn heavy_catalog_native_asset_wins_even_when_it_is_newer_than_lrcat() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = Catalog::open(None).await.expect("boot catalog");
    let pool = catalog.pool().clone();
    let store = Store::new(pool.clone());
    let lrcat = dir.path().join("older-lightroom.lrcat");
    build_minimal_lrcat(&lrcat);
    customize_minimal_lrcat(&lrcat, 2, "Imported", "2024", "Imported proof");
    let imported = import_lrcat(&pool, &lrcat, &CollateralPlacement::BesidePhotos)
        .await
        .expect("Lightroom import");
    let source_id = imported.source_id.expect("source");
    let fingerprint = vec![0x71_u8; 32];
    sqlx::query(
        "UPDATE file SET content_fingerprint = $1 WHERE asset_id IN \
         (SELECT asset_id FROM catalog_asset_source WHERE source_id = $2)",
    )
    .bind(fingerprint.as_slice())
    .bind(source_id)
    .execute(&pool)
    .await
    .expect("imported fingerprint");

    let native_asset = store.insert_asset(None).await.expect("native asset");
    let native_file = store
        .insert_file(
            native_asset,
            "raw",
            "/native/current.arw",
            &fingerprint,
            1,
            None,
        )
        .await
        .expect("native file");
    store
        .set_primary_file(native_asset, native_file)
        .await
        .expect("native primary");
    let native_variant = store
        .insert_variant(native_asset, "master", None)
        .await
        .expect("native master");
    let native_develop = serde_json::json!({
        "schema": "redlnx-native-develop-v1",
        "source": "native-redlnx",
        "payload": "must-survive"
    });
    sqlx::query("INSERT INTO develop (variant_id, adjustments) VALUES ($1, $2)")
        .bind(native_variant)
        .bind(&native_develop)
        .execute(&pool)
        .await
        .expect("native develop");
    store
        .set_ratings_flags(&[(native_asset, 4)])
        .await
        .expect("native rating");

    let reconciled = store
        .reconcile_catalog_source_assets()
        .await
        .expect("reconcile native first");
    assert_eq!(reconciled.merged_assets, 1);
    assert_eq!(reconciled.conflicts, 1);
    let (linked_asset,): (Uuid,) =
        sqlx::query_as("SELECT DISTINCT asset_id FROM catalog_asset_source WHERE source_id = $1")
            .bind(source_id)
            .fetch_one(&pool)
            .await
            .expect("source moved to native survivor");
    assert_eq!(linked_asset, native_asset);
    let (flags, adjustments): (i32, serde_json::Value) = sqlx::query_as(
        "SELECT rf.flags, d.adjustments FROM ratings_flags rf \
         JOIN variant v ON v.asset_id = rf.asset_id AND v.kind = 'master' \
         JOIN develop d ON d.variant_id = v.id WHERE rf.asset_id = $1",
    )
    .bind(native_asset)
    .fetch_one(&pool)
    .await
    .expect("native state");
    assert_eq!(flags, 4);
    assert_eq!(adjustments, native_develop);
}
