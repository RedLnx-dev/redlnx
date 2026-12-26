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
// RenderSession facade: the Tauri side of the `redlnx_engine::render_session`
// actor, the only UI entry to the interactive develop render.
//
// The engine owns pacing, coalescing and generations. The frame module
// coordinates source/base preparation, checkpoint rendering and presentation;
// commands publish complete snapshots and manage the session lifecycle.

use crate::state::AppState;
use crate::tauri_commands::base_identity::BakedIdentity;
use crate::tauri_commands::develop_frame_payload::DevelopFramePayload;
use crate::tauri_commands::manual_edit::{EditPhotoMetadata, EditSession, MaskProducerStatus};
use backend::{
    bayer_refine_needed, chained_baseline_region, develop_refine_plan, presentation_demand,
};
use checkpoints::CheckpointContext;
use redlnx_common::DevelopSettings;
use redlnx_engine::render_session::{BackendTimings, CancelToken, RenderKind, RenderSession};
use serde::Deserialize;
use std::sync::Mutex;
use tauri::Manager;
use tauri::{AppHandle, State};
use timing::timed_clone;

#[path = "render_session_base.rs"]
mod base_selection;

#[path = "render_session_interaction.rs"]
mod interaction;

#[path = "render_session_open.rs"]
pub(crate) mod opening;

#[path = "render_session_prebuild.rs"]
mod prebuild;

#[path = "render_session_output.rs"]
mod output;

#[path = "render_session_region.rs"]
mod region;

#[path = "render_session_source.rs"]
mod source;

#[path = "render_session_backend.rs"]
mod backend;

#[path = "render_session_checkpoints.rs"]
mod checkpoints;

#[path = "render_session_events.rs"]
mod events;

#[path = "render_session_frame.rs"]
mod frame;

#[path = "render_session_looks.rs"]
mod looks;

#[path = "render_session_timing.rs"]
mod timing;

#[path = "render_session_base_build.rs"]
mod base_build;

#[path = "render_session_snapshot.rs"]
mod snapshot;

#[path = "render_session_chain.rs"]
mod chain;

#[path = "render_session_prefix.rs"]
mod prefix;

#[path = "render_session_display.rs"]
mod display;

#[path = "render_session_display_region.rs"]
mod display_region;

pub use backend::DevelopBackend;
pub(crate) use backend::viewport_refine_max_dim;
pub use prebuild::reclaim_device_caches;

/// The editor's transient planes draw on the RAM preview part.
fn preview_memory() -> &'static redlnx_common::resource_budget::Pool {
    redlnx_common::resource_budget::ram(redlnx_common::resource_budget::Part::Preview)
}

// =====================================================================
// Render tier policy, internal to this backend: the contract names no
// resolutions, so these numbers can change without touching its invariants.
// =====================================================================

/// Idle / release long side.
pub(crate) const IDLE_MAX_DIM: u32 = 2048;
/// Whole-frame quality tiers used when the native presenter outgrows the idle
/// preview. Each step has enough headroom to absorb the small viewport changes
/// of a trackpad pinch without jumping straight to the sensor's native size.
const VIEWPORT_REFINE_MAX_DIMS: [u32; 5] = [2560, 3072, 4096, 5120, 6144];
/// Long side while a non-tonal slider is being dragged (~40% of the idle
/// pixels through the chain).
const INTERACTIVE_MAX_DIM: u32 = 1280;
/// Long side of the provisional first paint, shown while the reference base
/// is still being built. No drag maps here: a lower drag tier is not a remedy
/// for a slow lever.
const PROVISIONAL_MAX_DIM: u32 = 640;

// =====================================================================
// Watch payload + frame
// =====================================================================

