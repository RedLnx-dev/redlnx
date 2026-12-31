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
// Single-photo develop commands. Other per-photo editor views reuse them, so
// keep signatures stable.
//
// The frontend owns the authoritative adjustments and publishes snapshots to
// the RenderSession facade (`tauri_commands::render_session`), which runs the
// interactive render. This module holds the one-photo session cache (decoded
// frame, base and checkpoint slots) and the non-render commands (XMP I/O, lens
// override, export). The XMP sidecar is written next to the RAW with the same
// parser/writer the export uses.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use redlnx_app::command_support::security_block::{self, Feature};
use redlnx_common::{
    CameraProfile, DevelopSettings, FilmSimulation, RetouchPoint, TransformSettings,
    brand_compatible, camera_profile_for_film_simulation,
};
use redlnx_core::{RawLinearFrame, RawProcessor};
#[cfg(test)]
use redlnx_render::RenderContext;
use redlnx_render::operators::geometry::lens::LensProfileSource;
use redlnx_render::{LinearImage, OutputFormat, PreviewBase, RenderOptions};
use redlnx_xmp::{XmpLoadState, XmpWriter, load_xmp};
use serde::{Deserialize, Serialize};
use tauri::{Emitter, State};

use super::checkpoint_slots::{CheckpointSlots, TonescaleCheckpointSlots};
use super::derived_bases::DerivedBases;
use crate::state::AppState;

/// The develop base a freshly-opened (no-XMP) photo starts from: the
/// **Standard** baseline, matching `render::neutral_baseline_adjustments`.
/// `CanonStandard` maps through
/// `camera_profile_to_ui` to `UiSelection::Standard`. Imported XMP files keep
/// their own profile through `parse_xmp`.
pub(crate) fn fresh_develop_base() -> DevelopSettings {
    // `user_defaults`, not `default`: the user-facing cold start (mild colour NR
    // and early capture-sharpen placement), not the mathematical identity.
    DevelopSettings::user_defaults()
}

/// The develop of a photo with no edit: the fresh rendered state for a JPEG or
/// TIFF, else the cold start with the camera's own film simulation profile.
pub(crate) fn cold_start_base(
    rendered_source: bool,
    shot_film_simulation: Option<FilmSimulation>,
    camera_model: Option<&str>,
) -> DevelopSettings {
    if rendered_source {
        return redlnx_render::nonraw::fresh_rendered_adjustments();
    }
    let mut base = fresh_develop_base();
    // Prefer an exact DCP, then the native profile for the camera's simulation.
    if let Some(simulation) = shot_film_simulation {
        base.camera_profile = as_shot_camera_profile(camera_model, simulation);
    }
    base
}

pub(crate) fn is_raw(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(redlnx_core::files::is_raw_extension)
}

/// [`cold_start_base`] for a photo not decoded yet. A monochrome sensor shows
/// only in the decoded frame, so that photo opens black-and-white in Manual
/// alone.
pub fn cold_start_develop(path: &Path, exif: &redlnx_common::ExifMetadata) -> DevelopSettings {
    let raw = is_raw(path);
    let simulation = raw
        .then(|| redlnx_core::read_raf_film_simulation(path))
        .flatten();
    cold_start_base(!raw, simulation, exif.model.as_deref())
}

fn as_shot_camera_profile(model: Option<&str>, simulation: FilmSimulation) -> CameraProfile {
    redlnx_app::camera_looks::camera_matched_dcp(model, simulation)
        .and_then(|path| {
            path.file_name()
                .map(|name| CameraProfile::Custom(name.to_string_lossy().into_owned()))
        })
        .unwrap_or_else(|| camera_profile_for_film_simulation(simulation))
}

// =====================================================================
// Session cache (one-slot — single photo open at a time)
// =====================================================================

/// Cached state for the open photo. The decoded frame is kept across edits;
/// the XMP-loaded adjustments back "Reset to XMP".
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MaskProducerStatus {
    NotStarted,
    InFlight,
    Ready,
    Failed { reason: String },
}

pub struct EditSession {
    pub session_id: u64,
    /// Monotonic identity of the non-adjustment inputs behind the render
    /// checkpoints (base pixels, bound semantic rasters). Edits do not bump it,
    /// so a superseded edit's checkpoint stays reusable by hash; cache
    /// invalidations do, so an in-flight render cannot store a slot derived
    /// from the old base or rasters.
    pub(crate) checkpoint_context_revision: u64,
    pub photo_path: PathBuf,
    pub frame: std::sync::Arc<RawLinearFrame>,
    pub active_dcp_path: Option<PathBuf>,
    pub exif_orientation: Option<u16>,
    /// The photo's EXIF, kept so a live lens-profile override
    /// (`set_lens_override`) can re-resolve coeffs at the same focal/aperture
    /// without re-decoding the RAW.
    pub exif: redlnx_common::ExifMetadata,
    /// Image aspect (W/H) at open, the second input to the lens resolve.
    pub image_aspect: f64,
    pub xmp_loaded: bool,
    pub xmp_load_error: Option<String>,
    pub xmp_adjustments: DevelopSettings,
    /// The render version `xmp_adjustments` were saved under: what the master
    /// record of a first copy keeps.
    pub xmp_render_version: Option<u32>,
    /// The photo with no edit (`EditPhotoMetadata::base_adjustments`): what
    /// "Reset photo" restores.
    pub base_adjustments: DevelopSettings,
    pub(crate) initial_provisional_pending: bool,
    /// Cached pre-develop buffer (demosaic + colour matrix + downscale),
    /// keyed by `current_base_max_dim`. `None` until the first preview render.
    pub preview_base: Option<std::sync::Arc<PreviewBase>>,
    pub denoise_strength: f32,
    /// The Sensor Denoise the photo opened with, while nothing computed for it
    /// is on disk: previews render without it until the user confirms
    /// (`denoise_precompute::denoise_hold_release`) or changes it by hand.
    pub(crate) denoise_held: Option<redlnx_common::AiDenoise>,
    /// Strength-independent model outputs, shared by preview tiers and export
    /// for this photo only. A new EditSession gets a fresh cache.
    pub denoise_planes: redlnx_render::denoise_plane::DenoisePlaneMemoryCache,
    /// Number of opt-in Bayer-source decodes paid by this open photo.
    pub bayer_source_decode_count: u64,
    /// The `max_dim` the cached `preview_base` was built for; a different
    /// requested size invalidates it.
    pub current_base_max_dim: Option<u32>,
    /// Derived bases, one per interactive render tier: downscales of
    /// `preview_base`, not a second demosaic. The double resize is slightly
    /// softer than a direct one; only transient drag frames use it, the idle
    /// render uses the main base. Policy: [`super::derived_bases`].
    pub derived_bases: DerivedBases,
    /// The photo's scene label (`scene_label_for_type`), which picks the look
    /// layer of a loaded prior. Classified once, lazily when a look is active,
    /// from the rendered preview. `None` until then.
    pub scene_key: Option<String>,
    /// The photo's phase key when the loaded pack carries phase prototypes and
    /// one wins the cosine. Resolved with `scene_key` from the same embedding;
    /// used only to pick the look.
    pub phase_key: Option<String>,
    /// The scene scores the catalog keeps for the photo's job, which key the
    /// look with the photo's own ([`super::mood_look::classify_scene_label`]).
    pub job_scores: super::mood_look::JobScores,
    /// Per-tier spatial checkpoint residency. Each entry is the
    /// `render_to_checkpoint` buffer keyed by `(max_dim, upstream-param-hash)`;
    /// policy and lifetime live in [`super::checkpoint_slots`].
    pub checkpoint: CheckpointSlots,
    /// Per-tier economic sub-checkpoint residency. A clarity/texture/dehaze
    /// edit can reuse the matching tier's pre-clarity buffer and recompute only
    /// the two costly spatial operators above it.
    pub economic: CheckpointSlots,
    /// Per-tier tonescale checkpoint residency. Tone-lever drags can return to
    /// a visited tier and rerun only the exact display tail there. Its host
    /// image is authoritative; an optional device mirror is revocable cache.
    /// A base change keeps one tier of the previous base as a zoom region's
    /// reference only, never as a hit.
    pub tonescale: TonescaleCheckpointSlots,
    /// Display-tail inputs of the last settled whole-canvas frame, so a film
    /// sample reruns only that tail on its tonescale checkpoint.
    pub settled_display: Option<super::look_thumbs::SettledDisplay>,
    /// The before/after baseline snapshot of the newest baseline render and
    /// that render's edit id: an edit's refine chains the baseline's region
    /// from it.
    pub(crate) compare_baseline: Option<(u64, super::render_session::DevelopEditState)>,
    /// The film carousel's shared mini develop and the key of the edit it was
    /// developed for: the strip's further requests only apply LUTs to it.
    #[cfg(not(feature = "gpu"))]
    pub(crate) look_thumb_develop: Option<(u64, std::sync::Arc<redlnx_render::LinearImage>)>,
    /// An edit was made since the library last got this photo's develop: the
    /// stored previews are republished once, when the session is left.
    pub preview_dirty: bool,
    /// `settled_display` shows the newest edit and was not published yet: the
    /// one frame worth publishing when the session is left.
    pub preview_settled: bool,
    /// The open found a catalog develop for this photo (an lrcat import or a
    /// RedLnx save): an edit even with no XMP and no RedLnx history.
    pub catalog_develop: bool,
    pub sharpening_native:
        std::sync::Arc<redlnx_render::operators::detail::sharpening_native::NativeDetailCache>,
    /// A viewport region was developed from the base or the economic checkpoint,
    /// so the tier has no canvas checkpoints yet: the actor's next idle refine
    /// builds them silently for the pans that follow (`DevelopBackend::refine_plan`).
    pub checkpoint_warm_wanted: bool,
    /// Lensfun correction resolved once at open from EXIF and image aspect
    /// (`redlnx_engine::lens_profile::resolve_render_correction`). Unscaled
    /// coefficients; the per-edit enable and 0..100 scales live in the
    /// adjustments. Every `RenderContext` (preview and export) carries the same
    /// value. `None` when no lens matched.
    pub lens_profile: Option<redlnx_render::operators::geometry::lens::ResolvedLensCorrection>,
    /// Per-photo semantic-mask raster store: producers upload weight rasters
    /// here; preview and export resolve them through the same snapshot. Fresh
    /// per open.
    pub raster_store: std::sync::Arc<redlnx_engine::raster_store::RasterStore>,
    pub(crate) active_mask_owner: Option<uuid::Uuid>,
    pub(crate) mask_source_fingerprint: super::mask_producer::MaskSourceFingerprint,
    /// Per-photo state and once-only gate for the on-demand BiRefNet producer.
    /// Failure retains a short reason for the mask panel; reopening the photo
    /// creates a fresh `NotStarted` state and permits one new attempt.
    pub(crate) mask_producer_status: std::sync::Arc<std::sync::Mutex<MaskProducerStatus>>,
    /// Per-photo state and once-only gate for the on-demand UperNet sky
    /// producer: same lifecycle as [`EditSession::mask_producer_status`],
    /// independent gate, so Subject and Sky run in either order.
    pub(crate) sky_producer_status: std::sync::Arc<std::sync::Mutex<MaskProducerStatus>>,
    pub(crate) depth_producer_status: std::sync::Arc<std::sync::Mutex<MaskProducerStatus>>,
    /// Lens corrections of the frame the bound depth raster was measured on.
    /// Depth is estimated on the lens-corrected frame the render blurs, so
    /// other corrections call the producer again.
    pub(crate) depth_lens: std::sync::Arc<std::sync::Mutex<Option<redlnx_common::LensCorrections>>>,
    /// Resident-byte budget for this session's cached render buffers: the RAM
    /// preview part at open ([`resolve_cache_budget_bytes`]). `0` disables the cap.
    /// Render admission bounds the mandatory base/checkpoint before allocation;
    /// each committed cache seam and derived base is evicted under pressure.
    pub cache_budget_bytes: usize,
    /// Bookkeeping for the per-edit cost line, see [`EditCostTrail`].
    pub(crate) edit_cost: EditCostTrail,
    /// The frozen pre-mask source of the last Point Color request, see
    /// [`super::point_color`]. Cache only: rebuilt from a checkpoint on a miss.
    pub(crate) point_color_source: Option<super::point_color::PointColorSource>,
}

/// Per-session state behind the `edit-cost` line
/// (`redlnx_render::edit_cost`): the monotone edit id, the adjustments the next
/// edit is diffed against, and when the current id's interactive frame
/// finished its develop chain. Per session because a reopened photo restarts
/// the id at 1.
#[derive(Default)]
pub(crate) struct EditCostTrail {
    pub(crate) id: u64,
    pub(crate) previous: Option<redlnx_render::edit_cost::AdjustmentsSnapshot>,
    /// Anchor for the deferred full-res pass's `dt_ms`: stamped at the end of
    /// the interactive develop chain and read at the end of the full one, so
    /// the delta excludes both encodes.
    pub(crate) interactive_at: Option<std::time::Instant>,
}

static NEXT_EDIT_SESSION_ID: AtomicU64 = AtomicU64::new(1);

fn next_edit_session_id() -> u64 {
    NEXT_EDIT_SESSION_ID.fetch_add(1, Ordering::Relaxed)
}

/// The editor's caches live in the RAM preview part.
pub(crate) fn resolve_cache_budget_bytes() -> usize {
    use redlnx_common::resource_budget::{Part, ram};
    usize::try_from(ram(Part::Preview).capacity_bytes()).unwrap_or(usize::MAX)
}

impl EditSession {
    /// The tag the develop shows under `transform`: the edit's frame
    /// orientation when it sets one, else the file's EXIF tag.
    pub fn orientation_for(&self, transform: &TransformSettings) -> u16 {
        let presented = self
            .frame
            .orientation_baked()
            .then_some(self.exif_orientation);
        redlnx_render::operators::orientation::for_edit(
            self.exif_orientation,
            presented.flatten(),
            transform.orientation,
        )
        .unwrap_or(1)
    }

    /// Admit a requested render using the existing tiers, without changing the
    /// viewport policy when its mandatory buffers fit. Reserve the decoded frame,
    /// one base and one tonescale plane; optional checkpoints are evictable.
    /// A decoded frame alone can exceed a user-specified budget: fail explicitly
    /// rather than pretend that evicting derived tiers could make it fit.
    pub(crate) fn admitted_render_tier(&self, requested: u32) -> Result<u32, String> {
        // Pressure trims optional cache entries; it must not invalidate the
        // decoded source. New working planes pass physical admission separately.
        let cap = self.cache_budget_bytes;
        if self.cache_budget_bytes == 0 {
            return Ok(requested);
        }
        let native_long = self.frame.width.max(self.frame.height) as u128;
        let native_short = self.frame.width.min(self.frame.height) as u128;
        let frame_bytes = std::mem::size_of_val(self.frame.data()) as u128
            + self
                .frame
                .bayer_model_source()
                .map_or(0, redlnx_core::BayerModelSource::resident_bytes) as u128;
        let fits = |dim: u32| {
            let long = u128::from(dim).min(native_long);
            let short = (native_short * long).div_ceil(native_long);
            let plane = long * short * std::mem::size_of::<[f32; 3]>() as u128;
            frame_bytes + 2 * plane <= cap as u128
        };
        let tiers = [requested, 6144, 5120, 4096, 3072, 2560, 2048, 1280, 640];
        tiers
            .into_iter()
            .filter(|&tier| tier <= requested)
            .find(|&tier| fits(tier))
            .ok_or_else(|| format!(
                "session RAM budget ({cap} bytes) cannot hold decoded frame ({frame_bytes} bytes) and minimum develop buffers"
            ))
    }

    pub(crate) fn take_initial_provisional(&mut self) -> bool {
        std::mem::take(&mut self.initial_provisional_pending)
    }

    pub(crate) fn invalidate_checkpoint_context(&mut self) {
        self.checkpoint_context_revision = self.checkpoint_context_revision.wrapping_add(1);
    }

    pub fn replace_frame(&mut self, frame: RawLinearFrame, dcp_path: Option<PathBuf>) {
        if self.active_dcp_path != dcp_path {
            self.denoise_planes.clear();
        }
        self.frame = std::sync::Arc::new(frame);
        self.active_dcp_path = dcp_path;
        self.invalidate_preview_bases();
    }

    pub(crate) fn invalidate_preview_bases(&mut self) {
        self.invalidate_checkpoint_context();
        self.preview_base = None;
        self.current_base_max_dim = None;
        self.derived_bases.clear();
        self.checkpoint.clear();
        self.economic.clear();
        self.tonescale.clear();
        self.sharpening_native.clear();
        self.point_color_source = None;
        self.settled_display = None;
        self.compare_baseline = None;
        #[cfg(not(feature = "gpu"))]
        {
            self.look_thumb_develop = None;
        }
    }

    fn export_denoise_strength(&self, adjustments: &DevelopSettings) -> f32 {
        adjustments.ai_denoise.render_strength()
    }

    /// Approximate resident bytes of the cached render buffers: the RAW frame,
    /// every host pixel plane and the bases' mirrors. The checkpoints' device
    /// sides count against the device, whose room releases them
    /// (`reclaim_device_caches`). A spatial checkpoint that is its economic
    /// input (the cut wrote nothing) holds the same allocation and counts once.
    pub fn cache_bytes(&self) -> usize {
        let mut total = std::mem::size_of_val(self.frame.data());
        total += self
            .frame
            .bayer_model_source()
            .map_or(0, redlnx_core::BayerModelSource::resident_bytes);
        match &self.preview_base {
            Some(base) => {
                total += base.image.resident_bytes();
                total += self
                    .derived_bases
                    .iter()
                    .map(|(_, derived)| derived.image.resident_bytes_beside(&base.image))
                    .sum::<usize>();
            }
            None => total += self.derived_bases.bytes(),
        }
        total += self.checkpoint.bytes();
        total += self.economic.bytes();
        total -= self
            .economic
            .iter()
            .filter_map(|(max_dim, economic)| {
                self.checkpoint
                    .get(max_dim)
                    .map(|spatial| economic.checkpoint.shared_host_bytes(&spatial.checkpoint))
            })
            .sum::<usize>();
        total += self.tonescale.bytes();
        total += self.sharpening_native.resident_bytes();
        total += self.denoise_planes.bytes();
        total += self
            .raster_store
            .retouch_fills()
            .map_or(0, |fills| fills.bytes());
        total += self
            .point_color_source
            .as_ref()
            .map_or(0, super::point_color::PointColorSource::bytes);
        total
    }

    /// Enforce [`EditSession::cache_budget_bytes`]; no-op under budget. Under
    /// pressure, drop recomputable buffers cheapest-to-rebuild first (the
    /// tonescale reference a base change kept, economic, checkpoint, derived,
    /// extra tonescale tiers), largest plane first within each, until the cache
    /// fits. Frame, `preview_base` and one tonescale tier always stay. A dropped
    /// buffer is rebuilt on the next cache miss, pixel-identical.
    pub fn enforce_cache_budget(&mut self) {
        let cap = self.cache_budget_bytes;
        if self.cache_budget_bytes == 0 || self.cache_bytes() <= cap {
            return;
        }
        let before = self.cache_bytes();
        let mut evicted: Vec<&'static str> = Vec::new();
        if self.point_color_source.take().is_some() {
            evicted.push("point-color-source");
        }
        if self.cache_bytes() > cap && self.checkpoint.drop_kept() {
            evicted.push("dehaze-reference");
        }
        if self.cache_bytes() > cap && self.tonescale.drop_kept() {
            evicted.push("tonescale-reference");
        }
        if self.cache_bytes() > cap && !self.economic.is_empty() {
            while self.cache_bytes() > cap && self.economic.evict_largest() {}
            evicted.push("economic");
        }
        if self.cache_bytes() > cap && !self.checkpoint.is_empty() {
            while self.cache_bytes() > cap && self.checkpoint.evict_largest() {}
            evicted.push("checkpoint");
        }
        if self.cache_bytes() > cap && !self.derived_bases.is_empty() {
            while self.cache_bytes() > cap && self.derived_bases.evict_largest() {}
            evicted.push("derived");
        }
        if self.cache_bytes() > cap && self.sharpening_native.resident_bytes() > 0 {
            self.sharpening_native.clear();
            evicted.push("sharpening-native");
        }
        if self.cache_bytes() > cap && self.tonescale.len() > 1 {
            while self.cache_bytes() > cap && self.tonescale.len() > 1 {
                self.tonescale.evict_largest();
            }
            evicted.push("tonescale-extra");
        }
        if self.cache_bytes() > cap
            && std::sync::Arc::make_mut(&mut self.frame).drop_bayer_model_source()
        {
            evicted.push("bayer-source");
        }
        while self.cache_bytes() > cap && self.denoise_planes.evict_largest() {
            if !evicted.contains(&"denoise-plane") {
                evicted.push("denoise-plane");
            }
        }
        if let Some(fills) = self.raster_store.retouch_fills() {
            while self.cache_bytes() > cap && fills.evict_largest() {
                if !evicted.contains(&"retouch-fills") {
                    evicted.push("retouch-fills");
                }
            }
        }
        if !evicted.is_empty() {
            redlnx_common::trace_event!(
                "edit_cache",
                "cap_mb={} before_mb={} after_mb={} evicted={:?}",
                cap / (1 << 20),
                before / (1 << 20),
                self.cache_bytes() / (1 << 20),
                evicted
            );
        }
    }

