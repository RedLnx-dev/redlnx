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

pub mod export;
mod install;
pub mod worker;

pub use install::{PluginIndex, index, install_curated, install_folder};

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use redlnx_common::plugins::PluginSelection;
use redlnx_engine::plugins::{InstalledPlugin, scan, verify};
use serde::Serialize;

static CANCELLED: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicUsize = AtomicUsize::new(0);

pub struct PluginExportRun;
impl PluginExportRun {
    pub fn enter() -> Self {
        RUNNING.fetch_add(1, Ordering::Relaxed);
        Self
    }
}
impl Drop for PluginExportRun {
    fn drop(&mut self) {
        RUNNING.fetch_sub(1, Ordering::Relaxed);
    }
}

pub fn begin_export(has_plugins: bool) -> Option<PluginExportRun> {
    has_plugins.then(PluginExportRun::enter)
}

pub fn reset_cancel() {
    CANCELLED.store(false, Ordering::Relaxed);
}
pub fn cancelled() -> bool {
    CANCELLED.load(Ordering::Relaxed)
}
pub fn cancel() -> bool {
    if RUNNING.load(Ordering::Relaxed) == 0 {
        return false;
    }
    CANCELLED.store(true, Ordering::Relaxed);
    true
}

pub fn root() -> PathBuf {
    crate::app_paths::default_app_data_dir().join("plugins")
}

fn consent_path() -> PathBuf {
    root().join("consents.json")
}

#[derive(Serialize)]
pub struct PluginInfo {
    #[serde(flatten)]
    pub plugin: InstalledPlugin,
    pub consented: bool,
}

pub fn list() -> Vec<PluginInfo> {
    let consents = consents();
    scan(&directories())
        .into_iter()
        .map(|plugin| {
            let consented = consents.contains(&plugin.manifest_hash);
            PluginInfo { plugin, consented }
        })
        .collect()
}

fn directories() -> Vec<PathBuf> {
    let bundled = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(|path| path.join("plugins")));
    bundled.into_iter().chain(std::iter::once(root())).collect()
}

fn consents() -> BTreeSet<String> {
    std::fs::read(consent_path())
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub fn resolve(selection: &PluginSelection) -> Result<InstalledPlugin, String> {
    let plugin = scan(&directories())
        .into_iter()
        .find(|plugin| plugin.manifest.id == selection.plugin_id)
        .ok_or_else(|| format!("plugin not installed: {}", selection.plugin_id))?;
    verify(&plugin, selection)?;
    if !consents().contains(&plugin.manifest_hash) {
        return Err(format!("plugin consent required: {}", selection.plugin_id));
    }
    Ok(plugin)
}

pub fn consent(id: &str, manifest_hash: &str) -> Result<(), String> {
    let plugin = scan(&directories())
        .into_iter()
        .find(|plugin| plugin.manifest.id == id)
        .ok_or("plugin not installed")?;
    if plugin.manifest_hash != manifest_hash {
        return Err("plugin manifest changed, review the new version".into());
    }
    let selection = PluginSelection {
        plugin_id: id.into(),
        slot: plugin.manifest.capabilities[0],
        parameters: Default::default(),
    };
    verify(&plugin, &selection)?;
    std::fs::create_dir_all(root()).map_err(|error| error.to_string())?;
    let path = consent_path();
    let _guard = redlnx_common::canonical_io::lock_canonical_path(&path)
        .map_err(|error| error.to_string())?;
    let mut consent = consents();
    consent.insert(manifest_hash.into());
    let bytes = serde_json::to_vec_pretty(&consent).map_err(|error| error.to_string())?;
    redlnx_common::canonical_io::atomic_write_canonical(&path, &bytes)
        .map_err(|error| error.to_string())
}