/// The complete immutable edit-state snapshot the JS client publishes on
/// every input (inv. 3: whole state, never a delta). The client sends facts
/// (which slider is dragging, full-res wanted); the resolution tier they map
/// to is decided here.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevelopEditState {
    pub adjustments: DevelopSettings,
    /// Revisions of the session's external look slots, whose pixels are not
    /// carried in this snapshot but still invalidate an otherwise equal edit.
    #[serde(default)]
    pub look_version: u64,
    #[serde(default)]
    pub active_look_pack: Option<String>,
    /// Opt-in display colour management (view-only transform before encode).
    #[serde(default)]
    pub display_cm: bool,
    /// AI Raw Denoise strength, `0..=100`. Session-only and spatial-lazy: a
    /// drag keeps the last baked base; release rebuilds it on GPU.
    #[serde(default)]
    pub denoise_strength: f32,
    /// `lr_seam` v1 toggle: off unless the snapshot asks for the translated
    /// render view.
    #[serde(default)]
    pub lr_seam_v1: bool,
    #[serde(default)]
    pub baseline_hold: bool,
    /// The crop tool holds the viewer: the frame renders whole (crop widened,
    /// straighten kept) because the overlay addresses fractions of the whole
    /// picture. Only this render's copy of the crop is widened.
    #[serde(default)]
    pub crop_tool: bool,
    /// The crop tool's canvas, `[left, top, right, bottom]` in fractions of the
    /// frame: past it by the room the viewer leaves around. `None` = the frame.
    #[serde(default)]
    pub crop_window: Option<[f32; 4]>,
    /// The slider field currently being dragged (`None` = not dragging).
    /// Tier mapping is backend policy: every lever → INTERACTIVE_MAX_DIM, or
    /// the idle tier when the resident checkpoint serves the drag.
    #[serde(default)]
    pub drag: Option<String>,
    /// Full-native quality at the photo's native long side. Explicit zoom
    /// requests it directly; the actor also derives it from `refine_eligible`
    /// after a user edit settles.
    #[serde(default)]
    pub full_res: bool,
    /// The explicit zoom's native-quality intent, kept across the preview-first
    /// tier mapping: the snapshot emits at 2048 and the actor arms the native
    /// pass with delay 0 right after.
    #[serde(default)]
    pub full_res_immediate: bool,
    /// Actor-owned whole-frame target for a viewport quality refine, derived
    /// from physical display demand. Never accepted from JS.
    #[serde(skip)]
    refine_max_dim: Option<u32>,
    /// Actor-owned viewport region for a quality refine: the visible canvas
    /// rectangle when the viewport edge asked. Never accepted from JS.
    #[serde(skip)]
    refine_region: Option<crate::native_preview_presenter::ViewportRegionRequest>,
    /// Actor-owned: this pass only builds and caches the tier's canvas
    /// checkpoints after a region was developed without them, and presents
    /// nothing. Never accepted from JS.
    #[serde(skip)]
    warm_checkpoints: bool,
    /// Actor-owned: this pass only builds the native base and keeps it for
    /// the first 1:1 zoom (`render_session_prebuild`), and presents nothing.
    /// Never accepted from JS.
    #[serde(skip)]
    prebuild_base: bool,
    /// Actor-owned: this warm pass is the rest's native chain, built only while
    /// the device token is free. Never accepted from JS.
    #[serde(skip)]
    prebuild_warm: bool,
    /// Actor-owned: the baseline render a chained baseline region refines.
    /// `None` = the render's own edit is the baseline. Never accepted from JS.
    #[serde(skip)]
    baseline_revision: Option<u64>,
    /// The current snapshot contains a user pixel edit worth refining
    /// after its idle preview. Merely opening or navigating never does.
    #[serde(default)]
    pub refine_eligible: bool,
}

/// A settled quality refine the backend hands to the actor: the refined
/// snapshot plus the pacing delay (0 for viewport demand or explicit zoom,
/// the idle window for a settled edit).
pub struct DeferredFullRefine {
    pub state: DevelopEditState,
    pub delay_ms: u64,
}

