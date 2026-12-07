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

use super::models::{SEGMENTER_CACHE, load_segmenter};
use super::request::click_inputs;
use super::{ClickHover, ClickHoverPreview, SamClickPoint};
use crate::state::AppState;
use redlnx_app::runtime_setup::ClickModel;
use tauri::{AppHandle, Manager};

/// Long side of the hover preview: the shape a click would take, drawn as
/// the pointer moves; the click's edge tiles come with the click.
const HOVER_LONG_SIDE: u32 = 512;

/// No hover can preview a click with the resolved click model, known without
/// the GPU: none installed, EfficientSAM, or a segmenter the CPU took, which
/// [`load_segmenter`] refuses.
fn hover_unsupported() -> bool {
    match redlnx_app::runtime_setup::resolve_click_model() {
        None | Some(ClickModel::EfficientSam(_)) => true,
        Some(model) => SEGMENTER_CACHE.get().is_some_and(|cache| {
            cache.is_loaded_for(&model)
                && cache
                    .with_loaded(|segmenter, _| segmenter.execution_provider() == "CPU")
                    .unwrap_or(false)
        }),
    }
}

/// What a click at `point` (a fraction of the displayed frame) would select,
/// on the displayed frame: ZIM's decoder over the photo's embedding, which the
/// first hover encodes and the click then reuses. `points` previews a prompt
/// of several, as a person chosen in the people strip is drawn.
pub(super) async fn click_hover_preview(
    app: AppHandle,
    point: Option<SamClickPoint>,
    points: Option<Vec<SamClickPoint>>,
) -> Result<ClickHover, String> {
    if hover_unsupported() {
        return Ok(ClickHover::Unsupported);
    }
    let prompt: Vec<SamClickPoint> = points
        .unwrap_or_default()
        .into_iter()
        .chain(point)
        .collect();
    if prompt.is_empty() {
        return Err("a hover needs a point".into());
    }
    let inputs = click_inputs(&app, prompt, None).await?;
    // The host input is prepared before the GPU token, so the renders waiting
    // for the token do not wait for it.
    let rgb = super::request::prepare_rgb(inputs.clone(), "click-hover").await?;
    let quota = redlnx_app::governor::governor()
        .acquire(redlnx_app::governor::JobKind::MaskProducer)
        .await;
    quota
        .spawn_blocking("click-hover", move |_| {
            let Some(model) = redlnx_app::runtime_setup::resolve_click_model() else {
                return Ok(ClickHover::Unsupported);
            };
            // A device lost under the hover: its session reopens on the new
            // device and the preview runs once more.
            let map = redlnx_common::resource_budget::retry_after_device_loss(|| {
                let loaded = match load_segmenter(&model) {
                    Ok(loaded) => loaded,
                    Err(_) if hover_unsupported() => return Ok(None),
                    Err(error) => return Err(error),
                };
                redlnx_engine::mask_producer::preview_click_selection(
                    &loaded.model,
                    rgb.as_raw(),
                    rgb.width(),
                    rgb.height(),
                    inputs.exif_orientation,
                    &inputs.prompt,
                    HOVER_LONG_SIDE,
                )
            })?;
            let Some(map) = map else {
                return Ok(ClickHover::Unsupported);
            };
            let weights: Vec<u8> = map
                .weights
                .iter()
                .map(|weight| (weight.clamp(0.0, 1.0) * 255.0).round() as u8)
                .collect();
            let projected = redlnx_render::operators::geometry::project_grid(
                weights,
                map.width,
                map.height,
                &inputs.transform,
            )
            .ok_or_else(|| "invalid hover preview geometry".to_string())?;
            Ok(ClickHover::Preview(ClickHoverPreview {
                width: projected.width,
                height: projected.height,
                weights: projected.weights,
            }))
        })
        .await
        .map_err(|error| format!("click-hover task panicked: {error}"))?
}

/// The displayed photo's click embedding, encoded as soon as the GPU is free
/// so the first hover only decodes. Dropped when another photo opened while
/// it waited.
pub(super) async fn click_prewarm(app: AppHandle) -> Result<(), String> {
    let center = SamClickPoint {
        x: 0.5,
        y: 0.5,
        positive: true,
    };
    let inputs = click_inputs(&app, vec![center], None).await?;
    let rgb = super::request::prepare_rgb(inputs.clone(), "click-prewarm").await?;
    let quota = redlnx_app::governor::governor()
        .acquire(redlnx_app::governor::JobKind::MaskProducer)
        .await;
    if !super::super::mask_producer::raster_store_is_current(
        &app.state::<AppState>(),
        &inputs.store,
    ) {
        return Ok(());
    }
    quota
        .spawn_blocking("click-prewarm", move |_| {
            let Some(model) = redlnx_app::runtime_setup::resolve_click_model() else {
                return Ok(());
            };
            let loaded = load_segmenter(&model)?;
            redlnx_engine::mask_producer::preview_click_selection(
                &loaded.model,
                rgb.as_raw(),
                rgb.width(),
                rgb.height(),
                inputs.exif_orientation,
                &inputs.prompt,
                HOVER_LONG_SIDE,
            )?;
            Ok(())
        })
        .await
        .map_err(|error| format!("click-prewarm task panicked: {error}"))?
}