    /// Drop every cut's checkpoint and every derived base above `max_dim`,
    /// recomputed on a miss like [`EditSession::enforce_cache_budget`]'s. The
    /// preview base stays whatever its tier: the tiers below derive from it.
    /// `false` when nothing was above.
    pub(crate) fn evict_tiers_above(&mut self, max_dim: u32) -> bool {
        fn evict<T>(cache: &mut super::tier_cache::TierCache<T>, max_dim: u32) -> bool {
            let above: Vec<u32> = cache
                .iter()
                .map(|(dim, _)| dim)
                .filter(|dim| *dim > max_dim)
                .collect();
            above.iter().for_each(|dim| cache.remove(*dim));
            !above.is_empty()
        }
        let reference = self.tonescale.kept().is_some_and(|(dim, _)| dim > max_dim)
            && self.tonescale.drop_kept();
        [
            evict(&mut self.checkpoint, max_dim),
            evict(&mut self.economic, max_dim),
            evict(&mut self.tonescale, max_dim),
            evict(&mut self.derived_bases, max_dim),
        ]
        .contains(&true)
            || reference
    }
}

/// Wrapper Tauri can manage: must be Send + Sync. Render generations live in
/// the RenderSession actor (`redlnx_engine::render_session`); the render polls
/// its [`CancelToken`](redlnx_engine::render_session::CancelToken).
#[derive(Default)]
pub struct ManualEditState(pub Mutex<Option<EditSession>>);

#[derive(Serialize)]
pub struct RetouchSourceSuggestion {
    x: f32,
    y: f32,
}

#[tauri::command]
pub fn resolve_transform_crop(
    width: u32,
    height: u32,
    transform: TransformSettings,
) -> redlnx_common::CropSettings {
    redlnx_render::operators::geometry::transform::constrained_crop(width, height, &transform)
}

#[derive(Serialize)]
pub struct RetouchFrame {
    to_display: [[f32; 3]; 3],
    to_canvas: [[f32; 3]; 3],
}

/// The maps between the oriented canvas retouch spots are stored on and the
/// displayed frame of `transform`. `None` while Upright waits for pixels.
#[tauri::command]
pub fn retouch_frame(
    width: u32,
    height: u32,
    transform: TransformSettings,
) -> Option<RetouchFrame> {
    redlnx_render::operators::geometry::transform::canvas_display_maps(width, height, &transform)
        .map(|(to_display, to_canvas)| RetouchFrame {
            to_display,
            to_canvas,
        })
}

#[tauri::command]
pub async fn suggest_retouch_source(
    state: State<'_, AppState>,
    center: RetouchPoint,
    radius: f32,
    transform: TransformSettings,
) -> Result<RetouchSourceSuggestion, String> {
    let (base, session_id) = {
        let guard = state
            .manual_edit
            .0
            .lock()
            .map_err(|_| "manual-edit session lock poisoned".to_string())?;
        let session = guard
            .as_ref()
            .ok_or_else(|| "no manual-edit session open".to_string())?;
        let base = session
            .preview_base
            .as_ref()
            .or(session.derived_bases.largest())
            .ok_or_else(|| "preview base is not ready".to_string())?;
        (base.clone(), session.session_id)
    };
    // A device-resident base reads back whole, so it is read outside the
    // session lock.
    let requested_base = base.clone();
    let point = tauri::async_runtime::spawn_blocking(move || {
        Ok::<_, String>(
            redlnx_render::operators::retouch::suggest_source_scaled_oriented(
                base.image
                    .read_host()
                    .map_err(|error| error.to_string())?
                    .as_ref(),
                center,
                radius,
                &transform,
                redlnx_render::operators::detail::DetailScale::from_factor(base.detail_scale),
                base.orientation_for(&transform),
            ),
        )
    })
    .await
    .map_err(|error| format!("retouch source search failed: {error}"))??;
    if !session_base_is(&state, session_id, &requested_base)? {
        return Err("photo or preview base changed during the retouch source search".into());
    }
    Ok(RetouchSourceSuggestion {
        x: point.x,
        y: point.y,
    })
}

/// Whether `base` is still the open session's base: what was read from it
/// outside the session lock answers only for that base.
fn session_base_is(
    state: &AppState,
    session_id: u64,
    base: &std::sync::Arc<PreviewBase>,
) -> Result<bool, String> {
    let guard = state
        .manual_edit
        .0
        .lock()
        .map_err(|_| "manual-edit session lock poisoned")?;
    Ok(guard.as_ref().is_some_and(|session| {
        session.session_id == session_id
            && session
                .preview_base
                .as_ref()
                .or(session.derived_bases.largest())
                .is_some_and(|current| std::sync::Arc::ptr_eq(current, base))
    }))
}

#[derive(Debug, Serialize)]
pub struct RedEyeSuggestion {
    x: f32,
    y: f32,
    radius: f32,
}

/// Red pupils of the open photo in display-normalized coordinates for
/// `transform`. YuNet eye landmarks bound the search; each candidate still has
/// to show the red signal the correction acts on.
#[tauri::command]
pub async fn detect_red_eyes(
    state: State<'_, AppState>,
    transform: TransformSettings,
) -> Result<Vec<RedEyeSuggestion>, String> {
    let started = std::time::Instant::now();
    let (lens_corrections, film_negative) = state
        .last_develop_state
        .lock()
        .map_err(|_| "develop-state lock poisoned".to_string())?
        .as_ref()
        .map(|edit| {
            (
                edit.adjustments.lens_corrections.clone(),
                edit.adjustments.film_negative,
            )
        })
        .ok_or_else(|| "preview edit state is not ready".to_string())?;
    let (base, lens_profile, photo_path) = {
        let guard = state
            .manual_edit
            .0
            .lock()
            .map_err(|_| "manual-edit session lock poisoned".to_string())?;
        let session = guard
            .as_ref()
            .ok_or_else(|| "no manual-edit session open".to_string())?;
        let base = session
            .preview_base
            .as_ref()
            .or(session.derived_bases.largest())
            .ok_or_else(|| "preview base is not ready".to_string())?;
        (
            std::sync::Arc::downgrade(base),
            session.lens_profile,
            session.photo_path.clone(),
        )
    };
    // The host input is read back and lens-corrected before the GPU token, so
    // the renders waiting for the token do not wait for it.
    let input_base = base.clone();
    let (input, scale, orientation) = tauri::async_runtime::spawn_blocking(move || {
        let base = input_base
            .upgrade()
            .ok_or_else(|| "red-eye request belongs to a closed edit session".to_string())?;
        // Retouch executes after lens correction, before orientation and
        // geometry.
        let input = super::mask_producer::prepare_subject_input(
            base.image.to_host().map_err(|error| error.to_string())?,
            &base,
            lens_profile.as_ref(),
            &lens_corrections,
            &film_negative,
        );
        Ok::<_, String>((
            input,
            redlnx_render::operators::detail::DetailScale::from_factor(base.detail_scale),
            base.orientation_for(&transform),
        ))
    })
    .await
    .map_err(|error| format!("red-eye detection task failed: {error}"))??;
    let quota = redlnx_app::governor::governor()
        .acquire(redlnx_app::governor::JobKind::InteractiveInference)
        .await;
    let (suggestions, faces, provider) = quota
        .spawn_blocking("red-eye-detection", move |_| {
            if base.strong_count() == 0 {
                return Err("red-eye request belongs to a closed edit session".to_string());
            }
            let (detector, status) =
                redlnx_app::command_support::cull_models::load_cull_face_detector();
            let detector =
                detector.ok_or_else(|| format!("face detector unavailable: {status}"))?;
            let (suggestions, faces) =
                red_eye_suggestions(&detector, &input, &transform, scale, orientation)?;
            Ok::<_, String>((
                suggestions,
                faces,
                detector.execution_provider().to_string(),
            ))
        })
        .await
        .map_err(|error| format!("red-eye detection task failed: {error}"))??;
    redlnx_common::trace_event!(
        "red_eye",
        "photo={} faces={} candidates={} provider={} total_ms={}",
        photo_path.display(),
        faces,
        suggestions.len(),
        provider,
        started.elapsed().as_millis() as u64
    );
    Ok(suggestions)
}

/// Red pupils of `input`, the frame retouch executes in, as display-normalized
/// spots for `transform`, plus the number of detected faces. The neutral
/// display rendition is resampled through the spots' own inverse geometry, so
/// the detector and the red analysis see the photo as displayed.
fn red_eye_suggestions(
    detector: &redlnx_ml::CullFaceDetector,
    input: &super::mask_producer::SubjectInput,
    transform: &TransformSettings,
    scale: redlnx_render::operators::detail::DetailScale,
    exif_orientation: Option<u16>,
) -> Result<(Vec<RedEyeSuggestion>, usize), String> {
    use redlnx_render::operators::retouch::red_eye;
    let view = image::DynamicImage::ImageRgb8(red_eye::display_view(
        input.model_rgb(),
        transform,
        scale,
        exif_orientation,
    ));
    let faces = detector
        .detect(&view)
        .map_err(|error| format!("face detection failed: {error}"))?;
    let eyes = faces
        .iter()
        .filter_map(|face| face.landmarks.map(|marks| [marks[0], marks[1]]))
        .collect::<Vec<_>>();
    let view = view.as_rgb8().expect("constructed as RGB8");
    let suggestions = red_eye::find_red_eyes(view, &eyes)
        .into_iter()
        .map(|candidate| RedEyeSuggestion {
            x: candidate.center.x,
            y: candidate.center.y,
            radius: candidate.radius,
        })
        .collect();
    Ok((suggestions, faces.len()))
}

// =====================================================================
// Serializable response payloads
// =====================================================================

/// Capture metadata the develop open returns; the UI fills the toolbar from it.
#[derive(Debug, Serialize)]
pub struct EditCaptureMetadata {
    pub lens: Option<String>,
    pub capture_time: Option<String>,
    /// Pixel dimensions after applying the EXIF orientation shown by Develop.
    pub display_width: u32,
    pub display_height: u32,
    /// The EXIF tag those dimensions apply; an edit's frame orientation turns
    /// them from it.
    pub orientation: u16,
}

fn edit_capture_metadata(
    exif: &redlnx_common::ExifMetadata,
    width: u32,
    height: u32,
) -> EditCaptureMetadata {
    let (display_width, display_height) = redlnx_render::operators::orientation::display_dimensions(
        width,
        height,
        exif.orientation.unwrap_or(1),
    );
    EditCaptureMetadata {
        lens: exif.lens.clone(),
        capture_time: exif.date_taken.clone(),
        display_width,
        display_height,
        orientation: exif.orientation.unwrap_or(1),
    }
}

#[derive(Debug, Serialize)]
pub struct EditPhotoMetadata {
    pub rendered_source: bool,
    /// The frame carries a sensor mosaic, the input AI NR reads.
    pub sensor_mosaic: bool,
    pub unsupported_incremental_wb: bool,
    pub photo_path: String,
    pub width: u32,
    pub height: u32,
    pub camera_make: Option<String>,
    pub camera_model: Option<String>,
    pub xmp_loaded: bool,
    pub xmp_load_error: Option<String>,
    /// Camera as-shot neutral (`RawLinearFrame::as_shot_neutral`) as Kelvin and
    /// tint: the slider's start position without XMP and the anchor the relative
    /// WB operator treats as identity. `0` = degenerate estimate (the UI falls
    /// back to 5500). Not written into `adjustments.temperature`, which stays the
    /// As-Shot sentinel 0 without XMP.
    pub as_shot_temperature: u32,
    pub as_shot_tint: f32,
    /// Adjustments parsed from the sidecar (or `DevelopSettings::default()`
    /// if no sidecar). The frontend mirrors this as the initial store.
    pub adjustments: DevelopSettings,
    /// The photo with no edit at all: the cold start of a photo without a
    /// sidecar (camera-matched profile, EXIF capture fields). The before/after
    /// view compares against it by default.
    pub base_adjustments: DevelopSettings,
    /// Resolved lens name at open, and where its corrections come from (the
    /// photo's own data, the lens database or both); `None` when nothing
    /// resolved. Display only: the correction lives in the session.
    pub lens_profile_name: Option<String>,
    pub lens_profile_source: Option<LensProfileSource>,
    /// The film simulation the RAF was shot in, read from the file. Not written
    /// into `adjustments`: it only tells the Calibration dropdown which
    /// camera-matched profile to offer. `None` for non-Fuji containers and RAFs
    /// whose maker notes name no simulation.
    pub shot_film_simulation: Option<FilmSimulation>,
    pub capture_metadata: EditCaptureMetadata,
    /// The render version the develop the photo opens on was saved under,
    /// beside the current one: the develop view says when they differ.
    /// `None` for no RedLnx develop, or one saved before saves recorded it.
    pub saved_render_version: Option<u32>,
    pub render_version: u32,
    /// [`EditSession::denoise_held`] is set: the frontend asks before it runs.
    pub denoise_held: bool,
}

/// One row of the Calibration panel's CameraProfile dropdown.
///
/// Order is part of the payload: `section` and `rank` place the row, and the
/// dropdown renders them as received (it re-sorts only the imported-DCP block),
/// so installed DCPs cannot move the native sections.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraProfileBaselineOption {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub profile: CameraProfile,
    pub section: String,
    /// Header for a section whose name is data, the vendor group an imported
    /// DCP declares. Empty for the fixed sections, which the UI translates.
    pub section_label: String,
    /// Position in the emitted order, 0-based over the whole list.
    pub rank: usize,
}

/// The camera's own profile for the photo; the list opens with it.
const SECTION_AS_SHOT: &str = "asShot";
const SECTION_PROFILES: &str = "profiles";
const SECTION_LOOKS: &str = "looks";
const SECTION_IMPORTED: &str = "imported";

/// A row before it is ranked: `rank` is stamped once over the assembled list,
/// so no builder has to know its own offset.
fn profile_row(
    id: impl Into<String>,
    label: impl Into<String>,
    kind: &str,
    section: &str,
    profile: CameraProfile,
) -> CameraProfileBaselineOption {
    CameraProfileBaselineOption {
        id: id.into(),
        label: label.into(),
        kind: kind.to_string(),
        profile,
        section: section.to_string(),
        section_label: String::new(),
        rank: 0,
    }
}

/// The baseline options of the Calibration dropdown as (id, label). The id is
/// the verbatim serde variant name of `CameraProfile`
/// (crates/common/src/types/profiles.rs); a plain label such as "Standard"
/// fails to deserialize.
//
// "Standard" is `CanonStandard`, the profile of the cold start
// (`DevelopSettings::user_defaults`), mapped to `UiSelection::Standard`.
// "Standard Compatible" is `AdobeStandard`, the generic Standard an imported
// develop names, mapped to `UiSelection::StandardCompatible`. "Monochrome" is
// the native `ColorlessLnx`, mapped to `CameraProfileBaseline::Monochrome`.
const CAMERA_PROFILE_BASELINES: &[(&str, &str)] = &[
    ("AdobeNeutral", "Neutral"),
    ("CanonStandard", "Standard"),
    ("AdobeStandard", "Standard Compatible"),
    ("AdobeLandscape", "Landscape"),
    ("AdobePortrait", "Portrait"),
    ("ColorlessLnx", "Monochrome"),
];

// =====================================================================
// Tauri commands
// =====================================================================

pub(crate) struct PreparedEditSource {
    exif: redlnx_common::ExifMetadata,
    shot_film_simulation: Option<FilmSimulation>,
    imported: Option<redlnx_catalog::ImportedDevelop>,
    sidecar: XmpLoadState,
    /// What happened to the sidecar since the RedLnx save: a develop changed
    /// elsewhere is a history step, not the photo.
    pub(crate) external: redlnx_catalog::SidecarChange,
    saved_render_version: Option<u32>,
}

/// Read metadata once while the independent pixel decode is running.
pub(crate) fn prepare_edit_source(
    path: &Path,
    imported: Option<redlnx_catalog::ImportedDevelop>,
) -> PreparedEditSource {
    let started = std::time::Instant::now();
    let exif = RawProcessor::new().extract_exif_metadata(path);
    let exif_us = started.elapsed().as_micros() as u64;
    let step = std::time::Instant::now();
    // The camera setting is absent from sidecars and seeds photos with no edit.
    let shot_film_simulation = redlnx_core::read_raf_film_simulation(path);
    let film_simulation_us = step.elapsed().as_micros() as u64;
    let step = std::time::Instant::now();
    let xmp_path = redlnx_core::files::get_xmp_path(path);
    let sidecar = redlnx_catalog::ImportedDevelop::load_sidecar(imported.as_ref(), &xmp_path);
    let external = redlnx_catalog::ImportedDevelop::external_edit(imported.as_ref(), &xmp_path);
    // The develop opens on the sidecar when it parsed, else on the catalog's.
    let saved_render_version = redlnx_catalog::ImportedDevelop::saved_render_version(
        imported.as_ref(),
        &sidecar,
        &xmp_path,
    );
    redlnx_common::trace_event!(
        "edit_cost",
        "photo={} exif_us={} film_simulation_us={} sidecar_us={} total_us={}",
        path.display(),
        exif_us,
        film_simulation_us,
        step.elapsed().as_micros() as u64,
        started.elapsed().as_micros() as u64
    );
    PreparedEditSource {
        exif,
        shot_film_simulation,
        imported,
        sidecar,
        external,
        saved_render_version,
    }
}