const WHOLE_FRAME: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

/// The canvas of the open crop tool, `None` with the tool closed.
pub(crate) fn crop_canvas(open: bool, window: Option<[f32; 4]>) -> Option<[f32; 4]> {
    open.then(|| window.unwrap_or(WHOLE_FRAME))
}

impl DevelopEditState {
    pub(crate) fn crop_canvas(&self) -> Option<[f32; 4]> {
        crop_canvas(self.crop_tool, self.crop_window)
    }
}

/// The crop tool needs the full, unconstrained warped canvas so its overlay's
/// fractions address the same source coordinates as the persisted crop. A
/// canvas past the frame is a window on the warp, not a cut of it.
fn widen_crop_to_canvas(transform: &mut redlnx_common::TransformSettings, canvas: [f32; 4]) {
    let [left, top, right, bottom] = canvas;
    transform.crop.left = left;
    transform.crop.top = top;
    transform.crop.right = right;
    transform.crop.bottom = bottom;
    transform.crop.enabled = canvas == WHOLE_FRAME;
    transform.crop.constrain_to_image = false;
}

pub(crate) fn prepare_effective_preview_adjustments(
    source: &DevelopSettings,
    lr_seam_v1: bool,
    crop_canvas: Option<[f32; 4]>,
) -> (DevelopSettings, Option<redlnx_render::PostLut>) {
    let mut adjustments = if lr_seam_v1 {
        redlnx_engine::lr_seam::translate_for_render(
            source,
            redlnx_engine::lr_seam::SeamVersion::V1Calibrated,
        )
        .0
    } else {
        source.clone()
    };
    if let Some(canvas) = crop_canvas {
        widen_crop_to_canvas(&mut adjustments.transform, canvas);
    }
    let camera_look = redlnx_app::camera_looks::prepare_camera_look(&mut adjustments);
    // The staged preview renders from these adjustments without binding them
    // itself: a measured film look binds here, as the export binds it.
    let adjustments = redlnx_render::operators::dcp::bind_look(&adjustments, None).into_owned();
    (adjustments, camera_look)
}

/// One rendered frame as handed to the emitter.
pub struct DevelopFrame {
    pub payload: DevelopFramePayload,
    pub width: u32,
    pub height: u32,
    pub full_res: bool,
    pub warning: Option<String>,
    /// AI denoise failed and the frame was rendered without it; the cause is
    /// in the log, the client names the outcome in its own language.
    pub denoise_unavailable: bool,
    /// The tier this frame was rendered at (long side in px). The client cannot
    /// derive it; a tier change is presented as a crossfade, a repaint as a swap.
    pub max_dim: u32,
    /// The canvas/region this frame covers when it is a viewport refinement of
    /// an already-presented full canvas. `None` = the buffer is the whole
    /// canvas, the ordinary frame.
    pub region: Option<PreviewRegion>,
    /// Fresh NR plane awaiting deferred persistence, admitted by the emitter
    /// only after this frame was delivered.
    pub pending_collateral:
        Option<std::sync::Arc<redlnx_render::denoise_plane::PendingDenoiseCollateral>>,
    /// Scope buckets binned on the CPU, only when this frame will not reach a
    /// device (the native path bins the texture it presents), so the compressed
    /// fallback keeps its scopes.
    pub scope_readout: Option<redlnx_render::scope_readout::ScopeReadout>,
    /// This frame's denoise is provisional: the deferred pass re-renders the
    /// tier with the finalised Bayer-level plane (~3 s measured). The client
    /// keeps the camera preview meanwhile instead of fading to this frame.
    pub nr_pending: bool,
    pub provisional: bool,
    pub producer_adjustments: Option<DevelopSettings>,
    /// Rendered from the baseline adjustments for the before/after view: the
    /// presenter parks it beside the edit instead of replacing it. Carries the
    /// revision of the baseline render it belongs to, so a region refinement
    /// lands only on its own baseline canvas.
    pub baseline: Option<u64>,
}

