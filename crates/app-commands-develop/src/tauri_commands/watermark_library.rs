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
// The watermark library: one named definition per JSON file in the portable
// `watermarks/` folder, beside the image assets its layers reference. No
// catalog table, so the folder is portable as is; a package is one definition
// plus its assets.
//
// The name is the identity: exports select by name, a rename rewrites the file,
// and two definitions can never share one.

use std::path::{Path, PathBuf};

use redlnx_render::watermark::{
    WatermarkArt, WatermarkInk, WatermarkLayer, WatermarkPlacement, WatermarkSpec,
};
use serde::{Deserialize, Serialize};

use super::raster_export_multi::resolve_unique_output;
use super::watermark::{WatermarkContext, expand_template, image_art, watermarks_dir};
use super::watermark_fonts;

/// Suffix that tells a definition apart from the image assets around it.
pub const DEFINITION_SUFFIX: &str = ".watermark.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LayerArt {
    Text {
        /// Tokens expanded per photo: `{copyright}` `{date}` `{year}` `{name}`.
        template: String,
        /// Family name. Absent, or missing on this machine, = the embedded face.
        #[serde(default)]
        font: Option<String>,
        /// sRGB `[0,1]`. Absent = the ink that contrasts with the frame.
        #[serde(default)]
        ink: Option<[f32; 3]>,
        #[serde(default)]
        outline: bool,
    },
    /// A file name inside the library folder, never a path.
    Image { reference: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DefinitionLayer {
    pub art: LayerArt,
    #[serde(default)]
    pub placement: WatermarkPlacement,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WatermarkDefinition {
    pub name: String,
    #[serde(default)]
    pub layers: Vec<DefinitionLayer>,
}

/// What a definition would do before a run touches a photo: `errors` stop the
/// export, `warnings` are only shown. The panel and the export dialog read both
/// through the same call.
#[derive(Debug, Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatermarkCheck {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

impl WatermarkCheck {
    pub fn is_blocked(&self) -> bool {
        !self.errors.is_empty()
    }
}

/// What the editor draws, and which definition layer each drawn layer is.
/// `apply` numbers only what it composited, so an unbuildable layer shifts
/// every later index; `sources` maps them back for handles, selection and drag.
pub struct EditorSpec {
    pub spec: WatermarkSpec,
    pub sources: Vec<usize>,
    pub notes: Vec<String>,
}

/// A definition and every file in the folder that could not be read as one.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryListing {
    pub definitions: Vec<WatermarkDefinition>,
    /// Files that failed to parse, listed so a broken definition stays visible.
    pub unreadable: Vec<String>,
}

impl WatermarkDefinition {
    /// This photo's spec. A layer that cannot be built fails the whole
    /// definition: an export never applies a partial mark.
    pub fn resolve(&self, photo: &WatermarkContext) -> Result<WatermarkSpec, String> {
        if self.layers.is_empty() {
            return Err(format!("watermark '{}' has no layers", self.name));
        }
        let layers = self
            .layers
            .iter()
            .enumerate()
            .map(|(index, layer)| {
                build_layer(layer, Some(photo))
                    .map(|(built, _)| built)
                    .map_err(|error| layer_error(&self.name, index, &error))
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(WatermarkSpec { layers })
    }

    /// The editor's view: the layers that can be drawn, plus what stopped the
    /// rest, so the panel keeps drawing while a layer is being typed. Never for
    /// an export.
    pub fn resolve_partial(&self, photo: &WatermarkContext) -> EditorSpec {
        let mut spec = WatermarkSpec { layers: Vec::new() };
        let mut sources = Vec::new();
        let mut notes = Vec::new();
        for (index, layer) in self.layers.iter().enumerate() {
            match build_layer(layer, Some(photo)) {
                Ok((built, warnings)) => {
                    spec.layers.push(built);
                    sources.push(index);
                    notes.extend(warnings);
                }
                Err(error) => notes.push(layer_error(&self.name, index, &error)),
            }
        }
        EditorSpec {
            spec,
            sources,
            notes,
        }
    }

    /// The same build, without a photo: what is broken and what merely needs
    /// saying, for the panel and for the pre-run gate.
    pub fn check(&self) -> WatermarkCheck {
        let mut check = WatermarkCheck::default();
        if self.layers.is_empty() {
            check
                .errors
                .push(format!("watermark '{}' has no layers", self.name));
            return check;
        }
        for (index, layer) in self.layers.iter().enumerate() {
            match build_layer(layer, None) {
                Ok((_, warnings)) => check.warnings.extend(warnings),
                Err(error) => check.errors.push(layer_error(&self.name, index, &error)),
            }
        }
        check
    }
}

fn layer_error(name: &str, index: usize, error: &str) -> String {
    format!("watermark '{name}' layer {}: {error}", index + 1)
}

/// Build one layer. `photo` absent = the pre-run check, where tokens cannot be
/// expanded yet and a non-empty template is all that can be asked of the text.
fn build_layer(
    layer: &DefinitionLayer,
    photo: Option<&WatermarkContext>,
) -> Result<(WatermarkLayer, Vec<String>), String> {
    let mut warnings = Vec::new();
    let art = match &layer.art {
        LayerArt::Image { reference } => image_art(reference)?,
        LayerArt::Text {
            template,
            font,
            ink,
            outline,
        } => {
            if template.trim().is_empty() {
                return Err("the text is empty".to_string());
            }
            let text = match photo {
                Some(photo) => {
                    let expanded = expand_template(template, photo);
                    if expanded.trim().is_empty() {
                        return Err(format!("'{template}' resolved to nothing for this photo"));
                    }
                    expanded
                }
                None => template.clone(),
            };
            let bytes = match font.as_deref() {
                Some(family) => {
                    let loaded = watermark_fonts::load(family);
                    if loaded.is_none() && family != watermark_fonts::EMBEDDED_FAMILY {
                        warnings.push(format!(
                            "font '{family}' is not installed on this machine — using the embedded face"
                        ));
                    }
                    loaded
                }
                None => None,
            };
            WatermarkArt::Text {
                text,
                font: bytes,
                ink: ink.map_or(WatermarkInk::Auto, WatermarkInk::Fixed),
                outline: *outline,
            }
        }
    };
    Ok((
        WatermarkLayer {
            art,
            placement: layer.placement,
        },
        warnings,
    ))
}

/// Sanitized so a name can never steer the write out of the library folder.
fn file_stem_for(name: &str) -> String {
    let stem: String = name
        .trim()
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == ' ' || ch == '-' || ch == '_' {
                ch
            } else {
                '-'
            }
        })
        .collect();
    let stem = stem.trim().to_string();
    if stem.is_empty() {
        "watermark".to_string()
    } else {
        stem
    }
}

fn definition_files() -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(watermarks_dir())
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.ends_with(DEFINITION_SUFFIX))
        })
        .collect();
    files.sort();
    files
}