/// Assemble the develop session around an already-decoded frame: XMP sidecar,
/// lens, masks, session slot, and the metadata the UI bootstraps from. The
/// decode belongs to the caller (`render_session::open_render_session`, the
/// single develop entry point) because its frame may come from the neighbour
/// prefetch instead of rawler.
pub(crate) fn build_edit_session(
    state: &AppState,
    path: String,
    prepared: PreparedEditSource,
    frame: RawLinearFrame,
    mask_source_fingerprint: super::mask_producer::MaskSourceFingerprint,
) -> Result<(EditSession, EditPhotoMetadata), String> {
    let started = std::time::Instant::now();
    let path_buf = PathBuf::from(&path);
    let xmp_path = redlnx_core::files::get_xmp_path(&path_buf);
    let PreparedEditSource {
        exif,
        shot_film_simulation,
        imported,
        sidecar,
        external: _,
        saved_render_version,
    } = prepared;

    let rendered_source = frame.is_rendered_source();
    let sensor_mosaic = frame.cfa().is_some();
    let monochrome = frame.is_monochrome();
    let width = frame.width as u32;
    let height = frame.height as u32;
    // As-shot neutral for the slider start and the relative WB anchor, read
    // before the frame moves into the session. Does not set the temperature.
    let (as_shot_temperature, as_shot_tint, _) = frame.as_shot_neutral();

    let camera_make = exif.make.clone();
    let camera_model = exif.model.clone();
    let exif_orientation = exif.orientation;
    let capture_metadata = edit_capture_metadata(&exif, width, height);

    let image_aspect = if height > 0 {
        width as f64 / height as f64
    } else {
        1.5
    };

    // The sidecar is parsed before the lens resolve below, so a saved
    // `lens_corrections.profile_override` wins over EXIF. `base_adjustments` is
    // the no-edit cold start and the before/after reference; a parsed sidecar or
    // imported catalogue state carries its own profile.
    let mut base_adjustments = cold_start_base(
        rendered_source,
        shot_film_simulation,
        camera_model.as_deref(),
    );
    // A monochrome sensor opens as black-and-white.
    if monochrome && !rendered_source {
        base_adjustments.convert_to_grayscale = true;
    }
    let (xmp_loaded, xmp_load_error, mut adjustments) = match sidecar {
        XmpLoadState::Absent => (
            false,
            None,
            imported
                .map(|develop| develop.adjustments)
                .unwrap_or_else(|| base_adjustments.clone()),
        ),
        XmpLoadState::Parsed(adjustments) => (true, None, *adjustments),
        XmpLoadState::Invalid(error) => {
            tracing::warn!(
                path = %xmp_path.display(),
                error = %error,
                "manual-edit sidecar is invalid; using a fresh in-memory base"
            );
            (false, Some(error.to_string()), base_adjustments.clone())
        }
    };
    let unsupported_incremental_wb = rendered_source
        && (adjustments
            .incremental_temperature
            .is_some_and(|v| v != 0.0)
            || adjustments.incremental_tint.is_some_and(|v| v != 0.0));
    // Only some sidecars carry `exif:*`; fill the capture fields from EXIF
    // where missing. A sidecar value always wins.
    adjustments.fill_capture_metadata_from(&exif);
    base_adjustments.fill_capture_metadata_from(&exif);
    // `crs:` Point Colors open as editable samples; the `crs:` entries stay in
    // the sidecar untouched.
    redlnx_render::operators::colour::crs_point_color::translate_into(&mut adjustments);

    // Resolve the lens profile once per open: a saved override forces that DB
    // lens, otherwise EXIF auto-match. `None` = no lens or no calibration.
    let adjustments_us = started.elapsed().as_micros() as u64;
    let lens_at = std::time::Instant::now();
    let resolved_lens = redlnx_engine::lens_profile::resolve_for_source(
        &path_buf,
        &exif,
        image_aspect,
        adjustments.lens_corrections.profile_override.as_deref(),
    );
    let lens_profile_name = resolved_lens.as_ref().map(|(name, _)| name.clone());
    let lens_profile = resolved_lens.map(|(_, corr)| corr);
    let lens_profile_source = lens_profile.as_ref().map(|corr| corr.source());
    let lens_us = lens_at.elapsed().as_micros() as u64;

    let cache_budget_bytes = resolve_cache_budget_bytes();

    // Saved masks come back before the session's first render reads them.
    let masks_at = std::time::Instant::now();
    let raster_store = std::sync::Arc::new(redlnx_engine::raster_store::RasterStore::new());
    raster_store.set_retouch_fills(
        state
            .collateral_placement()
            .ok()
            .and_then(|placement| redlnx_app::collateral::retouch_fills(&placement, &path_buf)),
    );
    mask_source_fingerprint.validate(&path_buf)?;
    // A mask problem never keeps the photo closed: the affected selection
    // opens unavailable and applies nothing, everything else stays editable.
    let mut unavailable_reason = None;
    let geometry = if super::mask_producer::needs_mask_geometry(&adjustments) {
        match mask_source_fingerprint.fingerprint(&path_buf) {
            Ok(source) => Some(redlnx_engine::mask_geometry::geometry_key(
                &source,
                &adjustments.lens_corrections,
                &adjustments.film_negative,
                lens_profile.as_ref(),
            )),
            Err(error) => {
                unavailable_reason = Some(error);
                None
            }
        }
    } else {
        None
    };
    let restored = match state.collateral_placement().and_then(|placement| {
        redlnx_app::mask_selection::restore_master_with_geometry(
            &path_buf,
            &placement,
            &raster_store,
            &mut adjustments,
            geometry.as_deref(),
        )
    }) {
        Ok(restored) => restored,
        Err(error) => {
            tracing::warn!(
                target: "redlnx_app::manual_edit",
                photo = %path_buf.display(),
                %error,
                "saved mask data unreadable; exact selections open without their rasters"
            );
            unavailable_reason.get_or_insert(format!("saved mask data unreadable: {error}"));
            0
        }
    };
    if let Some(reason) = unavailable_reason {
        redlnx_app::mask_selection::mark_exact_masks_unavailable(
            &raster_store,
            &adjustments,
            &reason,
        );
    }
    if restored > 0 {
        tracing::info!(
            target: "redlnx_app::manual_edit",
            photo = %path_buf.display(),
            restored,
            "mask rasters restored from the photo collateral"
        );
    }
    let restored_depth = raster_store
        .kind_binding(redlnx_render::operators::masks_semantic::SemanticMaskKind::Depth)
        .is_some();
    let restored_subject = raster_store
        .kind_binding(redlnx_render::operators::masks_semantic::SemanticMaskKind::Subject)
        .is_some();
    let restored_sky = raster_store
        .kind_binding(redlnx_render::operators::masks_semantic::SemanticMaskKind::Sky)
        .is_some();
    let masks_us = masks_at.elapsed().as_micros() as u64;
    // Sensor Denoise asks before its first run on a photo: with nothing
    // computed for it on disk, the previews start without it.
    let denoise_held = (adjustments.ai_denoise.render_strength() > 0.0
        && !frame.skips_sensor_denoise()
        && !state
            .collateral_placement()
            .ok()
            .and_then(|placement| {
                redlnx_app::collateral::denoise_plane_store(&placement, &path_buf)
            })
            .is_some_and(|store| {
                super::denoise_precompute::compatible_plane(
                    store.path(),
                    adjustments.ai_denoise.model,
                )
            }))
    .then_some(adjustments.ai_denoise);

    let session = EditSession {
        session_id: next_edit_session_id(),
        checkpoint_context_revision: 0,
        photo_path: path_buf.clone(),
        frame: std::sync::Arc::new(frame),
        active_dcp_path: None,
        exif_orientation,
        exif,
        image_aspect,
        xmp_loaded,
        xmp_load_error: xmp_load_error.clone(),
        xmp_adjustments: adjustments.clone(),
        xmp_render_version: saved_render_version,
        base_adjustments: base_adjustments.clone(),
        initial_provisional_pending: true,
        // Built on the first preview render.
        preview_base: None,
        denoise_strength: 0.0,
        denoise_held,
        denoise_planes: Default::default(),
        bayer_source_decode_count: 0,
        current_base_max_dim: None,
        derived_bases: DerivedBases::default(),
        // Classified lazily on the first styled render of this photo.
        scene_key: None,
        phase_key: None,
        job_scores: Default::default(),
        checkpoint: CheckpointSlots::default(),
        economic: CheckpointSlots::default(),
        tonescale: TonescaleCheckpointSlots::default(),
        settled_display: None,
        compare_baseline: None,
        #[cfg(not(feature = "gpu"))]
        look_thumb_develop: None,
        preview_dirty: false,
        preview_settled: false,
        catalog_develop: false,
        sharpening_native: Default::default(),
        checkpoint_warm_wanted: false,
        lens_profile,
        raster_store,
        active_mask_owner: None,
        mask_source_fingerprint,
        mask_producer_status: std::sync::Arc::new(std::sync::Mutex::new(if restored_subject {
            MaskProducerStatus::Ready
        } else {
            MaskProducerStatus::NotStarted
        })),
        sky_producer_status: std::sync::Arc::new(std::sync::Mutex::new(if restored_sky {
            MaskProducerStatus::Ready
        } else {
            MaskProducerStatus::NotStarted
        })),
        depth_producer_status: std::sync::Arc::new(std::sync::Mutex::new(if restored_depth {
            MaskProducerStatus::Ready
        } else {
            MaskProducerStatus::NotStarted
        })),
        depth_lens: std::sync::Arc::new(std::sync::Mutex::new(
            restored_depth.then(|| adjustments.lens_corrections.clone()),
        )),
        cache_budget_bytes,
        edit_cost: EditCostTrail::default(),
        point_color_source: None,
    };
    redlnx_common::trace_event!(
        "edit_cost",
        "photo={} adjustments_us={} lens_us={} masks_us={} total_us={}",
        path_buf.display(),
        adjustments_us,
        lens_us,
        masks_us,
        started.elapsed().as_micros() as u64
    );
    Ok((
        session,
        EditPhotoMetadata {
            rendered_source,
            sensor_mosaic,
            unsupported_incremental_wb,
            photo_path: path,
            width,
            height,
            camera_make,
            camera_model,
            xmp_loaded,
            xmp_load_error,
            as_shot_temperature,
            as_shot_tint,
            adjustments,
            base_adjustments,
            lens_profile_name,
            lens_profile_source,
            shot_film_simulation,
            capture_metadata,
            saved_render_version,
            render_version: redlnx_common::RENDER_VERSION,
            denoise_held: denoise_held.is_some(),
        },
    ))
}

/// Encoding controls of the open photo's export, in the batch-export
/// vocabulary; absent controls mean full-size JPEG.
///
/// The export runs the batch export's full render chain, not the preview pipe,
/// with the preview's adjustment handling. The loaded look LUT and pinned pack
/// are baked through `RenderOptions::post_luts` in the preview's order (look,
/// then pack), so the file matches the preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ManualExportEncoding {
    format: OutputFormat,
    quality: u8,
    max_file_size_bytes: Option<u64>,
    max_dimension: Option<u32>,
    resolution_dpi: redlnx_render::PhysicalResolutionDpi,
    output_profile: redlnx_render::color::OutputProfile,
    embed_metadata: bool,
}

impl ManualExportEncoding {
    fn apply_to(self, options: &mut RenderOptions) {
        options.format = self.format;
        options.quality = self.quality;
        options.max_file_size_bytes = self.max_file_size_bytes;
        options.max_dimension = self.max_dimension;
        options.resolution_dpi = self.resolution_dpi;
        options.metadata = if self.embed_metadata {
            None
        } else {
            Some(redlnx_render::ExportMetadata::default())
        };
        options.output_profile = self.output_profile;
    }
}

/// The mark this export carries, through the one gate every export path uses.
fn resolve_export_watermark(
    photo_path: &Path,
    watermark_name: Option<&str>,
    encoding: ManualExportEncoding,
    metadata: &redlnx_render::ExportMetadata,
) -> Result<Option<redlnx_render::watermark::WatermarkSpec>, String> {
    use crate::tauri_commands::watermark::{WatermarkContext, WatermarkRequest};

    let selected = crate::tauri_commands::watermark_library::selected(watermark_name)?;
    let request = WatermarkRequest::inherited(true, encoding.format, selected.as_ref());
    if !request.wants_mark() {
        return Ok(None);
    }
    crate::tauri_commands::watermark::gate_run(&request, "watermark")?;
    let exif = metadata.exif.clone().unwrap_or_default();
    let date = crate::tauri_commands::watermark::capture_date(exif.date_taken.as_deref());
    let ctx = WatermarkContext {
        exif: &exif,
        source_stem: photo_path
            .file_stem()
            .and_then(|name| name.to_str())
            .unwrap_or(""),
        date: &date,
    };
    crate::tauri_commands::watermark::resolve_request(&request, &ctx)
}

fn resolve_manual_export_encoding(
    format: Option<&str>,
    quality: Option<u8>,
    max_file_size_kb: Option<u32>,
    max_dimension: Option<u32>,
    resolution_dpi: Option<redlnx_render::PhysicalResolutionDpi>,
    output_profile: Option<&str>,
    embed_metadata: Option<bool>,
) -> Result<ManualExportEncoding, String> {
    let format_token = format.unwrap_or("jpg");
    let format = OutputFormat::from_extension(format_token)
        .ok_or_else(|| format!("unsupported output format: '{format_token}'"))?;
    Ok(ManualExportEncoding {
        format,
        quality: quality.unwrap_or(92),
        max_file_size_bytes: redlnx_render::max_file_size_bytes(max_file_size_kb),
        max_dimension: max_dimension.filter(|dimension| *dimension > 0),
        resolution_dpi: resolution_dpi.unwrap_or_default(),
        output_profile: output_profile
            .and_then(redlnx_render::color::OutputProfile::from_token)
            .unwrap_or_default(),
        embed_metadata: embed_metadata.unwrap_or(true),
    })
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn export_current_jpg(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    out_path: String,
    adjustments: DevelopSettings,
    lr_seam_v1: Option<bool>,
    quality: Option<u8>,
    max_file_size_kb: Option<u32>,
    max_dimension: Option<u32>,
    resolution_dpi: Option<redlnx_render::PhysicalResolutionDpi>,
    format: Option<String>,
    embed_metadata: Option<bool>,
    output_profile: Option<String>,
    photo_path: Option<String>,
    watermark_name: Option<String>,
    plugins: Option<Vec<redlnx_common::plugins::PluginSelection>>,
) -> Result<String, String> {
    let plugins = plugins.unwrap_or_default();
    redlnx_app::plugins::reset_cancel();
    let cancel = crate::tauri_commands::raster_export::SINGLE_EXPORT_CANCEL.clone();
    cancel.store(false, std::sync::atomic::Ordering::SeqCst);
    if out_path.trim().is_empty() {
        return Err("no output path provided".to_string());
    }
    crate::tauri_commands::export_perf::apply_gpu_arm();
    let encoding = resolve_manual_export_encoding(
        format.as_deref(),
        quality,
        max_file_size_kb,
        max_dimension,
        resolution_dpi,
        output_profile.as_deref(),
        embed_metadata,
    )?;

    redlnx_app::plugins::export::gate(&plugins, encoding.format)?;
    let _plugin_run = redlnx_app::plugins::begin_export(!plugins.is_empty());

    let requested_path = photo_path
        .as_deref()
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(PathBuf::from);
    let session_export = {
        let guard = state
            .manual_edit
            .0
            .lock()
            .map_err(|_| "manual-edit session lock poisoned")?;
        guard
            .as_ref()
            .filter(|session| {
                requested_path
                    .as_ref()
                    .is_none_or(|path| session.photo_path == *path)
            })
            .map(|session| {
                (
                    session.photo_path.clone(),
                    session.frame.is_rendered_source(),
                    session.scene_key.clone(),
                    session.phase_key.clone(),
                    session.lens_profile,
                    super::mask_producer::export_raster_store(&session.raster_store),
                    session.active_mask_owner,
                    session.mask_source_fingerprint.clone(),
                    session.export_denoise_strength(&adjustments),
                    session.denoise_planes.clone(),
                )
            })
    };
    let use_session_looks = session_export.is_some();
    let (
        photo_path,
        rendered_source,
        cached_scene,
        cached_phase,
        lens_profile,
        mask_rasters,
        mask_owner,
        mask_fingerprint_cache,
        denoise_strength,
        denoise_planes,
    ) = if let Some(snapshot) = session_export {
        snapshot
    } else {
        let photo_path =
            requested_path.ok_or_else(|| "no photo loaded — open a photo first".to_string())?;
        let exif = RawProcessor::new().extract_exif_metadata(&photo_path);
        let lens_profile = redlnx_engine::lens_profile::resolve_for_source(
            &photo_path,
            &exif,
            3.0 / 2.0,
            adjustments.lens_corrections.profile_override.as_deref(),
        )
        .map(|(_, correction)| correction);
        let raster_store = redlnx_engine::raster_store::RasterStore::new();
        let source_cache = super::mask_producer::MaskSourceIdentity::for_decoded(&photo_path)?;
        let rendered = photo_path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(redlnx_render::nonraw::is_nonraw_render_extension);
        (
            photo_path,
            rendered,
            None,
            None,
            lens_profile,
            std::sync::Arc::new(raster_store),
            None,
            source_cache,
            0.0,
            Default::default(),
        )
    };
    // A photo exported without its open session copies its kept fills too.
    if mask_rasters.retouch_fills().is_none() {
        let placement = state.collateral_placement().ok();
        mask_rasters.set_retouch_fills(
            placement.and_then(|placement| {
                redlnx_app::collateral::retouch_fills(&placement, &photo_path)
            }),
        );
    }
    let look = use_session_looks
        .then(|| crate::tauri_commands::mood_look::snapshot(&state))
        .flatten();
    let active_pack = crate::tauri_commands::look_packs::snapshot_for_photo(
        &state,
        &adjustments,
        use_session_looks,
    );
    let out = PathBuf::from(out_path.trim());
    let denoise_plane_store = (denoise_strength > 0.0)
        .then(|| state.collateral_placement().ok())
        .flatten()
        .and_then(|placement| redlnx_app::collateral::denoise_plane_store(&placement, &photo_path))
        .map(|store| store.with_memory_cache(denoise_planes));
    let nr_plan = state.nr_plan();
    let mask_placement = state.collateral_placement().ok();
    let claim_cancel = cancel.clone();
    let photo_key = photo_path.to_string_lossy().into_owned();
    let stored_iptc =
        super::raster_export::stored_iptc_for_paths(std::slice::from_ref(&photo_key)).await?;

    let (written, bytes) = tauri::async_runtime::spawn_blocking(move || {
        redlnx_render::export_cancel::scope(cancel, move || {
            // Same seam translation as `render_develop_frame`, so the file
            // matches the screen. Off = adjustments untouched.
            let mut adjustments = if lr_seam_v1.unwrap_or(false) {
                redlnx_engine::lr_seam::translate_for_render(
                    &adjustments,
                    redlnx_engine::lr_seam::SeamVersion::V1Calibrated,
                )
                .0
            } else {
                adjustments
            };
            if rendered_source {
                adjustments =
                    redlnx_render::nonraw::bind_source_adjustments(&adjustments, true).into_owned();
            }
            let scene_for_look = cached_scene.unwrap_or_default();
            let phase_for_look = cached_phase;

            // Preview order: the extracted look for the session scene, then the
            // pinned pack at full weight.
            let mut post_luts = Vec::new();
            let (camera_look, dcp_path) =
                redlnx_app::camera_looks::prepare_render_sources(&mut adjustments);
            // Log which tables were baked in: no signed provenance chain carries
            // them yet.
            tracing::info!(
                target: "redlnx_app::export",
                photo = %photo_path.display(),
                tables = %crate::tauri_commands::colour_tables::summary_line(
                    &crate::tauri_commands::colour_tables::describe_colour_tables(
                        &adjustments,
                        camera_look.as_ref(),
                        look.as_ref(),
                        Some(&(scene_for_look.clone(), phase_for_look.clone())),
                        active_pack.as_ref(),
                    ),
                ),
                "export colour tables"
            );
            post_luts.extend(camera_look);
            if let Some(look) = &look {
                post_luts
                    .extend(look.post_lut_for_scene(phase_for_look.as_deref(), &scene_for_look));
            }
            if let Some(pack) = active_pack {
                post_luts.push(pack.post_lut());
            }

            let own_metadata = super::raster_export::photo_metadata(
                &photo_path,
                RawProcessor::new().extract_exif_metadata(&photo_path),
                stored_iptc.get(&photo_key),
            );
            let watermark = resolve_export_watermark(
                &photo_path,
                watermark_name.as_deref(),
                encoding,
                &own_metadata,
            )?;
            let mut options = RenderOptions {
                format: OutputFormat::Jpeg,
                quality: 92,
                max_file_size_bytes: None,
                max_dimension: None,
                resolution_dpi: redlnx_render::PhysicalResolutionDpi::default(),
                denoise: false,
                // Same resolved lens profile as the preview.
                lens_profile,
                dcp_path,
                metadata: None,
                output_profile: redlnx_render::color::OutputProfile::Srgb,
                post_luts,
                mask_rasters: Some(redlnx_render::MaskRasterHandle(std::sync::Arc::new(
                    mask_rasters.snapshot(),
                ))),
                watermark,
                denoise_plane: denoise_plane_store.clone(),
                nr_plan: Some(nr_plan),
            };
            encoding.apply_to(&mut options);
            if options.metadata.is_none() {
                options.metadata = Some(own_metadata);
            }
            // The photo's one reservation, as a batch photo takes it.
            let memory = redlnx_app::export_budget::estimate_export_memory(
                &photo_path,
                &adjustments.transform,
                &[options.max_dimension],
            )
            .unwrap_or_default();
            let Some(claim) = crate::tauri_commands::export_perf::claim_slot(memory, || {
                claim_cancel.load(std::sync::atomic::Ordering::SeqCst)
                    || redlnx_app::plugins::cancelled()
            }) else {
                return Err(redlnx_render::export_cancel::CANCELLED.to_string());
            };
            let mut mask_quota = None;
            let bytes = claim.run(|| {
                Ok::<_, String>(if !super::recipe_master::uses_raster_masks(&adjustments) {
                    if plugins.is_empty() {
                        redlnx_render::render_adjustments_to_file_with_denoise(
                            &photo_path,
                            &adjustments,
                            &out,
                            &options,
                            denoise_strength,
                        )
                        .map_err(|error| format!("export render failed: {error}"))?
                    } else {
                        redlnx_app::plugins::export::render(
                            &photo_path,
                            &adjustments,
                            &out,
                            &options,
                            Some(denoise_strength),
                            &plugins,
                            &|progress| {
                                let _ = app.emit("plugin-job-progress", progress);
                            },
                        )?
                    }
                } else {
                    let mask_placement = mask_placement
                        .as_ref()
                        .ok_or("mask collateral placement unavailable for export")?;
                    let mut resolve_masks =
                        |frame: &redlnx_core::RawLinearFrame,
                         ctx: &redlnx_render::RenderContext,
                         adjustments: &mut DevelopSettings,
                         strength: f32| {
                            super::mask_producer::resolve_export_masks(
                                super::mask_producer::ExportMaskSource {
                                    photo: &photo_path,
                                    placement: mask_placement,
                                    store: &mask_rasters,
                                    restore_collateral: !use_session_looks,
                                    owner: mask_owner,
                                    fingerprint_cache: Some(&mask_fingerprint_cache),
                                },
                                frame,
                                ctx,
                                adjustments,
                                strength,
                                &mut mask_quota,
                                redlnx_app::plugins::cancelled,
                            )
                            .map_err(redlnx_render::RenderError::Pipeline)
                        };
                    if plugins.is_empty() {
                        redlnx_render::render_adjustments_to_file_with_mask_resolver(
                            &photo_path,
                            &adjustments,
                            &out,
                            &options,
                            Some(denoise_strength),
                            &mut resolve_masks,
                        )
                        .map_err(|error| format!("export render failed: {error}"))?
                    } else {
                        let prepared = redlnx_render::prepare_render_with_mask_resolver(
                            &photo_path,
                            &adjustments,
                            &options,
                            Some(denoise_strength),
                            &mut resolve_masks,
                        )
                        .map_err(|error| error.to_string())?;
                        redlnx_app::plugins::export::encode(
                            &prepared.image,
                            &out,
                            &prepared.options,
                            &plugins,
                            &|progress| {
                                let _ = app.emit("plugin-job-progress", progress);
                            },
                        )?
                    }
                })
            })?;
            Ok::<_, String>((out, bytes))
        })
    })
    .await
    .map_err(|e| format!("export task panicked: {e}"))??;

    tracing::info!(
        target: "redlnx_app::export",
        out = %written.display(),
        out_bytes = bytes,
        "export_current_jpg done"
    );
    Ok(written.display().to_string())
}

/// A 5×5 patch of the lens-corrected frame, read from the cached pre-develop
/// linear Rec.2020 base through the lens rows' own remaps.
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WbSourcePatch {
    pub center: [u32; 2],
    pub base_size: [u32; 2],
    pub linear_rgb: [f32; 3],
}

fn wb_source_point(
    x: f32,
    y: f32,
    base: &PreviewBase,
    transform: &TransformSettings,
) -> Result<(i64, i64), String> {
    if !x.is_finite() || !y.is_finite() || !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
        return Err("sample outside the displayed image".into());
    }
    // Solved Upright lives in the sliders and inverts exactly; an unsolved one
    // is solved by the render on its own frame, and re-solving it here could
    // pick another transform than the one on screen.
    if redlnx_render::operators::geometry::transform::upright_needs_pixels(transform) {
        return Err("sampling waits for Upright to be applied".into());
    }
    let image = &base.image;
    let (sx, sy) = redlnx_render::operators::geometry::transform::display_to_pre_geometry_normalized_oriented_unclamped(
        x, y, image.width, image.height, transform, base.orientation_for(transform),
    ).ok_or("the photo's geometry cannot be inverted")?;
    if !sx.is_finite()
        || !sy.is_finite()
        || !(0.0..=1.0).contains(&sx)
        || !(0.0..=1.0).contains(&sy)
    {
        return Err("sample falls outside the source image".into());
    }
    Ok((
        (f64::from(sx) * f64::from(image.width.saturating_sub(1))).round() as i64,
        (f64::from(sy) * f64::from(image.height.saturating_sub(1))).round() as i64,
    ))
}

