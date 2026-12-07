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

use tempfile::tempdir;

use super::*;
use crate::{BatchJournalRow, Catalog, JobPolicy, JobSchedule, JournalStatus};

#[tokio::test]
#[ignore = "heavy-catalog"]
async fn heavy_catalog_backup_round_trip_and_cross_machine_relink() {
    let catalog = Catalog::open(None).await.expect("boot catalog");
    let root = tempdir().expect("temp root");
    let collections = root.path().join("collections");
    let style_library = root.path().join("style-library.json");
    let sources = BackupSources::new(collections.clone(), style_library.clone());
    std::fs::write(
        &style_library,
        br#"{"profiles":{"style-1":{"created_at":"2026-07-18T10:00:00Z"}}}"#,
    )
    .expect("style library");

    let store = Store::new(catalog.pool().clone()).with_collections_dir(Some(collections.clone()));
    let source_asset = store.insert_asset(None).await.expect("asset");
    let raw_fingerprint = [7u8; 32];
    let raw_file = store
        .insert_file(
            source_asset,
            "raw",
            "C:/source/photo.arw",
            &raw_fingerprint,
            42,
            None,
        )
        .await
        .expect("raw");
    store
        .set_primary_file(source_asset, raw_file)
        .await
        .expect("primary");
    store
        .insert_variant(source_asset, "master", None)
        .await
        .expect("source master");
    let native_adjustments = redlnx_common::DevelopSettings {
        exposure: 0.5,
        ..Default::default()
    };
    store
        .save_native_develop(
            "C:/source/photo.arw",
            native_adjustments.clone(),
            "2026-07-18T11:00:00Z".parse().unwrap(),
        )
        .await
        .expect("native develop");
    let source_xmp = root.path().join("source.xmp");
    std::fs::write(&source_xmp, b"xmp").expect("source xmp");
    let xmp_fingerprint = [8u8; 32];
    store
        .insert_file(
            source_asset,
            "xmp",
            source_xmp.to_string_lossy().as_ref(),
            &xmp_fingerprint,
            3,
            None,
        )
        .await
        .expect("xmp");

    let collection = store
        .collection_create("Portable", None)
        .await
        .expect("collection");
    store
        .collection_add_assets(collection, &[source_asset])
        .await
        .expect("member");
    store
        .collection_set_train_include(collection, true)
        .await
        .expect("train flag");
    store
        .folder_set_train_include("C:/source", true)
        .await
        .expect("train folder");
    store
        .job_policy_set(&JobPolicy {
            stage: "catalog_backup".to_string(),
            enabled: true,
            schedule: JobSchedule::Idle,
            user_paused: false,
            rate: None,
            scope: None,
            duty_cycle: Some(50),
        })
        .await
        .expect("policy");
    store
        .journal_record_pending(&BatchJournalRow {
            batch_id: "batch-1".to_string(),
            asset_id: source_asset.to_string(),
            xmp_path: source_xmp.to_string_lossy().to_string(),
            prior_xmp: Some(b"before".to_vec()),
            prior_state: None,
            applied_state: serde_json::json!({"exposure": 1}),
            pack_id: "pack".to_string(),
            pack_hash: "hash".to_string(),
            model_id: "model".to_string(),
            seam_version: "v1".to_string(),
            confidence: 0.9,
            ts: "2026-07-18T10:00:00Z".to_string(),
            status: JournalStatus::Pending,
            rolled_back_at: None,
        })
        .await
        .expect("journal");

    let report = create_backup(catalog.pool(), root.path(), &sources)
        .await
        .expect("backup");
    assert!(report.manifest.estimated_bytes > 0);

    sqlx::query("DELETE FROM develop WHERE adjustments->>'source' = 'native-redlnx'")
        .execute(catalog.pool())
        .await
        .expect("wipe native develop");
    sqlx::query("DELETE FROM collection")
        .execute(catalog.pool())
        .await
        .expect("wipe collections");
    for table in ["batch_apply_journal", "train_folder", "job_policy"] {
        sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {table}")))
            .execute(catalog.pool())
            .await
            .expect("wipe delta");
    }
    std::fs::remove_dir_all(&collections).expect("wipe collection files");
    std::fs::write(&style_library, br#"{"profiles":{}}"#).expect("wipe styles");

    let restored = restore_backup(
        catalog.pool(),
        Path::new(&report.bundle_path),
        &sources,
        RestoreMode::Replace,
    )
    .await
    .expect("round-trip restore");
    assert_eq!(restored.collection_members, 1);
    assert_eq!(restored.unmatched_collection_members, 0);
    assert!(
        std::fs::read_to_string(&style_library)
            .expect("restored styles")
            .contains("style-1")
    );
    assert!(
        store
            .job_policy("catalog_backup")
            .await
            .expect("policy")
            .enabled
    );
    assert_eq!(
        store
            .journal_entries("batch-1")
            .await
            .expect("journal")
            .len(),
        1
    );
    let restored_native: (serde_json::Value,) = sqlx::query_as("SELECT adjustments FROM develop")
        .fetch_one(catalog.pool())
        .await
        .expect("restored native develop");
    assert_eq!(
        crate::NativeDevelopEnvelope::from_value(restored_native.0)
            .expect("native envelope")
            .adjustments,
        native_adjustments
    );

    for table in ["collection", "file", "asset"] {
        sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {table}")))
            .execute(catalog.pool())
            .await
            .expect("wipe identity");
    }
    std::fs::remove_dir_all(&collections).expect("wipe collection files again");
    let destination_asset = store.insert_asset(None).await.expect("destination asset");
    let destination_raw = store
        .insert_file(
            destination_asset,
            "raw",
            "D:/moved/photo.arw",
            &raw_fingerprint,
            42,
            None,
        )
        .await
        .expect("destination raw");
    store
        .set_primary_file(destination_asset, destination_raw)
        .await
        .expect("destination primary");
    store
        .insert_variant(destination_asset, "master", None)
        .await
        .expect("destination master");
    let destination_xmp = root.path().join("moved.xmp");
    std::fs::write(&destination_xmp, b"xmp").expect("destination xmp");
    store
        .insert_file(
            destination_asset,
            "xmp",
            destination_xmp.to_string_lossy().as_ref(),
            &xmp_fingerprint,
            3,
            None,
        )
        .await
        .expect("destination xmp row");

    let cross_machine = restore_backup(
        catalog.pool(),
        Path::new(&report.bundle_path),
        &sources,
        RestoreMode::Replace,
    )
    .await
    .expect("cross-machine restore");
    assert_eq!(cross_machine.unmatched_assets, 0);
    let members: Vec<(Uuid,)> =
        sqlx::query_as("SELECT asset_id FROM collection_member WHERE collection_id = $1")
            .bind(collection)
            .fetch_all(catalog.pool())
            .await
            .expect("portable members");
    assert_eq!(members, vec![(destination_asset,)]);
    let journal = store
        .journal_entries("batch-1")
        .await
        .expect("portable journal");
    assert_eq!(journal[0].asset_id, destination_asset.to_string());
    assert_eq!(
        journal[0].xmp_path,
        crate::path_text::canonical_path_of(&destination_xmp)
    );
    let train_folders: Vec<(String,)> = sqlx::query_as("SELECT dir FROM train_folder ORDER BY dir")
        .fetch_all(catalog.pool())
        .await
        .expect("portable train folders");
    assert_eq!(train_folders, vec![("D:/moved".to_string(),)]);
    let cross_machine_native: (serde_json::Value,) =
        sqlx::query_as("SELECT adjustments FROM develop")
            .fetch_one(catalog.pool())
            .await
            .expect("cross-machine native develop");
    assert_eq!(
        crate::NativeDevelopEnvelope::from_value(cross_machine_native.0)
            .expect("portable native envelope")
            .adjustments,
        native_adjustments
    );
}
