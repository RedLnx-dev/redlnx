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

// SPDX-License-Identifier: AGPL-3.0-only
//
// Look packs. A pack is a
// directory: a `pack.json` manifest, its LUT/HaldCLUT files and, for FOSS packs,
// its own LICENSE/NOTICE.
//
// `scan(dirs)` reads bundled (crates/render/assets/packs/) and user
// (<catalog>/packs/) packs through the same code. Not wired into `render_with`:
// resolved cubes go through `apply_3d_lut`.
//
// Fail-soft: a malformed manifest or unreadable entry is logged and skipped, so
// one bad user pack cannot hide the shipped ones.
//
// Entries reuse the crate's LUT readers:
//   *.cube / *.cube.gz -> `read_cube`
//   *.png / *.tif      -> `load_hald_clut_resampled` (resampled to the crate
//                         DEFAULT_SIZE cube)

use std::collections::BTreeMap;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};

use crate::operators::lut3d::{
    DEFAULT_SIZE, Lut3D, LutEncoding, apply_3d_lut, bake_lut_from_chain, load_hald_clut_resampled,
    read_cube,
};

const MAX_PACK_CUBE_SIZE: usize = 64;

/// What a pack ships. Only `Lut`/`Haldclut` resolve to a `Lut3D`; `Basecurve`
/// and `Dcp` are reserved manifest kinds with no reader yet, recognised and
/// skipped with a log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PackKind {
    Lut,
    Haldclut,
    Basecurve,
    Dcp,
}

/// Working colour space a pack's cubes are authored in, recorded for the apply
/// seam; the loader does no colour transform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum PackColorspace {
    #[default]
    Srgb,
    Rec709,
}

/// One look in a pack manifest: a stable `key`, the `file` next to `pack.json`,
/// and a human `label` for the UI.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PackEntry {
    pub key: String,
    pub file: String,
    pub label: String,
}

/// `pack.json` — the manifest at the root of a pack directory.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PackManifest {
    pub name: String,
    pub kind: PackKind,
    pub entries: Vec<PackEntry>,
    #[serde(default)]
    pub colorspace: PackColorspace,
    /// The transfer the pack's cubes index; absent = linear, as packs were
    /// written before it existed.
    #[serde(default)]
    pub encoding: LutEncoding,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub attribution: String,
    #[serde(default)]
    pub source_url: String,
}

/// A resolved look: the loaded cube plus the provenance the UI surfaces. Cheap
/// to clone (`Arc`-shared cube), so the render path can snapshot it off a lock.
#[derive(Clone)]
pub struct PackLook {
    /// Namespaced `"<pack>/<entry.key>"` — unique across packs by construction.
    pub key: String,
    pub label: String,
    pub pack: String,
    pub attribution: String,
    pub colorspace: PackColorspace,
    /// Entry file this cube came from. Which dir won the key (bundled vs user)
    /// is only known at scan time.
    pub file: PathBuf,
    pub lut: Arc<Lut3D>,
}

/// Loaded look registry keyed by namespaced look key. Later dirs override
/// earlier ones, so a user pack can shadow a bundled key.
#[derive(Clone, Default)]
pub struct PackRegistry {
    looks: BTreeMap<String, PackLook>,
}

impl PackRegistry {
    pub fn get(&self, key: &str) -> Option<&PackLook> {
        self.looks.get(key)
    }

    /// Resolved looks in stable key order (BTreeMap) — deterministic UI lists.
    pub fn looks(&self) -> impl Iterator<Item = &PackLook> {
        self.looks.values()
    }

    /// Adds looks no scanned pack holds; a scanned key keeps its own.
    pub fn extend(&mut self, looks: impl IntoIterator<Item = PackLook>) {
        for look in looks {
            self.looks.entry(look.key.clone()).or_insert(look);
        }
    }

    pub fn len(&self) -> usize {
        self.looks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.looks.is_empty()
    }
}

/// Stateless entry point. `scan` is the whole API surface: hand it the dirs to
/// read (bundled first, user second) and get a fail-soft registry back.
pub struct PackLoader;

impl PackLoader {
    /// Shared directory discovery for self-contained packs and plugins.
    pub fn manifest_directories(dirs: &[PathBuf], manifest: &str) -> Vec<PathBuf> {
        let mut found = Vec::new();
        for dir in dirs {
            let Ok(entries) = std::fs::read_dir(dir) else {
                continue;
            };
            let mut entries: Vec<_> = entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.is_dir() && path.join(manifest).is_file())
                .collect();
            entries.sort();
            found.extend(entries);
        }
        found
    }

    /// Scan `dirs` (e.g. `[bundled_dir, user_dir]`) through one path and merge.
    /// Missing or unreadable dirs are skipped; the result is always valid.
    pub fn scan(dirs: &[PathBuf]) -> PackRegistry {
        let mut looks: BTreeMap<String, PackLook> = BTreeMap::new();
        for dir in dirs {
            scan_dir(dir, &mut looks);
        }
        PackRegistry { looks }
    }
}

