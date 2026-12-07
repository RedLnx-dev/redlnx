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

//! Read-only attach to the library store the app is already running.
//!
//! The CLIP probe reads the library's vectors for its sampled photos, without
//! disturbing anything. `Catalog::open` would start a second embedded Postgres
//! over the same data dir and run the migrations against live data, so this
//! module reads the running server's port from `postmaster.pid` and the
//! password the app persisted, connects, and only issues SELECTs. With the app
//! closed there is no `postmaster.pid` and the caller reports "not running".

use std::collections::HashMap;
use std::path::PathBuf;

use redlnx_catalog::{PgPool, Store};
use redlnx_ml::clip::DEFAULT_CLIP_MODEL;

/// Line of `postmaster.pid` holding the port (1-based, per the Postgres file
/// format: pid, data dir, start time, port, …).
const POSTMASTER_PORT_LINE: usize = 4;
const BOOTSTRAP_SUPERUSER: &str = "postgres";
const APP_DATABASE: &str = "redlnx";

/// The library's own CLIP vectors for `paths`, keyed by path. Scoring these
/// instead of re-embedding the files measures the index the product queries.
pub fn clip_embeddings(paths: &[String]) -> Result<HashMap<String, Vec<f32>>, String> {
    let url = running_database_url()?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("preflight semantic runtime: {error}"))?;
    runtime.block_on(async move {
        let pool = PgPool::connect(&url)
            .await
            .map_err(|error| format!("library store unreachable: {error}"))?;
        let rows = Store::new(pool.clone())
            .embeddings_for_paths(paths, DEFAULT_CLIP_MODEL)
            .await
            .map_err(|error| format!("embedding read failed: {error}"));
        pool.close().await;
        rows
    })
}

fn library_store_dir() -> PathBuf {
    crate::catalog_dir::library_dir()
}

fn running_database_url() -> Result<String, String> {
    let store_dir = library_store_dir();
    let pid_file = store_dir.join("data").join("postmaster.pid");
    let pid = std::fs::read_to_string(&pid_file)
        .map_err(|_| "library store not running (no postmaster.pid)".to_string())?;
    let port = pid
        .lines()
        .nth(POSTMASTER_PORT_LINE - 1)
        .map(str::trim)
        .filter(|port| !port.is_empty())
        .ok_or_else(|| format!("no port in '{}'", pid_file.display()))?;
    let password = std::fs::read_to_string(store_dir.join("pgpass"))
        .map_err(|error| format!("library password unreadable: {error}"))?;
    Ok(format!(
        "postgresql://{BOOTSTRAP_SUPERUSER}:{}@127.0.0.1:{port}/{APP_DATABASE}",
        password.trim()
    ))
}
