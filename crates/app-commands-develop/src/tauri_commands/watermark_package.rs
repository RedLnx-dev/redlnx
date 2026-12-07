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
// A watermark as one file: the definition, the images its layers reference, and
// the faces its text needs, in a zip that reproduces the mark on another machine.
//
// The definition inside references bare asset names and font family names,
// never paths: import re-homes the files into the receiving library and the
// font index finds faces by their name tables.

use std::collections::HashSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use zip::write::SimpleFileOptions;

use super::raster_export_multi::resolve_unique_output;
use super::watermark_library::{LayerArt, WatermarkDefinition};

const DEFINITION_ENTRY: &str = "definition.json";
const ASSETS_PREFIX: &str = "assets/";
const FONTS_PREFIX: &str = "fonts/";

/// A watermark is a logo and a face, not a photo library: past these numbers the
/// archive is not one of ours and is refused before anything is written.
const MAX_ENTRIES: usize = 64;
const MAX_ENTRY_BYTES: u64 = 64 << 20;

pub fn asset_references(definition: &WatermarkDefinition) -> Vec<String> {
    definition
        .layers
        .iter()
        .filter_map(|layer| match &layer.art {
            LayerArt::Image { reference } => Some(reference.clone()),
            LayerArt::Text { .. } => None,
        })
        .collect()
}

pub fn font_families(definition: &WatermarkDefinition) -> Vec<String> {
    definition
        .layers
        .iter()
        .filter_map(|layer| match &layer.art {
            LayerArt::Text { font, .. } => font.clone(),
            LayerArt::Image { .. } => None,
        })
        .collect()
}

/// Write the archive. `assets` is the folder holding the referenced images;
/// `fonts` pairs each family with the file to carry for it.
pub fn write_package(
    definition: &WatermarkDefinition,
    assets: &Path,
    fonts: &[(String, PathBuf)],
    archive: &Path,
) -> Result<(), String> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let json = serde_json::to_string_pretty(definition).map_err(|error| error.to_string())?;
    zip.start_file(DEFINITION_ENTRY, options)
        .map_err(|error| error.to_string())?;
    zip.write_all(json.as_bytes())
        .map_err(|error| error.to_string())?;

    let mut written: HashSet<String> = HashSet::new();
    for reference in asset_references(definition) {
        if !written.insert(reference.clone()) {
            continue;
        }
        let source = assets.join(&reference);
        let bytes = std::fs::read(&source)
            .map_err(|error| format!("read asset {}: {error}", source.display()))?;
        zip.start_file(format!("{ASSETS_PREFIX}{reference}"), options)
            .map_err(|error| error.to_string())?;
        zip.write_all(&bytes).map_err(|error| error.to_string())?;
    }
    for (family, path) in fonts {
        let name = format!(
            "{FONTS_PREFIX}{}.{}",
            file_safe(family),
            path.extension()
                .and_then(|value| value.to_str())
                .unwrap_or("ttf")
        );
        if !written.insert(name.clone()) {
            continue;
        }
        let bytes = std::fs::read(path)
            .map_err(|error| format!("read font {}: {error}", path.display()))?;
        zip.start_file(name, options)
            .map_err(|error| error.to_string())?;
        zip.write_all(&bytes).map_err(|error| error.to_string())?;
    }
    let cursor = zip.finish().map_err(|error| error.to_string())?;
    if let Some(parent) = archive.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(archive, cursor.into_inner())
        .map_err(|error| format!("write {}: {error}", archive.display()))
}

