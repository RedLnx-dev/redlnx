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

use redlnx_app::runtime_setup::ClickModel;
use redlnx_ml::{ClickSegmenter, EfficientSamSegmenter, KeyedModelLoadCache, ZimSegmenter};

pub(super) static SEGMENTER_CACHE: std::sync::OnceLock<
    KeyedModelLoadCache<ClickModel, ClickSegmenter>,
> = std::sync::OnceLock::new();

/// The load status of the ZIM asset: the click session's when it is the one
/// Settings resolves and it runs that asset's encoder.
pub(crate) fn model_status() -> redlnx_ml::ModelLoadStatus {
    let file = redlnx_app::runtime_setup::ZIM_ENCODER_MODEL_FILE;
    match (
        redlnx_app::runtime_setup::resolve_click_model(),
        SEGMENTER_CACHE.get(),
    ) {
        (Some(model @ ClickModel::Zim { .. }), Some(cache)) if matches!(&model, ClickModel::Zim { encoder, .. } if encoder.ends_with(file)) => {
            cache.status_for(&model)
        }
        _ => redlnx_ml::ModelLoadStatus::NotStarted,
    }
}

/// The click session for `model` is loaded: its weights need no memory more.
pub(crate) fn click_model_loaded(model: &ClickModel) -> bool {
    SEGMENTER_CACHE
        .get()
        .is_some_and(|cache| cache.is_loaded_for(model))
}

/// The click segmenter for `model`, loaded once and shared by clicks and
/// hovers; one that came up on the CPU is refused.
pub(super) fn load_segmenter(
    model: &ClickModel,
) -> Result<redlnx_ml::CachedModel<ClickSegmenter>, String> {
    redlnx_app::engine_compile::compile_for_mask(
        redlnx_app::engine_compile::MaskEngines::Click,
        || false,
    );
    let loaded = SEGMENTER_CACHE
        .get_or_init(|| {
            KeyedModelLoadCache::in_family(
                super::super::mask_producer::MaskModelFamily::Sam.name(),
                None,
            )
        })
        .get_or_load(model.clone(), || {
            match model {
                ClickModel::Zim { encoder, decoder } => ZimSegmenter::load(encoder, decoder)
                    .map(|model| ClickSegmenter::Zim(Box::new(model))),
                ClickModel::EfficientSam(path) => {
                    tracing::warn!(
                        target: "redlnx_app::sam_select",
                        model = %path.display(),
                        "ZIM is not installed; click selection falls back to EfficientSAM"
                    );
                    EfficientSamSegmenter::load(path)
                        .map(|model| ClickSegmenter::EfficientSam(Box::new(model)))
                }
            }
            .map_err(|error| error.to_string())
        })?;
    let provider = loaded.model.execution_provider();
    if !loaded.cached {
        tracing::info!(
            target: "redlnx_app::sam_select",
            provider = %provider,
            model = %loaded.model.model_path().display(),
            "{} segmenter loaded",
            loaded.model.name()
        );
    }
    if provider == "CPU" {
        return Err(format!(
            "{} initialized on CPU; click-select requires an active GPU provider",
            loaded.model.name()
        ));
    }
    Ok(loaded)
}
