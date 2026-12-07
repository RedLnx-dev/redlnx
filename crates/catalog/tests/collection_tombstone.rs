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

//! Membership survives a delete from disk: the collection file records the
//! delete instead of losing the member, a restore of the same content brings
//! the membership back, and neither a rebuild nor a merge of two copies of the
//! folder ever resurrects what the photographer deleted.

use std::path::{Path, PathBuf};

use redlnx_catalog::{COLLECTION_FILE_EXT, Catalog, PgPool, Store, read_collection_file};
use uuid::Uuid;

const FINGERPRINT: &[u8] = &[7u8; 32];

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

async fn member_count(pool: &PgPool, collection_id: Uuid) -> i64 {
    sqlx::query_as::<_, (i64,)>("SELECT count(*) FROM collection_member WHERE collection_id = $1")
        .bind(collection_id)
        .fetch_one(pool)
        .await
        .expect("member count")
        .0
}

#[tokio::test]
#[ignore = "heavy-catalog"]
async fn heavy_catalog_rebuild_does_not_resurrect_a_tombstoned_member() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = Catalog::open(None).await.expect("boot catalog");
    let store =
        Store::new(catalog.pool().clone()).with_collections_dir(Some(dir.path().to_path_buf()));
    let collection = store
        .collection_create("Wedding", None)
        .await
        .expect("create");
    let asset = insert_photo(&store, "/photos/RAW_0101.RAF", FINGERPRINT).await;
    let kept = insert_photo(&store, "/photos/RAW_0102.RAF", &[9u8; 32]).await;
    store
        .collection_add_assets(collection, &[asset, kept])
        .await
        .expect("add");
    store
        .retire_deleted_assets(&[asset])
        .await
        .expect("delete from disk");
    store
        .emit_all_collection_files(dir.path())
        .await
        .expect("emit");

    // The photo exists again in this catalog — the resurrection hazard.
    insert_photo(&store, "/photos/RAW_0101.RAF", FINGERPRINT).await;
    let report = store
        .rebuild_collections_from_dir(dir.path())
        .await
        .expect("rebuild");
    assert_eq!(report.tombstoned_members, 1);
    assert_eq!(report.members, 1);
    assert_eq!(member_count(catalog.pool(), collection).await, 1);

    let rebuilt = read_collection_file(&file_path(dir.path(), collection)).expect("read");
    assert!(
        rebuilt
            .members
            .iter()
            .any(|member| member.path_hint == "/photos/RAW_0101.RAF" && member.is_tombstoned())
    );
}