/// Unpack into the receiving library. Assets land under a free name that the
/// returned definition references, so importing twice never shares one file
/// between two definitions.
pub fn read_package(
    archive: &Path,
    assets_into: &Path,
    fonts_into: &Path,
) -> Result<WatermarkDefinition, String> {
    let file = std::fs::File::open(archive)
        .map_err(|error| format!("open {}: {error}", archive.display()))?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file))
        .map_err(|error| format!("read {}: {error}", archive.display()))?;
    if zip.len() > MAX_ENTRIES {
        return Err(format!(
            "the package has {} entries; the limit is {MAX_ENTRIES}",
            zip.len()
        ));
    }
    let mut definition: Option<WatermarkDefinition> = None;
    let mut renamed: Vec<(String, String)> = Vec::new();
    std::fs::create_dir_all(assets_into)
        .map_err(|error| format!("create {}: {error}", assets_into.display()))?;

    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(|error| error.to_string())?;
        let entry_name = entry.name().map_err(|error| error.to_string())?;
        if entry.size() > MAX_ENTRY_BYTES {
            return Err(format!(
                "package entry {entry_name} declares {} bytes; the per-entry limit is {MAX_ENTRY_BYTES}",
                entry.size()
            ));
        }
        // `enclosed_name` is what stops an entry named `../..` from writing
        // outside the library.
        let Some(name) = entry.enclosed_name() else {
            return Err(format!("unsafe path in package: {entry_name}"));
        };
        let name = name.to_string_lossy().replace('\\', "/");
        let mut bytes = Vec::new();
        entry
            .read_to_end(&mut bytes)
            .map_err(|error| format!("read {name}: {error}"))?;
        if name == DEFINITION_ENTRY {
            definition = Some(
                serde_json::from_slice(&bytes)
                    .map_err(|error| format!("parse {DEFINITION_ENTRY}: {error}"))?,
            );
        } else if let Some(asset) = name.strip_prefix(ASSETS_PREFIX) {
            let stored = store_beside(assets_into, asset, &bytes)?;
            if stored != asset {
                renamed.push((asset.to_string(), stored));
            }
        } else if let Some(font) = name.strip_prefix(FONTS_PREFIX) {
            std::fs::create_dir_all(fonts_into)
                .map_err(|error| format!("create {}: {error}", fonts_into.display()))?;
            let target = fonts_into.join(file_safe(font));
            if !target.exists() {
                std::fs::write(&target, &bytes)
                    .map_err(|error| format!("write {}: {error}", target.display()))?;
            }
        }
    }

    let mut definition =
        definition.ok_or_else(|| format!("the package has no {DEFINITION_ENTRY}"))?;
    if definition.name.trim().is_empty() {
        return Err("the packaged watermark has no name".to_string());
    }
    for (from, to) in renamed {
        for layer in &mut definition.layers {
            if let LayerArt::Image { reference } = &mut layer.art
                && *reference == from
            {
                *reference = to.clone();
            }
        }
    }
    Ok(definition)
}

/// Write `name`'s bytes into `dir`, taking a suffix rather than overwriting a
/// file that is already there — another definition may reference it.
fn store_beside(dir: &Path, name: &str, bytes: &[u8]) -> Result<String, String> {
    let safe = file_safe(name);
    let path = Path::new(&safe);
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("watermark");
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("png");
    let mut taken: HashSet<PathBuf> = HashSet::new();
    let target = resolve_unique_output(dir, stem, extension, &mut taken);
    std::fs::write(&target, bytes)
        .map_err(|error| format!("write {}: {error}", target.display()))?;
    target
        .file_name()
        .and_then(|value| value.to_str())
        .map(str::to_string)
        .ok_or_else(|| "asset name is not valid UTF-8".to_string())
}

/// One path component, whatever came in.
fn file_safe(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '.' || ch == '-' || ch == '_' || ch == ' ' {
                ch
            } else {
                '-'
            }
        })
        .collect();
    let cleaned = cleaned.trim_matches('.').trim().to_string();
    if cleaned.is_empty() {
        "asset".to_string()
    } else {
        cleaned
    }
}

/// Send one watermark: the definition, its assets, and the faces this machine has
/// for its text. `destination` is a folder or the archive path itself.
#[tauri::command]
pub fn watermark_package_export(name: String, destination: String) -> Result<String, String> {
    let definition = super::watermark_library::find(&name)
        .ok_or_else(|| format!("watermark '{name}' is not in the library"))?;
    let fonts: Vec<(String, PathBuf)> = font_families(&definition)
        .into_iter()
        .filter_map(|family| super::watermark_fonts::path_of(&family).map(|path| (family, path)))
        .collect();
    let requested = PathBuf::from(destination.trim());
    let archive = if requested.extension().is_some() {
        requested
    } else {
        requested.join(format!(
            "{}.redlnx-watermark.zip",
            file_safe(&definition.name)
        ))
    };
    write_package(
        &definition,
        &super::watermark::watermarks_dir(),
        &fonts,
        &archive,
    )?;
    Ok(archive.display().to_string())
}

/// Receive one watermark. A name already in the library is kept: the import lands
/// beside it rather than replacing what the user already has.
#[tauri::command]
pub fn watermark_package_import(archive: String) -> Result<WatermarkDefinition, String> {
    let library = super::watermark::watermarks_dir();
    let mut definition = read_package(
        Path::new(archive.trim()),
        &library,
        &library.join(super::watermark_fonts::LIBRARY_FONTS_DIR),
    )?;
    let taken = super::watermark_library::listing();
    if taken
        .definitions
        .iter()
        .any(|existing| existing.name == definition.name)
    {
        let mut candidate = format!("{} imported", definition.name);
        let mut suffix = 2;
        while taken
            .definitions
            .iter()
            .any(|existing| existing.name == candidate)
        {
            candidate = format!("{} imported {suffix}", definition.name);
            suffix += 1;
        }
        definition.name = candidate;
    }
    super::watermark_library::save(&definition, None)
}