enum DevelopedTerminal {
    #[cfg(feature = "gpu")]
    Resident(redlnx_render::presenter::DisplayReadyGpuFrame),
    Host(redlnx_render::pipeline::LinearImage),
}

impl DevelopedTerminal {
    fn dimensions(&self) -> (u32, u32) {
        match self {
            #[cfg(feature = "gpu")]
            Self::Resident(frame) => (frame.key().width, frame.key().height),
            Self::Host(image) => (image.width, image.height),
        }
    }
}

#[cfg(feature = "gpu")]
fn preview_frame_key(
    photo_path: &std::path::Path,
    cancel: &CancelToken,
    native_density: bool,
    width: u32,
    height: u32,
    base_long: u32,
) -> redlnx_render::presenter::PreviewFrameKey {
    redlnx_render::presenter::PreviewFrameKey::full(
        photo_path.to_string_lossy().into_owned(),
        cancel.generation(),
        cancel.edit_id(),
        match cancel.kind() {
            RenderKind::Provisional => redlnx_render::presenter::PreviewTier::Thumbnail,
            _ if native_density => redlnx_render::presenter::PreviewTier::Full,
            _ => redlnx_render::presenter::PreviewTier::Progressive2048,
        },
        width,
        height,
    )
    .with_base_long(base_long)
}

/// The canvas/region a frame was cut from. `None` on a frame = the buffer is
/// the whole canvas.
#[derive(Clone, Copy, Debug)]
pub struct PreviewRegion {
    pub canvas: (u32, u32),
    pub region: redlnx_render::frame_context::FrameRegion,
}

// =====================================================================
// Real backend
// =====================================================================

/// The AppState slot holding the live actor (one session per open photo,
/// inv. 1 — open replaces it wholesale after closing the previous one).
pub(crate) type RenderSessionSlot = Mutex<Option<RenderSession<DevelopBackend>>>;

// =====================================================================
// Tauri commands (thin)
// =====================================================================

/// Open a photo for interactive develop: close the previous session (inv. 9:
/// drop with awaited cancellation, then create), decode and cache the RAW,
/// start the actor, and return the bootstrap metadata.
///
/// The decode runs on a blocking thread, or is skipped when the neighbour
/// prefetch already produced the frame. Each leg is timed into `open-cost`.
///
/// Supersede (`develop_navigation`): the open claims the newest navigation
/// generation and checks its token before each leg, so queued opens from a
/// held arrow key serialize before the decode and only the newest proceeds.
/// `Ok(None)` is that supersede, not an error: a newer open owns the screen.
#[tauri::command]
pub async fn open_render_session(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<Option<EditPhotoMetadata>, String> {
    // Tauri builds a command's future on the IPC thread, the main thread on
    // Windows with its 1 MB stack, which this future overflows: box it.
    Box::pin(opening::open(app, state, path)).await
}

/// Close the develop session: drop the actor, awaiting the cooperative
/// cancellation of any in-flight render (inv. 9).
#[tauri::command]
pub async fn close_render_session(state: State<'_, AppState>) -> Result<(), String> {
    let navigation = state.develop_navigation.claim();
    let Some(_turn) = state.develop_navigation.wait_turn(&navigation).await else {
        return Ok(());
    };
    // The publish runs on in the background: closing does not wait for it.
    let _ = drain_render_session(&state).await;
    Ok(())
}

/// How long exit waits for the in-flight render to reach its seam. A render
/// that never returns would keep the process alive with no window, and the
/// single-instance plugin hands every later launch to that process.
const SHUTDOWN_GRACE: std::time::Duration = std::time::Duration::from_secs(10);

pub async fn shutdown_render_session(state: &AppState) {
    // Which wait ran out: an open holding the navigation turn, or the
    // in-flight render the session close awaits and the publish after it.
    let turned = std::sync::atomic::AtomicBool::new(false);
    let drain = async {
        let _turn = state.develop_navigation.shutdown().await;
        turned.store(true, std::sync::atomic::Ordering::Relaxed);
        // The publish reads the catalog, which the exit closes after this.
        match drain_render_session(state).await {
            Some(publish) => publish.await,
            None => Ok(()),
        }
    };
    match tokio::time::timeout(SHUTDOWN_GRACE, drain).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => {
            tracing::error!(%error, "could not drain render session during shutdown");
        }
        Err(_) => tracing::error!(
            grace_s = SHUTDOWN_GRACE.as_secs(),
            waiting_for = if turned.load(std::sync::atomic::Ordering::Relaxed) {
                "the in-flight render or its preview publish"
            } else {
                "an open holding the navigation turn"
            },
            "render session did not drain within the grace; exiting anyway"
        ),
    }
}

