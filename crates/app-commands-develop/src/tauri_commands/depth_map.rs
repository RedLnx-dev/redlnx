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

//! On-demand depth preparation for the current corrected preview, under Governor admission.
//! Relative depth is shared by range masks; model inference stays local.

use serde::Serialize;
use tauri::AppHandle;

const DEPTH_SUPERSEDED: &str = "depth request superseded by lens corrections";
const CLOSED_SESSION: &str = "mask request belongs to a closed edit session";

#[path = "depth_map/models.rs"]
mod models;

#[path = "depth_map/request.rs"]
mod request;

#[path = "depth_map/background.rs"]
mod background;

#[path = "depth_map/inference.rs"]
mod inference;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DepthMapPreparation {
    depth_ref: String,
    raster_id: String,
    width: u32,
    height: u32,
    provider: String,
    cached: bool,
    inference_ms: u64,
    upload_ms: u64,
    total_ms: u64,
    photo_path: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DepthMapRefreshed {
    photo_path: String,
    mask_owner: Option<String>,
    lens_corrections: redlnx_common::LensCorrections,
    depth_ref: String,
}

pub(super) struct ProducedDepth {
    pub(super) depth_ref: String,
    raster_id: String,
    width: u32,
    height: u32,
    provider: String,
    cached: bool,
    inference_ms: u64,
    upload_ms: u64,
}

pub(crate) use background::maybe_start_depth_producer;
pub(super) use inference::run_depth_map;
pub(crate) use models::{estimator_loaded, model_status};
use request::prepare_for_session;

#[tauri::command]
pub async fn prepare_depth_map(app: AppHandle) -> Result<DepthMapPreparation, String> {
    prepare_for_session(app, None, None).await
}
