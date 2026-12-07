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

use serde::{Deserialize, Serialize};
use tauri::AppHandle;

const CLOSED_SESSION: &str = "mask request belongs to a closed edit session";

#[path = "sam_select/click.rs"]
mod click;

#[path = "sam_select/request.rs"]
mod request;

#[path = "sam_select/hover.rs"]
mod hover;

#[path = "sam_select/geometry.rs"]
mod geometry;

#[path = "sam_select/models.rs"]
mod models;

#[path = "sam_select/inference.rs"]
mod inference;

#[path = "sam_select/copy.rs"]
mod copy;

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SamClickPoint {
    x: f32,
    y: f32,
    positive: bool,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SamSelectionBox {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SamClickSelection {
    mask_id: String,
    raster_id: String,
    width: u32,
    height: u32,
    coverage: f32,
    predicted_iou: f32,
    provider: String,
    inference_ms: u64,
    upload_ms: u64,
    total_ms: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClickHoverPreview {
    width: u32,
    height: u32,
    weights: Vec<u8>,
}

/// A hover's answer, `{ kind: "preview", width, height, weights }` or
/// `{ kind: "unsupported" }`: no click model, one without a cheap first pass
/// (EfficientSAM), or one the CPU took. That holds until the click model
/// changes, so the caller can stop asking instead of queueing for the GPU at
/// every pointer move.
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ClickHover {
    Preview(ClickHoverPreview),
    Unsupported,
}

pub(crate) struct ProducedSelection {
    raster_id: String,
    width: u32,
    height: u32,
    coverage: f32,
    predicted_iou: f32,
    provider: String,
    inference_ms: u64,
    upload_ms: u64,
}

use click::click_select;
pub(crate) use inference::run_click_selection;
pub(crate) use models::{click_model_loaded, model_status};

/// Select the person under the click and hand back a mask the develop panel can
/// show: the id is minted here, carrying the RedLnx self-attribution marker, so
/// the selection is a real user mask from the moment it exists rather than a
/// nameless raster the UI has to adopt.
#[tauri::command]
pub async fn create_click_selection(
    app: AppHandle,
    points: Vec<SamClickPoint>,
    selection_box: Option<SamSelectionBox>,
) -> Result<SamClickSelection, String> {
    if points.is_empty() && selection_box.is_none() {
        return Err("a click selection needs at least one point".to_string());
    }
    click_select(
        app,
        redlnx_common::masking::redlnx_mask_id(),
        points,
        selection_box,
    )
    .await
}

#[tauri::command]
pub async fn click_hover_preview(
    app: AppHandle,
    point: Option<SamClickPoint>,
    points: Option<Vec<SamClickPoint>>,
) -> Result<ClickHover, String> {
    hover::click_hover_preview(app, point, points).await
}

#[tauri::command]
pub async fn click_prewarm(app: AppHandle) -> Result<(), String> {
    hover::click_prewarm(app).await
}

#[tauri::command]
pub fn copy_mask_selections(
    app: AppHandle,
    photo_path: String,
    pairs: Vec<(String, String)>,
) -> Result<(), String> {
    copy::copy_mask_selections(app, photo_path, pairs)
}
