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

use redlnx_common::{DevelopSettings, Mask, RetouchSpot, TransformSettings};
use serde::Serialize;
use tauri::State;

use crate::state::AppState;

/// The parts of an edit a quarter turn moves.
#[derive(Serialize)]
pub struct QuarterTurn {
    transform: TransformSettings,
    masks: Vec<Mask>,
    spots: Vec<RetouchSpot>,
}

/// Turn the open photo's edit a quarter turn on the display
/// (`sensor_geometry::rotate_quarter_turn`); the UI applies it as one step.
#[tauri::command]
pub fn rotate_quarter_turn(
    state: State<'_, AppState>,
    transform: TransformSettings,
    masks: Vec<Mask>,
    spots: Vec<RetouchSpot>,
    clockwise: bool,
) -> Result<QuarterTurn, String> {
    let file_orientation = state
        .manual_edit
        .0
        .lock()
        .map_err(|_| "manual-edit session lock poisoned".to_string())?
        .as_ref()
        .ok_or_else(|| "no manual-edit session open".to_string())?
        .exif_orientation;
    let mut edit = DevelopSettings {
        transform,
        masks,
        spots,
        ..Default::default()
    };
    redlnx_common::sensor_geometry::rotate_quarter_turn(&mut edit, file_orientation, clockwise);
    Ok(QuarterTurn {
        transform: edit.transform,
        masks: edit.masks,
        spots: edit.spots,
    })
}
