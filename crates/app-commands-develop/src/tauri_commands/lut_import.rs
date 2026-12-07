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
// Standalone `.cube` import. The file is read, checked and copied into the
// user's packs dir under a key that survives restarts; the original is never
// written. Every import lands in the `imported-luts` pack, whose manifest
// declares its cubes sRGB-encoded: grading LUTs are authored on display-encoded
// values, and the display seam applies them through that transfer.
//
// Refused, with the reason and an alternative: a 1D or unreadable file,
// non-numeric values, an input range other than 0..1, a LUT for camera log
// footage.

use std::path::Path;

use redlnx_render::{LutEncoding, PackColorspace, PackEntry, PackKind, PackManifest, read_cube};
use serde::Serialize;
use tauri::State;

use crate::state::AppState;

pub const IMPORTED_LUT_PACK: &str = "imported-luts";
const MAX_CUBE_BYTES: u64 = 64 * 1024 * 1024;
/// Transfers of camera log footage, as LUT makers spell them in one word or
/// two ("F-Log", "SLog3", "Log C").
const LOG_INPUTS: [&str; 18] = [
    "flog", "flog2", "slog", "slog2", "slog3", "vlog", "logc", "logc3", "logc4", "clog", "clog2",
    "clog3", "nlog", "dlog", "log3g10", "cineon", "acescct", "hlg",
];

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ImportedLut {
    /// The look key photos persist (`imported-luts/<entry>`).
    pub key: String,
    pub label: String,
    /// The same file was already imported: nothing was copied again.
    pub duplicate: bool,
}

/// Imports rewrite the one pack manifest: one at a time.
static IMPORTING: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[tauri::command(async)]
pub fn import_cube_lut(path: String, state: State<'_, AppState>) -> Result<ImportedLut, String> {
    let _importing = IMPORTING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let packs_dir = redlnx_app::catalog_dir::packs_dir();
    let imported = import_cube_into(Path::new(&path), &packs_dir)?;
    publish(imported, &state)
}

/// Stores a cube RedLnx made itself (`bytes`, `.cube` text) as an imported
/// LUT, under the same checks and key, and loads it for the develop.
pub(crate) fn store_own_cube(
    bytes: &[u8],
    stem: &str,
    state: &AppState,
) -> Result<ImportedLut, String> {
    let _importing = IMPORTING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let imported = store_cube(bytes, stem, &redlnx_app::catalog_dir::packs_dir())?;
    publish(imported, state)
}

fn publish(imported: ImportedLut, state: &AppState) -> Result<ImportedLut, String> {
    // A duplicate copied nothing: the registry already holds its look.
    if imported.duplicate && state.pack_looks().get(&imported.key).is_some() {
        return Ok(imported);
    }
    let registry = super::look_packs::reload_registry();
    if registry.get(&imported.key).is_none() {
        return Err(format!("{} was copied but did not load", imported.label));
    }
    *state
        .pack_looks
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = registry;
    Ok(imported)
}

pub(crate) fn import_cube_into(source: &Path, packs_dir: &Path) -> Result<ImportedLut, String> {
    let bytes = read_source(source)?;
    let stem = source
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("LUT")
        .to_string();
    store_cube(&bytes, &stem, packs_dir)
}

fn store_cube(bytes: &[u8], stem: &str, packs_dir: &Path) -> Result<ImportedLut, String> {
    let title = checked_title(bytes, stem)?;
    let digest = blake3::hash(bytes).to_hex()[..12].to_string();
    let dir = packs_dir.join(IMPORTED_LUT_PACK);
    let mut manifest = read_manifest(&dir)?;
    if let Some(entry) = manifest
        .entries
        .iter()
        .find(|entry| entry.key.ends_with(&digest))
    {
        return Ok(ImportedLut {
            key: format!("{IMPORTED_LUT_PACK}/{}", entry.key),
            label: entry.label.clone(),
            duplicate: true,
        });
    }
    let entry_key = format!(
        "{}-{digest}",
        redlnx_engine::profiling::slugify_filename(stem)
    );
    let file = format!("{entry_key}.cube");
    std::fs::create_dir_all(&dir).map_err(|error| format!("create {}: {error}", dir.display()))?;
    std::fs::write(dir.join(&file), bytes).map_err(|error| format!("copy LUT: {error}"))?;
    manifest.entries.push(PackEntry {
        key: entry_key.clone(),
        file,
        label: title.clone(),
    });
    write_manifest(&dir, &manifest)?;
    Ok(ImportedLut {
        key: format!("{IMPORTED_LUT_PACK}/{entry_key}"),
        label: title,
        duplicate: false,
    })
}

