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
// The mask models: their caches and load status, the release policy between
// engine tiers and the Auto plan's probe.

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MaskModelFamily {
    Subject,
    Sky,
    Depth,
    Sam,
    FaceParts,
}

impl MaskModelFamily {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Subject => redlnx_app::auto_crop::SUBJECT_MODEL_FAMILY,
            Self::Sky => "sky",
            Self::Depth => "depth",
            Self::Sam => "sam",
            Self::FaceParts => "face-parts",
        }
    }
}

#[path = "models/status.rs"]
mod status;
pub use status::feature_model_status;

#[path = "models/cache.rs"]
mod cache;
pub(super) use cache::{
    MATTING_SEGMENTER_CACHE, MODNET_SEGMENTER_CACHE, RVM_SEGMENTER_CACHE, load_hr_matting,
    load_matting, load_rvm, people_draft_on_cpu, release_hr_matting,
    release_subject_models_for_tier, release_unheld_models, subject_cache,
};

#[path = "models/auto.rs"]
mod auto;
pub(super) use auto::{
    AUTO_MASK_PLAN, AutoMaskPlan, AutoPlanInputs, cached_auto_plan_is_cpu, plan_is_cpu,
    plan_model_files, resolve_auto_mask_plan, subject_hr_model, subject_matte_model,
};

#[path = "models/candidates.rs"]
mod candidates;
pub(super) use candidates::{AutoCandidate, auto_candidates};

#[path = "models/sky.rs"]
mod sky;
pub(super) use sky::{
    SKY_SEGMENTER_CACHE, load_sky_segmenter, sky_capability_key, sky_loads_on_cpu,
};
