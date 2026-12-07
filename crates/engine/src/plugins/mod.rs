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

mod runner;
#[cfg(test)]
mod tests;

pub use runner::{PluginProgress, run};

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use redlnx_common::plugins::{PluginAsset, PluginManifest, PluginProvenance, PluginSelection};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct InstalledPlugin {
    pub manifest: PluginManifest,
    pub manifest_hash: String,
    #[serde(skip)]
    pub directory: PathBuf,
}

pub fn platform() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

pub fn scan(dirs: &[PathBuf]) -> Vec<InstalledPlugin> {
    let mut registry = BTreeMap::new();
    for directory in redlnx_render::packs::PackLoader::manifest_directories(dirs, "plugin.json") {
        if directory
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with('.'))
        {
            continue;
        }
        match load(&directory) {
            Ok(plugin) => {
                registry.insert(plugin.manifest.id.clone(), plugin);
            }
            Err(error) => tracing::warn!(%error, "plugin manifest skipped"),
        }
    }
    registry.into_values().collect()
}

pub fn load(directory: &Path) -> Result<InstalledPlugin, String> {
    let path = directory.join("plugin.json");
    let metadata = std::fs::metadata(&path).map_err(|error| error.to_string())?;
    if metadata.len() > 1024 * 1024 {
        return Err("plugin manifest exceeds 1 MiB".into());
    }
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    let manifest: PluginManifest =
        serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
    manifest.validate()?;
    if !manifest.entries.contains_key(platform()) {
        return Err("plugin has no entry for this platform".into());
    }
    Ok(InstalledPlugin {
        manifest,
        manifest_hash: blake3::hash(&bytes).to_hex().to_string(),
        directory: directory.to_path_buf(),
    })
}

pub fn hash_file(path: &Path) -> Result<String, String> {
    let mut file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    let mut hasher = blake3::Hasher::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = file.read(&mut buffer).map_err(|error| error.to_string())?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

pub fn asset_path(plugin: &InstalledPlugin, asset: &PluginAsset) -> Result<PathBuf, String> {
    let root = plugin
        .directory
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let path = root
        .join(&asset.file)
        .canonicalize()
        .map_err(|error| error.to_string())?;
    if !path.starts_with(&root) || !path.is_file() {
        return Err(format!(
            "plugin asset escapes its directory: {}",
            asset.file
        ));
    }
    if hash_file(&path)? != asset.blake3.to_ascii_lowercase() {
        return Err(format!("plugin asset hash mismatch: {}", asset.file));
    }
    Ok(path)
}

pub fn verify(
    plugin: &InstalledPlugin,
    selection: &PluginSelection,
) -> Result<PluginProvenance, String> {
    let current = load(&plugin.directory)?;
    if current.manifest_hash != plugin.manifest_hash {
        return Err("plugin manifest changed, consent required again".into());
    }
    if selection.plugin_id != plugin.manifest.id
        || !plugin.manifest.capabilities.contains(&selection.slot)
    {
        return Err("plugin does not support this export slot".into());
    }
    let entry = &plugin.manifest.entries[platform()];
    asset_path(plugin, &entry.executable)?;
    for asset in &entry.files {
        asset_path(plugin, asset)?;
    }
    let mut model_hashes = BTreeMap::new();
    for model in &plugin.manifest.models {
        asset_path(plugin, model)?;
        model_hashes.insert(model.file.clone(), model.blake3.clone());
    }
    Ok(PluginProvenance {
        id: plugin.manifest.id.clone(),
        version: plugin.manifest.version.clone(),
        manifest_hash: plugin.manifest_hash.clone(),
        binary_hash: entry.executable.blake3.clone(),
        model_hashes,
        parameters: plugin.manifest.resolve_parameters(&selection.parameters)?,
    })
}
