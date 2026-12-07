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

use redlnx_app::gpx_geotag::{GeotagPreview, GeotagReport, GeotagRequest, SyncProgress};

#[tauri::command]
pub async fn gpx_track_geometry(
    paths: Vec<String>,
    max_interpolation_gap_seconds: i64,
) -> Result<redlnx_app::gpx_geotag::GeotagTrackGeometry, String> {
    redlnx_app::gpx_geotag::geometry(paths, max_interpolation_gap_seconds).await
}

#[tauri::command]
pub async fn preview_gpx_geotag(request: GeotagRequest) -> Result<GeotagPreview, String> {
    redlnx_app::gpx_geotag::preview(super::library::library_pool().await?, request).await
}

fn emit(app: &tauri::AppHandle) {
    let mut mutation = super::library_mutations::LibraryMutationPayload::new("gps");
    mutation.browse = true;
    super::library_mutations::emit_library_mutation(app, mutation);
}

/// Bring the XMP sidecars level with the catalog in the background. What it
/// leaves behind shows on its jobs row, never as a notification.
pub(crate) fn sync_sidecars(pool: redlnx_catalog::PgPool) {
    tauri::async_runtime::spawn(redlnx_app::gpx_geotag::sync(pool));
}

#[tauri::command]
pub async fn apply_gpx_geotag(
    app: tauri::AppHandle,
    preview: GeotagPreview,
) -> Result<GeotagReport, String> {
    let pool = super::library::library_pool().await?;
    let result = redlnx_app::gpx_geotag::apply(pool.clone(), preview).await?;
    if result.applied > 0 {
        emit(&app);
        sync_sidecars(pool);
    }
    Ok(result)
}

#[tauri::command]
pub fn geotag_progress() -> Option<SyncProgress> {
    redlnx_app::gpx_geotag::progress()
}

#[tauri::command]
pub async fn undo_gpx_geotag(
    app: tauri::AppHandle,
    batch_id: String,
) -> Result<GeotagReport, String> {
    let pool = super::library::library_pool().await?;
    let result = redlnx_app::gpx_geotag::undo(pool.clone(), batch_id).await?;
    if result.applied > 0 {
        emit(&app);
        sync_sidecars(pool);
    }
    Ok(result)
}
