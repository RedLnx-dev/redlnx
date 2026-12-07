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
use super::models::load_segmenter;
use super::{CLOSED_SESSION, ProducedSelection};
use redlnx_engine::raster_store::RasterStore;
use redlnx_ml::SamPrompt;

/// `rgb`: the photo's neutral model input (`neutral_model_input_srgb8`).
pub(crate) fn run_click_selection(
    rgb: &image::RgbImage,
    exif_orientation: u16,
    store: &RasterStore,
    prompt: &SamPrompt,
    mask_id: &str,
    job: &MaskJob<'_>,
    is_cancelled: impl Fn() -> bool,
) -> Result<ProducedSelection, String> {
    if is_cancelled() {
        return Err("mask request belongs to a closed edit session".into());
    }
    let model = redlnx_app::runtime_setup::resolve_click_model().ok_or_else(|| {
        "Click selection model not found (ZIM-B) — install it in Settings".to_string()
    })?;
    let estimate =
        super::super::mask_producer::estimated_click_new_bytes(rgb.width(), rgb.height(), &model);
    let _memory = job.admit(|| estimate, &is_cancelled, CLOSED_SESSION)?;
    // A device lost under the click: its session reopens on the new device
    // and the selection runs once more.
    let (loaded, produced) = redlnx_common::resource_budget::retry_after_device_loss(|| {
        let loaded = load_segmenter(&model)?;
        if is_cancelled() {
            return Err("mask request belongs to a closed edit session".into());
        }
        let produced = redlnx_engine::mask_producer::produce_click_selection(
            &loaded.model,
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            exif_orientation,
            prompt,
            mask_id,
            store,
        )?;
        Ok((loaded, produced))
    })?;
    store.set_producer(
        &produced.raster,
        &redlnx_app::mask_selection::producer_identity(
            redlnx_app::mask_selection::ProducerFamily::Click,
        ),
    );
    let provider = loaded.model.execution_provider();
    Ok(ProducedSelection {
        raster_id: produced.raster.as_str().to_string(),
        width: produced.raster_width,
        height: produced.raster_height,
        coverage: produced.coverage,
        predicted_iou: produced.predicted_iou,
        provider,
        inference_ms: produced.inference_ms,
        upload_ms: produced.upload_ms,
    })
}