pub fn read_definition(path: &Path) -> Result<WatermarkDefinition, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("read {}: {error}", path.display()))?;
    let definition: WatermarkDefinition = serde_json::from_str(&text)
        .map_err(|error| format!("parse {}: {error}", path.display()))?;
    if definition.name.trim().is_empty() {
        return Err(format!("{} has no name", path.display()));
    }
    Ok(definition)
}

pub fn listing() -> LibraryListing {
    let mut definitions = Vec::new();
    let mut unreadable = Vec::new();
    for path in definition_files() {
        match read_definition(&path) {
            Ok(definition) => definitions.push(definition),
            Err(error) => unreadable.push(error),
        }
    }
    definitions.sort_by_key(|definition| definition.name.to_lowercase());
    LibraryListing {
        definitions,
        unreadable,
    }
}

/// The definition an export asked for by name, matched exactly as saved.
pub fn find(name: &str) -> Option<WatermarkDefinition> {
    let wanted = name.trim();
    definition_files()
        .into_iter()
        .filter_map(|path| read_definition(&path).ok())
        .find(|definition| definition.name == wanted)
}

/// The definition a job selected, resolved once per run. A name the library
/// does not have is an error, never a silent unmarked export.
pub fn selected(name: Option<&str>) -> Result<Option<WatermarkDefinition>, String> {
    let Some(name) = name.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    find(name)
        .map(Some)
        .ok_or_else(|| format!("watermark '{name}' is not in the library"))
}

