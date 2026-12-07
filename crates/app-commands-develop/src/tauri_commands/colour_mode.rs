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
//
// The colour-mode switch of the open photo: the develop carried into the
// target mode's controls by `colour_bridge::convert`, given the photo's own
// colours as the colour rows read them. The client records the returned
// develop as one history step. The Colorist panel's wheel reads the photo's
// colours at the Colorist's input.

use redlnx_common::{ColourMode, DevelopSettings};
use redlnx_engine::mood;
use redlnx_render::color::{LIN_REC2020_TO_AP1, LIN_REC2020_TO_LIN_SRGB};
use redlnx_render::colour_bridge;
use tauri::{AppHandle, Manager};

use super::point_color::{PointColorEdit, colour_rows_colours, fitted_colours};
use crate::state::AppState;

/// Most colours the Colorist wheel draws, one dot each.
const WHEEL_SAMPLES: usize = 16_384;

/// The open photo's colours at the Colorist's input, each the average of the
/// area it covers, with the matrices that place them on the wheel. Packed
/// little-endian as `[width, height]` u32, linear Rec.2020 to AP1 and to
/// linear Rec.709 (row-major f32), then the colours as linear Rec.2020 f32
/// triplets.
#[tauri::command]
pub async fn colorist_wheel_colours(
    app: AppHandle,
    edit: PointColorEdit,
) -> Result<tauri::ipc::Response, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let image = fitted_colours(
            state.inner(),
            &edit,
            WHEEL_SAMPLES,
            redlnx_render::render_colorist_source,
        )?;
        let matrices = [LIN_REC2020_TO_AP1, LIN_REC2020_TO_LIN_SRGB];
        let mut bytes = Vec::with_capacity(8 + 72 + image.pixels.len() * 12);
        bytes.extend_from_slice(&image.width.to_le_bytes());
        bytes.extend_from_slice(&image.height.to_le_bytes());
        for value in matrices.iter().flatten().chain(&image.pixels).flatten() {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        Ok(tauri::ipc::Response::new(bytes))
    })
    .await
    .map_err(|error| format!("colorist wheel task panicked: {error}"))?
}

/// `edit`'s develop in `target`. With no colour edit to carry, only the mode
/// changes and no photo colour is read. Without the photo's colours the bridge
/// solves on its fixed set. The Mood's colour stays the Mood's: off before the
/// bridge, back where the Mood writes it after, so its next move takes away
/// exactly what it added.
#[tauri::command]
pub async fn switch_colour_mode(
    app: AppHandle,
    target: ColourMode,
    edit: PointColorEdit,
) -> Result<DevelopSettings, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let started = std::time::Instant::now();
        let mut develop = edit.adjustments.clone();
        mood::withdraw_colour(&mut develop);
        let develop = &develop;
        let colours = colour_bridge::folds(develop, target)
            .then(|| {
                let state = app.state::<AppState>();
                colour_rows_colours(state.inner(), &edit, colour_bridge::PHOTO_SAMPLES)
                    .inspect_err(|error| {
                        tracing::warn!(
                            target: "redlnx_app::colour_mode",
                            %error,
                            "photo colours unavailable; the bridge solves on its fixed set"
                        );
                    })
                    .ok()
            })
            .flatten();
        let read_ms = started.elapsed().as_millis() as u64;
        let mut conversion = colour_bridge::convert(develop, target, colours.as_deref())
            .map_err(|error| format!("colour mode conversion failed: {error:?}"))?;
        // A switch is no correction: the record follows the colour to the
        // levers and the sets it lands on.
        redlnx_engine::develop_record::carry(develop, &mut conversion.develop);
        mood::restore_colour(&mut conversion.develop);
        let residual = &conversion.residual;
        redlnx_common::trace_event!(
            "colour_mode",
            "mode={} colours={} exact={} mean={} p95={} read_ms={} total_ms={}",
            target.token(),
            colours.as_ref().map_or(0, Vec::len),
            residual.exact,
            residual.mean,
            residual.p95,
            read_ms,
            started.elapsed().as_millis() as u64
        );
        Ok(conversion.develop)
    })
    .await
    .map_err(|error| format!("colour mode task panicked: {error}"))?
}