fn wb_source_patch(
    x: f32,
    y: f32,
    base: &PreviewBase,
    adjustments: &DevelopSettings,
) -> Result<WbSourcePatch, String> {
    let image = base.image.read_host().map_err(|error| error.to_string())?;
    if image.width < 5 || image.height < 5 {
        return Err("preview base is too small for a complete 5×5 sample".into());
    }
    // `center` is in the lens-corrected frame the geometry inverse lands in;
    // the patch is read from the base through the same lens remaps.
    let (cx, cy) = wb_source_point(x, y, base, &adjustments.transform)?;
    let (w, h) = (i64::from(image.width), i64::from(image.height));
    if cx < 2 || cy < 2 || cx >= w - 2 || cy >= h - 2 {
        return Err("move inside the image for a complete 5×5 sample".into());
    }
    let linear_rgb = redlnx_render::operators::geometry::lens::source_patch_mean(
        &image,
        base.resolved_lens_profile(adjustments).as_ref(),
        &adjustments.lens_corrections,
        cx,
        cy,
        2,
    )
    .ok_or("sample falls outside the lens-corrected source image")?;
    Ok(WbSourcePatch {
        center: [cx as u32, cy as u32],
        base_size: [image.width, image.height],
        linear_rgb,
    })
}

/// The colour of the patch `source` names where the film negative inversion
/// receives it: `source`'s own leaves out the lens rows' radial gains.
pub(super) fn inversion_patch(
    source: &WbSourcePatch,
    base: &PreviewBase,
    adjustments: &DevelopSettings,
) -> Result<[f32; 3], String> {
    let image = redlnx_engine::manual_white_balance::inversion_input(
        base,
        adjustments,
        redlnx_core::previews::MAX_VIEWER_MAX_DIM,
    )?;
    // `image` may be smaller than the base `center` is counted on.
    let at = |axis: usize, side: u32| {
        let scale = f64::from(side - 1) / f64::from(source.base_size[axis] - 1);
        (f64::from(source.center[axis]) * scale).round() as i64
    };
    redlnx_render::operators::geometry::lens::source_patch_mean(
        &image,
        None,
        &redlnx_common::LensCorrections::default(),
        at(0, image.width),
        at(1, image.height),
        2,
    )
    .ok_or_else(|| "move inside the image for a complete 5×5 sample".into())
}

/// A loupe pick on the open photo: the point as fractions of the displayed
/// frame, and the native frame it was made on, none on the raster path.
pub(super) struct LoupePick {
    pub x: f64,
    pub y: f64,
    pub photo_path: String,
    pub frame_generation: Option<String>,
    pub frame_coherence_id: Option<String>,
}