fn path_of(name: &str) -> Option<PathBuf> {
    let wanted = name.trim();
    definition_files()
        .into_iter()
        .find(|path| read_definition(path).is_ok_and(|definition| definition.name == wanted))
}

/// Write `definition`, replacing the file of `previous_name` when this is a
/// rename. A name already taken by another definition is refused, not
/// overwritten.
pub fn save(
    definition: &WatermarkDefinition,
    previous_name: Option<&str>,
) -> Result<WatermarkDefinition, String> {
    let name = definition.name.trim().to_string();
    if name.is_empty() {
        return Err("the watermark needs a name".to_string());
    }
    let previous = previous_name
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let existing = path_of(&name);
    if existing.is_some() && previous != Some(name.as_str()) {
        return Err(format!("a watermark named '{name}' already exists"));
    }
    let dir = watermarks_dir();
    std::fs::create_dir_all(&dir).map_err(|error| format!("create {}: {error}", dir.display()))?;
    let target = match &existing {
        Some(path) => path.clone(),
        None => {
            let mut taken = std::collections::HashSet::new();
            let stem = file_stem_for(&name);
            let candidate = resolve_unique_output(&dir, &stem, "json", &mut taken);
            // `resolve_unique_output` owns the collision suffix; the double
            // extension is this library's own naming.
            candidate.with_file_name(format!(
                "{}{DEFINITION_SUFFIX}",
                candidate
                    .file_stem()
                    .and_then(|value| value.to_str())
                    .unwrap_or(&stem)
            ))
        }
    };
    let stored = WatermarkDefinition {
        name,
        layers: definition.layers.clone(),
    };
    let json = serde_json::to_string_pretty(&stored).map_err(|error| error.to_string())?;
    // Runs on every pause in an edit (the panel has no Save button): atomic,
    // so a crash cannot leave a torn file.
    redlnx_common::canonical_io::atomic_write_canonical(&target, json.as_bytes())
        .map_err(|error| format!("write {}: {error}", target.display()))?;
    if let Some(old) = previous
        .filter(|value| *value != stored.name)
        .and_then(path_of)
        .filter(|old| old != &target)
    {
        let _ = std::fs::remove_file(old);
    }
    Ok(stored)
}

#[tauri::command]
pub fn watermark_definitions_list() -> LibraryListing {
    listing()
}

#[tauri::command]
pub fn watermark_definition_save(
    definition: WatermarkDefinition,
    previous_name: Option<String>,
) -> Result<WatermarkDefinition, String> {
    save(&definition, previous_name.as_deref())
}

#[tauri::command]
pub fn watermark_definition_delete(name: String) -> Result<(), String> {
    let path = path_of(&name).ok_or_else(|| format!("watermark '{name}' is not in the library"))?;
    std::fs::remove_file(&path).map_err(|error| format!("delete {}: {error}", path.display()))
}

/// Copy a definition under a free name. The assets are shared, not duplicated:
/// the library folder is one place and both definitions reference the same file.
#[tauri::command]
pub fn watermark_definition_duplicate(name: String) -> Result<WatermarkDefinition, String> {
    let source = find(&name).ok_or_else(|| format!("watermark '{name}' is not in the library"))?;
    let taken = listing();
    let mut candidate = format!("{} copy", source.name);
    let mut suffix = 2;
    while taken
        .definitions
        .iter()
        .any(|definition| definition.name == candidate)
    {
        candidate = format!("{} copy {suffix}", source.name);
        suffix += 1;
    }
    save(
        &WatermarkDefinition {
            name: candidate,
            layers: source.layers,
        },
        None,
    )
}

/// What the panel and the export dialog state before a run: `None` = nothing
/// selected, which is never an error.
#[tauri::command]
pub fn watermark_check(name: Option<String>) -> WatermarkCheck {
    let Some(name) = name
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
    else {
        return WatermarkCheck::default();
    };
    match find(&name) {
        Some(definition) => definition.check(),
        None => WatermarkCheck {
            errors: vec![format!("watermark '{name}' is not in the library")],
            warnings: Vec::new(),
        },
    }
}

#[cfg(test)]
#[path = "watermark_library_tests.rs"]
mod tests;
