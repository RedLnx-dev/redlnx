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

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::backup::model::{COLLECTIONS_DIR, RestoreMode, STYLES_DIR};
use crate::collection_file::{
    COLLECTION_FILE_EXT, merge_collection_files, read_collection_file, scan_collection_dir,
    write_collection_file,
};
use crate::error::Result;
use crate::workspaces::{
    WORKSPACE_FILE_EXT, merge_workspace_files, read_workspace_file, scan_workspace_dir,
    write_workspace_document,
};

/// Where a backup goes: the chosen bundle itself, or a new
/// `<catalog>-<date>.redlnxbackup` in the chosen folder. A second backup the
/// same day replaces the first.
pub fn resolved_bundle_path(selected: &Path, catalog_name: &str) -> PathBuf {
    let ext = crate::backup::BACKUP_EXT;
    if selected
        .extension()
        .is_some_and(|found| found.eq_ignore_ascii_case(ext))
    {
        selected.to_path_buf()
    } else {
        let date = chrono::Local::now().format("%Y-%m-%d");
        selected.join(format!("{catalog_name}-{date}.{ext}"))
    }
}

pub fn directory_metrics(path: &Path) -> (u64, u64) {
    let mut files = 0u64;
    let mut bytes = 0u64;
    visit_files(path, &mut |file| {
        files += 1;
        bytes += file.metadata().map_or(0, |metadata| metadata.len());
    });
    (files, bytes)
}

pub fn copy_directory(source: &Path, target: &Path) -> Result<u64> {
    if !source.exists() {
        return Ok(0);
    }
    let mut copied = 0u64;
    copy_directory_inner(source, source, target, &mut copied)?;
    Ok(copied)
}

fn copy_directory_inner(
    root: &Path,
    current: &Path,
    target: &Path,
    copied: &mut u64,
) -> Result<()> {
    for entry in std::fs::read_dir(current)? {
        let entry = entry?;
        let source_path = entry.path();
        if source_path.is_dir() {
            copy_directory_inner(root, &source_path, target, copied)?;
            continue;
        }
        let relative = source_path
            .strip_prefix(root)
            .map_err(|error| std::io::Error::other(error.to_string()))?;
        let target_path = target.join(relative);
        if let Some(parent) = target_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(&source_path, &target_path)?;
        *copied += 1;
    }
    Ok(())
}

pub fn restore_collections(
    bundle: &Path,
    destination: &Path,
    mode: RestoreMode,
) -> Result<(u64, u64)> {
    let source = bundle.join(COLLECTIONS_DIR);
    let (backup_files, skipped) = scan_collection_dir(&source);
    std::fs::create_dir_all(destination)?;
    if mode == RestoreMode::Replace {
        remove_files_with_extension(destination, COLLECTION_FILE_EXT)?;
    }
    let mut restored = 0u64;
    let mut conflicts = skipped as u64;
    for incoming in backup_files {
        let target = destination.join(format!("{}.{}", incoming.id, COLLECTION_FILE_EXT));
        let mut resolved = incoming;
        if mode == RestoreMode::Merge && target.exists() {
            // Per-member LWW: a whole-file overwrite resurrects members the
            // other copy records as deleted.
            match read_collection_file(&target) {
                Ok(existing) => {
                    if existing != resolved {
                        conflicts += 1;
                    }
                    resolved = merge_collection_files(&existing, &resolved);
                }
                Err(_) => conflicts += 1,
            }
        }
        write_collection_file(destination, &resolved)?;
        restored += 1;
    }
    let (restored_workspaces, workspace_conflicts) =
        restore_workspaces(&source, destination, mode)?;
    Ok((
        restored + restored_workspaces,
        conflicts + workspace_conflicts,
    ))
}

