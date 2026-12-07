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

//! Real PostgreSQL regression for durable persistent startup and narrowly scoped
//! checkpoint recovery. All cluster data is synthetic and temporary.

use super::Catalog;

#[tokio::test]
#[ignore = "heavy-catalog"]
async fn heavy_catalog_durable_reopen_quarantines_checkpoint_without_losing_rows() {
    let root = tempfile::tempdir().unwrap();
    let catalog = Catalog::open(Some(root.path().to_path_buf()))
        .await
        .unwrap();
    for (query, expected) in [
        ("SHOW fsync", "on"),
        ("SHOW full_page_writes", "on"),
        ("SHOW synchronous_commit", "off"),
        ("SHOW lc_messages", "C"),
    ] {
        let actual: String = sqlx::query_scalar(query)
            .fetch_one(catalog.pool())
            .await
            .unwrap();
        assert_eq!(actual, expected, "{query}");
    }
    assert!(
        Catalog::open(Some(root.path().to_path_buf()))
            .await
            .is_err()
    );
    sqlx::query("CREATE TABLE durability_probe (value TEXT NOT NULL)")
        .execute(catalog.pool())
        .await
        .unwrap();
    sqlx::query("INSERT INTO durability_probe VALUES ('preserved')")
        .execute(catalog.pool())
        .await
        .unwrap();
    catalog.pool().close().await;
    drop(catalog);

    let logical = root.path().join("data/pg_logical");
    std::fs::write(logical.join("replorigin_checkpoint"), [0; 8]).unwrap();
    let catalog = Catalog::open(Some(root.path().to_path_buf()))
        .await
        .unwrap();
    let actual: String = sqlx::query_scalar("SELECT value FROM durability_probe")
        .fetch_one(catalog.pool())
        .await
        .unwrap();
    assert_eq!(actual, "preserved");
    let quarantines: Vec<_> = std::fs::read_dir(logical)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("replorigin_checkpoint.corrupt-")
        })
        .collect();
    assert_eq!(quarantines.len(), 1);
    assert_eq!(std::fs::read(&quarantines[0]).unwrap(), [0; 8]);
    catalog.pool().close().await;
    drop(catalog);

    let temporary = Catalog::open(None).await.unwrap();
    let fsync: String = sqlx::query_scalar("SHOW fsync")
        .fetch_one(temporary.pool())
        .await
        .unwrap();
    assert_eq!(fsync, "off");
    temporary.pool().close().await;
}