/// What `read` finds on the pre-develop patch under `pick`, off the main
/// thread. The pick is refused when the frame it was made on, or the base the
/// patch comes from, changed before the answer.
pub(super) async fn read_picked_patch<T: Send + 'static>(
    state: &AppState,
    pick: LoupePick,
    adjustments: DevelopSettings,
    read: impl FnOnce(&WbSourcePatch, &PreviewBase, &DevelopSettings) -> Result<T, String>
    + Send
    + 'static,
) -> Result<T, String> {
    let LoupePick {
        x,
        y,
        photo_path,
        frame_generation,
        frame_coherence_id,
    } = pick;
    let native_key = match (frame_generation, frame_coherence_id) {
        (None, None) => None,
        (Some(generation), Some(coherence)) => Some((
            generation
                .parse::<u64>()
                .map_err(|_| "invalid native frame generation")?,
            coherence
                .parse::<u64>()
                .map_err(|_| "invalid native frame coherence")?,
        )),
        _ => return Err("incomplete native preview frame identity".into()),
    };
    let native_matches = || -> bool {
        #[cfg(feature = "gpu")]
        {
            state.native_preview.wb_frame_matches(
                &photo_path,
                x,
                y,
                native_key.unwrap().0,
                native_key.unwrap().1,
            )
        }
        #[cfg(not(feature = "gpu"))]
        {
            false
        }
    };
    if native_key.is_some() && !native_matches() {
        return Err("the preview frame changed before the pick".into());
    }
    let (base, session_id) = {
        let guard = state
            .manual_edit
            .0
            .lock()
            .map_err(|_| "manual-edit session lock poisoned")?;
        let session = guard.as_ref().ok_or("no photo loaded")?;
        if session.photo_path != Path::new(&photo_path) {
            return Err("the pick no longer matches the open photo".into());
        }
        let base = session
            .preview_base
            .as_ref()
            .or(session.derived_bases.largest())
            .ok_or("preview not ready")?;
        (base.clone(), session.session_id)
    };
    // A device-resident base reads back whole, so it is read outside the
    // session lock.
    let requested_base = base.clone();
    let found = tauri::async_runtime::spawn_blocking(move || {
        let source = wb_source_patch(x as f32, y as f32, &base, &adjustments)?;
        read(&source, &base, &adjustments)
    })
    .await
    .map_err(|error| format!("pick failed: {error}"))??;
    if !session_base_is(state, session_id, &requested_base)? {
        return Err("the preview base changed during the pick".into());
    }
    if native_key.is_some() && !native_matches() {
        return Err("the preview frame changed during the pick".into());
    }
    Ok(found)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WbSamplePick {
    pub solution: redlnx_engine::manual_white_balance::WbSolution,
    pub source: WbSourcePatch,
}

/// Sample exactly the pre-develop base advertised by the loupe, as the
/// positive of a film negative. The UI sends display fractions; this uses the
/// render geometry inverse before EXIF and refuses non-invertible/unsupported
/// warps instead of picking another patch.
// Tauri binds the existing flat JS request by named fields; grouping parameters
// would change the command's wire contract, so keep this exception local.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn pick_wb_sample(
    state: State<'_, AppState>,
    x: f64,
    y: f64,
    photo_path: String,
    adjustments: DevelopSettings,
    lr_seam_v1: bool,
    frame_generation: Option<String>,
    frame_coherence_id: Option<String>,
) -> Result<WbSamplePick, String> {
    let pick = LoupePick {
        x,
        y,
        photo_path,
        frame_generation,
        frame_coherence_id,
    };
    read_picked_patch(
        &state,
        pick,
        adjustments,
        move |source, base, adjustments| {
            use redlnx_engine::manual_white_balance::fit_with_white;
            use redlnx_render::operators::basic::film_negative;
            let negative = &adjustments.film_negative;
            let sample = if film_negative::is_identity(negative) {
                source.linear_rgb
            } else {
                film_negative::positive(inversion_patch(source, base, adjustments)?, negative)
            };
            if sample.iter().all(|channel| *channel <= 0.0) {
                return Err("white balance sample is too dark".into());
            }
            if sample.iter().any(|channel| *channel <= 0.0) {
                return Err("white balance sample has an unusable linear channel".into());
            }
            let solution = fit_with_white(
                sample,
                base.as_shot_cct,
                base.as_shot_tint,
                base.capture_white,
                adjustments,
                redlnx_engine::lr_seam::SeamVersion::from_v1_toggle(lr_seam_v1),
            )
            .ok_or("sample cannot be neutralized within the white balance range")?;
            Ok(WbSamplePick {
                solution,
                source: *source,
            })
        },
    )
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoWbResult {
    pub solution: Option<redlnx_engine::manual_white_balance::WbSolution>,
    pub confidence: f32,
    pub status: AutoWbStatus,
    /// The develop's record with the solution's white on it, for the editor to
    /// put on the photo with the solution.
    pub record: Option<redlnx_common::DevelopRecord>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AutoWbStatus {
    Strong,
    Fallback,
    AlreadyBalanced,
    Unusable,
}

#[allow(clippy::too_many_arguments)]
fn resolve_auto_wb(
    analysis: redlnx_render::operators::basic::auto_white_balance::Analysis,
    mode: redlnx_render::operators::basic::auto_white_balance::Method,
    as_shot: (f32, f32),
    capture_white: Option<redlnx_core::CaptureWhite>,
    adjustments: &DevelopSettings,
    seam: redlnx_engine::lr_seam::SeamVersion,
    scene: Option<&str>,
    daylight_exif: bool,
) -> AutoWbResult {
    use redlnx_engine::manual_white_balance::{
        WbSolution, fit_weak_hint_with_white, fit_with_white, valid_as_shot,
    };
    use redlnx_render::operators::basic::auto_white_balance::Method;

    let anchor_valid = valid_as_shot(as_shot.0, as_shot.1);
    let strong = analysis.estimate.and_then(|estimate| {
        if matches!(mode, Method::Pro) && !anchor_valid {
            return None;
        }
        fit_with_white(
            estimate.sample_rgb,
            as_shot.0,
            as_shot.1,
            capture_white,
            adjustments,
            seam,
        )
        .map(|solution| (solution, estimate.confidence))
    });
    // Scene is only an optional safeguard for colour-dominant content, never
    // an illuminant measurement. It is cached only when another consumer has
    // already classified this photo; no model runs to service a WB click.
    let protect_colour = matches!(scene, Some("Forest" | "Landscape"))
        || (matches!(scene, Some("Concert" | "Night")) && !daylight_exif);
    let weak = if strong.is_none() && matches!(mode, Method::Pro) {
        analysis.fallback.and_then(|estimate| {
            fit_weak_hint_with_white(
                estimate.sample_rgb,
                as_shot.0,
                as_shot.1,
                capture_white,
                adjustments,
                seam,
                protect_colour,
            )
            .map(|solution| (solution, estimate.confidence))
        })
    } else {
        None
    };
    let source = if strong.is_some() {
        "strong"
    } else if weak.is_some() {
        "weak"
    } else {
        "anchor"
    };
    let (solution, confidence, status) = if let Some((solution, confidence)) = strong {
        (Some(solution), confidence, AutoWbStatus::Strong)
    } else if let Some((solution, confidence)) = weak {
        (Some(solution), confidence, AutoWbStatus::Fallback)
    } else if matches!(mode, Method::Pro) && valid_as_shot(as_shot.0, as_shot.1) {
        // The as-shot sentinel is a real photographic baseline, including when
        // no tile survives or a purported neutral fails the reachable fit.
        (
            Some(WbSolution {
                temperature: 0,
                tint: 0,
                neutral_residual: 0.0,
            }),
            0.0,
            AutoWbStatus::Fallback,
        )
    } else {
        (None, 0.0, AutoWbStatus::Unusable)
    };
    let (solution, status) = match solution {
        Some(solution)
            if solution.temperature == adjustments.temperature
                && solution.tint == adjustments.tint =>
        {
            (None, AutoWbStatus::AlreadyBalanced)
        }
        other => (other, status),
    };
    tracing::info!(
        backend = analysis.backend,
        method = ?mode,
        source,
        status = ?status,
        strong_tiles = analysis.estimate.map(|e| e.supporting_tiles),
        weak_tiles = analysis.fallback.map(|e| e.supporting_tiles),
        strong_fit_rejected = analysis.estimate.is_some() && source != "strong",
        weak_fit_rejected = analysis.fallback.is_some() && source == "anchor",
        confidence,
        "Auto WB decision (confidence is heuristic)"
    );
    let white_record = redlnx_engine::auto_develop::white_record;
    AutoWbResult {
        record: solution.map(|w| white_record(adjustments, (w.temperature, w.tint), seam)),
        solution,
        confidence,
        status,
    }
}

#[tauri::command]
pub async fn auto_white_balance(
    state: State<'_, AppState>,
    photo_path: String,
    adjustments: DevelopSettings,
    lr_seam_v1: bool,
    mode: redlnx_render::operators::basic::auto_white_balance::Method,
) -> Result<AutoWbResult, String> {
    let (base, session_id, revision, scene, daylight_exif) = {
        let guard = state
            .manual_edit
            .0
            .lock()
            .map_err(|_| "manual-edit session lock poisoned")?;
        let session = guard.as_ref().ok_or("no photo loaded")?;
        if session.photo_path != Path::new(&photo_path) {
            return Err("photo changed".into());
        }
        let base = session
            .preview_base
            .as_ref()
            .or(session.derived_bases.largest())
            .ok_or("preview not ready")?;
        (
            base.clone(),
            session.session_id,
            session.checkpoint_context_revision,
            session.scene_key.clone(),
            redlnx_engine::pipeline::white_balance::is_outdoor_daylight(&session.exif),
        )
    };
    let requested_base = base.clone();
    let result = redlnx_app::governor::governor()
        .acquire(redlnx_app::governor::JobKind::AutoWhiteBalance)
        .await
        .spawn_blocking("auto white balance", move |quota| {
            let analysis = redlnx_render::operators::basic::auto_white_balance::analyze(
                redlnx_engine::manual_white_balance::metered_input(&base, &adjustments)?.as_ref(),
                quota.decode_workers,
                mode,
            )?;
            Ok::<_, String>(resolve_auto_wb(
                analysis,
                mode,
                (base.as_shot_cct, base.as_shot_tint),
                base.capture_white,
                &adjustments,
                redlnx_engine::lr_seam::SeamVersion::from_v1_toggle(lr_seam_v1),
                scene.as_deref(),
                daylight_exif,
            ))
        })
        .await
        .map_err(|e| format!("white balance analysis failed: {e}"))??;
    if !base_still_current(&state, session_id, revision, &requested_base)? {
        return Err("photo or processing context changed during white balance analysis".into());
    }
    Ok(result)
}

/// Whether the open session still holds `base` for the same photo and
/// processing context as when an analysis took it.
pub(super) fn base_still_current(
    state: &AppState,
    session_id: u64,
    revision: u64,
    base: &std::sync::Arc<PreviewBase>,
) -> Result<bool, String> {
    let guard = state
        .manual_edit
        .0
        .lock()
        .map_err(|_| "manual-edit session lock poisoned")?;
    Ok(guard.as_ref().is_some_and(|s| {
        s.session_id == session_id
            && s.checkpoint_context_revision == revision
            && s.preview_base
                .as_ref()
                .or(s.derived_bases.largest())
                .is_some_and(|current| std::sync::Arc::ptr_eq(current, base))
    }))
}

/// The Auto's develop of the open photo, with the stamp its history step
/// keeps once the editor puts it on the photo.
#[derive(Debug, Serialize)]
pub struct AutoDevelopOutcome {
    pub adjustments: DevelopSettings,
    pub stamp: redlnx_common::AutoStamp,
}

/// Optional style overlay layered on top of Develop Auto.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum AutoOverlay {
    /// Trained Personal Base (`photographer_edit` + learned corrections).
    Personal,
    /// Onboarding "Your look" baseline (light/look on levers owned by Auto).
    Taste,
    /// Onboarding "Your look" baseline, plus WB warmth bias on top of the
    /// neutral white point the wand just solved.
    TasteWithWhite,
}

/// The Develop's Auto (`redlnx_engine::auto_develop`) on the open photo's base:
/// `adjustments` with its exposure and tone levers decided again, and its
/// white unless `white` is false; the rest of the edit as it was. Plain Auto
/// (`overlay` is `None`) stays pure neutral normalization. With `Taste` or
/// `TasteWithWhite` (Smart before any Alter Ego pack is trained), the
/// onboarding preferences shape look, tone bias and optional white warmth on
/// levers not moved by hand. With `Personal`, `adjustments` is the Personal
/// Base's plan of the Auto's Smart option: the style's edit and learned
/// correction land on top of the tone the Auto decided
/// (`redlnx_engine::learned_correction::over_auto`).
#[tauri::command]
pub async fn auto_develop(
    state: State<'_, AppState>,
    photo_path: String,
    adjustments: DevelopSettings,
    lr_seam_v1: bool,
    white: Option<bool>,
    overlay: Option<AutoOverlay>,
) -> Result<AutoDevelopOutcome, String> {
    let (base, session_id, revision, fresh, exif) = {
        let guard = state
            .manual_edit
            .0
            .lock()
            .map_err(|_| "manual-edit session lock poisoned")?;
        let session = guard.as_ref().ok_or("no photo loaded")?;
        if session.photo_path != Path::new(&photo_path) {
            return Err("photo changed".into());
        }
        let base = session
            .preview_base
            .as_ref()
            .or(session.derived_bases.largest())
            .ok_or("preview not ready")?;
        (
            base.clone(),
            session.session_id,
            session.checkpoint_context_revision,
            session.base_adjustments.clone(),
            session.exif.clone(),
        )
    };
    let requested_base = base.clone();
    let facts = super::mood_jobs::known_facts(&photo_path);
    let seam = redlnx_engine::lr_seam::SeamVersion::from_v1_toggle(lr_seam_v1);
    let taste = match overlay {
        Some(AutoOverlay::Taste | AutoOverlay::TasteWithWhite) => redlnx_app::user_profile::load()
            .ok()
            .filter(|profile| profile.wizard_completed)
            .map(|profile| {
                redlnx_app::user_profile::editing_preferences_to_auto_taste(
                    &profile.editing_preferences,
                )
            })
            .unwrap_or_default(),
        None | Some(AutoOverlay::Personal) => redlnx_engine::auto_develop::AutoTaste::default(),
    };
    let white_mode = if white.unwrap_or(true) {
        redlnx_engine::auto_develop::AutoWhite::Compute
    } else if overlay == Some(AutoOverlay::TasteWithWhite) {
        redlnx_engine::auto_develop::AutoWhite::BiasOnly
    } else {
        redlnx_engine::auto_develop::AutoWhite::Keep
    };
    let auto_options = redlnx_engine::auto_develop::AutoOptions {
        white: white_mode,
        taste,
    };
    let auto = redlnx_app::governor::governor()
        .acquire(redlnx_app::governor::JobKind::InteractiveInference)
        .await
        .spawn_blocking("auto develop", move |_| {
            redlnx_engine::auto_develop::auto_develop_under_mood(
                &base,
                &adjustments,
                &fresh,
                &exif,
                seam,
                facts.as_ref(),
                auto_options,
            )
        })
        .await
        .map_err(|e| format!("auto develop failed: {e}"))??;
    if !base_still_current(&state, session_id, revision, &requested_base)? {
        return Err("photo or processing context changed during auto develop".into());
    }
    let mut adjustments = auto.adjustments;
    if overlay == Some(AutoOverlay::Personal)
        && let Some(style) =
            redlnx_app::profiling_core::pack::personal::load(&state.style_library_path)?
    {
        let learned = redlnx_app::profiling_core::pack::learned::in_force(
            &state.style_library,
            &state.style_library_path,
            &style,
        )?;
        redlnx_engine::learned_correction::over_auto(
            &mut adjustments,
            style.photographer_edit.as_ref(),
            &learned,
        );
    }
    Ok(AutoDevelopOutcome {
        adjustments,
        stamp: redlnx_common::AutoStamp {
            version: redlnx_engine::auto_develop::VERSION,
        },
    })
}

/// The Auto as the editor put it on the open photo, into the photo's history:
/// an Auto dropped before it reached the photo leaves no step. A copy's
/// develop is not the master's history, so an Auto on a copy is not recorded.
#[tauri::command]
pub async fn record_auto_develop(
    state: State<'_, AppState>,
    photo_path: String,
    adjustments: DevelopSettings,
    stamp: redlnx_common::AutoStamp,
) -> Result<(), String> {
    // On the heap, as `save_xmp_sidecar` is.
    Box::pin(async move {
        let photo_path = PathBuf::from(photo_path);
        let on_copy = {
            let guard = state
                .manual_edit
                .0
                .lock()
                .map_err(|_| "manual-edit session lock poisoned")?;
            let session = guard.as_ref().ok_or("no photo loaded")?;
            if session.photo_path != photo_path {
                return Err("photo changed".to_string());
            }
            session.active_mask_owner.is_some()
        };
        if on_copy {
            return Ok(());
        }
        let mask_assets = bound_mask_assets(&state, &photo_path).await?;
        master_develop_store(&state, super::library::library_pool(), &photo_path)
            .await?
            .append_auto_history(
                &photo_path,
                adjustments,
                chrono::Utc::now(),
                stamp,
                mask_assets,
            )
            .await
            .map_err(|error| format!("failed to record the Auto in the history: {error}"))
    })
    .await
}

/// The open photo's scene label (`scene_label_for_type`), which keys the loaded
/// look, or `None` before the first styled render classified it.
#[tauri::command]
pub fn get_current_scene_label(state: State<'_, AppState>) -> Result<Option<String>, String> {
    let guard = state
        .manual_edit
        .0
        .lock()
        .map_err(|_| "manual-edit session lock poisoned")?;
    Ok(guard.as_ref().and_then(|s| s.scene_key.clone()))
}

/// The lens a session resolved, for the selector: its name and where its
/// corrections come from.
#[derive(Serialize)]
pub struct ResolvedLensInfo {
    name: String,
    source: LensProfileSource,
}

/// The lensfun DB as `{key, maker, model, mounts}` rows (~1.5k) for the lens
/// selector, without coefficients: `set_lens_override` resolves them by `key`.
#[tauri::command]
pub fn list_lenses() -> Vec<redlnx_engine::lens_profile::LensSummary> {
    redlnx_engine::lens_profile::list_lens_summaries()
}

/// Force the open photo's lens profile to the named DB lens (`Some(key)`), or
/// restore the EXIF auto-match (`None`). Invalidates every cached base built
/// with the old profile and aborts the in-flight render. Returns the resolved
/// lens, `None` when nothing resolved. Any lens is accepted regardless of
/// mount or body.
#[tauri::command]
pub fn set_lens_override(
    state: State<'_, AppState>,
    name: Option<String>,
) -> Result<Option<ResolvedLensInfo>, String> {
    let lens = state
        .last_develop_state
        .lock()
        .map_err(|_| "develop-state lock poisoned")?
        .as_ref()
        .map(|edit| edit.adjustments.lens_corrections.clone())
        .unwrap_or_default();
    let mut guard = state
        .manual_edit
        .0
        .lock()
        .map_err(|_| "manual-edit session lock poisoned")?;
    let session = guard
        .as_mut()
        .ok_or_else(|| "no photo loaded — open a photo first".to_string())?;
    let lens_geometry = |resolved: Option<&_>| {
        redlnx_engine::mask_geometry::geometry_key("", &lens, &Default::default(), resolved)
    };
    let old_geometry = lens_geometry(session.lens_profile.as_ref());
    let resolved = redlnx_engine::lens_profile::resolve_for_source(
        &session.photo_path,
        &session.exif,
        session.image_aspect,
        name.as_deref(),
    );
    let resolved_info = resolved.as_ref().map(|(name, corr)| ResolvedLensInfo {
        name: name.clone(),
        source: corr.source(),
    });
    session.lens_profile = resolved.map(|(_, corr)| corr);
    let geometry_changed = old_geometry != lens_geometry(session.lens_profile.as_ref());
    if geometry_changed {
        for kind in [
            redlnx_render::operators::masks_semantic::SemanticMaskKind::Subject,
            redlnx_render::operators::masks_semantic::SemanticMaskKind::Background,
            redlnx_render::operators::masks_semantic::SemanticMaskKind::Sky,
            redlnx_render::operators::masks_semantic::SemanticMaskKind::Depth,
        ] {
            session.raster_store.unbind_kind(kind);
        }
        session.mask_producer_status =
            std::sync::Arc::new(std::sync::Mutex::new(MaskProducerStatus::NotStarted));
        session.sky_producer_status =
            std::sync::Arc::new(std::sync::Mutex::new(MaskProducerStatus::NotStarted));
        session.depth_producer_status =
            std::sync::Arc::new(std::sync::Mutex::new(MaskProducerStatus::NotStarted));
        session.depth_lens = Default::default();
    }
    session.invalidate_checkpoint_context();

    // The lens profile is baked into every cached base, so all of them go.
    session.preview_base = None;
    session.current_base_max_dim = None;
    session.derived_bases.clear();
    session.checkpoint.clear();
    // The economic slot derives from the base too.
    session.economic.clear();
    session.tonescale.clear();
    session.sharpening_native.clear();
    drop(guard);

    // Abort the in-flight render; the frontend's next snapshot re-renders.
    crate::tauri_commands::render_session::invalidate_render_session(&state);

    Ok(resolved_info)
}

/// Reset the in-memory adjustments to what the XMP sidecar holds (or
/// `DevelopSettings::default()` if no sidecar). The UI uses this
/// for the "Reset to XMP" toolbar button.
#[tauri::command]
pub fn load_xmp_sidecar(state: State<'_, AppState>) -> Result<DevelopSettings, String> {
    let guard = state
        .manual_edit
        .0
        .lock()
        .map_err(|_| "manual-edit session lock poisoned")?;
    let session = guard
        .as_ref()
        .ok_or_else(|| "no photo loaded".to_string())?;
    Ok(session.xmp_adjustments.clone())
}

/// Return the photo with no edit, exactly as develop-open builds it for a photo
/// without a sidecar (camera-matched profile and EXIF capture fields included),
/// without mutating the session or its on-disk sidecar.
#[tauri::command]
pub fn reset_photo_adjustments(state: State<'_, AppState>) -> Result<DevelopSettings, String> {
    let guard = state
        .manual_edit
        .0
        .lock()
        .map_err(|_| "manual-edit session lock poisoned")?;
    Ok(guard.as_ref().map_or_else(fresh_develop_base, |session| {
        session.base_adjustments.clone()
    }))
}

/// Save the supplied adjustments: catalog, `.redlnx` history and the XMP
/// sidecar next to the currently-loaded RAW. The writer merges with an
/// existing sidecar (preserves unrelated fields). Resolves to the XMP path, or
/// to an empty string when the catalog holds the develop and the sidecar did
/// not land: that photo is listed in the system status until it is written.
#[tauri::command]
pub async fn save_xmp_sidecar(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    adjustments: DevelopSettings,
    expected_photo_path: Option<String>,
) -> Result<String, String> {
    // Tauri builds a command's future on the IPC thread, the main thread on
    // Windows with its 1 MB stack; the autosave's measured 360 KB there and
    // overflowed it after a slider edit. It lives on the heap.
    let xmp_path = Box::pin(save_develop(
        &state,
        super::library::library_pool,
        adjustments,
        expected_photo_path,
    ))
    .await?;
    if let Some(folder) = Path::new(&xmp_path).parent() {
        flush_folder_behind(app, folder);
    }
    Ok(xmp_path)
}

/// [`save_xmp_sidecar`] without the Tauri shell: `catalog` gives the pool of the
/// catalog the save writes, asked for only when a step needs it.
pub(crate) async fn save_develop<C>(
    state: &AppState,
    catalog: impl Fn() -> C,
    adjustments: DevelopSettings,
    expected_photo_path: Option<String>,
) -> Result<String, String>
where
    C: Future<Output = Result<redlnx_catalog::PgPool, String>>,
{
    let started_at = std::time::Instant::now();
    let (session_id, photo_path, baseline, mask_assets) =
        match save_scope(&state.manual_edit, expected_photo_path.as_deref())? {
            SaveScope::Session(snapshot) => {
                if snapshot.owner.is_some() {
                    return Err("the active copy cannot save the master XMP".into());
                }
                let mask_assets = persist_save_masks(state, &snapshot, &adjustments, false).await;
                (
                    Some(snapshot.session_id),
                    snapshot.photo_path,
                    snapshot.baseline,
                    mask_assets,
                )
            }
            SaveScope::Elsewhere(photo_path) => {
                let baseline = sidecar_baseline(&photo_path).await?;
                if let Some(xmp_path) =
                    save_unlisted_master(state, catalog(), &photo_path, &adjustments, &baseline)
                        .await?
                {
                    return Ok(xmp_path);
                }
                let mask_assets = bound_mask_assets(state, &photo_path).await?;
                (None, photo_path, baseline, mask_assets)
            }
        };
    // Marked as the save starts, not when it lands: the save a navigation
    // flushes is still writing when the next open checks the flag.
    super::develop_preview::mark_dirty(state, &photo_path);
    let saved_at = chrono::Utc::now();
    let store = master_develop_store(state, catalog(), &photo_path).await?;
    let path = photo_path.to_string_lossy().into_owned();
    let writing = sidecar_writes().lock().await;
    // The catalog first: the photo opens on it, and a folder that takes no
    // writes cannot stop it. The row keeps the stamp of the XMP on disk until
    // the new one lands, so that file is never read as a change made elsewhere.
    let develop = redlnx_catalog::MoodDevelop {
        path: path.clone(),
        adjustments: adjustments.clone(),
        xmp: redlnx_catalog::XmpStamp::of(&redlnx_core::files::get_xmp_path(&photo_path)),
    };
    let held = store
        .save_native_develops(&[develop], saved_at)
        .await
        .map_err(|error| format!("failed to save the develop in the catalog: {error}"))?
        > 0;
    // Only an open photo knows what it opened on.
    let opened = session_id.is_some().then(|| baseline.clone());
    let history = store
        .append_user_history_citing(
            &photo_path,
            adjustments.clone(),
            saved_at,
            mask_assets,
            opened,
        )
        .await;
    let xmp_photo_path = photo_path.clone();
    let xmp_adjustments = adjustments.clone();
    let written = tauri::async_runtime::spawn_blocking(move || {
        write_xmp_sidecar(
            &xmp_photo_path,
            &xmp_adjustments,
            &baseline,
            Some(redlnx_common::RENDER_VERSION),
        )
    })
    .await
    .map_err(|error| format!("XMP write task panicked: {error}"))?;
    if let Ok(xmp_path) = &written {
        // Refresh the cached XMP baseline so a subsequent "Reset to XMP"
        // matches what was just saved.
        if let Some(session_id) = session_id {
            commit_xmp_save(
                &state.manual_edit,
                session_id,
                adjustments.clone(),
                Some(redlnx_common::RENDER_VERSION),
            );
        }
        if let Some(stamp) = redlnx_catalog::XmpStamp::of(xmp_path) {
            store
                .record_xmp_stamp(&path, stamp)
                .await
                .map_err(|error| format!("XMP saved, but its stamp was not kept: {error}"))?;
        }
        sweep_save_temps(state, &photo_path);
    }
    match &history {
        Ok(history) => {
            store
                .project_native_history(history)
                .await
                .map_err(|error| format!("history saved, but its projection failed: {error}"))?;
        }
        // Listed with the photo (an XMP that failed too already is): a retry
        // writes the step from the catalog.
        Err(error) if written.is_ok() => {
            security_block::record(Feature::Sidecar, None, &photo_path, error);
        }
        Err(_) => {}
    }
    drop(writing);
    // A row saved later (a clock set back) keeps its develop: then the files
    // were this one's only record, and their failure is the save's.
    if !held && let Err(error) = &history {
        return Err(format!("failed to append native history: {error}"));
    }
    let written = match written {
        Err(error) if !held => {
            return Err(format!(
                "native history preserved, but failed to write XMP: {error}"
            ));
        }
        written => written,
    };
    super::scene_sample::offer([path]);

    redlnx_common::trace_event!(
        "edit_cost",
        "save-cost total_ms={} photo={}",
        started_at.elapsed().as_millis(),
        photo_path.file_name().unwrap_or_default().to_string_lossy()
    );
    Ok(written
        .map(|xmp_path| xmp_path.display().to_string())
        .unwrap_or_default())
}

/// One saved develop state of the open photo, oldest first: the `history`
/// section of the `.redlnx` sidecar, one step per save, distinct from the
/// in-memory undo stack. Each step carries full adjustments for restore; the
/// panel diffs consecutive steps itself.
#[derive(Debug, Serialize)]
pub struct DevelopHistoryStep {
    pub step_id: String,
    pub sequence: i64,
    pub occurred_at: String,
    pub source: String,
    pub label: Option<String>,
    pub adjustments: DevelopSettings,
}

#[tauri::command]
pub async fn develop_history(
    state: State<'_, AppState>,
) -> Result<Vec<DevelopHistoryStep>, String> {
    history_steps(&state).await
}

/// [`develop_history`] without the Tauri shell.
pub(crate) async fn history_steps(state: &AppState) -> Result<Vec<DevelopHistoryStep>, String> {
    let snapshot = snapshot_xmp_save(&state.manual_edit)?;
    let photo_path = snapshot.photo_path.clone();
    let placement = state.collateral_placement()?;
    let carrier = redlnx_catalog::photo_sidecar_path(&photo_path, &placement)
        .map_err(|error| format!("failed to resolve the sidecar path: {error}"))?;
    let steps =
        tauri::async_runtime::spawn_blocking(move || redlnx_catalog::read_history_file(&carrier))
            .await
            .map_err(|error| format!("history read task panicked: {error}"))?
            .map_err(|error| format!("failed to read the develop history: {error}"))?;
    restore_history_clicks(
        &snapshot,
        &placement,
        &snapshot.raster_store,
        snapshot.owner,
        steps.iter().map(|step| step.adjustments.clone()),
    );
    Ok(steps
        .into_iter()
        .map(|step| DevelopHistoryStep {
            step_id: step.step_id,
            sequence: step.sequence,
            occurred_at: step.occurred_at.to_rfc3339(),
            source: step.source.as_str().to_string(),
            label: step.label,
            adjustments: step.adjustments,
        })
        .collect())
}

/// Name `adjustments`, the develop of the open photo, as a version of it.
#[tauri::command]
pub async fn name_develop_version(
    state: State<'_, AppState>,
    name: String,
    adjustments: DevelopSettings,
    expected_photo_path: Option<String>,
) -> Result<(), String> {
    // On the heap, as [`save_xmp_sidecar`]'s future.
    Box::pin(name_version(&state, name, adjustments, expected_photo_path)).await
}

async fn name_version(
    state: &AppState,
    name: String,
    adjustments: DevelopSettings,
    expected_photo_path: Option<String>,
) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("a version needs a name".into());
    }
    let snapshot = snapshot_xmp_save(&state.manual_edit)?;
    check_save_path(&snapshot, expected_photo_path.as_deref())?;
    let photo_path = snapshot.photo_path;
    let mask_assets = bound_mask_assets(state, &photo_path).await?;
    let store = master_develop_store(state, super::library::library_pool(), &photo_path).await?;
    let _writing = sidecar_writes().lock().await;
    store
        .name_history_version(
            &photo_path,
            adjustments,
            name.to_string(),
            chrono::Utc::now(),
            mask_assets,
        )
        .await
        .map_err(|error| format!("failed to save the version: {error}"))
}

/// Give a version of the open photo another name, or take it off the list with
/// none: its step stays in the history. A name is not a develop, so a photo that
/// has got copies since keeps the versions it had.
#[tauri::command]
pub async fn label_develop_version(
    state: State<'_, AppState>,
    step_id: String,
    name: Option<String>,
    expected_photo_path: Option<String>,
) -> Result<(), String> {
    let snapshot = snapshot_xmp_save(&state.manual_edit)?;
    check_save_path(&snapshot, expected_photo_path.as_deref())?;
    let name = name
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty());
    let pool = super::library::library_pool()
        .await
        .map_err(|error| format!("history persistence could not start: {error}"))?;
    let store =
        redlnx_catalog::Store::new(pool).with_collateral_placement(state.collateral_placement()?);
    let _writing = sidecar_writes().lock().await;
    store
        .label_history_step(&snapshot.photo_path, &step_id, name)
        .await
        .map_err(|error| format!("failed to change the version: {error}"))
}

