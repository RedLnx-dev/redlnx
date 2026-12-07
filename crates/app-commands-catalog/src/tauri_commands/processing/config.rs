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

//! Pipeline-config assembly from runtime settings and the apply options, and
//! the white balance a style applies with; snapshots the current runtime
//! settings from app state.

use redlnx_common::PipelineConfig;
use tauri::State;

use crate::state::AppState;
use crate::types::RuntimeSettings;

/// The white balance a style applies with: the photographer's relative trend when the pack learned one, otherwise the
/// scene-aware estimate. Measured against the as-shot point on the alter-ego
/// bench, the estimate brought the predicted tint 3-5 units closer to the
/// photographer's develops on three jobs and lowered every image distance. The
/// job's hand-edited photos move it afterwards (`work_anchors::sync_job_recipe`).
pub(crate) fn style_wb_policy(
    family: &[redlnx_common::StyleProfile],
) -> redlnx_common::WhiteBalancePolicy {
    if family.iter().any(profile_has_learned_wb) {
        redlnx_common::WhiteBalancePolicy::StyleLearned
    } else {
        redlnx_common::WhiteBalancePolicy::Neutral
    }
}

/// True when the adaptive model carries a relative white-balance fit.
/// Absolute temperature/tint regressions do not opt a pack into learned WB.
pub(crate) fn profile_has_learned_wb(style: &redlnx_common::StyleProfile) -> bool {
    style
        .adaptive_model
        .as_ref()
        .is_some_and(|model| model.white_balance_offsets.is_some())
}

pub(crate) fn build_processing_config(settings: &RuntimeSettings) -> PipelineConfig {
    PipelineConfig {
        workers: settings.preferred_worker_count(),
        use_gpu: settings.device != "cpu",
        ..Default::default()
    }
}

pub(crate) fn current_runtime_settings(
    state: &State<'_, AppState>,
) -> Result<RuntimeSettings, String> {
    state
        .runtime_settings
        .lock()
        .map(|settings| settings.clone())
        .map_err(|e| e.to_string())
}

/// The Intensity slider (0-100) as the pipeline's style strength (0-1).
pub(crate) fn apply_style_strength(config: &mut PipelineConfig, style_strength: Option<f32>) {
    if let Some(value) = style_strength {
        config.style_strength = value.clamp(0.0, 100.0) / 100.0;
    }
}
