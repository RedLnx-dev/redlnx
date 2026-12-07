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

use super::super::mask_producer::MaskJob;
use super::inference::run_click_selection;
use super::request::{ClickInputs, click_inputs};
use super::{SamClickPoint, SamClickSelection, SamSelectionBox};
use crate::state::AppState;
use redlnx_engine::raster_store::RasterStore;
use tauri::{AppHandle, Manager};

pub(super) async fn click_select(
    app: AppHandle,
    mask_id: String,
    points: Vec<SamClickPoint>,
    selection_box: Option<SamSelectionBox>,
) -> Result<SamClickSelection, String> {
    let started = std::time::Instant::now();
    let inputs = click_inputs(&app, points, selection_box).await?;
    let state = app.state::<AppState>();
    let ClickInputs {
        photo_path,
        store,
        prompt,
        source,
        exif_orientation,
        ..
    } = inputs.clone();

    // The host input is prepared before the GPU token, so the renders waiting
    // for the token do not wait for it.
    let rgb = super::request::prepare_rgb(inputs, "click-select").await?;
    let quota = redlnx_app::governor::governor()
        .acquire(redlnx_app::governor::JobKind::MaskProducer)
        .await;
    if !crate::tauri_commands::mask_producer::raster_store_is_current(&state, &store) {
        return Err("mask request belongs to a closed edit session".into());
    }
    let mask_id_for_job = mask_id.clone();
    let expected_store = store.clone();
    let worker_app = app.clone();
    let produced = quota
        .spawn_blocking("click-selection", move |quota| {
            let is_cancelled = || {
                !crate::tauri_commands::mask_producer::raster_store_is_current(
                    &worker_app.state::<AppState>(),
                    &store,
                )
            };
            if is_cancelled() {
                return Err("mask request belongs to a closed edit session".into());
            }
            let staging = RasterStore::new();
            let produced = run_click_selection(
                &rgb,
                exif_orientation,
                &staging,
                &prompt,
                &mask_id_for_job,
                &MaskJob::stepwise(quota),
                is_cancelled,
            )?;
            super::super::mask_producer::commit_staged_rasters(
                &worker_app.state::<AppState>(),
                &store,
                &staging,
                &source.geometry,
                &[],
                &[&mask_id_for_job],
            )?;
            Ok::<_, String>(produced)
        })
        .await
        .map_err(|error| format!("click-select task panicked: {error}"))??;

    if !crate::tauri_commands::mask_producer::raster_store_is_current(&state, &expected_store) {
        return Err("mask request belongs to a closed edit session".into());
    }

    // No re-send of the develop state: the id is new, so no published state
    // draws this raster until the caller adds its mask, which publishes.
    redlnx_common::trace_event!(
        "sam_click",
        "photo={} mask_id={} raster={} coverage={} predicted_iou={} provider={} inference_ms={} upload_ms={} total_ms={}",
        photo_path.display(),
        mask_id,
        format!("{}x{}", produced.width, produced.height),
        produced.coverage,
        produced.predicted_iou,
        produced.provider,
        produced.inference_ms,
        produced.upload_ms,
        started.elapsed().as_millis() as u64
    );
    Ok(SamClickSelection {
        mask_id,
        raster_id: produced.raster_id,
        width: produced.width,
        height: produced.height,
        coverage: produced.coverage,
        predicted_iou: produced.predicted_iou,
        provider: produced.provider,
        inference_ms: produced.inference_ms,
        upload_ms: produced.upload_ms,
        total_ms: started.elapsed().as_millis() as u64,
    })
}
