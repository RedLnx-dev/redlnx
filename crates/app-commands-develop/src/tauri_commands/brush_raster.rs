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

//! Legacy Brush raster collateral upload for the current edit session.
//!
//! The render path derives Brush coverage from strokes. This binding therefore
//! must not republish `last_develop_state`: that cache can lag a newly-created
//! Brush or outlive a deleted one, so replaying it here can resurrect stale UI
//! state. The next ordinary render snapshot observes the binding when relevant.

use redlnx_engine::raster_store::RasterStore;
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

use crate::state::AppState;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrushRasterUpload {
    raster_id: String,
    upload_count: u64,
}

fn upload_and_bind(
    store: &RasterStore,
    mask_id: &str,
    width: u32,
    height: u32,
    weights: Vec<u8>,
) -> Result<BrushRasterUpload, String> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| "brush raster dimensions overflow".to_string())?;
    if width == 0 || height == 0 || weights.len() != expected {
        return Err(format!(
            "brush raster payload mismatch: {width}x{height} needs {expected} weights, got {}",
            weights.len()
        ));
    }
    let weights = weights
        .into_iter()
        .map(|weight| weight as f32 / 255.0)
        .collect();
    let id = store.upload(width, height, weights);
    store.bind_mask(mask_id, id.clone());
    Ok(BrushRasterUpload {
        raster_id: id.as_str().to_string(),
        upload_count: store.upload_count(),
    })
}

fn ensure_photo_matches(current: &Path, requested: &Path) -> Result<(), String> {
    if current == requested {
        Ok(())
    } else {
        Err("brush raster upload belongs to a replaced photo".to_string())
    }
}

#[tauri::command]
pub fn upload_brush_raster(
    app: AppHandle,
    photo_path: String,
    mask_id: String,
    width: u32,
    height: u32,
    weights: Vec<u8>,
) -> Result<BrushRasterUpload, String> {
    let state = app.state::<AppState>();
    let requested_photo = PathBuf::from(photo_path);
    let result = {
        let mut guard = state
            .manual_edit
            .0
            .lock()
            .map_err(|_| "manual-edit session poisoned".to_string())?;
        let session = guard
            .as_mut()
            .ok_or_else(|| "no manual-edit session open".to_string())?;
        ensure_photo_matches(&session.photo_path, &requested_photo)?;
        upload_and_bind(&session.raster_store, &mask_id, width, height, weights)?
    };
    Ok(result)
}
