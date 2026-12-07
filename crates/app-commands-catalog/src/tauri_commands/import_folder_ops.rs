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

//! Folder edits from the import source tree: create and rename.
//!
//! A rename is a bare filesystem call only while the catalog holds no path
//! under the folder; otherwise it would orphan those photos, so it goes through
//! the file operations (journal, bytes, repoint). An unreachable catalog
//! refuses the rename.

use std::path::{Component, Path, PathBuf};

use redlnx_catalog::Store;

use super::library::library_pool;

/// A folder name is one path segment. Separators and parent hops would make the
/// rename a move to somewhere the photographer never pointed at.
fn checked_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("choose a folder name".to_string());
    }
    let mut components = Path::new(name).components();
    let single_name = matches!(components.next(), Some(Component::Normal(_)));
    if name.contains(['/', '\\']) || !single_name || components.next().is_some() {
        return Err("a folder name cannot contain a path".to_string());
    }
    Ok(name)
}

fn folder_string(path: &Path) -> String {
    path.to_string_lossy().to_string()
}

#[tauri::command]
pub async fn import_create_folder(parent: String, name: String) -> Result<String, String> {
    let target = PathBuf::from(&parent).join(checked_name(&name)?);
    let created = target.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if created.exists() {
            return Err(format!("{} already exists", created.display()));
        }
        std::fs::create_dir(&created)
            .map_err(|error| super::folder_access::access_error(&created, error))
    })
    .await
    .map_err(|error| format!("create folder task failed: {error}"))??;
    Ok(folder_string(&target))
}

#[tauri::command]
pub async fn import_rename_folder(
    app: tauri::AppHandle,
    path: String,
    name: String,
) -> Result<String, String> {
    let source = PathBuf::from(&path);
    let name = checked_name(&name)?;
    let parent = source
        .parent()
        .ok_or_else(|| "this folder has no parent to rename it in".to_string())?;
    let target = parent.join(name);
    if target == source {
        return Ok(folder_string(&target));
    }
    if target.exists() {
        return Err(format!("{} already exists", target.display()));
    }
    let registered = Store::new(library_pool().await?)
        .files_under_folder(&source)
        .await
        .map_err(|error| format!("catalog check: {error}"))?;
    if registered > 0 {
        super::library_fileops_apply::library_fileops_move_folder(
            app,
            folder_string(&source),
            folder_string(&target),
        )
        .await?;
        return Ok(folder_string(&target));
    }
    let (from, to) = (source.clone(), target.clone());
    tauri::async_runtime::spawn_blocking(move || {
        std::fs::rename(&from, &to).map_err(|error| super::folder_access::access_error(&to, error))
    })
    .await
    .map_err(|error| format!("rename folder task failed: {error}"))??;
    Ok(folder_string(&target))
}
