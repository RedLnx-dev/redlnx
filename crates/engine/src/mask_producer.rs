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
// Semantic-mask producers, per photo on demand. Every model follows the
// same pattern:
//   1. run inference on the already-decoded preview RGB (never a second
//      full-res RAW decode) under the Governor GPU token;
//   2. turn the model output into f32 weight rasters (0..=1, row-major);
//   3. `RasterStore::upload` each raster (content-addressed, idempotent) and
//      `bind_kind` it as the photo's editorial layer for its semantic family;
//   4. the caller invalidates the render session and re-publishes the edit
//      state; the next render resolves the rasters.
//
// Produce-and-bind only: the app owns the trigger, the Governor quota and
// the invalidate.

use crate::raster_store::RasterId;

#[path = "mask_producer/sky.rs"]
mod sky;
pub use sky::{produce_sky, produce_sky_edge, sky_has_edge};

#[path = "mask_producer/people.rs"]
mod people;
pub use people::{PEOPLE_MIN_COVERAGE, people_by_sky, sky_without_people};

#[path = "mask_producer/planes.rs"]
mod planes;

#[path = "mask_producer/click.rs"]
mod click;
pub use click::{preview_click_selection, produce_click_selection};

#[path = "mask_producer/depth.rs"]
mod depth;
pub use depth::{produce_depth_map, produce_depth_map_with_commit};

#[path = "mask_producer/subject.rs"]
mod subject;
pub use subject::{produce_subject_background, produce_subject_placed};

#[path = "mask_producer/composition.rs"]
mod composition;
pub use composition::compose_refined_subject;

#[path = "mask_producer/refined.rs"]
mod refined;
pub use refined::{
    produce_subject_light_with_cancel, produce_subject_refined, produce_subject_refined_with_cancel,
};

#[path = "mask_producer/matting.rs"]
mod matting;
pub use matting::{
    produce_people_by_sky, produce_people_by_sky_matted, produce_subject_hr_band,
    produce_subject_matted,
};

#[path = "mask_producer/binding.rs"]
mod binding;

pub const SUBJECT_PRODUCER_CANCELLED: &str = "subject mask producer cancelled";

/// Host bytes the edge placement of [`produce_sky`] and
/// [`produce_subject_placed`] adds for a `width` x `height` model input, the
/// placed planes included.
pub fn edge_placement_peak_bytes(width: u32, height: u32) -> u64 {
    crate::mask_edge_refine::EdgeGuide::peak_bytes(width, height)
}

/// What one BiRefNet pass produced and bound.
pub struct ProducedSubjectMasks {
    pub subject: RasterId,
    pub background: RasterId,
    /// Raster resolution (the model's letterboxed content size, aspect-true).
    pub raster_width: u32,
    pub raster_height: u32,
    /// Fraction of raster pixels with subject weight > 0.5 (sanity check).
    pub subject_coverage: f32,
    pub inference_ms: u64,
    pub upload_ms: u64,
}

/// What one click-prompted selection pass produced and bound.
pub struct ProducedClickMask {
    pub raster: RasterId,
    pub raster_width: u32,
    pub raster_height: u32,
    pub coverage: f32,
    pub predicted_iou: f32,
    pub inference_ms: u64,
    pub upload_ms: u64,
}

/// What one per-photo Depth-Anything pass produced and bound.
pub struct ProducedDepthMap {
    pub depth_ref: String,
    pub raster: RasterId,
    pub raster_width: u32,
    pub raster_height: u32,
    pub cached: bool,
    pub inference_ms: u64,
    pub upload_ms: u64,
}

/// What one UperNet sky pass produced and bound.
pub struct ProducedSkyMask {
    pub sky: RasterId,
    /// Every landscape kind bound, the sky first; only the sky with the
    /// sky-only model.
    pub kinds: Vec<redlnx_render::operators::masks_semantic::SemanticMaskKind>,
    /// Raster resolution (the model's letterboxed content size, aspect-true).
    pub raster_width: u32,
    pub raster_height: u32,
    /// Fraction of raster pixels with sky weight > 0.5 (sanity check).
    pub sky_coverage: f32,
    pub inference_ms: u64,
    /// The edge placement of the planes that select something.
    pub refine_ms: u64,
    pub upload_ms: u64,
}

#[cfg(test)]
use crate::raster_store::RasterStore;
#[cfg(test)]
use redlnx_ml::{ForegroundMap, ForegroundSegmenter};

#[cfg(test)]
#[path = "mask_producer_tests.rs"]
mod tests;