fn scan_dir(dir: &Path, out: &mut BTreeMap<String, PackLook>) {
    for pack_dir in PackLoader::manifest_directories(&[dir.to_path_buf()], "pack.json") {
        let manifest_path = pack_dir.join("pack.json");
        match load_pack(&pack_dir, &manifest_path) {
            Ok(resolved) => {
                for look in resolved {
                    let key = look.key.clone();
                    let winner = look.file.clone();
                    if let Some(loser) = out.insert(key.clone(), look) {
                        tracing::warn!(
                            "packs: key '{}' from {} overrides previous pack entry from {}",
                            key,
                            winner.display(),
                            loser.file.display()
                        );
                    }
                }
            }
            Err(err) => {
                tracing::warn!("packs: skip malformed pack {} ({err})", pack_dir.display())
            }
        }
    }
}

fn load_pack(pack_dir: &Path, manifest_path: &Path) -> Result<Vec<PackLook>, String> {
    let text = std::fs::read_to_string(manifest_path).map_err(|err| err.to_string())?;
    let manifest: PackManifest = serde_json::from_str(&text).map_err(|err| err.to_string())?;

    if !is_safe_manifest_id(&manifest.name) {
        tracing::warn!(
            "packs: skip pack with unsafe name '{}' in {}",
            manifest.name,
            pack_dir.display()
        );
        return Ok(Vec::new());
    }

    if matches!(manifest.kind, PackKind::Basecurve | PackKind::Dcp) {
        tracing::info!(
            "packs: '{}' kind={:?} is a reserved slot — skipped (no reader for this kind yet)",
            manifest.name,
            manifest.kind
        );
        return Ok(Vec::new());
    }

    let mut looks = Vec::with_capacity(manifest.entries.len());
    for entry in &manifest.entries {
        if !is_safe_manifest_id(&entry.key) {
            tracing::warn!(
                "packs: skip entry '{}' in '{}' (empty or path-like key)",
                entry.key,
                manifest.name
            );
            continue;
        }
        let file_path = pack_dir.join(&entry.file);
        // Resampling an oversized cube happens in its own domain; the
        // encoding is stamped after.
        match resolve_entry(&file_path).map(|lut| Lut3D {
            encoding: manifest.encoding,
            ..lut
        }) {
            Ok(lut) => looks.push(PackLook {
                key: format!("{}/{}", manifest.name, entry.key),
                label: entry.label.clone(),
                pack: manifest.name.clone(),
                attribution: manifest.attribution.clone(),
                colorspace: manifest.colorspace,
                file: file_path,
                lut: Arc::new(lut),
            }),
            Err(err) => tracing::warn!(
                "packs: skip entry '{}' in '{}' ({err})",
                entry.key,
                manifest.name
            ),
        }
    }
    Ok(looks)
}

fn is_safe_manifest_id(id: &str) -> bool {
    !id.is_empty() && !id.contains(['/', '\\'])
}

/// Resolve one entry file to a `Lut3D` by extension, reusing the existing LUT
/// loaders. `.cube.gz` is checked before `.cube` (the double extension).
fn resolve_entry(path: &Path) -> Result<Lut3D, String> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();

    if name.ends_with(".cube.gz") {
        let file = File::open(path).map_err(|err| err.to_string())?;
        cap_pack_cube_size(
            read_cube(BufReader::new(GzDecoder::new(file))).map_err(|err| err.to_string())?,
            path,
        )
    } else if name.ends_with(".cube") {
        let file = File::open(path).map_err(|err| err.to_string())?;
        cap_pack_cube_size(
            read_cube(BufReader::new(file)).map_err(|err| err.to_string())?,
            path,
        )
    } else if name.ends_with(".png") || name.ends_with(".tif") || name.ends_with(".tiff") {
        let bytes = std::fs::read(path).map_err(|err| err.to_string())?;
        load_hald_clut_resampled(&bytes, DEFAULT_SIZE).map_err(|err| err.to_string())
    } else {
        Err(format!(
            "unsupported entry file '{name}' (want .cube / .cube.gz / .png Hald)"
        ))
    }
}

fn cap_pack_cube_size(lut: Lut3D, path: &Path) -> Result<Lut3D, String> {
    if lut.size <= MAX_PACK_CUBE_SIZE {
        return Ok(lut);
    }
    tracing::warn!(
        "packs: resample oversized LUT {} from {}^3 to {}^3",
        path.display(),
        lut.size,
        DEFAULT_SIZE
    );
    Ok(resample_lut(&lut, DEFAULT_SIZE))
}

fn resample_lut(native: &Lut3D, target_size: usize) -> Lut3D {
    let mut lut = bake_lut_from_chain(|img| apply_3d_lut(img, native), target_size);
    lut.title = native.title.clone();
    lut
}

#[cfg(test)]
#[path = "packs_tests.rs"]
mod tests;
