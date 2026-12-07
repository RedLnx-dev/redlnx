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

use redlnx_app::photo_merge::{self, MergeKind, MergeOptions, MergeStatus};
use redlnx_catalog::Store;
use tauri::Emitter;
use uuid::Uuid;

#[tauri::command]
pub async fn photo_merge_prepare(
    app: tauri::AppHandle,
    asset_ids: Vec<Uuid>,
    kind: MergeKind,
    options: Option<MergeOptions>,
) -> Result<(), String> {
    let store = Store::new(super::library::library_pool().await?);
    photo_merge::begin(kind)?;
    tauri::async_runtime::spawn(async move {
        let events = app.clone();
        let result = photo_merge::prepare(
            store,
            asset_ids,
            kind,
            options.unwrap_or_default(),
            super::ingest_probe::probe_photo,
            move |status| {
                let _ = events.emit("photo-merge-progress", status);
            },
        )
        .await;
        photo_merge::finish(result);
        let _ = app.emit("photo-merge-progress", photo_merge::status());
    });
    Ok(())
}

#[tauri::command]
pub async fn photo_merge_save(
    app: tauri::AppHandle,
    preview_id: Uuid,
    auto_tone: bool,
) -> Result<(), String> {
    // Auto Tone settings are saved as a develop edit, which writes collateral.
    let placement = tauri::Manager::state::<crate::state::AppState>(&app).collateral_placement()?;
    let store =
        Store::new(super::library::library_pool().await?).with_collateral_placement(placement);
    photo_merge::begin_save(preview_id)?;
    tauri::async_runtime::spawn(async move {
        let events = app.clone();
        let result = photo_merge::save(store, preview_id, auto_tone, move |status| {
            let _ = events.emit("photo-merge-progress", status);
        })
        .await;
        photo_merge::finish(result);
        let _ = app.emit("photo-merge-progress", photo_merge::status());
    });
    Ok(())
}

#[tauri::command]
pub fn photo_merge_progress() -> MergeStatus {
    photo_merge::status()
}

#[tauri::command]
pub fn photo_merge_cancel() {
    photo_merge::cancel();
}

// Async: the preview runs the develop chain and must not block the main thread.
#[tauri::command(async)]
pub fn photo_merge_preview(
    preview_id: Uuid,
    auto_tone: bool,
) -> Result<tauri::ipc::Response, String> {
    photo_merge::preview_bytes(preview_id, auto_tone).map(tauri::ipc::Response::new)
}

#[tauri::command]
pub fn photo_merge_discard(preview_id: Option<Uuid>) -> Result<(), String> {
    photo_merge::discard(preview_id)
}

#[tauri::command]
pub async fn library_merge_stacks(
    asset_ids: Vec<Uuid>,
) -> Result<Vec<redlnx_catalog::asset_lineage::MergeStack>, String> {
    Store::new(super::library::library_pool().await?)
        .merge_stacks(&asset_ids)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn library_create_stack(top_id: Uuid, asset_ids: Vec<Uuid>) -> Result<(), String> {
    Store::new(super::library::library_pool().await?)
        .create_stack(top_id, &asset_ids)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn library_set_merge_stacked(asset_id: Uuid, stacked: bool) -> Result<(), String> {
    Store::new(super::library::library_pool().await?)
        .set_merge_stacked(asset_id, stacked)
        .await
        .map_err(|e| e.to_string())
}