fn read_source(source: &Path) -> Result<Vec<u8>, String> {
    let is_cube = source
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cube"));
    if !is_cube {
        return Err("RedLnx imports .cube LUT files".to_string());
    }
    let size = std::fs::metadata(source)
        .map_err(|error| format!("{}: {error}", source.display()))?
        .len();
    if size > MAX_CUBE_BYTES {
        return Err(format!(
            "the file is {} MB, more than a 3D LUT needs (limit {} MB)",
            size / (1024 * 1024),
            MAX_CUBE_BYTES / (1024 * 1024)
        ));
    }
    std::fs::read(source).map_err(|error| format!("{}: {error}", source.display()))
}

/// The look's name once the cube passes every check.
fn checked_title(bytes: &[u8], stem: &str) -> Result<String, String> {
    let lut = read_cube(bytes).map_err(|error| match error {
        redlnx_render::LutError::Parse(reason) if reason.contains("1D") => {
            "1D LUTs are not supported: RedLnx imports 3D .cube looks".to_string()
        }
        error => format!("not a readable 3D .cube LUT ({error})"),
    })?;
    let finite = lut
        .data
        .iter()
        .flatten()
        .chain(lut.domain_min.iter())
        .chain(lut.domain_max.iter())
        .all(|value| value.is_finite());
    if !finite {
        return Err("the LUT holds values that are not numbers (NaN or infinite)".to_string());
    }
    if lut.domain_min != [0.0; 3] || lut.domain_max != [1.0; 3] {
        return Err(format!(
            "input range {:?}..{:?} is not supported: RedLnx applies a .cube to display values \
             in 0..1. Export the LUT for a 0..1 sRGB input",
            lut.domain_min, lut.domain_max
        ));
    }
    let title = lut
        .title
        .map(|title| title.trim().to_string())
        .filter(|title| !title.is_empty())
        .unwrap_or_else(|| stem.to_string());
    let lowered = format!("{stem} {title}").to_ascii_lowercase();
    let words: Vec<&str> = lowered
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    let names = words
        .iter()
        .map(|word| word.to_string())
        .chain(words.windows(2).map(|pair| pair.concat()));
    if let Some(log) = names
        .into_iter()
        .find(|name| LOG_INPUTS.contains(&name.as_str()))
    {
        return Err(format!(
            "this LUT is made for camera log footage ({log}): RedLnx applies it to the \
             developed photo. Use the version made for sRGB input"
        ));
    }
    Ok(title)
}

fn read_manifest(dir: &Path) -> Result<PackManifest, String> {
    let path = dir.join("pack.json");
    if !path.is_file() {
        return Ok(PackManifest {
            name: IMPORTED_LUT_PACK.to_string(),
            kind: PackKind::Lut,
            entries: Vec::new(),
            colorspace: PackColorspace::Srgb,
            encoding: LutEncoding::Srgb,
            license: String::new(),
            attribution: "Imported LUT".to_string(),
            source_url: String::new(),
        });
    }
    let text =
        std::fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
}

/// Replaced atomically, so a crash never leaves half a manifest that would
/// hide every LUT imported before.
fn write_manifest(dir: &Path, manifest: &PackManifest) -> Result<(), String> {
    let path = dir.join("pack.json");
    redlnx_common::canonical_io::atomic_write_json(&path, manifest)
        .map_err(|error| format!("{}: {error}", path.display()))
}