/// Closes the session and returns the preview publish that leaving it started.
async fn drain_render_session(state: &AppState) -> Option<tauri::async_runtime::JoinHandle<()>> {
    #[cfg(feature = "gpu")]
    state.native_preview.close();
    state.scopes.clear();
    // The session is the only consumer of a prefetched neighbour: closing it
    // invalidates the pending jobs before their next decode and releases the
    // frames they left behind.
    state.develop_prefetch.clear();
    let previous = state
        .render_session
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .take();
    if let Some(session) = previous {
        session.close().await;
    }
    crate::tauri_commands::develop_preview::publish_if_dirty(state)
}

/// Publish a new edit-state snapshot to the actor's 1-slot mailbox. Fire and
/// forget: frames come back on the subscribed raw frame channel.
#[tauri::command]
pub fn set_render_state(
    state: State<'_, AppState>,
    edit_state: DevelopEditState,
    force: Option<bool>,
) -> Result<(), String> {
    if state.develop_navigation.is_closing() {
        return Ok(());
    }
    // A develop drag is user activity: keep background pools tightened.
    redlnx_app::governor::governor().touch_input();
    // A zoom request is a quality escalation, not a render tier: publish the
    // 2048 snapshot first and let the actor's full-res refine follow, so a
    // slider release while zoomed does not block the first preview on native work.
    let edited = edit_state.refine_eligible && !edit_state.baseline_hold;
    let edit_state = normalize_interactive_state(edit_state);
    // Remember the latest snapshot: out-of-band session mutations (the
    // semantic-mask producer binding rasters) re-publish it to repaint the
    // open photo without waiting for the next user input.
    let mut awaits_frame = false;
    if !edit_state.baseline_hold
        && let Ok(mut last) = state.last_develop_state.lock()
    {
        awaits_frame = last.as_ref().is_none_or(|last| {
            last.crop_canvas() != edit_state.crop_canvas()
                || last.adjustments != edit_state.adjustments
        });
        *last = Some(edit_state.clone());
    }
    crate::tauri_commands::mask_producer::invalidate_geometry_for_edit(
        &state,
        &edit_state.adjustments,
    )?;
    let initial_provisional = {
        let mut guard = state
            .manual_edit
            .0
            .lock()
            .map_err(|_| "manual-edit session lock poisoned")?;
        let session = guard
            .as_mut()
            .ok_or_else(|| "no photo loaded — open a render session first".to_string())?;
        // Marked at the edit, not at its save: a photo left before the autosave
        // is saved once its session is gone.
        session.preview_dirty |= edited;
        session.preview_settled &= !awaits_frame;
        session.take_initial_provisional()
    };
    let guard = state
        .render_session
        .lock()
        .map_err(|_| "render-session slot poisoned")?;
    let session = guard
        .as_ref()
        .ok_or_else(|| "no render session open — call open_render_session first".to_string())?;
    if force.unwrap_or(false) {
        session.invalidate();
    }
    if initial_provisional {
        session.set_initial(edit_state);
    } else {
        session.set(edit_state);
    }
    Ok(())
}

