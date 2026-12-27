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

// SPDX-License-Identifier: AGPL-3.0-only

use super::super::mask_producer::InputSource;
use super::geometry::source_prompt;
use super::{SamClickPoint, SamSelectionBox};
use crate::state::AppState;
use redlnx_engine::raster_store::RasterStore;
use redlnx_ml::SamPrompt;
use tauri::{AppHandle, Manager};

/// What a click on the open photo works from, read under the session lock.
#[derive(Clone)]
pub(super) struct ClickInputs {
    pub(super) photo_path: std::path::PathBuf,
    pub(super) source: InputSource,
    pub(super) transform: redlnx_common::TransformSettings,
    pub(super) store: std::sync::Arc<RasterStore>,
    pub(super) prompt: SamPrompt,
    pub(super) exif_orientation: u16,
}

pub(super) async fn click_inputs(
    app: &AppHandle,
    points: Vec<SamClickPoint>,
    selection_box: Option<SamSelectionBox>,
) -> Result<ClickInputs, String> {
    super::super::mask_producer::prime_session_source(app).await?;
    let state = app.state::<AppState>();
    let (lens_corrections, film_negative, transform) = state
        .last_develop_state
        .lock()
        .map_err(|_| "develop-state lock poisoned".to_string())?
        .as_ref()
        .map(|edit| {
            (
                edit.adjustments.lens_corrections.clone(),
                edit.adjustments.film_negative,
                edit.adjustments.transform,
            )
        })
        .ok_or_else(|| "preview edit state is not ready".to_string())?;
    let guard = state
        .manual_edit
        .0
        .lock()
        .map_err(|_| "manual-edit session lock poisoned".to_string())?;
    let session = guard
        .as_ref()
        .ok_or_else(|| "no manual-edit session open".to_string())?;
    let base = super::super::mask_producer::session_base(session)
        .ok_or_else(|| "preview base is not ready".to_string())?;
    let exif_orientation = session.orientation_for(&transform);
    let displayed = redlnx_render::operators::orientation::display_dimensions(
        base.image.width,
        base.image.height,
        exif_orientation,
    );
    Ok(ClickInputs {
        photo_path: session.photo_path.clone(),
        source: InputSource::new(
            session,
            base,
            &lens_corrections,
            &film_negative,
            super::super::mask_producer::session_geometry_key(
                session,
                &lens_corrections,
                &film_negative,
            )?,
        ),
        prompt: source_prompt(
            points,
            selection_box,
            exif_orientation,
            displayed,
            &transform,
        ),
        transform,
        store: session.raster_store.clone(),
        exif_orientation,
    })
}

pub(super) async fn prepare_rgb(
    inputs: ClickInputs,
    task: &'static str,
) -> Result<std::sync::Arc<image::RgbImage>, String> {
    tauri::async_runtime::spawn_blocking(move || inputs.source.model_rgb(super::CLOSED_SESSION))
        .await
        .map_err(|error| format!("{task} task panicked: {error}"))?
}