#[tauri::command]
pub async fn list_photo_variants(
    state: State<'_, AppState>,
) -> Result<Vec<redlnx_catalog::PhotoVariantRecord>, String> {
    let (_, photo_path, master_adjustments, master_render_version) =
        snapshot_variant_context(&state.manual_edit)?;
    let pool = super::library::library_pool()
        .await
        .map_err(|error| format!("photo variant catalog could not start: {error}"))?;
    let store =
        redlnx_catalog::Store::new(pool).with_collateral_placement(state.collateral_placement()?);
    store
        .adopt_catalog_photo_variants(
            &photo_path,
            master_adjustments,
            master_render_version,
            chrono::Utc::now(),
        )
        .await
        .map_err(|error| format!("failed to adopt imported photo variants: {error}"))?;
    let mut variants = store
        .photo_variants_for_path(&photo_path)
        .await
        .map_err(|error| format!("failed to list photo variants: {error}"))?;
    // A copy opens like the photo: imported Point Colors as editable samples.
    for variant in &mut variants {
        redlnx_render::operators::colour::crs_point_color::translate_into(&mut variant.adjustments);
    }
    Ok(variants)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivatedPhotoVariant {
    adjustments: DevelopSettings,
    lens_profile_name: Option<String>,
    lens_profile_source: Option<LensProfileSource>,
}

#[tauri::command]
pub async fn activate_photo_variant(
    state: State<'_, AppState>,
    variant_id: Option<String>,
    expected_photo_path: Option<String>,
    history_adjustments: Option<Vec<DevelopSettings>>,
) -> Result<ActivatedPhotoVariant, String> {
    let snapshot = snapshot_xmp_save(&state.manual_edit)?;
    check_save_path(&snapshot, expected_photo_path.as_deref())?;
    let mut adjustments = snapshot.baseline.clone();
    let owner = if let Some(id) = variant_id {
        let id = parse_variant_id(&id)?;
        let pool = super::library::library_pool()
            .await
            .map_err(|error| error.to_string())?;
        let records = redlnx_catalog::Store::new(pool)
            .with_collateral_placement(state.collateral_placement()?)
            .photo_variants_for_path(&snapshot.photo_path)
            .await
            .map_err(|error| error.to_string())?;
        let record = records
            .into_iter()
            .find(|record| record.variant_id == id)
            .ok_or("photo variant no longer exists")?;
        adjustments = record.adjustments;
        (record.kind != "master").then_some(id)
    } else {
        None
    };
    redlnx_render::operators::colour::crs_point_color::translate_into(&mut adjustments);
    let (exif, image_aspect, source_cache) = {
        let guard = state
            .manual_edit
            .0
            .lock()
            .map_err(|_| "manual-edit session lock poisoned")?;
        let session = guard
            .as_ref()
            .filter(|session| session.session_id == snapshot.session_id)
            .ok_or("variant activation belongs to a closed edit session")?;
        (
            session.exif.clone(),
            session.image_aspect,
            session.mask_source_fingerprint.clone(),
        )
    };
    let resolved = redlnx_engine::lens_profile::resolve_for_source(
        &snapshot.photo_path,
        &exif,
        image_aspect,
        adjustments.lens_corrections.profile_override.as_deref(),
    );
    let lens_profile_name = resolved.as_ref().map(|(name, _)| name.clone());
    let lens_profile = resolved.map(|(_, correction)| correction);
    let lens_profile_source = lens_profile.as_ref().map(|correction| correction.source());
    let mut unavailable_reason = None;
    let geometry = if super::mask_producer::needs_mask_geometry(&adjustments) {
        match source_cache.fingerprint(&snapshot.photo_path) {
            Ok(source) => Some(redlnx_engine::mask_geometry::geometry_key(
                &source,
                &adjustments.lens_corrections,
                &adjustments.film_negative,
                lens_profile.as_ref(),
            )),
            Err(error) => {
                unavailable_reason = Some(error);
                None
            }
        }
    } else {
        None
    };
    let raster_store = std::sync::Arc::new(redlnx_engine::raster_store::RasterStore::new());
    let placement = state.collateral_placement()?;
    restore_history_clicks(
        &snapshot,
        &placement,
        &raster_store,
        owner,
        history_adjustments.unwrap_or_default(),
    );
    if let Err(error) = redlnx_app::mask_selection::restore_owner(
        &snapshot.photo_path,
        &placement,
        &raster_store,
        &mut adjustments,
        owner,
        geometry.as_deref(),
    ) {
        unavailable_reason.get_or_insert(format!("saved mask data unreadable: {error}"));
    }
    if let Some(reason) = unavailable_reason {
        redlnx_app::mask_selection::mark_exact_masks_unavailable(
            &raster_store,
            &adjustments,
            &reason,
        );
    }
    if owner != snapshot.owner {
        // Leaving the previous variant: publish its settled frame in the
        // background before its tonescale checkpoints are cleared.
        super::develop_preview::publish_if_dirty(&state);
    }
    {
        // Producers commit with this same lock order. No stale owner may publish
        // into the incoming owner while the frontend adopts its adjustments.
        let mut latest = state
            .last_develop_state
            .lock()
            .map_err(|_| "develop-state lock poisoned")?;
        let mut guard = state
            .manual_edit
            .0
            .lock()
            .map_err(|_| "manual-edit session lock poisoned")?;
        let session = guard
            .as_mut()
            .filter(|session| session.session_id == snapshot.session_id)
            .ok_or("variant activation belongs to a closed edit session")?;
        session.session_id = next_edit_session_id();
        session.active_mask_owner = owner;
        session.lens_profile = lens_profile;
        // The fills belong to the photo, not to the variant.
        raster_store.set_retouch_fills(session.raster_store.retouch_fills());
        session.raster_store = raster_store;
        let status = |kind| {
            std::sync::Arc::new(std::sync::Mutex::new(
                if session.raster_store.kind_binding(kind).is_some() {
                    MaskProducerStatus::Ready
                } else {
                    MaskProducerStatus::NotStarted
                },
            ))
        };
        let subject_status =
            status(redlnx_render::operators::masks_semantic::SemanticMaskKind::Subject);
        let sky_status = status(redlnx_render::operators::masks_semantic::SemanticMaskKind::Sky);
        let depth_status =
            status(redlnx_render::operators::masks_semantic::SemanticMaskKind::Depth);
        session.mask_producer_status = subject_status;
        session.sky_producer_status = sky_status;
        session.depth_producer_status = depth_status;
        session.depth_lens = std::sync::Arc::new(std::sync::Mutex::new(None));
        session.invalidate_checkpoint_context();
        session.preview_base = None;
        session.current_base_max_dim = None;
        session.derived_bases.clear();
        session.checkpoint.clear();
        session.economic.clear();
        session.tonescale.clear();
        session.settled_display = None;
        session.preview_settled = false;
        session.sharpening_native.clear();
        session.point_color_source = None;
        if let Some(latest) = latest.as_mut() {
            latest.adjustments = adjustments.clone();
        }
    }
    // Render the adopted variant here: the frontend sends no new snapshot when
    // its adjustments equal the ones on screen, and a bare invalidation would
    // cancel the in-flight render with nothing to replace it.
    super::render_session::republish_latest(&state);
    Ok(ActivatedPhotoVariant {
        adjustments,
        lens_profile_name,
        lens_profile_source,
    })
}

#[tauri::command]
pub async fn create_photo_variant(
    state: State<'_, AppState>,
    label: String,
    adjustments: DevelopSettings,
) -> Result<redlnx_catalog::PhotoVariantRecord, String> {
    let snapshot = snapshot_xmp_save(&state.manual_edit)?;
    persist_save_masks(&state, &snapshot, &adjustments, false).await;
    let target_id = uuid::Uuid::now_v7();
    redlnx_app::mask_selection::clone_owner(
        &snapshot.photo_path,
        &state.collateral_placement()?,
        snapshot.owner,
        target_id,
    )?;
    let pool = super::library::library_pool()
        .await
        .map_err(|error| format!("photo variant catalog could not start: {error}"))?;
    let record = redlnx_catalog::Store::new(pool)
        .with_collateral_placement(state.collateral_placement()?)
        .create_photo_variant_with_id(
            &snapshot.photo_path,
            target_id,
            &label,
            adjustments,
            snapshot.baseline,
            snapshot.baseline_render_version,
            chrono::Utc::now(),
        )
        .await
        .map_err(|error| format!("failed to create photo variant: {error}"))?;
    if let Some(source_id) = snapshot.owner {
        let root = super::library::previews_root();
        let from = source_id.to_string();
        let to = target_id.to_string();
        let _ = tauri::async_runtime::spawn_blocking(move || {
            redlnx_core::preview_store::copy_tiers(&root, &from, &to);
        })
        .await;
    }
    Ok(record)
}

#[tauri::command]
pub async fn duplicate_photo_variant(
    state: State<'_, AppState>,
    variant_id: String,
    label: String,
) -> Result<redlnx_catalog::PhotoVariantRecord, String> {
    let snapshot = snapshot_xmp_save(&state.manual_edit)?;
    let source_id = parse_variant_id(&variant_id)?;
    let pool = super::library::library_pool()
        .await
        .map_err(|error| format!("photo variant catalog could not start: {error}"))?;
    let store =
        redlnx_catalog::Store::new(pool).with_collateral_placement(state.collateral_placement()?);
    let records = store
        .photo_variants_for_path(&snapshot.photo_path)
        .await
        .map_err(|error| error.to_string())?;
    let source = records
        .iter()
        .find(|record| record.variant_id == source_id)
        .ok_or("photo variant no longer exists")?;
    let source_owner = (source.kind != "master").then_some(source_id);
    let target_id = uuid::Uuid::now_v7();
    redlnx_app::mask_selection::clone_owner(
        &snapshot.photo_path,
        &state.collateral_placement()?,
        source_owner,
        target_id,
    )?;
    let record = store
        .duplicate_photo_variant_with_id(
            &snapshot.photo_path,
            source_id,
            target_id,
            &label,
            chrono::Utc::now(),
        )
        .await
        .map_err(|error| format!("failed to duplicate photo variant: {error}"))?;
    if let Some(source_id) = source_owner {
        let root = super::library::previews_root();
        let from = source_id.to_string();
        let to = target_id.to_string();
        let _ = tauri::async_runtime::spawn_blocking(move || {
            redlnx_core::preview_store::copy_tiers(&root, &from, &to);
        })
        .await;
    }
    Ok(record)
}

#[tauri::command]
pub async fn rename_photo_variant(
    state: State<'_, AppState>,
    variant_id: String,
    label: String,
) -> Result<redlnx_catalog::PhotoVariantRecord, String> {
    let (_, photo_path, _, _) = snapshot_variant_context(&state.manual_edit)?;
    let variant_id = parse_variant_id(&variant_id)?;
    let pool = super::library::library_pool()
        .await
        .map_err(|error| format!("photo variant catalog could not start: {error}"))?;
    redlnx_catalog::Store::new(pool)
        .with_collateral_placement(state.collateral_placement()?)
        .rename_photo_variant(&photo_path, variant_id, &label, chrono::Utc::now())
        .await
        .map_err(|error| format!("failed to rename photo variant: {error}"))
}

#[tauri::command]
pub async fn save_photo_variant(
    state: State<'_, AppState>,
    variant_id: String,
    adjustments: DevelopSettings,
    expected_photo_path: Option<String>,
    mirror_xmp: Option<bool>,
) -> Result<redlnx_catalog::PhotoVariantRecord, String> {
    // The copy's autosave, built on the main thread like `save_xmp_sidecar`
    // (248 KB there): on the heap.
    Box::pin(save_photo_variant_boxed(
        state,
        variant_id,
        adjustments,
        expected_photo_path,
        mirror_xmp,
    ))
    .await
}

async fn save_photo_variant_boxed(
    state: State<'_, AppState>,
    variant_id: String,
    adjustments: DevelopSettings,
    expected_photo_path: Option<String>,
    mirror_xmp: Option<bool>,
) -> Result<redlnx_catalog::PhotoVariantRecord, String> {
    let scope = save_scope(&state.manual_edit, expected_photo_path.as_deref())?;
    let (session, photo_path) = match &scope {
        SaveScope::Session(snapshot) => (Some(&**snapshot), snapshot.photo_path.clone()),
        SaveScope::Elsewhere(photo_path) => (None, photo_path.clone()),
    };
    let variant_id = parse_variant_id(&variant_id)?;
    let pool = super::library::library_pool()
        .await
        .map_err(|error| format!("photo variant catalog could not start: {error}"))?;
    let store =
        redlnx_catalog::Store::new(pool).with_collateral_placement(state.collateral_placement()?);
    let records = store
        .photo_variants_for_path(&photo_path)
        .await
        .map_err(|error| format!("failed to inspect photo variants: {error}"))?;
    let Some(record) = records
        .iter()
        .find(|record| record.variant_id == variant_id)
    else {
        return Err(match session {
            Some(_) => "photo variant no longer exists".to_string(),
            None => format!("{SAVE_TARGET_GONE}: photo variant {variant_id}"),
        });
    };
    let owner = (record.kind != "master").then_some(variant_id);
    // Out of session the variant is the one the save names; the session's
    // rasters belong to the open photo, so the variant keeps its mask records.
    if let Some(snapshot) = session {
        if owner != snapshot.owner {
            return Err("save belongs to an inactive photo variant".into());
        }
        // Marked as the save starts, matching `save_develop_settings`: zero
        // render work on save; leaving the photo or switching variants
        // publishes in the background.
        super::develop_preview::mark_dirty_for_owner(&state, &photo_path, owner);
        persist_save_masks(&state, snapshot, &adjustments, false).await;
    }
    let record = store
        .save_photo_variant(
            &photo_path,
            variant_id,
            adjustments.clone(),
            chrono::Utc::now(),
        )
        .await
        .map_err(|error| format!("failed to save photo variant: {error}"))?;
    // The master owns the photo's XMP even with copies; a copy never writes it.
    if owner.is_none() && mirror_xmp.unwrap_or(false) {
        let baseline = match session {
            Some(snapshot) => snapshot.baseline.clone(),
            None => sidecar_baseline(&photo_path).await?,
        };
        let xmp_photo_path = photo_path.clone();
        let xmp_adjustments = adjustments.clone();
        let _writing = sidecar_writes().lock().await;
        // The master record holds the develop; a sidecar that did not land is
        // listed and written again from it.
        let written = tauri::async_runtime::spawn_blocking(move || {
            write_xmp_sidecar(
                &xmp_photo_path,
                &xmp_adjustments,
                &baseline,
                Some(redlnx_common::RENDER_VERSION),
            )
        })
        .await
        .map_err(|error| format!("XMP write task panicked: {error}"))?;
        if let (Ok(_), Some(snapshot)) = (&written, session) {
            commit_xmp_save(
                &state.manual_edit,
                snapshot.session_id,
                adjustments,
                Some(redlnx_common::RENDER_VERSION),
            );
        }
    }
    Ok(record)
}

#[tauri::command]
pub async fn delete_photo_variant(
    state: State<'_, AppState>,
    variant_id: String,
) -> Result<(), String> {
    let (_, photo_path, _, _) = snapshot_variant_context(&state.manual_edit)?;
    let variant_id = parse_variant_id(&variant_id)?;
    let pool = super::library::library_pool()
        .await
        .map_err(|error| format!("photo variant catalog could not start: {error}"))?;
    redlnx_catalog::Store::new(pool)
        .with_collateral_placement(state.collateral_placement()?)
        .delete_photo_variant(&photo_path, variant_id, chrono::Utc::now())
        .await
        .map_err(|error| format!("failed to delete photo variant: {error}"))?;
    if let Ok(mut guard) = state.manual_edit.0.lock()
        && let Some(session) = guard.as_mut()
        && session.photo_path == photo_path
        && session.active_mask_owner == Some(variant_id)
    {
        session.preview_dirty = false;
    }
    let root = super::library::previews_root();
    let vid = variant_id.to_string();
    tauri::async_runtime::spawn_blocking(move || {
        redlnx_core::preview_store::remove(&root, &vid);
    });
    Ok(())
}

/// The session's photo, its saved develop and the render version that develop
/// was saved under.
fn snapshot_variant_context(
    state: &ManualEditState,
) -> Result<(u64, PathBuf, DevelopSettings, Option<u32>), String> {
    let guard = state
        .0
        .lock()
        .map_err(|_| "manual-edit session lock poisoned")?;
    let session = guard
        .as_ref()
        .ok_or_else(|| "no photo loaded".to_string())?;
    if let Some(error) = &session.xmp_load_error {
        return Err(format!(
            "cannot manage photo variants because the existing sidecar could not be read: {error}"
        ));
    }
    Ok((
        session.session_id,
        session.photo_path.clone(),
        session.xmp_adjustments.clone(),
        session.xmp_render_version,
    ))
}

pub(super) fn parse_variant_id(value: &str) -> Result<uuid::Uuid, String> {
    value
        .parse()
        .map_err(|error| format!("invalid photo variant id: {error}"))
}

struct XmpSaveSnapshot {
    session_id: u64,
    photo_path: PathBuf,
    baseline: DevelopSettings,
    /// The render version `baseline` was saved under.
    baseline_render_version: Option<u32>,
    raster_store: std::sync::Arc<redlnx_engine::raster_store::RasterStore>,
    owner: Option<uuid::Uuid>,
    source_cache: super::mask_producer::MaskSourceFingerprint,
    exif: redlnx_common::ExifMetadata,
    image_aspect: f64,
}

fn snapshot_xmp_save(state: &ManualEditState) -> Result<XmpSaveSnapshot, String> {
    let guard = state
        .0
        .lock()
        .map_err(|_| "manual-edit session lock poisoned")?;
    let session = guard
        .as_ref()
        .ok_or_else(|| "no photo loaded".to_string())?;
    xmp_save_snapshot(session)
}

fn xmp_save_snapshot(session: &EditSession) -> Result<XmpSaveSnapshot, String> {
    if let Some(error) = &session.xmp_load_error {
        return Err(format!(
            "cannot save XMP because the existing sidecar could not be read: {error}"
        ));
    }
    Ok(XmpSaveSnapshot {
        session_id: session.session_id,
        photo_path: session.photo_path.clone(),
        baseline: session.xmp_adjustments.clone(),
        baseline_render_version: session.xmp_render_version,
        raster_store: session.raster_store.clone(),
        owner: session.active_mask_owner,
        source_cache: session.mask_source_fingerprint.clone(),
        exif: session.exif.clone(),
        image_aspect: session.image_aspect,
    })
}

/// Opens an error for a save whose photo or copy is gone: nothing is left to
/// write, and the editor drops that save without telling the user.
const SAVE_TARGET_GONE: &str = "save target no longer exists";

/// The photo a save writes. The session's photo, or the photo a save queued
/// before the editor moved on names: that one is written by path and the
/// session is left alone.
enum SaveScope {
    Session(Box<XmpSaveSnapshot>),
    Elsewhere(PathBuf),
}

fn save_scope(state: &ManualEditState, expected: Option<&str>) -> Result<SaveScope, String> {
    let guard = state
        .0
        .lock()
        .map_err(|_| "manual-edit session lock poisoned")?;
    let session = guard.as_ref();
    match expected.map(Path::new) {
        Some(path) if session.is_none_or(|session| session.photo_path != path) => {
            drop(guard);
            // A develop never lands on a path that no longer names a photo.
            if !path.is_file() {
                return Err(format!("{SAVE_TARGET_GONE}: {}", path.display()));
            }
            Ok(SaveScope::Elsewhere(path.to_path_buf()))
        }
        _ => xmp_save_snapshot(session.ok_or_else(|| "no photo loaded".to_string())?)
            .map(|snapshot| SaveScope::Session(Box::new(snapshot))),
    }
}

/// The XMP a photo outside the session was last saved with: what the merge
/// tells deleted masks from, as the session's baseline does for its photo.
async fn sidecar_baseline(photo_path: &Path) -> Result<DevelopSettings, String> {
    let xmp_path = redlnx_core::files::get_xmp_path(photo_path);
    match tauri::async_runtime::spawn_blocking(move || load_xmp(&xmp_path))
        .await
        .map_err(|error| format!("XMP read task panicked: {error}"))?
    {
        XmpLoadState::Parsed(adjustments) => Ok(*adjustments),
        XmpLoadState::Absent => Ok(DevelopSettings::default()),
        XmpLoadState::Invalid(error) => Err(format!(
            "cannot save XMP because the existing sidecar could not be read: {error}"
        )),
    }
}

/// The mask assets the master records of a photo outside the session bind.
/// Its history step cites them: the session's rasters belong to the open
/// photo, so this save writes no mask collateral and the records stay as the
/// photo's last session wrote them.
async fn bound_mask_assets(state: &AppState, photo_path: &Path) -> Result<Vec<String>, String> {
    let placement = state.collateral_placement()?;
    let photo = photo_path.to_path_buf();
    tauri::async_runtime::spawn_blocking(move || {
        redlnx_app::mask_selection::bound_asset_names(&photo, &placement, None)
    })
    .await
    .map_err(|error| format!("mask asset read task panicked: {error}"))
}

/// A master save of a photo outside the session whose copies the editor had
/// not listed when the save was queued: the edit is the master record's, with
/// its XMP mirrored as a copy-aware save of the master does. `None` for a
/// photo without copies.
async fn save_unlisted_master(
    state: &AppState,
    catalog: impl Future<Output = Result<redlnx_catalog::PgPool, String>>,
    photo_path: &Path,
    adjustments: &DevelopSettings,
    baseline: &DevelopSettings,
) -> Result<Option<String>, String> {
    let pool = catalog
        .await
        .map_err(|error| format!("photo variant catalog could not start: {error}"))?;
    let store =
        redlnx_catalog::Store::new(pool).with_collateral_placement(state.collateral_placement()?);
    let records = store
        .photo_variants_for_path(photo_path)
        .await
        .map_err(|error| format!("failed to inspect photo variants: {error}"))?;
    if records.is_empty() {
        return Ok(None);
    }
    let master = records
        .iter()
        .find(|record| record.kind == "master")
        .ok_or_else(|| format!("{SAVE_TARGET_GONE}: master of {}", photo_path.display()))?;
    store
        .save_photo_variant(
            photo_path,
            master.variant_id,
            adjustments.clone(),
            chrono::Utc::now(),
        )
        .await
        .map_err(|error| format!("failed to save photo variant: {error}"))?;
    let (xmp_photo_path, xmp_adjustments, baseline) = (
        photo_path.to_path_buf(),
        adjustments.clone(),
        baseline.clone(),
    );
    let _writing = sidecar_writes().lock().await;
    // As for a copy-aware save of the master: a sidecar that did not land is
    // listed and written again from the master record.
    let written = tauri::async_runtime::spawn_blocking(move || {
        write_xmp_sidecar(
            &xmp_photo_path,
            &xmp_adjustments,
            &baseline,
            Some(redlnx_common::RENDER_VERSION),
        )
    })
    .await
    .map_err(|error| format!("XMP write task panicked: {error}"))?;
    Ok(Some(
        written
            .map(|xmp_path| xmp_path.display().to_string())
            .unwrap_or_default(),
    ))
}

fn restore_history_clicks(
    snapshot: &XmpSaveSnapshot,
    placement: &redlnx_catalog::CollateralPlacement,
    raster_store: &redlnx_engine::raster_store::RasterStore,
    owner: Option<uuid::Uuid>,
    history: impl IntoIterator<Item = DevelopSettings>,
) {
    fn retain_history_clicks(
        masks: &mut Vec<redlnx_common::Mask>,
        seen: &mut std::collections::HashSet<String>,
    ) {
        masks.retain_mut(|mask| match mask {
            redlnx_common::Mask::Subject(subject) => {
                subject.owns_raster() && seen.insert(subject.id.clone())
            }
            redlnx_common::Mask::Combined(combined) => {
                retain_history_clicks(&mut combined.components, seen);
                !combined.components.is_empty()
            }
            _ => false,
        });
    }
    let mut historical_ids = std::collections::HashSet::new();
    for mut held in history {
        retain_history_clicks(&mut held.masks, &mut historical_ids);
        held.subject_masks
            .retain(|subject| subject.owns_raster() && historical_ids.insert(subject.id.clone()));
        held.lens_blur = None;
        if !super::mask_producer::needs_mask_geometry(&held) {
            continue;
        }
        let held_store = redlnx_engine::raster_store::RasterStore::new();
        let held_resolved = redlnx_engine::lens_profile::resolve_for_source(
            &snapshot.photo_path,
            &snapshot.exif,
            snapshot.image_aspect,
            held.lens_corrections.profile_override.as_deref(),
        );
        let Ok(source) = snapshot.source_cache.fingerprint(&snapshot.photo_path) else {
            return;
        };
        let held_geometry = redlnx_engine::mask_geometry::geometry_key(
            &source,
            &held.lens_corrections,
            &held.film_negative,
            held_resolved.as_ref().map(|(_, correction)| correction),
        );
        // An unavailable dormant selection cannot reject a valid current copy.
        // Keep its exact-id requirement so undo cannot substitute an editorial map.
        let _ = redlnx_app::mask_selection::restore_owner(
            &snapshot.photo_path,
            placement,
            &held_store,
            &mut held,
            owner,
            Some(&held_geometry),
        );
        let held_ids: std::collections::HashSet<String> =
            redlnx_app::mask_selection::click_selection_ids(&held)
                .into_iter()
                .collect();
        for id in held_store.missing_required_masks() {
            if held_ids.contains(&id) {
                raster_store.require_exact_mask(&id);
            }
        }
        for (mask_id, id) in held_store.mask_bindings() {
            if !held_ids.contains(&mask_id) {
                continue;
            }
            let Some(entry) = held_store.get(&id) else {
                continue;
            };
            raster_store.import_raster(id.clone(), entry);
            if let Some(producer) = held_store.producer(&id) {
                raster_store.set_producer(&id, &producer);
            }
            if let Some(key) = held_store.mask_geometry_key(&mask_id) {
                raster_store.bind_mask_with_geometry(&mask_id, id, &key);
            } else {
                raster_store.bind_mask(&mask_id, id);
            }
            raster_store.require_exact_mask(&mask_id);
        }
    }
}

/// A variant switch acts on the open photo only.
fn check_save_path(snapshot: &XmpSaveSnapshot, expected: Option<&str>) -> Result<(), String> {
    if expected.is_some_and(|path| Path::new(path) != snapshot.photo_path) {
        return Err("save belongs to a different edit photo".into());
    }
    Ok(())
}

/// Mask collateral is written before the history/XMP that reference it. It
/// never blocks that save: layers still being produced are regenerated on
/// reopen, unavailable selections keep their previous records, and a failed
/// write is logged so the develop itself is still saved. Returns the asset
/// file names the state binds, which its history step cites;
/// `cite_latest_step` for rasters a producer bound after that step was saved.
async fn persist_save_masks(
    state: &AppState,
    snapshot: &XmpSaveSnapshot,
    adjustments: &DevelopSettings,
    cite_latest_step: bool,
) -> Vec<String> {
    let geometry = if super::mask_producer::needs_mask_geometry(adjustments) {
        let source_cache = snapshot.source_cache.clone();
        let photo = snapshot.photo_path.clone();
        let identity =
            tauri::async_runtime::spawn_blocking(move || source_cache.fingerprint(&photo))
                .await
                .map_err(|error| format!("mask source identity task failed: {error}"))
                .and_then(|result| result);
        let source = match identity {
            Ok(source) => source,
            Err(error) => {
                tracing::warn!(
                    target: "redlnx_app::manual_edit",
                    photo = %snapshot.photo_path.display(),
                    %error,
                    "mask collateral left unchanged: the source identity is unavailable"
                );
                return Vec::new();
            }
        };
        let resolved = redlnx_engine::lens_profile::resolve_for_source(
            &snapshot.photo_path,
            &snapshot.exif,
            snapshot.image_aspect,
            adjustments.lens_corrections.profile_override.as_deref(),
        );
        Some(redlnx_engine::mask_geometry::geometry_key(
            &source,
            &adjustments.lens_corrections,
            &adjustments.film_negative,
            resolved.as_ref().map(|(_, correction)| correction),
        ))
    } else {
        None
    };
    let placement = match state.collateral_placement() {
        Ok(placement) => placement,
        Err(error) => {
            tracing::error!(target: "redlnx_app::manual_edit", %error, "mask collateral placement unavailable");
            return Vec::new();
        }
    };
    let photo = snapshot.photo_path.clone();
    let store = snapshot.raster_store.clone();
    let owner = snapshot.owner;
    let adjustments = adjustments.clone();
    let swept = (photo.clone(), placement.clone());
    let written = tauri::async_runtime::spawn_blocking(move || {
        redlnx_app::mask_selection::persist_owner_with(
            &photo,
            &placement,
            &store,
            &adjustments,
            owner,
            geometry.as_deref(),
            cite_latest_step,
        )
    })
    .await;
    // The folder's periodic cleanup runs beside the save, never in its way.
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(error) = redlnx_app::mask_selection::sweep_assets_if_due(&swept.0, &swept.1) {
            tracing::warn!(target: "redlnx_app::manual_edit", %error, "mask asset sweep failed");
        }
    });
    match written
        .map_err(|error| format!("mask persistence task panicked: {error}"))
        .and_then(|result| result)
    {
        Ok(persisted) => persisted.assets,
        Err(error) => {
            tracing::error!(
                target: "redlnx_app::manual_edit",
                photo = %snapshot.photo_path.display(),
                %error,
                "mask collateral could not be written; the develop is saved without it"
            );
            Vec::new()
        }
    }
}

