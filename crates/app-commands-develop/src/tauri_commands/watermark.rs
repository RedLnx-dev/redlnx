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
// The one gate between a mark and an export: single file, batch and
// multi-target all resolve their spec here. A requested mark that cannot be
// built fails the target; an unmarked file is never the fallback.
//
// A reference is a bare name inside the library, never a path, so a
// definition stays shareable across machines.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use redlnx_common::ExifMetadata;
use redlnx_render::OutputFormat;
use redlnx_render::watermark::{WatermarkArt, WatermarkImage, WatermarkSpec};

use super::raster_export_multi::resolve_unique_output;
use super::watermark_library::{WatermarkCheck, WatermarkDefinition};

/// Raster formats this build decodes (`image` with default features). No AVIF:
/// decoding it needs the `avif-native` feature and a system dav1d. No vector
/// formats.
const LIBRARY_EXTENSIONS: [&str; 6] = ["png", "webp", "jpg", "jpeg", "tif", "tiff"];

pub fn watermarks_dir() -> PathBuf {
    redlnx_app::catalog_dir::watermarks_dir()
}

/// What one export target brands with. An empty selection is `Off`, the only
/// way to an unmarked file (there is no master switch).
#[derive(Debug, Clone, Copy)]
pub enum WatermarkRequest<'a> {
    Off,
    /// The library definition the job selected by name, already resolved once for
    /// the run so every photo of it brands the same.
    Named(&'a WatermarkDefinition),
}

impl<'a> WatermarkRequest<'a> {
    /// A target takes the job's selection unless it opted out or its format
    /// cannot carry a mark (`OutputFormat::takes_watermark`): the UI shows such a
    /// target unmarked, so a scene-linear TIFF in a branded job is not a failure.
    pub fn inherited(
        apply: bool,
        format: OutputFormat,
        selected: Option<&'a WatermarkDefinition>,
    ) -> Self {
        match selected.filter(|_| apply && format.takes_watermark()) {
            Some(definition) => Self::Named(definition),
            None => Self::Off,
        }
    }

    /// Whether a mark was asked for: on `true` the caller must brand or fail.
    pub fn wants_mark(&self) -> bool {
        !matches!(self, Self::Off)
    }
}

/// Resolve what the target asked for. `Ok(None)` means nothing was asked.
pub fn resolve_request(
    request: &WatermarkRequest<'_>,
    ctx: &WatermarkContext,
) -> Result<Option<WatermarkSpec>, String> {
    match request {
        WatermarkRequest::Off => Ok(None),
        WatermarkRequest::Named(definition) => definition.resolve(ctx).map(Some),
    }
}

/// What the run would do, before the first render: the library file gone, a face
/// missing, a text with nothing in it. Errors stop the export; warnings are said.
pub fn preflight(request: &WatermarkRequest<'_>) -> WatermarkCheck {
    match request {
        WatermarkRequest::Off => WatermarkCheck::default(),
        WatermarkRequest::Named(definition) => definition.check(),
    }
}

/// Refuse the run on errors; log warnings.
pub fn gate_run(request: &WatermarkRequest<'_>, scope: &str) -> Result<(), String> {
    let check = preflight(request);
    if check.is_blocked() {
        return Err(format!("{scope}: {}", check.errors.join("; ")));
    }
    for warning in check.warnings {
        tracing::warn!(target: "redlnx_app::watermark", scope, "{warning}");
    }
    Ok(())
}

/// The names the panel offers.
#[tauri::command]
pub fn watermark_library_list() -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(watermarks_dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().is_file())
        .filter(|entry| {
            entry
                .path()
                .extension()
                .and_then(|value| value.to_str())
                .is_some_and(|value| {
                    LIBRARY_EXTENSIONS
                        .iter()
                        .any(|allowed| value.eq_ignore_ascii_case(allowed))
                })
        })
        .filter_map(|entry| entry.file_name().to_str().map(str::to_string))
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names
}

