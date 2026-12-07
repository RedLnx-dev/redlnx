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

//! Workspace commands — thin wrappers over `redlnx_catalog::workspaces`; the
//! files, the index and the lens resolution live in the store.

use redlnx_catalog::{Store, Workspace};
use tauri::AppHandle;
use uuid::Uuid;

use super::library_collections::collections_dir;
use super::library_mutations::{LibraryMutationPayload, emit_library_mutation_after};

pub async fn workspace_store() -> Result<Store, String> {
    Ok(Store::new(super::library::library_pool().await?)
        .with_collections_dir(Some(collections_dir()))
        .with_folder_work(redlnx_app::collateral::saved_placement()))
}

fn parse_id(value: &str) -> Result<Uuid, String> {
    value.parse().map_err(|error| format!("bad id: {error}"))
}

/// A workspace change moves no photo and no collection: the library views
/// re-scope from the returned workspace, the folder and collection browse
/// stays as it is.
fn changed(app: &AppHandle, result: Result<Workspace, String>) -> Result<Workspace, String> {
    emit_library_mutation_after(app, result, |_| {
        LibraryMutationPayload::new("workspace-changed")
    })
}

#[tauri::command]
pub async fn library_workspace_list() -> Result<Vec<Workspace>, String> {
    workspace_store()
        .await?
        .workspace_list()
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn library_workspace_create(app: AppHandle, name: String) -> Result<Workspace, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("empty workspace name".to_string());
    }
    let result = workspace_store()
        .await?
        .workspace_create(&name)
        .await
        .map_err(|error| error.to_string());
    changed(&app, result)
}

/// A new workspace over what one imported lrcat brought in.
#[tauri::command]
pub async fn library_workspace_from_source(
    app: AppHandle,
    source_id: String,
) -> Result<Workspace, String> {
    let result = workspace_store()
        .await?
        .workspace_from_source(parse_id(&source_id)?)
        .await
        .map_err(|error| error.to_string());
    changed(&app, result)
}

/// Name, defaults and presentation; folders and collections have their own commands.
#[tauri::command]
pub async fn library_workspace_update(
    app: AppHandle,
    workspace: Workspace,
) -> Result<Workspace, String> {
    if workspace.name.trim().is_empty() {
        return Err("empty workspace name".to_string());
    }
    let result = workspace_store()
        .await?
        .workspace_update(&workspace)
        .await
        .map_err(|error| error.to_string());
    changed(&app, result)
}

#[tauri::command]
pub async fn library_workspace_delete(app: AppHandle, workspace_id: String) -> Result<(), String> {
    let result = workspace_store()
        .await?
        .workspace_delete(parse_id(&workspace_id)?)
        .await
        .map_err(|error| error.to_string());
    emit_library_mutation_after(&app, result, |_| {
        LibraryMutationPayload::new("workspace-deleted")
    })
}

/// Add (`add = true`) or remove folders the workspace names.
#[tauri::command]
pub async fn library_workspace_folders(
    app: AppHandle,
    workspace_id: String,
    dirs: Vec<String>,
    add: bool,
) -> Result<Workspace, String> {
    let result = workspace_store()
        .await?
        .workspace_set_folders(parse_id(&workspace_id)?, &dirs, add)
        .await
        .map_err(|error| error.to_string());
    changed(&app, result)
}

/// Watch (`on = true`) one of the workspace's folders for new photos, or stop.
#[tauri::command]
pub async fn library_workspace_auto_import(
    app: AppHandle,
    workspace_id: String,
    dir: String,
    on: bool,
) -> Result<Workspace, String> {
    let result = workspace_store()
        .await?
        .workspace_set_auto_import(parse_id(&workspace_id)?, &dir, on)
        .await
        .map_err(|error| error.to_string());
    changed(&app, result)
}

/// Add (`add = true`) or remove collection roots the workspace names.
#[tauri::command]
pub async fn library_workspace_collections(
    app: AppHandle,
    workspace_id: String,
    collection_ids: Vec<String>,
    add: bool,
) -> Result<Workspace, String> {
    let ids = collection_ids
        .iter()
        .map(|id| parse_id(id))
        .collect::<Result<Vec<_>, _>>()?;
    let result = workspace_store()
        .await?
        .workspace_set_collections(parse_id(&workspace_id)?, &ids, add)
        .await
        .map_err(|error| error.to_string());
    changed(&app, result)
}
