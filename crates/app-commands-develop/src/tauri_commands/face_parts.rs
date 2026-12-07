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

use redlnx_common::PeopleMaskOptions;
use redlnx_engine::face_parts::FacePartCandidate;
use serde::Serialize;
use tauri::AppHandle;

#[path = "face_parts/models.rs"]
mod models;

#[path = "face_parts/selection.rs"]
mod selection;

#[path = "face_parts/detection.rs"]
mod detection;

#[path = "face_parts/parser.rs"]
mod parser;

#[path = "face_parts/source.rs"]
mod source;

#[path = "face_parts/geometry.rs"]
mod geometry;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FacePartSelection {
    mask_id: Option<String>,
    /// The request's options, with the chosen person's reference for a
    /// single-person selection.
    options: Option<PeopleMaskOptions>,
    raster_id: Option<String>,
    photo_path: String,
    session_id: u64,
    mask_owner: Option<uuid::Uuid>,
    width: u32,
    height: u32,
    coverage: f32,
    candidates: Vec<FacePartCandidate>,
    /// Each candidate's face box `[left, top, right, bottom]` on the displayed
    /// frame (crop, straighten and flips applied); `None` off the geometry.
    display_boxes: Vec<Option<[f32; 4]>>,
    provider: String,
    inference_ms: u64,
}

use selection::select_face_parts;

pub(crate) use models::feature_model_status;
pub(crate) use parser::detect_and_parse_faces;
pub(crate) use source::{FaceSource, parser_rgb};

#[tauri::command]
pub async fn detect_faces(app: AppHandle) -> Result<FacePartSelection, String> {
    select_face_parts(app, None).await
}

#[tauri::command]
pub async fn create_face_part_selection(
    app: AppHandle,
    options: PeopleMaskOptions,
) -> Result<FacePartSelection, String> {
    select_face_parts(app, Some(options)).await
}