/// Workspace files sit in the collections directory: the same restore, with
/// the workspace merge (newer header, union of what it names).
fn restore_workspaces(source: &Path, destination: &Path, mode: RestoreMode) -> Result<(u64, u64)> {
    let (backup_files, skipped) = scan_workspace_dir(source);
    if mode == RestoreMode::Replace {
        remove_files_with_extension(destination, WORKSPACE_FILE_EXT)?;
    }
    let mut restored = 0u64;
    let mut conflicts = skipped as u64;
    for incoming in backup_files {
        let target = destination.join(format!("{}.{WORKSPACE_FILE_EXT}", incoming.workspace.id));
        let mut resolved = incoming;
        if mode == RestoreMode::Merge && target.exists() {
            match read_workspace_file(&target) {
                Ok(existing) => {
                    if existing != resolved {
                        conflicts += 1;
                    }
                    resolved = merge_workspace_files(&existing, &resolved);
                }
                Err(_) => conflicts += 1,
            }
        }
        write_workspace_document(destination, &resolved)?;
        restored += 1;
    }
    Ok((restored, conflicts))
}

pub fn restore_style_library(
    backup_file: &Path,
    destination: &Path,
    mode: RestoreMode,
) -> Result<u64> {
    if !backup_file.exists() {
        return Ok(0);
    }
    if mode == RestoreMode::Replace || !destination.exists() {
        if let Some(parent) = destination.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(backup_file, destination)?;
        return Ok(1);
    }
    let mut existing: Value = serde_json::from_slice(&std::fs::read(destination)?)?;
    let incoming: Value = serde_json::from_slice(&std::fs::read(backup_file)?)?;
    let Some(existing_profiles) = existing.get_mut("profiles").and_then(Value::as_object_mut)
    else {
        std::fs::copy(backup_file, destination)?;
        return Ok(1);
    };
    let Some(incoming_profiles) = incoming.get("profiles").and_then(Value::as_object) else {
        return Ok(0);
    };
    let mut restored = 0u64;
    for (id, profile) in incoming_profiles {
        let replace = existing_profiles
            .get(id)
            .is_none_or(|current| profile_timestamp(profile) >= profile_timestamp(current));
        if replace {
            existing_profiles.insert(id.clone(), profile.clone());
            restored += 1;
        }
    }
    redlnx_common::canonical_io::atomic_write_canonical(
        destination,
        serde_json::to_vec_pretty(&existing)?.as_slice(),
    )?;
    Ok(restored)
}

pub fn restore_style_files(bundle: &Path, destination: &Path, mode: RestoreMode) -> Result<u64> {
    let source = bundle.join(STYLES_DIR);
    if !source.exists() {
        return Ok(0);
    }
    if mode == RestoreMode::Replace {
        if destination.exists() {
            std::fs::remove_dir_all(destination)?;
        }
        return copy_directory(&source, destination);
    }
    copy_missing_directory(&source, &source, destination)
}

fn copy_missing_directory(root: &Path, current: &Path, target: &Path) -> Result<u64> {
    let mut copied = 0u64;
    for entry in std::fs::read_dir(current)? {
        let source_path = entry?.path();
        if source_path.is_dir() {
            copied += copy_missing_directory(root, &source_path, target)?;
            continue;
        }
        let relative = source_path
            .strip_prefix(root)
            .map_err(|error| std::io::Error::other(error.to_string()))?;
        let target_path = target.join(relative);
        if target_path.exists() {
            continue;
        }
        if let Some(parent) = target_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(source_path, target_path)?;
        copied += 1;
    }
    Ok(copied)
}

fn profile_timestamp(profile: &Value) -> &str {
    profile
        .get("last_used")
        .and_then(Value::as_str)
        .or_else(|| profile.get("created_at").and_then(Value::as_str))
        .unwrap_or("")
}

fn remove_files_with_extension(dir: &Path, extension: &str) -> Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().and_then(|value| value.to_str()) == Some(extension) {
            std::fs::remove_file(path)?;
        }
    }
    Ok(())
}

fn visit_files(path: &Path, visitor: &mut impl FnMut(&Path)) {
    let Ok(entries) = std::fs::read_dir(path) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            visit_files(&path, visitor);
        } else {
            visitor(&path);
        }
    }
}