fn normalize_interactive_state(mut state: DevelopEditState) -> DevelopEditState {
    if state.full_res {
        // Emit the interactive tier now and carry the zoom intent, so the actor
        // arms the native pass with delay 0 right after (not behind REFINE_IDLE_MS).
        state.full_res = false;
        state.full_res_immediate = true;
        state.refine_eligible = true;
    }
    state
}

fn bayer_refine_base_reusable(
    kind: RenderKind,
    status: redlnx_render::operators::ai_denoise_bayer::BayerRefineStatus,
) -> bool {
    kind != RenderKind::DenoisePlane
        || status != redlnx_render::operators::ai_denoise_bayer::BayerRefineStatus::Pending
}

/// Bump the session generation without new state: an in-flight render dies at
/// its next seam and its frame is dropped at the emit-gate. For session-side
/// mutations (lens override) that invalidate the cached bases and are
/// immediately followed by a `set_render_state` from the store update.
pub(crate) fn invalidate_render_session(state: &AppState) {
    if let Ok(guard) = state.render_session.lock()
        && let Some(session) = guard.as_ref()
    {
        session.invalidate();
    }
}

pub(crate) fn republish_after_raster_bind(app: &AppHandle, photo_path: &std::path::Path) {
    rerender(app, Some(photo_path));
}

/// Drop the open photo's cached cuts and render its current state again;
/// `photo`: only while that photo is open.
pub(crate) fn rerender(app: &AppHandle, photo: Option<&std::path::Path>) {
    let state = app.state::<AppState>();
    {
        let Ok(mut guard) = state.manual_edit.0.lock() else {
            return;
        };
        let Some(session) = guard.as_mut() else {
            return;
        };
        if photo.is_some_and(|photo| session.photo_path != photo) {
            return;
        }
        session.invalidate_checkpoint_context();
        session.tonescale.clear();
        session.sharpening_native.clear();
    }
    invalidate_render_session(&state);

    let last = state
        .last_develop_state
        .lock()
        .ok()
        .and_then(|slot| slot.clone());
    if let Some(edit_state) = last
        && let Ok(guard) = state.render_session.lock()
        && let Some(session) = guard.as_ref()
    {
        session.set(edit_state);
    }
}

pub(crate) fn republish_latest(state: &AppState) {
    let last = state
        .last_develop_state
        .lock()
        .ok()
        .and_then(|slot| slot.clone());
    if let Some(edit_state) = last
        && let Ok(guard) = state.render_session.lock()
        && let Some(session) = guard.as_ref()
    {
        session.invalidate();
        session.set(edit_state);
    }
}

#[cfg(feature = "gpu")]
pub(crate) fn republish_for_viewport_demand(state: &AppState) {
    let region = state.native_preview.viewport_region_request();
    let last = state
        .last_develop_state
        .lock()
        .ok()
        .and_then(|slot| slot.clone())
        .and_then(|state| arm_viewport_demand(state, region));
    if let Some(edit_state) = last
        && let Ok(guard) = state.render_session.lock()
        && let Some(session) = guard.as_ref()
    {
        session.set(edit_state);
    }
}

/// A viewport asking another region or density of the edit on screen: refine
/// that edit rather than republish it, since a new edit lays a base of a new
/// revision and drops the composed region. While the newest edit has no frame
/// yet the actor refuses the refine and the edit is republished armed.
#[cfg(feature = "gpu")]
pub(crate) fn refine_for_viewport_demand(state: &AppState) {
    submit_viewport_demand(state, true, false);
}

