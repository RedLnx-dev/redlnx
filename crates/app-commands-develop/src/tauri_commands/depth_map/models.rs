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

use redlnx_ml::{DepthAnythingEstimator, ModelLoadCache};

pub(super) static ESTIMATOR_CACHE: std::sync::OnceLock<ModelLoadCache<DepthAnythingEstimator>> =
    std::sync::OnceLock::new();
pub(super) static ESTIMATOR_CACHE_PATH: std::sync::Mutex<Option<std::path::PathBuf>> =
    std::sync::Mutex::new(None);
pub(crate) fn model_status() -> redlnx_ml::ModelLoadStatus {
    let expected = redlnx_app::runtime_setup::resolve_depth_model_path();
    let cached = ESTIMATOR_CACHE_PATH
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if expected.as_ref() != cached.as_ref() {
        return redlnx_ml::ModelLoadStatus::NotStarted;
    }
    ESTIMATOR_CACHE
        .get()
        .map(ModelLoadCache::status)
        .unwrap_or(redlnx_ml::ModelLoadStatus::NotStarted)
}

/// The depth model is loaded: its weights need no memory more.
pub(crate) fn estimator_loaded() -> bool {
    ESTIMATOR_CACHE.get().is_some_and(ModelLoadCache::is_loaded)
}
