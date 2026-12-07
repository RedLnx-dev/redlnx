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

//! Thin map doors reuse the library query IR and semantic execution policy.

use super::library_map_scope;
use redlnx_catalog::{
    FacetFilter, QueryIr, Store,
    map::{MapExtent, MapMarkers, MapMonth},
};
use serde::Serialize;
use uuid::Uuid;

use super::library::{facet_vocab, library_pool, semantic_query_ids};

/// Places matching typed text, from the bundled offline index.
#[tauri::command]
pub async fn map_place_search(
    query: String,
) -> Result<Vec<redlnx_app::place_search::Place>, String> {
    tauri::async_runtime::spawn_blocking(move || redlnx_app::place_search::search(&query))
        .await
        .map_err(|error| error.to_string())?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryMapExtent {
    #[serde(flatten)]
    pub extent: MapExtent,
    pub query: QueryIr,
    pub scope_id: String,
    pub semantic_candidate_limit: Option<i64>,
    pub semantic_limited: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryMapMarkers {
    #[serde(flatten)]
    pub markers: MapMarkers,
    pub semantic_limited: bool,
}

async fn restricted_assets(
    app: &tauri::AppHandle,
    store: &Store,
    query: &QueryIr,
) -> Result<Option<Vec<Uuid>>, String> {
    let missing =
        (query.facets.missing == Some(true)).then(super::library_file_ops::known_missing_asset_ids);
    if query.is_relational_only() {
        return Ok(missing);
    }
    let ranked = semantic_query_ids(app, None, store, query, missing.as_deref()).await?;
    Ok(Some(ranked.into_iter().map(|(id, _)| id).collect()))
}

#[tauri::command]
pub async fn library_map_extent(
    app: tauri::AppHandle,
    text: String,
    facets: Option<FacetFilter>,
    smart_id: Option<String>,
) -> Result<LibraryMapExtent, String> {
    let store = Store::new(library_pool().await?);
    let mut query = if let Some(id) = smart_id {
        let id = id
            .parse()
            .map_err(|e| format!("invalid smart collection id: {e}"))?;
        let row = store
            .get_smart_collection(id)
            .await
            .map_err(|e| e.to_string())?
            .ok_or("smart collection not found")?;
        serde_json::from_value::<QueryIr>(row.ir).map_err(|e| e.to_string())?
    } else {
        let vocab = facet_vocab().await?;
        redlnx_catalog::parse_query(&text, &vocab)
    };
    if let Some(explicit) = facets {
        query.merge_explicit(&explicit);
    }
    let mut query = store
        .resolve_smart_scope(&query)
        .await
        .map_err(|e| e.to_string())?;
    // The map shows the same largest stable semantic candidate set as the
    // grid's grow-on-scroll executor. Relational maps remain uncapped.
    query.limit = redlnx_catalog::store::QUERY_LIMIT_CAP;
    let ids = restricted_assets(&app, &store, &query).await?;
    let extent = store
        .map_extent(&query.facets, ids.as_deref())
        .await
        .map_err(|e| e.to_string())?;
    let semantic = !query.is_relational_only();
    let scope_id = library_map_scope::insert(query.clone(), if semantic { ids } else { None })?;
    Ok(LibraryMapExtent {
        scope_id,
        semantic_candidate_limit: semantic
            .then_some(redlnx_catalog::store::STABLE_SEMANTIC_PAGE_CAP),
        semantic_limited: !query.is_relational_only(),
        query,
        extent,
    })
}

fn scope_ids(scope: &library_map_scope::MapScope) -> Option<std::sync::Arc<Vec<Uuid>>> {
    scope.semantic_ids.clone().or_else(|| {
        (scope.query.facets.missing == Some(true))
            .then(|| std::sync::Arc::new(super::library_file_ops::known_missing_asset_ids()))
    })
}

#[tauri::command]
pub async fn library_map_assets(
    scope_id: String,
    bounds: [f64; 4],
    zoom: f64,
) -> Result<LibraryMapMarkers, String> {
    let scope = library_map_scope::get(&scope_id)?;
    let semantic_limited = !scope.query.is_relational_only();
    if let Some(markers) = library_map_scope::cached_markers(&scope_id, bounds, zoom) {
        return Ok(LibraryMapMarkers {
            markers,
            semantic_limited,
        });
    }
    let cache_revision = library_map_scope::revision();
    let ids = scope_ids(&scope);
    let store = Store::new(library_pool().await?);
    let markers = store
        .map_markers(
            &scope.query.facets,
            ids.as_deref().map(Vec::as_slice),
            bounds,
            zoom,
        )
        .await
        .map_err(|e| e.to_string())?;
    library_map_scope::remember_markers(&scope_id, bounds, zoom, cache_revision, markers.clone());
    Ok(LibraryMapMarkers {
        markers,
        semantic_limited,
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryMapMembers {
    pub assets: Vec<redlnx_catalog::AssetCard>,
    pub total: i64,
    /// Only on the first page: the area's time rail does not change while paging.
    pub months: Option<Vec<MapMonth>>,
}

#[tauri::command]
pub async fn library_map_members(
    scope_id: String,
    bounds: [f64; 4],
    offset: Option<i64>,
    limit: Option<i64>,
) -> Result<LibraryMapMembers, String> {
    let scope = library_map_scope::get(&scope_id)?;
    let scoped_ids = scope_ids(&scope);
    let store = Store::new(library_pool().await?);
    let offset = offset.unwrap_or(0);
    let (total, ids) = store
        .map_member_ids(
            &scope.query.facets,
            scoped_ids.as_deref().map(Vec::as_slice),
            bounds,
            offset,
            limit.unwrap_or(50),
        )
        .await
        .map_err(|e| e.to_string())?;
    let months = if offset == 0 {
        Some(
            store
                .map_member_months(
                    &scope.query.facets,
                    scoped_ids.as_deref().map(Vec::as_slice),
                    bounds,
                )
                .await
                .map_err(|e| e.to_string())?,
        )
    } else {
        None
    };
    let cards = store
        .asset_master_cards_by_ids(&ids)
        .await
        .map_err(|e| e.to_string())?;
    let mut by_asset: std::collections::HashMap<_, _> = cards
        .into_iter()
        .map(|card| (card.asset_id, card))
        .collect();
    let assets = ids
        .into_iter()
        .filter_map(|id| by_asset.remove(&id))
        .collect();
    Ok(LibraryMapMembers {
        assets,
        total,
        months,
    })
}

#[tauri::command]
pub fn library_map_close(scope_id: String) -> Result<(), String> {
    library_map_scope::close(&scope_id)
}
