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

use crate::files::is_raw_extension;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

const DERIVED_TRAINING_SUFFIXES: &[&str] = &[
    "-migliorato-nr",
    "_migliorato_nr",
    "-enhanced-nr",
    "_enhanced_nr",
    "-topaz-rawdenoise",
    "_topaz_rawdenoise",
    "-rawdenoise",
    "_rawdenoise",
    "-denoise",
    "_denoise",
    "-migliorato",
    "_migliorato",
    "-enhanced",
    "_enhanced",
    "-nr",
    "_nr",
];

pub fn discover_photos_in_inputs(folder_paths: Vec<String>) -> Result<Vec<String>, String> {
    discover_files_in_inputs(folder_paths, is_batch_photo_extension)
}

fn discover_files_in_inputs(
    input_paths: Vec<String>,
    accepts_extension: impl Fn(&str) -> bool + Copy,
) -> Result<Vec<String>, String> {
    if input_paths.is_empty() {
        return Ok(Vec::new());
    }

    let mut all_files: Vec<PathBuf> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();

    for input_path in input_paths {
        let path = PathBuf::from(input_path);
        if !path.exists() {
            continue;
        }

        if path.is_dir() {
            for entry in WalkDir::new(&path)
                .into_iter()
                .filter_map(|entry| entry.ok())
            {
                if !entry.file_type().is_file() {
                    continue;
                }
                let file = entry.path().to_path_buf();
                if path_has_extension(&file, accepts_extension) && seen.insert(file.clone()) {
                    all_files.push(file);
                }
            }
        } else if path.is_file()
            && path_has_extension(&path, accepts_extension)
            && seen.insert(path.clone())
        {
            all_files.push(path);
        }
    }

    all_files.sort();

    Ok(all_files
        .into_iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect())
}

fn path_has_extension(path: &Path, accepts_extension: impl Fn(&str) -> bool) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(accepts_extension)
        .unwrap_or(false)
}

fn is_batch_photo_extension(ext: &str) -> bool {
    let ext_lower = ext.to_lowercase();
    is_raw_extension(&ext_lower)
        || redlnx_common::media::RENDERED_EXTENSIONS.contains(&ext_lower.as_str())
}

/// `IMG.xmp` belongs to the RAW `IMG.ARW` beside it (the sidecar convention),
/// so a rendered `IMG.JPG` there cannot write its edits under that name
/// without overwriting the RAW's. One folder listing serves every photo in it.
#[derive(Default)]
pub struct RawSidecarOwners(HashMap<PathBuf, HashSet<String>>);

impl RawSidecarOwners {
    /// Whether a RAW beside the non-RAW `photo_path` owns its sidecar name.
    pub fn owns_sidecar_of(&mut self, photo_path: &Path) -> bool {
        let rendered = photo_path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| !is_raw_extension(ext));
        let (Some(dir), Some(stem)) = (photo_path.parent(), photo_path.file_stem()) else {
            return false;
        };
        rendered
            && self
                .0
                .entry(dir.to_path_buf())
                .or_insert_with(|| raw_stems_in(dir))
                .contains(&stem.to_string_lossy().to_lowercase())
    }
}

fn raw_stems_in(dir: &Path) -> HashSet<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return HashSet::new();
    };
    entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
        .filter(|path| path_has_extension(path, is_raw_extension))
        .filter_map(|path| Some(path.file_stem()?.to_string_lossy().to_lowercase()))
        .collect()
}

pub fn infer_raw_path_for_xmp(xmp_path: &Path) -> Option<PathBuf> {
    const CANDIDATE_EXTENSIONS: &[&str] = &[
        "cr2", "cr3", "nef", "nrw", "arw", "dng", "raf", "orf", "rw2", "pef", "x3f", "erf", "mos",
        "iiq", "3fr", "rwl", "kdc", "srw",
    ];

    if let Some(candidate) = raw_path_from_extended_xmp_sidecar(xmp_path) {
        return Some(candidate);
    }

    for ext in CANDIDATE_EXTENSIONS {
        let candidate = xmp_path.with_extension(ext);
        if candidate.exists() {
            return Some(candidate);
        }

        let candidate_upper = xmp_path.with_extension(ext.to_ascii_uppercase());
        if candidate_upper.exists() {
            return Some(candidate_upper);
        }
    }

    let parent = xmp_path.parent()?;
    let stem = xmp_path.file_stem()?.to_string_lossy().to_lowercase();
    let entries = std::fs::read_dir(parent).ok()?;

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }

        let extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(is_raw_extension)
            .unwrap_or(false);
        if !extension {
            continue;
        }

        let candidate_stem = path.file_stem()?.to_string_lossy().to_lowercase();
        if candidate_stem == stem {
            return Some(path);
        }
    }

    None
}

fn raw_path_from_extended_xmp_sidecar(xmp_path: &Path) -> Option<PathBuf> {
    let candidate = xmp_path.with_file_name(xmp_path.file_stem()?);
    let is_raw = candidate
        .extension()
        .and_then(|ext| ext.to_str())
        .map(is_raw_extension)
        .unwrap_or(false);

    if is_raw && candidate.exists() {
        Some(candidate)
    } else {
        None
    }
}

pub fn is_derived_training_asset_path(path: &Path) -> bool {
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("");
    normalized_original_candidate_stem(stem).is_some()
}

pub fn find_xmp_sidecar_for_raw(raw_path: &Path) -> Option<PathBuf> {
    crate::files::existing_sidecar_path(raw_path)
}

pub fn resolve_original_raw_for_training(path: &Path) -> Option<PathBuf> {
    let parent = path.parent()?;
    let stem = path.file_stem()?.to_str()?;
    let original_stem = normalized_original_candidate_stem(stem)?;
    let current_path_lower = path.to_string_lossy().to_ascii_lowercase();

    let mut candidates: Vec<PathBuf> = std::fs::read_dir(parent)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|entry_path| entry_path.is_file())
        .filter(|entry_path| {
            entry_path
                .extension()
                .and_then(|ext| ext.to_str())
                .map(is_raw_extension)
                .unwrap_or(false)
        })
        .filter(|entry_path| {
            entry_path
                .file_stem()
                .and_then(|value| value.to_str())
                .map(|value| value.eq_ignore_ascii_case(&original_stem))
                .unwrap_or(false)
        })
        .filter(|entry_path| {
            entry_path.to_string_lossy().to_ascii_lowercase() != current_path_lower
        })
        .collect();

    candidates.sort_by_key(|candidate| {
        let ext = candidate
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase())
            .unwrap_or_default();
        let dng_penalty = usize::from(ext == "dng");
        (
            dng_penalty,
            ext,
            candidate.to_string_lossy().to_ascii_lowercase(),
        )
    });

    candidates.into_iter().next()
}

fn normalized_original_candidate_stem(stem: &str) -> Option<String> {
    let mut normalized = stem.trim().to_ascii_lowercase();
    let original = normalized.clone();

    loop {
        let mut matched_suffix = None;
        for suffix in DERIVED_TRAINING_SUFFIXES {
            if normalized.ends_with(suffix) {
                matched_suffix = Some(*suffix);
                break;
            }
        }

        let Some(suffix) = matched_suffix else {
            break;
        };

        normalized.truncate(normalized.len().saturating_sub(suffix.len()));
        normalized = normalized.trim_end_matches(['-', '_']).to_string();
        if normalized.is_empty() {
            return None;
        }
    }

    if normalized == original {
        None
    } else {
        Some(normalized)
    }
}

#[cfg(test)]
#[path = "photo_files_tests.rs"]
mod tests;
