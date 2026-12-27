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
// The pre-colour state a cached `PreviewBase` must match to be reused,
// resolved from the frame and the edit together.
//
// A base records what it baked, an edit what the user asked: the raw CA pass
// is Bayer-only, so on other sensors the two differ for the same photo.

use redlnx_common::{DevelopSettings, HlReconMode};
use redlnx_core::raw_processor::RawLinearFrame;
use redlnx_render::PreviewBase;
use redlnx_render::operators::basic::film_negative::camera_temperature;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct BakedIdentity {
    pub(crate) hl_recon_mode: HlReconMode,
    pub(crate) raw_auto_ca: bool,
    /// Bits, not the float: the cache wants "the same value", and NaN is not
    /// a strength any base holds.
    denoise_strength: u32,
    denoise_model: Option<redlnx_common::AiDenoiseModel>,
    dcp_temperature: Option<u32>,
}

impl BakedIdentity {
    /// What a base built now, for this frame, would record.
    pub(crate) fn resolve(
        frame: &RawLinearFrame,
        adjustments: &DevelopSettings,
        denoise_strength: f32,
    ) -> Self {
        Self {
            hl_recon_mode: adjustments.hl_recon_mode,
            raw_auto_ca: redlnx_render::preview::bakes_raw_auto_ca(
                frame,
                adjustments
                    .lens_corrections
                    .chromatic_aberration
                    .remove_chromatic_aberration,
            ),
            denoise_strength: denoise_strength.to_bits(),
            denoise_model: (denoise_strength > 0.0).then_some(adjustments.ai_denoise.model),
            dcp_temperature: frame.dcp_temperature_for(camera_temperature(adjustments)),
        }
    }

    fn of(base: &PreviewBase) -> Self {
        Self {
            hl_recon_mode: base.hl_recon_mode,
            raw_auto_ca: base.raw_auto_ca,
            denoise_strength: base.denoise_strength.to_bits(),
            denoise_model: (base.denoise_strength > 0.0).then_some(
                base.denoise_model
                    .unwrap_or(redlnx_common::AiDenoiseModel::RawNind),
            ),
            dcp_temperature: base.dcp_temperature,
        }
    }

    /// Pre-colour state only. Which render may reuse the base (demosaic
    /// intent, Bayer refine status) is the caller's check, about the request.
    pub(crate) fn matches(self, base: &PreviewBase) -> bool {
        self == Self::of(base)
    }
}