/// The master's mask collateral written again as of its last save, outside a
/// save: a raster bound after it (the Subject at the photo's size) reaches
/// the collateral without waiting for the next edit. A copy keeps its rasters
/// for its own next save.
pub(crate) async fn persist_session_masks(state: &AppState, photo_path: &Path) {
    let Ok(snapshot) = snapshot_xmp_save(&state.manual_edit) else {
        return;
    };
    if snapshot.photo_path != photo_path || snapshot.owner.is_some() {
        return;
    }
    let adjustments = snapshot.baseline.clone();
    persist_save_masks(state, &snapshot, &adjustments, true).await;
}

async fn master_develop_store(
    state: &AppState,
    catalog: impl Future<Output = Result<redlnx_catalog::PgPool, String>>,
    photo_path: &std::path::Path,
) -> Result<redlnx_catalog::Store, String> {
    let pool = catalog
        .await
        .map_err(|error| format!("native history persistence could not start: {error}"))?;
    let store =
        redlnx_catalog::Store::new(pool).with_collateral_placement(state.collateral_placement()?);
    if !store
        .photo_variants_for_path(photo_path)
        .await
        .map_err(|error| format!("failed to inspect photo variants: {error}"))?
        .is_empty()
    {
        return Err("this photo has variants; the develop belongs to one of them".to_string());
    }
    Ok(store)
}

/// Develop sidecar writes, one at a time: a sidecar written again from the
/// catalog never lands after, and over, a newer save of the same photo.
pub(super) fn sidecar_writes() -> &'static tokio::sync::Mutex<()> {
    static WRITES: std::sync::LazyLock<tokio::sync::Mutex<()>> =
        std::sync::LazyLock::new(Default::default);
    &WRITES
}

/// Writes the photo's sidecar, stamped with the render version `adjustments`
/// were saved under; a failure is listed in the system status with the photo
/// until a retry writes it from the catalog.
pub(super) fn write_xmp_sidecar(
    photo_path: &std::path::Path,
    adjustments: &DevelopSettings,
    baseline: &DevelopSettings,
    render_version: Option<u32>,
) -> redlnx_common::Result<PathBuf> {
    let claimed = redlnx_core::files::claim_sidecar(photo_path);
    let xmp_path = redlnx_core::files::writable_sidecar_path(photo_path);
    let written = claimed
        .and_then(|_| keep_original_sidecar(photo_path, &xmp_path))
        .map_err(redlnx_common::PhotoStyleError::from)
        .and_then(|()| {
            XmpWriter::new()
                .with_render_version(render_version)
                .write_editor(&xmp_path, adjustments, baseline)
        });
    match &written {
        Ok(()) => security_block::resolve(Feature::Sidecar, photo_path),
        Err(error) => security_block::record_write(Feature::Sidecar, photo_path, &xmp_path, error),
    }
    written.map(|()| xmp_path)
}

/// Before RedLnx first writes a sidecar another application made (it has no
/// `xmlns:redlnx` yet), its bytes are kept once in the photo's collateral
/// folder as `<sidecar name>.original`: for a Lightroom or Camera Raw user
/// the XMP may be the only copy of that develop. A first copy kept stays.
fn keep_original_sidecar(photo_path: &Path, xmp_path: &Path) -> std::io::Result<()> {
    let bytes = match std::fs::read(xmp_path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if bytes
        .windows(b"xmlns:redlnx".len())
        .any(|window| window == b"xmlns:redlnx")
    {
        return Ok(());
    }
    let placement = redlnx_app::collateral::saved_placement();
    let dir =
        redlnx_catalog::collateral_dir(photo_path, &placement).map_err(std::io::Error::other)?;
    let mut name = xmp_path.file_name().unwrap_or_default().to_os_string();
    name.push(".original");
    let kept = dir.join(name);
    if kept.exists() {
        return Ok(());
    }
    std::fs::create_dir_all(&dir)?;
    redlnx_common::canonical_io::atomic_write_canonical(&kept, &bytes)
}

/// Leftovers of an interrupted atomic write in the two folders a save just
/// wrote (the photo's and its `.redlnx` folder), swept beside the save.
fn sweep_save_temps(state: &AppState, photo_path: &Path) {
    let mut dirs: Vec<PathBuf> = photo_path
        .parent()
        .map(Path::to_path_buf)
        .into_iter()
        .collect();
    if let Ok(placement) = state.collateral_placement()
        && let Ok(dir) = redlnx_catalog::collateral_dir(photo_path, &placement)
    {
        dirs.push(dir);
    }
    tauri::async_runtime::spawn_blocking(move || {
        for dir in dirs {
            redlnx_app::collateral::sweep_stale_temps(&dir);
        }
    });
}

/// Writes what a develop save left unwritten for `photo` (its history step,
/// its XMP) from the develop the catalog holds now, never from the save that
/// failed: a newer one may have landed since. A file that fails again stays
/// listed with its new reason; the error returned is a catalog that could not
/// be read.
async fn flush_develop_sidecar(state: &AppState, photo: &Path) -> Result<(), String> {
    if !photo.is_file() {
        // Nothing left to write for a photo moved or deleted since.
        security_block::resolve(Feature::Sidecar, photo);
        return Ok(());
    }
    let pool = super::library::library_pool()
        .await
        .map_err(|error| format!("catalog could not start: {error}"))?;
    let store =
        redlnx_catalog::Store::new(pool).with_collateral_placement(state.collateral_placement()?);
    let path = photo.to_string_lossy().into_owned();
    let writing = sidecar_writes().lock().await;
    let copies = match store.photo_variants_for_path(photo).await {
        Ok(copies) => copies,
        Err(error) => {
            security_block::record(Feature::Sidecar, None, photo, &error);
            return Ok(());
        }
    };
    // A photo with copies keeps its develop in the master record, whose
    // events are its history; one without, in the develop row.
    let has_copies = !copies.is_empty();
    // The XMP carries the render version that develop was saved under.
    let develop = if has_copies {
        copies
            .into_iter()
            .find(|record| record.kind == "master")
            .map(|record| (record.adjustments, record.render_version))
    } else {
        store
            .imported_master_develop_for_path(&path)
            .await
            .map_err(|error| error.to_string())?
            .filter(|develop| develop.redlnx_saved)
            .map(|develop| (develop.adjustments, develop.render_version))
    };
    let Some((develop, render_version)) = develop else {
        security_block::resolve(Feature::Sidecar, photo);
        return Ok(());
    };
    let mut history_error = None;
    if !has_copies {
        let mask_assets = bound_mask_assets(state, photo).await?;
        match store
            .append_user_history_if_new(photo, develop.clone(), chrono::Utc::now(), mask_assets)
            .await
        {
            Ok(Some(history)) => {
                store
                    .project_native_history(&history)
                    .await
                    .map_err(|error| error.to_string())?;
            }
            Ok(None) => {}
            Err(error) => history_error = Some(error),
        }
    }
    let session = snapshot_xmp_save(&state.manual_edit)
        .ok()
        .filter(|snapshot| snapshot.photo_path == photo);
    let baseline = match &session {
        Some(snapshot) => snapshot.baseline.clone(),
        None => match sidecar_baseline(photo).await {
            Ok(baseline) => baseline,
            Err(error) => {
                security_block::record(
                    Feature::Sidecar,
                    None,
                    photo,
                    &std::io::Error::other(error),
                );
                return Ok(());
            }
        },
    };
    let (xmp_photo, xmp_develop) = (photo.to_path_buf(), develop.clone());
    let written = tauri::async_runtime::spawn_blocking(move || {
        write_xmp_sidecar(&xmp_photo, &xmp_develop, &baseline, render_version)
    })
    .await
    .map_err(|error| format!("XMP write task panicked: {error}"))?;
    let Ok(xmp_path) = written else {
        // Listed with the XMP's reason; the step is written with it next time.
        return Ok(());
    };
    if let Some(stamp) = redlnx_catalog::XmpStamp::of(&xmp_path) {
        store
            .record_xmp_stamp(&path, stamp)
            .await
            .map_err(|error| error.to_string())?;
    }
    if let Some(snapshot) = session {
        commit_xmp_save(
            &state.manual_edit,
            snapshot.session_id,
            develop,
            render_version,
        );
    }
    sweep_save_temps(state, photo);
    if let Some(error) = history_error {
        security_block::record(Feature::Sidecar, None, photo, &error);
    }
    drop(writing);
    Ok(())
}

/// Folders whose owed develops were written behind a save, kept while any of
/// them stays listed: such a folder is not tried again on every save, only
/// after a Retry.
fn tried_folders() -> std::sync::MutexGuard<'static, std::collections::HashSet<PathBuf>> {
    static TRIED: std::sync::LazyLock<Mutex<std::collections::HashSet<PathBuf>>> =
        std::sync::LazyLock::new(Default::default);
    TRIED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A sidecar just written proves its folder takes writes again: the develops
/// still owed to the folder are written behind it.
fn flush_folder_behind(app: tauri::AppHandle, folder: &Path) {
    let owed: Vec<PathBuf> = security_block::listed(Feature::Sidecar)
        .into_iter()
        .filter(|photo| photo.parent() == Some(folder))
        .collect();
    if owed.is_empty() || !tried_folders().insert(folder.to_path_buf()) {
        return;
    }
    let folder = folder.to_path_buf();
    tauri::async_runtime::spawn(async move {
        let state = tauri::Manager::state::<AppState>(&app);
        for photo in &owed {
            if let Err(error) = Box::pin(flush_develop_sidecar(&state, photo)).await {
                tracing::warn!(photo = %photo.display(), %error, "develop sidecar not written behind its folder");
            }
        }
        let listed = security_block::listed(Feature::Sidecar);
        if !owed.iter().any(|photo| listed.contains(photo)) {
            tried_folders().remove(&folder);
        }
    });
}

/// Writes every listed develop sidecar from the catalog: the Retry of the
/// system status. A photo that fails again stays listed with its new reason.
#[tauri::command]
pub async fn retry_unwritten_sidecars(state: State<'_, AppState>) -> Result<(), String> {
    tried_folders().clear();
    let photos = security_block::listed(Feature::Sidecar);
    let mut failures = Vec::new();
    for photo in &photos {
        if let Err(error) = Box::pin(flush_develop_sidecar(&state, photo)).await {
            failures.push(format!("{}: {error}", photo.display()));
        }
    }
    // The same refusal leaves the list as it was: say so.
    let left = security_block::listed(Feature::Sidecar)
        .iter()
        .filter(|photo| photos.contains(photo))
        .count();
    if left > failures.len() {
        failures.push(format!("{left} sidecars still not written"));
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n"))
    }
}

fn commit_xmp_save(
    state: &ManualEditState,
    session_id: u64,
    adjustments: DevelopSettings,
    render_version: Option<u32>,
) -> bool {
    let Ok(mut guard) = state.0.lock() else {
        return false;
    };
    let Some(session) = guard.as_mut() else {
        return false;
    };
    if session.session_id != session_id {
        tracing::debug!(
            session_id,
            "discarding XMP save result for a replaced edit session"
        );
        return false;
    }
    session.xmp_loaded = true;
    session.xmp_load_error = None;
    session.xmp_adjustments = adjustments;
    session.xmp_render_version = render_version;
    true
}

async fn camera_preview_imported_settings(
    path: &Path,
    pool: redlnx_catalog::PgPool,
) -> Result<DevelopSettings, redlnx_catalog::CatalogError> {
    Ok(redlnx_catalog::Store::new(pool)
        .imported_master_develop_for_path(&path.to_string_lossy())
        .await?
        .map(|develop| develop.adjustments)
        .unwrap_or_else(fresh_develop_base))
}

enum CameraPreviewLensDecision {
    PassThrough,
    Warp(redlnx_common::LensSpline, bool),
    DeferToDevelop,
}

/// The develop open that follows this preview boots the library for the
/// imported master anyway (`render_session_open`), so waiting for the same
/// shared open here moves that wait ahead of the camera frame instead of
/// adding one. A library that already failed stays failed until restart.
async fn develop_library_pool() -> Option<redlnx_catalog::PgPool> {
    if let Some(pool) = super::library::library_pool_if_open() {
        return Some(pool);
    }
    if super::library::library_open_failed() {
        return None;
    }
    super::library::library_pool().await.ok()
}

/// `catalog_pool` is awaited only for a Sony or Fuji RAW whose embedded
/// distortion must be reconciled and that has no XMP sidecar.
async fn camera_preview_distortion(
    path: &Path,
    catalog_pool: impl std::future::Future<Output = Option<redlnx_catalog::PgPool>>,
) -> CameraPreviewLensDecision {
    let Some(camera) = redlnx_core::raw_processor::read_camera_preview_distortion(path) else {
        return CameraPreviewLensDecision::PassThrough;
    };
    if camera == redlnx_core::raw_processor::CameraPreviewDistortion::Unverified {
        return CameraPreviewLensDecision::DeferToDevelop;
    }
    let settings = match load_xmp(&redlnx_core::files::get_xmp_path(path)) {
        XmpLoadState::Parsed(adjustments) => *adjustments,
        XmpLoadState::Invalid(_) => fresh_develop_base(),
        XmpLoadState::Absent => {
            // Without the imported master we cannot know whether it disables
            // or replaces this correction: let the develop open paint its
            // authoritative first frame instead of guessing from defaults.
            let Some(pool) = catalog_pool.await else {
                tracing::info!(
                    "camera lens preflight deferred to developed frame: library unavailable"
                );
                return CameraPreviewLensDecision::DeferToDevelop;
            };
            match camera_preview_imported_settings(path, pool).await {
                Ok(adjustments) => adjustments,
                Err(error) => {
                    tracing::warn!(%error, "camera lens preflight deferred: catalog read failed");
                    return CameraPreviewLensDecision::DeferToDevelop;
                }
            }
        }
    };
    let lens = &settings.lens_corrections;
    let embedded_distortion = lens.enable_profile_corrections
        && lens.profile_override.is_none()
        && lens.distortion_amount > 0.0;
    match camera {
        redlnx_core::raw_processor::CameraPreviewDistortion::Unapplied(distortion) => {
            if !embedded_distortion {
                return CameraPreviewLensDecision::PassThrough;
            }
            CameraPreviewLensDecision::Warp(
                distortion.scaled((lens.distortion_amount / 100.0).clamp(0.0, 1.5)),
                lens.auto_scale,
            )
        }
        // The in-camera warp cannot be undone or rescaled from the JPEG; it
        // matches develop only at full strength with fill.
        redlnx_core::raw_processor::CameraPreviewDistortion::InCamera => {
            if embedded_distortion && lens.distortion_amount == 100.0 && lens.auto_scale {
                CameraPreviewLensDecision::PassThrough
            } else {
                CameraPreviewLensDecision::DeferToDevelop
            }
        }
        redlnx_core::raw_processor::CameraPreviewDistortion::Unverified => {
            unreachable!("deferred before settings are read")
        }
    }
}

fn warp_camera_preview_distortion(
    jpeg: &[u8],
    container_orientation: Option<u16>,
    distortion: redlnx_common::LensSpline,
    auto_scale: bool,
) -> Result<Vec<u8>, String> {
    let started = std::time::Instant::now();
    let decoded = image::load_from_memory(jpeg).map_err(|error| error.to_string())?;
    let oriented =
        redlnx_core::raw_processor::apply_exif_orientation(decoded, container_orientation);
    let rgb = oriented.to_rgb8();
    let (width, height) = rgb.dimensions();
    let decode_ms = started.elapsed().as_secs_f64() * 1_000.0;
    let mut pixels = LinearImage {
        width,
        height,
        // Geometry only: interpolate the display-encoded camera pixels without
        // inventing a new camera colour transform or reapplying its Auto CA.
        pixels: rgb
            .pixels()
            .map(|pixel| pixel.0.map(|value| f32::from(value) / 255.0))
            .collect(),
    };
    let convert_ms = started.elapsed().as_secs_f64() * 1_000.0 - decode_ms;
    redlnx_render::operators::geometry::lens::apply_resolved_with_auto_scale(
        &mut pixels,
        Some(redlnx_render::operators::geometry::lens::RadialDistortion::Spline(distortion)),
        None,
        auto_scale,
    );
    let remap_ms = started.elapsed().as_secs_f64() * 1_000.0 - decode_ms - convert_ms;
    let mut bytes = Vec::with_capacity(width as usize * height as usize * 3);
    for pixel in pixels.pixels {
        bytes.extend(pixel.map(|value| (value.clamp(0.0, 1.0) * 255.0).round() as u8));
    }
    let mut jpeg = Vec::with_capacity(1 << 18);
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 85)
        .encode(&bytes, width, height, image::ExtendedColorType::Rgb8)
        .map_err(|error| error.to_string())?;
    let encode_ms = started.elapsed().as_secs_f64() * 1_000.0 - decode_ms - convert_ms - remap_ms;
    redlnx_common::trace_event!(
        "edit_cost",
        "camera-remap decode_ms={decode_ms:.2} convert_ms={convert_ms:.2} remap_ms={remap_ms:.2} encode_ms={encode_ms:.2}"
    );
    #[cfg(test)]
    println!(
        "[camera-remap] decode_ms={decode_ms:.2} convert_ms={convert_ms:.2} remap_ms={remap_ms:.2} encode_ms={encode_ms:.2}"
    );
    Ok(jpeg)
}

