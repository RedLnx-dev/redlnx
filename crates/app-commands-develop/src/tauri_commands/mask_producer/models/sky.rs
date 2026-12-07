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

use super::MaskModelFamily;
use super::candidates::render_adapter_identity;
use redlnx_ml::{ModelLoadCache, UpernetSkySegmenter};

pub(in super::super) static SKY_SEGMENTER_CACHE: std::sync::OnceLock<
    ModelLoadCache<UpernetSkySegmenter>,
> = std::sync::OnceLock::new();
pub(super) static SKY_SEGMENTER_CACHE_PATH: std::sync::Mutex<Option<std::path::PathBuf>> =
    std::sync::Mutex::new(None);
/// The session's UperNet segmenter, loaded for each Run unless a pass of the
/// photo still to run holds it ([`redlnx_ml::hold_session`]); on the CPU
/// where this GPU failed it before and masks may run there.
pub(in super::super) fn load_sky_segmenter(
    model_path: &std::path::Path,
) -> Result<redlnx_ml::CachedModel<UpernetSkySegmenter>, String> {
    redlnx_app::engine_compile::compile_for_mask(
        redlnx_app::engine_compile::MaskEngines::Sky,
        || false,
    );
    SKY_SEGMENTER_CACHE
        .get_or_init(|| ModelLoadCache::in_family(MaskModelFamily::Sky.name(), None))
        .get_or_load(|| {
            *SKY_SEGMENTER_CACHE_PATH
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) =
                Some(model_path.to_path_buf());
            let failed_here = sky_capability_key(model_path, &redlnx_ml::preferred_provider_hint())
                .and_then(|key| redlnx_ml::provider_capability::unsupported_reason(&key))
                .filter(|_| redlnx_ml::mask_cpu_allowed());
            let model = match failed_here {
                Some(reason) => {
                    tracing::info!(
                        target: "redlnx_app::mask_producer",
                        %reason,
                        "UperNet sky loads on the CPU: this GPU failed it before"
                    );
                    UpernetSkySegmenter::load_pinned(model_path, "CPU")
                }
                None => UpernetSkySegmenter::load(model_path),
            }
            .map_err(|e| e.to_string())?;
            model.release_after_each_run();
            Ok(model)
        })
}

/// The sky graph loads on the CPU here: no GPU provider, or this GPU failed
/// it before (`run_sky_producer`); never where a mask runs on the GPU only.
pub(in super::super) fn sky_loads_on_cpu() -> bool {
    let provider = redlnx_ml::preferred_provider_hint();
    if !redlnx_ml::mask_cpu_allowed() {
        return false;
    }
    provider == "CPU"
        || redlnx_app::runtime_setup::resolve_sky_mask_model_path().is_some_and(|model| {
            sky_capability_key(&model, &provider)
                .and_then(|key| redlnx_ml::provider_capability::unsupported_reason(&key))
                .is_some()
        })
}

/// The sky graph's capability key on `provider` and this GPU; `None` on the
/// CPU and for a device the user pinned, where nothing is rerouted.
pub(in super::super) fn sky_capability_key(
    model_path: &std::path::Path,
    provider: &str,
) -> Option<redlnx_ml::provider_capability::ProviderCapabilityKey> {
    (provider != "CPU" && redlnx_ml::requested_device() == "auto")
        .then(|| {
            redlnx_ml::runtime::mask_probe_capability_key(
                model_path,
                provider,
                render_adapter_identity(),
                768,
                768,
            )
            .ok()
        })
        .flatten()
}
