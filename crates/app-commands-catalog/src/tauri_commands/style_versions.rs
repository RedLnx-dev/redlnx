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
// The versions of a style pack: a restore puts back one of the versions kept
// beside the library (`profiling_core::pack::versions`).

use redlnx_app::profiling_core::pack::{learned, versions};
use tauri::State;

use super::log_command_error;
use crate::state::AppState;

/// Put the pack back as its version `version_id` holds it, the pack as it is
/// now kept first as a version (`versions::restore`): its styles, with how it
/// learns and whether it is in Auto smart, and what it had learned. A pack
/// that learns keeps what it had learned over its fit until a develop of its
/// photos is saved after the restore (`style_learning::learn_pack`).
#[tauri::command]
pub async fn restore_style_version(
    state: State<'_, AppState>,
    pack_id: String,
    version_id: String,
) -> Result<(), String> {
    restore_version(&state, &pack_id, &version_id)
        .await
        .inspect_err(|error| log_command_error("restore_style_version", error))
}

async fn restore_version(state: &AppState, pack_id: &str, version_id: &str) -> Result<(), String> {
    // The newest develop saved now stands as read in what the pack learned.
    // No develop is known while no catalog is open.
    let saved = match super::library::library_pool_if_open() {
        Some(pool) => redlnx_catalog::Store::new(pool)
            .style_develops_saved(pack_id, false)
            .await
            .map_err(|error| error.to_string())?,
        None => None,
    };
    let learning = {
        let mut library = state.style_library.lock().map_err(|e| e.to_string())?;
        let learning =
            versions::restore(&state.style_library_path, &mut library, pack_id, version_id)?;
        library
            .save(&state.style_library_path)
            .map_err(|error| format!("Failed to save style library: {error}"))?;
        learning
    };
    // After the library, and outside its lock: a learning turn that read the
    // pack before the restore writes nothing after this, finding its fit or
    // its entry changed (`style_learning::learn_pack`).
    learned::update(&state.style_library_path, |packs| match learning {
        Some(mut learning) => {
            learning.saved = saved;
            packs.insert(pack_id.to_string(), learning);
        }
        None => {
            packs.remove(pack_id);
        }
    })
}
