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

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use redlnx_common::plugins::{
    PluginAdapter, PluginAsset, PluginEntry, PluginImageFormat, PluginManifest, PluginParameter,
    PluginSelection, PluginSlot, safe_id, safe_relative_file,
};
use redlnx_engine::plugins::{hash_file, load, platform, verify};
use serde::{Deserialize, Serialize};

use crate::command_support::security_block::{self, Feature};

const INDEX_URL: &str = "https://raw.githubusercontent.com/RedLnx-deps/redlnx-runtime-deps/plugin-index-v1/plugin-index.json";
static BROWSER_INDEX: OnceLock<Mutex<Option<PluginIndex>>> = OnceLock::new();

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PluginIndex {
    pub plugins: Vec<CuratedPlugin>,
    #[serde(default)]
    pub community: Vec<CommunityPlugin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fetch_error: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CommunityPlugin {
    pub name: String,
    pub source_url: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CuratedPlugin {
    pub id: String,
    pub name: String,
    pub version: String,
    pub license: String,
    pub source_url: String,
    pub image_format: PluginImageFormat,
    pub packages: BTreeMap<String, Package>,
    pub licenses: Vec<License>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Package {
    pub url: String,
    pub sha256: String,
    pub executable: String,
    pub architectures: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct License {
    pub file: String,
    pub url: String,
    pub sha256: String,
}

/// The sole index request, called by the browser's explicit open action.
pub fn index() -> Result<PluginIndex, String> {
    let client = redlnx_ml::download::client()?;
    let remote = (|| {
        let response = client
            .get(INDEX_URL)
            .timeout(std::time::Duration::from_secs(20))
            .send()
            .and_then(reqwest::blocking::Response::error_for_status)
            .map_err(|error| error.to_string())?;
        let mut bytes = Vec::new();
        response
            .take(1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| error.to_string())?;
        if bytes.len() > 1024 * 1024 {
            return Err("plugin index exceeds 1 MiB".into());
        }
        serde_json::from_slice::<PluginIndex>(&bytes).map_err(|error| error.to_string())
    })();
    let result = match remote {
        Ok(index) => index,
        Err(error) => {
            let mut index: PluginIndex =
                serde_json::from_str(include_str!("../../../app/assets/plugin-index.json"))
                    .map_err(|error| error.to_string())?;
            index.fetch_error = Some(error);
            index
        }
    };
    *BROWSER_INDEX
        .get_or_init(|| Mutex::new(None))
        .lock()
        .map_err(|_| "plugin index lock poisoned")? = Some(result.clone());
    Ok(result)
}

struct Staging(PathBuf);
impl Drop for Staging {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn stage() -> Result<Staging, String> {
    std::fs::create_dir_all(super::root()).map_err(|error| error.to_string())?;
    let path = super::root().join(format!(".install-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&path).map_err(|error| error.to_string())?;
    Ok(Staging(path))
}

fn publish(stage: &Staging) -> Result<String, String> {
    let plugin = load(&stage.0)?;
    let selection = PluginSelection {
        plugin_id: plugin.manifest.id.clone(),
        slot: plugin.manifest.capabilities[0],
        parameters: BTreeMap::new(),
    };
    verify(&plugin, &selection)?;
    let destination = super::root().join(&plugin.manifest.id);
    if destination.exists() {
        return Err("plugin is already installed".into());
    }
    std::fs::rename(&stage.0, destination).map_err(|error| error.to_string())?;
    Ok(plugin.manifest.id)
}

pub fn install_folder(source: &Path) -> Result<String, String> {
    load(source)?;
    let stage = stage()?;
    if stage
        .0
        .canonicalize()
        .map_err(|error| error.to_string())?
        .starts_with(source.canonicalize().map_err(|error| error.to_string())?)
    {
        return Err("plugin source folder contains the installation destination".into());
    }
    copy_folder(source, &stage.0, &mut 0, 0)?;
    publish(&stage)
}

fn copy_folder(
    source: &Path,
    destination: &Path,
    bytes: &mut u64,
    depth: usize,
) -> Result<(), String> {
    if depth > 64 {
        return Err("plugin folder nesting exceeds the installation limit".into());
    }
    for entry in std::fs::read_dir(source).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let metadata =
            std::fs::symlink_metadata(entry.path()).map_err(|error| error.to_string())?;
        if metadata.file_type().is_symlink() {
            return Err("plugin installation does not follow symbolic links".into());
        }
        let target = destination.join(entry.file_name());
        if metadata.is_dir() {
            std::fs::create_dir(&target).map_err(|error| error.to_string())?;
            copy_folder(&entry.path(), &target, bytes, depth + 1)?;
        } else if metadata.is_file() {
            *bytes = bytes.saturating_add(metadata.len());
            if *bytes > 16 * 1024 * 1024 * 1024 {
                return Err("plugin installation exceeds 16 GiB".into());
            }
            std::fs::copy(entry.path(), target).map_err(|error| error.to_string())?;
        } else {
            return Err("unsupported plugin file type".into());
        }
    }
    Ok(())
}

pub fn install_curated(
    id: &str,
    progress: crate::runtime_download::ProgressSink<'_>,
) -> Result<String, String> {
    let index = BROWSER_INDEX
        .get_or_init(|| Mutex::new(None))
        .lock()
        .map_err(|_| "plugin index lock poisoned")?
        .clone()
        .ok_or("open the plugin browser before installing")?;
    let plugin = index
        .plugins
        .into_iter()
        .find(|plugin| plugin.id == id)
        .ok_or("curated plugin not found")?;
    if plugin.id != "realesrgan-ncnn" || !safe_id(&plugin.id) || plugin.license.trim().is_empty() {
        return Err("unsupported curated plugin package".into());
    }
    let package = plugin
        .packages
        .get(platform())
        .ok_or("plugin is unavailable for this platform")?;
    if !package
        .architectures
        .iter()
        .any(|arch| arch == std::env::consts::ARCH)
    {
        return Err("curated enhancer is unavailable for this CPU architecture".into());
    }
    if !safe_relative_file(&package.executable) {
        return Err("invalid plugin executable path".into());
    }
    // A new attempt: what an earlier one had refused is listed again if it recurs.
    security_block::take(Feature::Plugin, None);
    let stage = stage()?;
    let archive = download(
        &package.url,
        &package.sha256,
        "plugin.zip",
        &stage.0,
        progress,
    )?;
    unpack(&archive, &stage.0)?;
    for license in &plugin.licenses {
        if !safe_relative_file(&license.file) {
            return Err("invalid plugin license path".into());
        }
        download(
            &license.url,
            &license.sha256,
            &license.file,
            &stage.0,
            progress,
        )?;
    }
    let asset = |file: &str| -> Result<PluginAsset, String> {
        Ok(PluginAsset {
            file: file.into(),
            blake3: hash_file(&contained_file(&stage.0, file)?)?,
        })
    };
    let executable = asset(&package.executable)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            contained_file(&stage.0, &package.executable)?,
            std::fs::Permissions::from_mode(0o755),
        )
        .map_err(|error| error.to_string())?;
    }
    let files = ["vcomp140.dll", "vcomp140d.dll"]
        .iter()
        .filter(|file| stage.0.join(file).is_file())
        .map(|file| asset(file))
        .collect::<Result<Vec<_>, _>>()?;
    let manifest = PluginManifest {
        id: plugin.id,
        name: plugin.name,
        version: plugin.version,
        license: plugin.license,
        source_url: plugin.source_url,
        image_format: PluginImageFormat::Png8,
        capabilities: vec![PluginSlot::Upscale],
        entries: BTreeMap::from([(
            platform().into(),
            PluginEntry {
                executable,
                args: Vec::new(),
                files,
                adapter: Some(PluginAdapter::RealesrganNcnn),
            },
        )]),
        models: vec![
            asset("models/realesrgan-x4plus.bin")?,
            asset("models/realesrgan-x4plus.param")?,
        ],
        parameters: BTreeMap::from([
            (
                "scale".into(),
                PluginParameter::Number {
                    label: "Scale".into(),
                    default: 4.0,
                    min: 4.0,
                    max: 4.0,
                    step: 1.0,
                },
            ),
            (
                "tile".into(),
                PluginParameter::Number {
                    label: "Tile".into(),
                    default: 0.0,
                    min: 0.0,
                    max: 2048.0,
                    step: 32.0,
                },
            ),
            (
                "gpu".into(),
                PluginParameter::Number {
                    label: "Vulkan device".into(),
                    default: 0.0,
                    min: 0.0,
                    max: 32.0,
                    step: 1.0,
                },
            ),
            (
                "tta".into(),
                PluginParameter::Boolean {
                    label: "TTA".into(),
                    default: false,
                },
            ),
        ]),
    };
    let bytes = serde_json::to_vec_pretty(&manifest).map_err(|error| error.to_string())?;
    redlnx_common::canonical_io::atomic_write_canonical(&stage.0.join("plugin.json"), &bytes)
        .map_err(|error| error.to_string())?;
    std::fs::remove_file(archive).map_err(|error| error.to_string())?;
    publish(&stage)
}

fn download(
    url: &str,
    pin: &str,
    name: &str,
    directory: &Path,
    progress: crate::runtime_download::ProgressSink<'_>,
) -> Result<PathBuf, String> {
    if pin.len() != 64 || !pin.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("plugin download hash is required".into());
    }
    let spec = crate::runtime_download::ArchiveSpec {
        url,
        archive_name: name,
        label: "plugin",
        expected_sha256: Some(pin),
        expected_size: None,
        host_locked: true,
        flavour: None,
        package_index: 0,
        package_count: 1,
    };
    Ok(
        crate::runtime_download::fetch_pinned_archive(&spec, directory, progress, Feature::Plugin)?
            .path,
    )
}

fn unpack(archive: &Path, directory: &Path) -> Result<(), String> {
    // A file security software or a policy keeps from landing is listed.
    let refused = |path: &Path, error: std::io::Error| {
        security_block::record(Feature::Plugin, None, path, &error);
        error.to_string()
    };
    let file = std::fs::File::open(archive).map_err(|error| error.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|error| error.to_string())?;
    let mut total = 0u64;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(|error| error.to_string())?;
        let entry_name = entry.name().map_err(|error| error.to_string())?;
        if !safe_relative_file(entry_name.trim_end_matches('/')) {
            return Err("plugin archive contains an unsafe path".into());
        }
        let path = entry
            .enclosed_name()
            .ok_or("plugin archive contains an unsafe path")?;
        if entry
            .unix_mode()
            .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err("plugin archive contains a symbolic link".into());
        }
        total = total.saturating_add(entry.size());
        if total > 2 * 1024 * 1024 * 1024 {
            return Err("plugin archive exceeds 2 GiB".into());
        }
        let target = directory.join(path);
        if entry.is_dir() {
            std::fs::create_dir_all(&target).map_err(|error| refused(&target, error))?;
        } else {
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent).map_err(|error| refused(parent, error))?;
            }
            let mut output = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&target)
                .map_err(|error| refused(&target, error))?;
            std::io::copy(&mut entry, &mut output).map_err(|error| refused(&target, error))?;
            output.flush().map_err(|error| refused(&target, error))?;
        }
    }
    Ok(())
}

fn contained_file(root: &Path, file: &str) -> Result<PathBuf, String> {
    if !safe_relative_file(file) {
        return Err("invalid plugin asset path".into());
    }
    let root = root.canonicalize().map_err(|error| error.to_string())?;
    let path = root
        .join(file)
        .canonicalize()
        .map_err(|error| error.to_string())?;
    if !path.starts_with(&root) || !path.is_file() {
        return Err("plugin asset escapes installation directory".into());
    }
    Ok(path)
}

#[cfg(test)]
#[path = "install_tests.rs"]
mod tests;
