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

//! Native-collection CRUD commands — thin wrappers over
//! `redlnx_catalog::collections`; all query logic lives in the store.

use std::path::PathBuf;

use redlnx_catalog::Store;
use tauri::AppHandle;
use uuid::Uuid;

use super::library_mutations::{
    LibraryMutationPayload, emit_library_mutation, emit_library_mutation_after,
};

/// Directory holding the canonical collection files, in the catalog.
pub fn collections_dir() -> PathBuf {
    redlnx_app::catalog_dir::collections_dir()
}

async fn store() -> Result<Store, String> {
    Ok(Store::new(super::library::library_pool().await?)
        .with_collections_dir(Some(collections_dir()))
        .with_folder_work(redlnx_app::collateral::saved_placement()))
}

fn parse_id(value: &str) -> Result<Uuid, String> {
    value.parse().map_err(|error| format!("bad id: {error}"))
}

fn parse_ids(values: &[String]) -> Result<Vec<Uuid>, String> {
    values.iter().map(|value| parse_id(value)).collect()
}

#[tauri::command]
pub async fn library_collection_create(
    app: AppHandle,
    name: String,
    parent_id: Option<String>,
) -> Result<String, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("empty collection name".to_string());
    }
    let parent_id = parent_id.as_deref().map(parse_id).transpose()?;
    let result = store()
        .await?
        .collection_create(&name, parent_id)
        .await
        .map_err(|error| error.to_string());
    let id = emit_library_mutation_after(&app, result, |id| {
        let mut payload = LibraryMutationPayload::new("collection-created");
        payload.collection_ids.push(id.to_string());
        payload.browse = true;
        payload
    })?;
    super::library::invalidate_facet_vocab();
    Ok(id.to_string())
}

#[tauri::command]
pub async fn library_collection_rename(
    app: AppHandle,
    collection_id: String,
    name: String,
) -> Result<(), String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("empty collection name".to_string());
    }
    let result = store()
        .await?
        .collection_rename(parse_id(&collection_id)?, &name)
        .await
        .map_err(|error| error.to_string());
    emit_library_mutation_after(&app, result, |_| {
        collection_browse_payload("collection-renamed", &[collection_id])
    })?;
    super::library::invalidate_facet_vocab();
    Ok(())
}

#[tauri::command]
pub async fn library_collection_move(
    app: AppHandle,
    collection_id: String,
    new_parent_id: Option<String>,
) -> Result<(), String> {
    let collection_id = parse_id(&collection_id)?;
    let new_parent_id = new_parent_id.as_deref().map(parse_id).transpose()?;
    let store = store().await?;
    let mut affected = store
        .collection_ancestor_ids(collection_id)
        .await
        .map_err(|error| error.to_string())?;
    if let Some(parent_id) = new_parent_id {
        affected.extend(
            store
                .collection_ancestor_ids(parent_id)
                .await
                .map_err(|error| error.to_string())?,
        );
    }
    affected.sort_unstable();
    affected.dedup();
    let affected = affected
        .into_iter()
        .map(|id| id.to_string())
        .collect::<Vec<_>>();
    let result = store
        .collection_move(collection_id, new_parent_id)
        .await
        .map_err(|error| error.to_string());
    emit_library_mutation_after(&app, result, |_| {
        let mut payload = collection_browse_payload("collection-moved", &affected);
        payload.covers = true;
        payload
    })
}

#[tauri::command]
pub async fn library_collection_set_style(
    app: AppHandle,
    collection_id: String,
    style: redlnx_catalog::CollectionStyle,
) -> Result<(), String> {
    let result = store()
        .await?
        .collection_set_style(parse_id(&collection_id)?, &style)
        .await
        .map_err(|error| error.to_string());
    emit_library_mutation_after(&app, result, |_| {
        collection_browse_payload("collection-style-set", &[collection_id])
    })
}

#[tauri::command]
pub async fn library_collection_reorder(
    app: AppHandle,
    collection_ids: Vec<String>,
) -> Result<(), String> {
    let result = store()
        .await?
        .collection_reorder(&parse_ids(&collection_ids)?)
        .await
        .map_err(|error| error.to_string());
    emit_library_mutation_after(&app, result, |_| {
        collection_browse_payload("collections-reordered", &collection_ids)
    })
}

#[tauri::command]
pub async fn library_collection_set_cover(
    app: AppHandle,
    collection_id: String,
    asset_id: Option<String>,
) -> Result<(), String> {
    let parsed_asset_id = asset_id.as_deref().map(parse_id).transpose()?;
    let result = store()
        .await?
        .collection_set_cover(parse_id(&collection_id)?, parsed_asset_id)
        .await
        .map_err(|error| error.to_string());
    emit_library_mutation_after(&app, result, |_| {
        collection_assets_payload(
            "collection-cover-set",
            std::slice::from_ref(&collection_id),
            asset_id.iter().cloned(),
        )
    })
}

#[tauri::command]
pub async fn library_collection_delete(
    app: AppHandle,
    collection_id: String,
) -> Result<(), String> {
    let collection_id = parse_id(&collection_id)?;
    let store = store().await?;
    let mut affected = store
        .collection_ancestor_ids(collection_id)
        .await
        .map_err(|error| error.to_string())?;
    affected.extend(
        store
            .collection_descendant_ids(collection_id)
            .await
            .map_err(|error| error.to_string())?,
    );
    affected.sort_unstable();
    affected.dedup();
    let affected = affected
        .into_iter()
        .map(|id| id.to_string())
        .collect::<Vec<_>>();
    let result = store
        .collection_delete(collection_id)
        .await
        .map_err(|error| error.to_string());
    emit_library_mutation_after(&app, result, |_| {
        let mut payload = collection_browse_payload("collection-deleted", &affected);
        payload.covers = true;
        payload
    })?;
    super::library::invalidate_facet_vocab();
    Ok(())
}

