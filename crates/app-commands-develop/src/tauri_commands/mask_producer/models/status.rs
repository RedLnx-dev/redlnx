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

use super::auto::AUTO_MASK_PLAN;
use super::cache::HR_MATTING_CACHE;
use super::sky::{SKY_SEGMENTER_CACHE, SKY_SEGMENTER_CACHE_PATH};
use redlnx_ml::{ModelLoadCache, ModelLoadStatus};

pub fn feature_model_status(asset_id: &str) -> ModelLoadStatus {
    use redlnx_app::runtime_setup::BIREFNET_MODEL_FILE;

    let (path, explicit) = match asset_id {
        "depth-anything-v2-small" => return crate::tauri_commands::depth_map::model_status(),
        "zim-vitb" => return crate::tauri_commands::sam_select::model_status(),
        "upernet-sky" => return sky_model_status(),
        "birefnet-hr-matting" => {
            return redlnx_app::runtime_setup::resolve_hr_matting_model_path()
                .zip(HR_MATTING_CACHE.get())
                .map_or(ModelLoadStatus::NotStarted, |(path, cache)| {
                    cache.status_for(&path)
                });
        }
        "face-parts-resnet18" => {
            return crate::tauri_commands::face_parts::feature_model_status(asset_id);
        }
        "birefnet-general" => {
            let path = redlnx_app::runtime_setup::find_matting_model_file(BIREFNET_MODEL_FILE);
            let status = path.as_ref().map_or(ModelLoadStatus::NotStarted, |path| {
                redlnx_app::auto_crop::subject_model_status_for(path)
            });
            (path, status)
        }
        _ => return ModelLoadStatus::NotStarted,
    };
    let auto = AUTO_MASK_PLAN
        .get()
        .and_then(|cache| {
            cache.with_loaded(|plan, in_use| {
                let matches = path.as_ref().is_some_and(|path| {
                    plan.coarse_path.as_ref() == Some(path)
                        || plan.refinement_path.as_ref() == Some(path)
                });
                matches.then_some(ModelLoadStatus::Loaded { in_use })
            })
        })
        .flatten();
    merge_model_status(explicit, auto)
}

fn sky_model_status() -> ModelLoadStatus {
    let expected = redlnx_app::runtime_setup::resolve_sky_mask_model_path();
    let cached = SKY_SEGMENTER_CACHE_PATH
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if expected.as_ref() != cached.as_ref() {
        return ModelLoadStatus::NotStarted;
    }
    SKY_SEGMENTER_CACHE
        .get()
        .map_or(ModelLoadStatus::NotStarted, ModelLoadCache::status)
}

fn merge_model_status(explicit: ModelLoadStatus, auto: Option<ModelLoadStatus>) -> ModelLoadStatus {
    match (explicit, auto) {
        (
            ModelLoadStatus::Loaded { in_use: left },
            Some(ModelLoadStatus::Loaded { in_use: right }),
        ) => ModelLoadStatus::Loaded {
            in_use: left || right,
        },
        (_, Some(ModelLoadStatus::Loaded { in_use })) => ModelLoadStatus::Loaded { in_use },
        (status, _) => status,
    }
}