/// Copy a chosen image into the library and return the name a mark references.
/// The file is decoded first: a mark that cannot be composited never becomes a
/// choice in the panel. An existing name is kept — the copy takes a suffix.
#[tauri::command]
pub fn watermark_library_import(source_path: String) -> Result<String, String> {
    let source = PathBuf::from(source_path.trim());
    let bytes =
        std::fs::read(&source).map_err(|error| format!("read '{}': {error}", source.display()))?;
    WatermarkImage::decode(&bytes)?;
    let extension = source
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("png")
        .to_lowercase();
    let stem = source
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("watermark");
    let dir = watermarks_dir();
    std::fs::create_dir_all(&dir).map_err(|error| format!("create {}: {error}", dir.display()))?;
    let mut taken: HashSet<PathBuf> = HashSet::new();
    let target = resolve_unique_output(&dir, stem, &extension, &mut taken);
    std::fs::write(&target, &bytes)
        .map_err(|error| format!("write '{}': {error}", target.display()))?;
    target
        .file_name()
        .and_then(|value| value.to_str())
        .map(str::to_string)
        .ok_or_else(|| "watermark name is not valid UTF-8".to_string())
}

pub struct WatermarkContext<'a> {
    /// The photo itself, whose sidecar may say its copyright; `None` for a
    /// sample.
    pub photo: Option<&'a Path>,
    pub exif: &'a ExifMetadata,
    pub source_stem: &'a str,
    /// EXIF capture date already normalized to `YYYY-MM-DD`, or empty.
    pub date: &'a str,
}

pub(crate) fn image_art(reference: &str) -> Result<WatermarkArt, String> {
    let path = resolve_reference(&watermarks_dir(), reference)?;
    let bytes = std::fs::read(&path)
        .map_err(|error| format!("read watermark '{}': {error}", path.display()))?;
    Ok(WatermarkArt::Image(WatermarkImage::decode(&bytes)?))
}

/// EXIF capture date (`YYYY:MM:DD hh:mm:ss`) as the `{date}` token wants it.
/// Absent = empty, which `{year}` then also resolves to nothing.
pub fn capture_date(date_taken: Option<&str>) -> String {
    let Some(raw) = date_taken else {
        return String::new();
    };
    raw.split_whitespace()
        .next()
        .unwrap_or(raw)
        .replace(':', "-")
}

/// Tokens: `{copyright}` `{date}` `{year}` `{name}`. An unknown token is left
/// verbatim so a typo shows up in the export instead of eating the text.
pub fn expand_template(template: &str, ctx: &WatermarkContext) -> String {
    // Read only for a mark that shows it.
    let own = ctx
        .photo
        .filter(|_| template.contains("{copyright}"))
        .and_then(redlnx_app::iptc_authoring::sidecar_copyright);
    let copyright = own
        .as_deref()
        .or_else(|| {
            ctx.exif
                .copyright
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
        })
        .or_else(|| {
            ctx.exif
                .raw_tags
                .get("Copyright")
                .map(String::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
        })
        .or_else(|| {
            ctx.exif
                .artist
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
        })
        .or_else(|| {
            ctx.exif
                .raw_tags
                .get("Artist")
                .map(String::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
        })
        .unwrap_or_default();
    template
        .replace("{copyright}", copyright)
        .replace("{date}", ctx.date)
        .replace("{year}", ctx.date.split('-').next().unwrap_or_default())
        .replace("{name}", ctx.source_stem)
}

fn resolve_reference(dir: &Path, reference: &str) -> Result<PathBuf, String> {
    let name = reference.trim();
    if name.is_empty() {
        return Err("watermark reference is empty".to_string());
    }
    if Path::new(name).components().count() != 1 {
        return Err(format!(
            "watermark reference must be a file name in the watermark library, got '{name}'"
        ));
    }
    let direct = dir.join(name);
    if direct.is_file() {
        return Ok(direct);
    }
    // A reference stored without its extension still finds its file, so a
    // recipe survives a library saved as .png next to one saved as .PNG.
    let candidate = std::fs::read_dir(dir).ok().and_then(|entries| {
        entries.flatten().map(|entry| entry.path()).find(|path| {
            path.file_stem()
                .and_then(|stem| stem.to_str())
                .is_some_and(|stem| stem.eq_ignore_ascii_case(name))
        })
    });
    candidate.ok_or_else(|| format!("watermark '{name}' not found in {}", dir.display()))
}