#[tauri::command]
pub async fn library_collection_add_assets(
    app: AppHandle,
    collection_id: String,
    asset_ids: Vec<String>,
) -> Result<u64, String> {
    let collection_id = parse_id(&collection_id)?;
    let store = store().await?;
    let affected = store
        .collection_ancestor_ids(collection_id)
        .await
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|id| id.to_string())
        .collect::<Vec<_>>();
    let result = store
        .collection_add_assets(collection_id, &parse_ids(&asset_ids)?)
        .await
        .map_err(|error| error.to_string());
    emit_library_mutation_after(&app, result, |_| {
        collection_assets_payload(
            "collection-assets-added",
            &affected,
            asset_ids.iter().cloned(),
        )
    })
}

#[tauri::command]
pub async fn library_collection_remove_assets(
    app: AppHandle,
    collection_id: String,
    asset_ids: Vec<String>,
) -> Result<u64, String> {
    let collection_id = parse_id(&collection_id)?;
    let store = store().await?;
    let affected = store
        .collection_ancestor_ids(collection_id)
        .await
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|id| id.to_string())
        .collect::<Vec<_>>();
    let result = store
        .collection_remove_assets(collection_id, &parse_ids(&asset_ids)?)
        .await
        .map_err(|error| error.to_string());
    emit_library_mutation_after(&app, result, |_| {
        collection_assets_payload(
            "collection-assets-removed",
            &affected,
            asset_ids.iter().cloned(),
        )
    })
}

#[derive(serde::Serialize)]
pub struct CollectionToggle {
    added: u64,
    removed: u64,
}

/// The target-collection key (B in the library): adds the photos, or takes
/// them out when they are all already in.
#[tauri::command]
pub async fn library_collection_toggle_assets(
    app: AppHandle,
    collection_id: String,
    asset_ids: Vec<String>,
) -> Result<CollectionToggle, String> {
    let collection_id = parse_id(&collection_id)?;
    let store = store().await?;
    let affected = store
        .collection_ancestor_ids(collection_id)
        .await
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|id| id.to_string())
        .collect::<Vec<_>>();
    let result = store
        .collection_toggle_assets(collection_id, &parse_ids(&asset_ids)?)
        .await
        .map(|(added, removed)| CollectionToggle { added, removed })
        .map_err(|error| error.to_string());
    emit_library_mutation_after(&app, result, |toggle| {
        collection_assets_payload(
            if toggle.removed > 0 {
                "collection-assets-removed"
            } else {
                "collection-assets-added"
            },
            &affected,
            asset_ids.iter().cloned(),
        )
    })
}

#[tauri::command]
pub async fn library_collection_transfer_assets(
    app: AppHandle,
    source_id: String,
    destination_id: String,
    asset_ids: Vec<String>,
    include_nested: bool,
) -> Result<(), String> {
    let source = parse_id(&source_id)?;
    let destination = parse_id(&destination_id)?;
    let ids = parse_ids(&asset_ids)?;
    let store = store().await?;
    let mut affected = store
        .collection_ancestor_ids(source)
        .await
        .map_err(|e| e.to_string())?;
    affected.extend(
        store
            .collection_ancestor_ids(destination)
            .await
            .map_err(|e| e.to_string())?,
    );
    if include_nested {
        affected.extend(
            store
                .collection_descendant_ids(source)
                .await
                .map_err(|e| e.to_string())?,
        );
    }
    affected.sort_unstable();
    affected.dedup();
    let affected = affected
        .into_iter()
        .map(|id| id.to_string())
        .collect::<Vec<_>>();
    let result = store
        .collection_transfer_assets(source, destination, &ids, include_nested)
        .await
        .map_err(|error| error.to_string());
    // A partial move may already have copied or removed memberships.
    emit_library_mutation(
        &app,
        collection_assets_payload("collection-assets-transferred", &affected, asset_ids),
    );
    result
}

fn collection_browse_payload(kind: &str, collection_ids: &[String]) -> LibraryMutationPayload {
    let mut payload = LibraryMutationPayload::new(kind);
    payload.collection_ids = collection_ids.to_vec();
    payload.browse = true;
    payload
}

fn collection_assets_payload(
    kind: &str,
    collection_ids: &[String],
    asset_ids: impl IntoIterator<Item = String>,
) -> LibraryMutationPayload {
    let mut payload = collection_browse_payload(kind, collection_ids);
    payload.asset_ids = asset_ids.into_iter().collect();
    payload.covers = true;
    payload
}

/// Rebuild the PG collection index from the canonical files on disk. "Delete
/// the DB → scan the dir → nothing lost." Thin wrapper over the store.
#[tauri::command]
pub async fn library_collections_rebuild() -> Result<redlnx_catalog::RebuildReport, String> {
    let report = store()
        .await?
        .rebuild_collections_from_dir(&collections_dir())
        .await
        .map_err(|error| error.to_string())?;
    super::library::invalidate_facet_vocab();
    Ok(report)
}