async fn camera_preview_bytes_with_pool(
    path_buf: PathBuf,
    catalog_pool: impl std::future::Future<Output = Option<redlnx_catalog::PgPool>>,
) -> Result<Vec<u8>, String> {
    let started_at = std::time::Instant::now();
    let preflight_started = std::time::Instant::now();
    let preview_distortion = camera_preview_distortion(&path_buf, catalog_pool).await;
    let preflight_ms = preflight_started.elapsed().as_secs_f64() * 1_000.0;
    if matches!(
        preview_distortion,
        CameraPreviewLensDecision::DeferToDevelop
    ) {
        redlnx_common::trace_event!(
            "edit_cost",
            "camera-preview deferred preflight_ms={preflight_ms:.2} ms={}",
            started_at.elapsed().as_millis()
        );
        return Ok(Vec::new());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let resolved = redlnx_core::previews::camera_preview(&path_buf);
        let kind = resolved.wire_kind();
        let (bytes, orientation) = match resolved {
            redlnx_core::previews::CameraPreview::PassThrough(jpeg) => (
                jpeg.to_vec(),
                redlnx_core::previews::container_orientation(&path_buf),
            ),
            redlnx_core::previews::CameraPreview::Reencoded(jpeg) => (jpeg, None),
            redlnx_core::previews::CameraPreview::Unavailable => (Vec::new(), None),
        };
        let warp_started = std::time::Instant::now();
        let bytes = match preview_distortion {
            CameraPreviewLensDecision::Warp(distortion, auto_scale) => {
                match warp_camera_preview_distortion(&bytes, orientation, distortion, auto_scale) {
                    Ok(corrected) => corrected,
                    Err(error) => {
                        tracing::warn!(%error, "camera lens warp failed; preserving camera JPEG");
                        bytes
                    }
                }
            }
            CameraPreviewLensDecision::PassThrough => bytes,
            CameraPreviewLensDecision::DeferToDevelop => {
                unreachable!("handled before JPEG extraction")
            }
        };
        redlnx_common::trace_event!("edit_cost", "camera-preview kind={kind} bytes={} preflight_ms={preflight_ms:.2} warp_ms={:.2} ms={}", bytes.len(), warp_started.elapsed().as_secs_f64() * 1_000.0, started_at.elapsed().as_millis());
        Ok(bytes)
    })
    .await
    .map_err(|e| format!("camera-preview task panicked: {e}"))?
}

/// The develop screen's first paint: the camera's embedded JPEG as raw bytes
/// (policy in `redlnx_core::previews::camera_preview`). An empty body means no
/// trustworthy camera frame (none in the RAW, or its lens state unknown because
/// the library could not be read); the caller then waits for the render. Not an
/// error.
///
/// Distinct from `load_embedded_preview_jpeg`, the import/viewer contract that
/// re-encodes the preview to the size its purpose asks for.
#[tauri::command]
pub async fn load_camera_preview_jpeg(path: String) -> Result<tauri::ipc::Response, String> {
    let bytes = camera_preview_bytes_with_pool(PathBuf::from(path), develop_library_pool()).await?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
pub async fn load_embedded_preview_jpeg(
    path: String,
    purpose: PreviewRequestPurpose,
) -> Result<tauri::ipc::Response, String> {
    let path_buf = PathBuf::from(&path);
    let purpose = match purpose {
        PreviewRequestPurpose::Import => redlnx_core::previews::PreviewPurpose::Import,
        PreviewRequestPurpose::Viewer => redlnx_core::previews::PreviewPurpose::Viewer {
            max_dim: super::library_previews::configured_large_target(),
        },
        PreviewRequestPurpose::FullZoom => redlnx_core::previews::PreviewPurpose::FullZoom,
        PreviewRequestPurpose::TierOne => redlnx_core::previews::PreviewPurpose::Tier1,
    };
    tauri::async_runtime::spawn_blocking(move || {
        let pixels = redlnx_core::previews::resolve(
            redlnx_core::previews::PreviewSource::new(&path_buf),
            purpose,
        )
        .map_err(|error| error.to_string())?;
        let redlnx_core::previews::PreviewPixels::DynamicImage(image) = pixels else {
            return Err("ephemeral preview unexpectedly resolved to encoded bytes".to_string());
        };
        let mut out = Vec::with_capacity(1 << 18);
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85);
        encoder
            .encode_image(&image)
            .map_err(|e| format!("embedded preview encode failed: {e}"))?;
        Ok(out)
    })
    .await
    .map_err(|e| format!("embedded-preview task panicked: {e}"))?
    .map(tauri::ipc::Response::new)
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PreviewRequestPurpose {
    Import,
    Viewer,
    FullZoom,
    TierOne,
}

/// The Calibration dropdown payload: the (smart or full) option rows plus the
/// full imported-DCP inventory size for the "Show all (N)" affordance.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraProfileOptionsPayload {
    pub options: Vec<CameraProfileBaselineOption>,
    /// Full imported-DCP inventory size — the "Show all (N)" number.
    pub total_dcp: usize,
    /// The row of the photo's current profile, compared by enum value. The UI
    /// must not match serialized strings: two encodings of one variant differ.
    pub active_id: Option<String>,
    /// Which row is the neutral baseline, so the UI does not have to guess it
    /// from a name.
    pub neutral_id: Option<String>,
    /// Product cold-start/reset choice, distinct from the neutral rendering.
    pub default_id: Option<String>,
    /// The row a photo without a sidecar opens on: the imported profile that is
    /// this body's rendering of the film simulation it was shot in. Usually
    /// `None`, which keeps the neutral cold start. A photo with a sidecar is
    /// never repositioned.
    pub preselect_id: Option<String>,
    /// The external-DCP disclosure the UI shows when an imported profile is
    /// picked. The Rust constant is the only copy of that legal wording, so it
    /// is not duplicated into the i18n catalogue.
    pub dcp_disclosure: String,
}

/// The photo-aware profile list. Presets and looks are always listed; the
/// imported DCPs (thousands of files) are filtered to names matching the EXIF
/// model (fallback: make), plus the `active` custom profile. `all=true` returns
/// every DCP.
///
/// The emitted order is the display order (see [`CameraProfileBaselineOption`]):
/// as shot, RedLnx profiles, looks, imported DCPs. `shot` and `film_simulation`
/// describe the photo as it arrived, so the camera's rendering stays listed
/// after another pick.
#[tauri::command(async)]
pub fn list_camera_profile_options(
    make: Option<String>,
    model: Option<String>,
    active: Option<CameraProfile>,
    shot: Option<CameraProfile>,
    film_simulation: Option<FilmSimulation>,
    all: Option<bool>,
) -> CameraProfileOptionsPayload {
    // The custom-profile file name, when the active profile is one: it is what
    // the smart DCP filter matches on. A preset carries no name and keeps the
    // filter to make/model.
    let active_custom_name = match &active {
        Some(CameraProfile::Custom(name)) => Some(name.clone()),
        _ => None,
    };
    let mut catalogue: Vec<CameraProfileBaselineOption> = CAMERA_PROFILE_BASELINES
        .iter()
        .map(|(id, label)| {
            profile_row(
                *id,
                *label,
                "preset",
                SECTION_PROFILES,
                serde_json::from_value(serde_json::Value::String(id.to_string()))
                    .expect("camera-profile baseline ids are enum variants"),
            )
        })
        .collect();
    // Looks are film looks; only a develop that saved one as profile lists it.
    let include_all = all.unwrap_or(false);
    catalogue.extend(
        redlnx_app::camera_looks::installed_looks()
            .into_iter()
            .filter(|look| active_custom_name.as_deref() == Some(look.id))
            .map(|look| {
                profile_row(
                    format!("look:{}", look.id),
                    look.id,
                    "look",
                    SECTION_LOOKS,
                    CameraProfile::Custom(look.id.to_string()),
                )
            }),
    );

    // Resolved before the smart filter so its row is kept like the active pick.
    let preselected_dcp = film_simulation.and_then(|simulation| {
        redlnx_app::camera_looks::camera_matched_dcp(model.as_deref(), simulation)
    });
    let preselected_name = preselected_dcp
        .as_ref()
        .and_then(|path| path.file_name())
        .map(|name| name.to_string_lossy().into_owned());
    let preselect_id = preselected_name
        .as_deref()
        .map(|name| format!("dcp:{name}"));

    let dcp_files = redlnx_app::camera_looks::imported_dcp_files();
    let total_dcp = dcp_files.len();
    let needle_model = model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);
    let needle_make = make
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);
    let needle_active = active_custom_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);

    let mut dcp_options: Vec<CameraProfileBaselineOption> = Vec::new();
    // Short display label by row id. Rows keep the whole file stem while the
    // smart filter matches make/model on it; survivors get the short label after.
    let mut dcp_labels: HashMap<String, String> = HashMap::new();
    let mut model_hits = 0usize;
    for path in dcp_files {
        let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        let Some(label) = path.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
            continue;
        };
        let haystack = label.to_lowercase();
        let is_active = needle_active
            .as_deref()
            .is_some_and(|a| name.to_lowercase() == *a || haystack == *a)
            || preselected_name.as_deref() == Some(name.as_str());
        let matches_model = needle_model
            .as_deref()
            .is_some_and(|m| contains_token(&haystack, m));
        let matches_make = needle_make
            .as_deref()
            .is_some_and(|m| contains_token(&haystack, m));
        if matches_model {
            model_hits += 1;
        }
        if include_all || is_active || matches_model || matches_make {
            let naming = redlnx_app::camera_looks::imported_dcp_naming(&path, &label);
            let id = format!("dcp:{name}");
            dcp_labels.insert(id.clone(), naming.label);
            dcp_options.push(CameraProfileBaselineOption {
                section_label: naming.group.unwrap_or_default(),
                ..profile_row(
                    id,
                    label,
                    "dcp",
                    SECTION_IMPORTED,
                    CameraProfile::Custom(name),
                )
            });
        }
    }
    // Model hits exist → drop the broader make-only matches (a whole brand can
    // be hundreds of bodies); the active pick always survives.
    if !include_all && model_hits > 0 {
        let needle_model = needle_model.as_deref().unwrap_or_default();
        dcp_options.retain(|option| {
            let haystack = option.label.to_lowercase();
            contains_token(&haystack, needle_model)
                || preselect_id.as_deref() == Some(option.id.as_str())
                || needle_active.as_deref().is_some_and(|a| {
                    haystack == *a || option.id.to_lowercase() == format!("dcp:{a}")
                })
        });
    }
    catalogue.extend(dcp_options.into_iter().map(|option| {
        CameraProfileBaselineOption {
            label: dcp_labels
                .remove(&option.id)
                .unwrap_or_else(|| option.label.clone()),
            ..option
        }
    }));
    let shot_options = as_shot_rows(
        make.as_deref(),
        film_simulation,
        shot.as_ref(),
        active.as_ref(),
        &catalogue,
    );
    if include_all
        || make
            .as_deref()
            .and_then(redlnx_common::normalize_camera_make_to_brand)
            == Some("Fujifilm")
    {
        let simulations = redlnx_common::profile_bridge::profiles_for_brand("Fujifilm")
            .into_iter()
            .filter(|profile| !shot_options.iter().any(|row| &row.profile == profile))
            .map(|profile| {
                let id = serde_json::to_value(&profile)
                    .unwrap()
                    .as_str()
                    .unwrap()
                    .to_string();
                let label = redlnx_xmp::encode_camera_profile(&profile)
                    .trim_start_matches("Camera ")
                    .to_string();
                CameraProfileBaselineOption {
                    section_label: "Fujifilm".into(),
                    ..profile_row(id, label, "preset", SECTION_PROFILES, profile)
                }
            });
        catalogue.splice(
            CAMERA_PROFILE_BASELINES.len()..CAMERA_PROFILE_BASELINES.len(),
            simulations,
        );
    }
    let options: Vec<CameraProfileBaselineOption> = shot_options
        .into_iter()
        .chain(catalogue)
        .enumerate()
        .map(|(index, option)| CameraProfileBaselineOption {
            rank: index,
            ..option
        })
        .collect();
    let active_id = active.and_then(|profile| {
        options
            .iter()
            .find(|option| option.profile == profile)
            .or_else(|| {
                let presets = options
                    .iter()
                    .position(|option| option.section == SECTION_PROFILES)?;
                equivalent_preset(&profile, &options[presets..])
            })
            .map(|option| option.id.clone())
    });
    let neutral_id = options
        .iter()
        .find(|option| option.profile == CameraProfile::AdobeNeutral)
        .map(|option| option.id.clone());
    let default_profile = DevelopSettings::user_defaults().camera_profile;
    let default_id = options
        .iter()
        .find(|option| option.profile == default_profile)
        .map(|option| option.id.clone());
    // Only announce a preselection the emitted list actually carries.
    let preselect_id = preselect_id.filter(|id| options.iter().any(|option| &option.id == id));
    CameraProfileOptionsPayload {
        options,
        total_dcp,
        active_id,
        neutral_id,
        default_id,
        preselect_id,
        dcp_disclosure: redlnx_render::operators::colour::camera_profile::DCP_DISCLOSURE_TEXT
            .to_string(),
    }
}

// =====================================================================
// Helpers
// =====================================================================

/// The "as shot" rows: the variant the file states, then the active profile
/// when the built list has no row for it.
///
/// The first comes from the photo, not the selection, so the section is stable
/// across picks. A maker variant from the sidecar counts only when its brand
/// matches the body: the develop base is `CanonStandard` on every camera.
fn as_shot_rows(
    make: Option<&str>,
    film_simulation: Option<FilmSimulation>,
    shot: Option<&CameraProfile>,
    active: Option<&CameraProfile>,
    catalogue: &[CameraProfileBaselineOption],
) -> Vec<CameraProfileBaselineOption> {
    let shot_variant = film_simulation
        .map(camera_profile_for_film_simulation)
        .or_else(|| {
            shot.filter(|profile| is_maker_variant(profile, make))
                .cloned()
        });
    let mut rows: Vec<CameraProfileBaselineOption> = Vec::new();
    for (profile, is_shot) in shot_variant
        .iter()
        .map(|profile| (profile, true))
        .chain(active.map(|profile| (profile, false)))
    {
        let already_listed = catalogue
            .iter()
            .chain(rows.iter())
            .any(|option| &option.profile == profile);
        // The active pick needs a row only to be named; one that renders as a
        // listed preset is named by that preset, not by an "as shot" duplicate.
        if already_listed || (!is_shot && equivalent_preset(profile, catalogue).is_some()) {
            continue;
        }
        if let Some(option) = active_profile_option(profile) {
            rows.push(option);
        }
    }
    rows
}

/// True when a profile is a maker's own rendering of the body that shot the
/// photo. The cross-brand DCP set and the RedLnx signatures are neither, and
/// `brand_compatible` abstains when the make cannot confirm the brand.
fn is_maker_variant(profile: &CameraProfile, make: Option<&str>) -> bool {
    let brand = redlnx_common::profile_bridge::profile_brand(profile);
    !matches!(brand, "Adobe" | "Unknown") && brand_compatible(profile, make)
}

/// The RedLnx preset a profile is only another name for (a maker's Standard,
/// the cross-brand Color, a Camera Landscape): the same native family and no simulation
/// of its own, so both render the same pixels.
fn equivalent_preset<'a>(
    profile: &CameraProfile,
    catalogue: &'a [CameraProfileBaselineOption],
) -> Option<&'a CameraProfileBaselineOption> {
    use redlnx_render::operators::colour::camera_profile::{UiSelection, camera_profile_to_ui};
    if redlnx_render::operators::film_simulation::film_sim_from_camera_profile(profile).is_some() {
        return None;
    }
    let ui = camera_profile_to_ui(profile);
    if matches!(ui, UiSelection::Custom(_) | UiSelection::ExternalDcp(_)) {
        return None;
    }
    catalogue[..CAMERA_PROFILE_BASELINES.len().min(catalogue.len())]
        .iter()
        .find(|option| camera_profile_to_ui(&option.profile) == ui)
}

/// `needle` as a whole word of `haystack`: "x-h2" names "fujifilm x-h2 standard"
/// but not the X-H2S's "fujifilm x-h2s standard".
fn contains_token(haystack: &str, needle: &str) -> bool {
    haystack.match_indices(needle).any(|(at, _)| {
        let before = haystack[..at].chars().next_back();
        let after = haystack[at + needle.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

/// The row that names the active profile when the built list has none: unit
/// variants outside `CAMERA_PROFILE_BASELINES` (maker looks such as
/// `FujifilmClassicChrome`). `Custom` is covered by the look/DCP rows, and a
/// missing `Custom` file is a genuine "not installed".
fn active_profile_option(profile: &CameraProfile) -> Option<CameraProfileBaselineOption> {
    let serde_json::Value::String(id) = serde_json::to_value(profile).ok()? else {
        return None;
    };
    Some(profile_row(
        id.clone(),
        // The variant name is a Rust identifier: a third-party brand token in
        // it never reaches the dropdown label.
        redlnx_app::camera_looks::sovereign_profile_label(&spaced_variant_name(&id)),
        "preset",
        SECTION_AS_SHOT,
        profile.clone(),
    ))
}

/// `FujifilmClassicChrome` -> `Fujifilm Classic Chrome`: a space at every
/// lower->upper boundary. Same rule the film-simulation readout applies UI-side,
/// so the two labels for one shot read alike.
fn spaced_variant_name(id: &str) -> String {
    let mut out = String::with_capacity(id.len() + 4);
    let mut prev_lower = false;
    for ch in id.chars() {
        if prev_lower && ch.is_uppercase() {
            out.push(' ');
        }
        prev_lower = ch.is_lowercase();
        out.push(ch);
    }
    out
}

/// JPEG-encode a render::LinearImage for the webview: sRGB-encoded with the
/// export's static dither, so the editor frame shows no 8-bit bands the
/// exported file does not have.
pub(crate) fn encode_linear_image_jpeg(
    image: &LinearImage,
    quality: u8,
) -> Result<Vec<u8>, String> {
    let rgb = redlnx_render::pipeline::to_output_u8_dithered(
        image,
        redlnx_render::color::OutputProfile::Srgb,
    );
    let (w, h) = (rgb.width(), rgb.height());
    redlnx_core::preview_jpeg::encode_rgb8(rgb.as_raw(), w, h, quality)
        .map_err(|error| format!("JPEG encode failed: {error}"))
}

#[cfg(test)]
#[path = "manual_edit_tests.rs"]
pub(super) mod tests;