/// `whole_frame`: the edit's refine develops the whole canvas at the view's
/// density instead of its region (`ViewportFollowUp::WholeFrame`).
#[cfg(feature = "gpu")]
fn submit_viewport_demand(state: &AppState, republish_pending_edit: bool, whole_frame: bool) {
    let region = (!whole_frame)
        .then(|| state.native_preview.viewport_region_request())
        .flatten();
    let demand = presentation_demand(state);
    let Some((native_long, subject_producer_in_flight, bayer_status)) = ({
        let guard = state.manual_edit.0.lock().ok();
        guard
            .as_ref()
            .and_then(|guard| guard.as_ref())
            .map(|session| {
                (
                    session.frame.width.max(session.frame.height) as u32,
                    session
                        .mask_producer_status
                        .lock()
                        .map(|status| matches!(*status, MaskProducerStatus::InFlight))
                        .unwrap_or(false),
                    session
                        .preview_base
                        .as_ref()
                        .map(|base| base.bayer_refine_status),
                )
            })
    }) else {
        return;
    };
    // Resolved before the actor's slot is held: it reads the session and the
    // presenter.
    let baseline = chained_baseline_region(state);
    let edit_visible = state.native_preview.compare_shows_edit();
    let mut asked = false;
    let mut edit_owed = false;
    if let Ok(guard) = state.render_session.lock()
        && let Some(session) = guard.as_ref()
    {
        session.refine_current(|current| {
            asked = true;
            // The newest snapshot is the before/after baseline: refine its own
            // region. The edit, when it owes one too, is published again and
            // its refine chains the baseline's region after its own.
            if current.baseline_hold {
                edit_owed = region.is_some();
                return baseline.filter(|_| !edit_owed);
            }
            // The before alone on screen: only the baseline has a view to refine.
            if !edit_visible {
                return baseline;
            }
            // The denoise plane finalisation is that edit's own next pass.
            if bayer_refine_needed(current, bayer_status) {
                return None;
            }
            let mut edit = current.clone();
            edit.full_res = false;
            edit.full_res_immediate = false;
            edit.refine_max_dim = None;
            edit.refine_region = None;
            arm_viewport_demand(edit, region)
                .and_then(|armed| {
                    develop_refine_plan(&armed, native_long, subject_producer_in_flight, demand)
                })
                .map(|plan| plan.state)
                .or(baseline)
        });
    }
    if (!asked && republish_pending_edit) || edit_owed {
        republish_for_viewport_demand(state);
    }
}

/// Ask the settled session to refine the region the second window zoomed into,
/// without disturbing the main viewer's parked frame.
#[cfg(feature = "gpu")]
pub fn refine_for_second_window(state: &AppState) {
    let Some((native_long, subject_producer_in_flight, bayer_status)) = ({
        let guard = state.manual_edit.0.lock().ok();
        guard
            .as_ref()
            .and_then(|guard| guard.as_ref())
            .map(|session| {
                (
                    session.frame.width.max(session.frame.height) as u32,
                    session
                        .mask_producer_status
                        .lock()
                        .map(|status| matches!(*status, MaskProducerStatus::InFlight))
                        .unwrap_or(false),
                    session
                        .preview_base
                        .as_ref()
                        .map(|base| base.bayer_refine_status),
                )
            })
    }) else {
        return;
    };
    if let Ok(guard) = state.render_session.lock()
        && let Some(session) = guard.as_ref()
    {
        session.refine_current(|current| {
            if bayer_refine_needed(current, bayer_status) {
                return None;
            }
            backend::second_region_refine(state, current, native_long, subject_producer_in_flight)
        });
    }
}

fn arm_viewport_demand(
    mut state: DevelopEditState,
    region: Option<crate::native_preview_presenter::ViewportRegionRequest>,
) -> Option<DevelopEditState> {
    if state.full_res_immediate {
        return None;
    }
    state.full_res = false;
    state.full_res_immediate = true;
    state.refine_eligible = true;
    state.refine_region = region;
    Some(state)
}

// =====================================================================
// The render itself
// =====================================================================

#[cfg(test)]
#[path = "render_session_tests.rs"]
mod tests;
