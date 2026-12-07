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

//! Rasters for the masks that select from their own prompt: a person's parts
//! (People masks, or face parts saved with a person reference) and objects
//! found from a brushed gesture (Object masks). When the edit holds no raster
//! for one, it is drawn again from the photo and bound to the mask id; until
//! then the mask applies nothing, never the shared subject layer.

use crate::state::AppState;
use std::sync::atomic::AtomicBool;

/// Prefix of the reason a selection carries once drawing it failed, so the
/// next frame does not try again.
pub(crate) const NOT_DRAWN: &str = "selection could not be drawn";

/// EfficientSAM takes at most six prompt entries.
const MAX_OBJECT_POINTS: usize = 6;

/// One selection job at a time.
static IN_FLIGHT: AtomicBool = AtomicBool::new(false);
/// One read of the photo's source identity at a time.
static PRIMING: AtomicBool = AtomicBool::new(false);

#[path = "selection_producer/query.rs"]
mod query;

#[path = "selection_producer/drawing.rs"]
mod drawing;

#[path = "selection_producer/job.rs"]
mod job;

pub(crate) use drawing::draw;
pub(crate) use job::maybe_start_selection_producer;
pub(crate) use query::{drawable_selections, pending};

pub(crate) fn requested_device(state: &AppState) -> Result<String, String> {
    Ok(state
        .runtime_settings
        .lock()
        .map_err(|_| "runtime settings lock poisoned")?
        .device
        .trim()
        .to_ascii_lowercase())
}
