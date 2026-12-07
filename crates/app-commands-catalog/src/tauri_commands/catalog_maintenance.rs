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

use std::sync::atomic::AtomicBool;

use redlnx_app::catalog_dir;
use redlnx_app::governor::governor;
use redlnx_catalog::maintenance::{CompactEstimate, CompactReport};
use redlnx_catalog::{DestinationVolume, Store};
use serde::Serialize;
use tauri::Emitter;

const PROGRESS_EVENT: &str = "catalog-compact-progress";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogCompactCheck {
    #[serde(flatten)]
    pub estimate: CompactEstimate,
    /// Free space on the catalog's disk; None when no volume answers for it.
    pub available_bytes: Option<u64>,
}

#[tauri::command]
pub async fn catalog_compact_estimate() -> Result<CatalogCompactCheck, String> {
    let pool = super::library::library_pool().await?;
    let estimate = Store::new(pool)
        .compact_estimate()
        .await
        .map_err(|error| error.to_string())?;
    Ok(CatalogCompactCheck {
        estimate,
        available_bytes: DestinationVolume::probe(&catalog_dir::library_dir()).available_bytes,
    })
}

/// Rewrites the tables the last estimate named, with the background jobs
/// parked: each rewrite locks its table until it ends.
#[tauri::command]
pub async fn catalog_compact(
    app: tauri::AppHandle,
    tables: Vec<String>,
) -> Result<CompactReport, String> {
    let pool = super::library::library_pool().await?;
    let store = Store::new(pool);
    // A rewrite needs room for the new copy of its table beside the old one.
    let estimate = store
        .compact_estimate()
        .await
        .map_err(|error| error.to_string())?;
    let largest = estimate
        .tables
        .iter()
        .filter(|table| tables.contains(&table.table))
        .map(|table| table.total_bytes.max(0) as u64)
        .max()
        .unwrap_or(0);
    if let Some(available) = DestinationVolume::probe(&catalog_dir::library_dir()).available_bytes
        && available < largest
    {
        return Err(format!(
            "not enough free disk space next to the catalog: {} MB needed, {} MB free",
            largest >> 20,
            available >> 20
        ));
    }

    let _lease = governor()
        .try_enter_foreground()
        .ok_or_else(|| "another foreground job owns the machine".to_string())?;
    super::library_ingest::library_ingest_park();
    super::library_previews::library_previews_park();
    super::library_fingerprint::library_fingerprint_park();
    super::library_semantic::library_semantic_park();
    super::library_faces::library_faces_park();
    super::profiling::wait_for_background_drain(&AtomicBool::new(false)).await?;

    let total = tables.len();
    store
        .compact(&tables, |done, table| {
            let _ = app.emit(
                PROGRESS_EVENT,
                serde_json::json!({ "done": done, "total": total, "table": table }),
            );
        })
        .await
        .map_err(|error| error.to_string())
}
