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
// What the rest below 1:1 builds for the first 1:1 zoom of the open photo:
// the whole native chain (committed and cached like the zoom's own warm pass,
// display analysis included), or only its base, kept aside, so the zoom skips
// the CFA upload, the raw corrections and the demosaic. Which one, if any, is
// the quota's call: the chain must run unbanded in the render part and fit the
// session cache, the base must build unbanded and its frame fit the preview
// part, and the device must hold what stays, so a machine with a small share
// or a device the models fill builds less or nothing. A model about to run on
// a pressed device takes what was built back.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Once, OnceLock, PoisonError};

use redlnx_common::resource_budget::{self, Part, Permit, need};
use tauri::{AppHandle, Manager};

use super::interaction::BaseBuild;
use crate::state::AppState;
use crate::tauri_commands::manual_edit::{EditSession, MaskProducerStatus};

/// Rest on the photo before the base is built: past the 2.0-2.5 s dwell of
/// stepping through a collection and the 3 s of the edit refine
/// (`REFINE_IDLE_MS`), so navigation never builds one.
pub(super) const NATIVE_BASE_IDLE_MS: u64 = 4000;

pub(super) struct Prebuilt {
    pub(super) build: Box<BaseBuild>,
    pub(super) max_dim: u32,
    pub(super) base: Arc<redlnx_render::PreviewBase>,
    _held: Permit,
}

/// One slot, the open photo's base. Its frame holds MiB of the preview device
/// part; a waiter on that part drops it before anything else of the part.
static PREBUILT: Mutex<Option<Prebuilt>> = Mutex::new(None);

fn slot() -> MutexGuard<'static, Option<Prebuilt>> {
    PREBUILT.lock().unwrap_or_else(PoisonError::into_inner)
}

fn reclaim(_need: u64) {
    if slot().take().is_some() {
        redlnx_common::trace_event!("prebuild", "native base prebuild released for a waiter");
    }
}

/// The app whose open photo a pressed device takes caches from, set by the
/// develop backend's first render.
static APP: OnceLock<AppHandle> = OnceLock::new();

pub(super) fn install(app: &AppHandle) {
    if APP.set(app.clone()).is_ok() {
        #[cfg(feature = "gpu")]
        {
            redlnx_render::gpu::context::on_recovered(after_device_loss);
            resource_budget::vram(Part::Preview).register_reclaimer(|_| {
                if let Some(app) = APP.get() {
                    app.state::<AppState>()
                        .native_preview
                        .reclaim_region_history();
                }
            });
        }
    }
}

/// Sent once the render gave up on the GPU after repeated device losses: it
/// stays on the CPU until the app restarts, which the UI offers.
#[cfg(feature = "gpu")]
const RENDER_ON_CPU_EVENT: &str = "render-on-cpu";

/// The render device was lost and replaced (or the CPU path took over): the
/// idle models let their sessions go, so the next run opens them on the new
/// device, and the editor renders again what it shows.
#[cfg(feature = "gpu")]
fn after_device_loss() {
    redlnx_ml::release_idle_models(&[]);
    if let Some(app) = APP.get() {
        if redlnx_render::gpu::context::on_cpu_until_restart()
            && let Err(error) = tauri::Emitter::emit(app, RENDER_ON_CPU_EVENT, ())
        {
            tracing::warn!(%error, "render on the CPU not reported to the UI");
        }
        super::rerender(app, None);
    }
}

/// Registered on the device ONNX part ahead of the idle models. A model about
/// to run past the user's share of the driver's budget takes back the render's
/// unseen device caches: the plane stash, the kept base, and every cached tier
/// above the shown whole-frame tier (the prebuilt native chain included). The
/// preview base stays, since lower tiers derive from it. A need of zero leaves
/// them.
pub fn reclaim_device_caches(need: u64) {
    if need == 0 || resource_budget::device_pressed(need) != Some(true) {
        return;
    }
    for part in [Part::Render, Part::Preview] {
        resource_budget::vram(part).reclaim(need);
    }
    let Some(app) = APP.get() else {
        return;
    };
    let state = app.state::<AppState>();
    // Read before the session is taken: no lock nests under it here.
    let demand = super::presentation_demand(&state).unwrap_or(0);
    // A render holding the session is never waited on.
    let Ok(mut guard) = state.manual_edit.0.try_lock() else {
        return;
    };
    let Some(session) = guard.as_mut() else {
        return;
    };
    let shown = super::viewport_refine_max_dim(
        session.frame.width.max(session.frame.height) as u32,
        demand,
    );
    let before = session.cache_bytes();
    if session.evict_tiers_above(shown) {
        redlnx_common::trace_event!(
            "edit_cache",
            "shown={} need_mib={} before_mb={} after_mb={}",
            shown,
            need >> 20,
            before >> 20,
            session.cache_bytes() >> 20
        );
    }
}

/// Bounds the idle models one release lets go: a cache another thread loads
/// again meanwhile must not keep the loop going.
const MAX_IDLE_RELEASES: usize = 16;

/// A release is running; a render that finds one leaves the job to it.
static RELEASING: AtomicBool = AtomicBool::new(false);

/// What the driver's budget must leave free for the renders at the photo's
/// size: one chain run on its frame.
pub(super) fn native_chain_need(session: &EditSession) -> u64 {
    need::bytes(
        need::CHAIN,
        session.frame.width as u32,
        session.frame.height as u32,
    )
}

/// The mirror of [`reclaim_device_caches`]: a render at the photo's size takes
/// the device from idle models, which reload at their next run. While the
/// driver's budget leaves less free than the chain's run, idle models are
/// released least recently used first, and TensorRT-RTX's pool returns what a
/// released session left. Measured on an RTX 4070 (61 MP, AI NR): resident idle
/// mask sessions took the first 1:1 from 2.6 s to 9.4 s, and releasing five on
/// the render's path cost 2.3 s, so release runs on its own thread. The gate is
/// the driver's budget: the user's share flagged pressure under a 45 MP render
/// that fit.
pub(super) fn release_idle_models_for_native(session: &EditSession) {
    let need = native_chain_need(session);
    let short = move || resource_budget::device_free().is_some_and(|free| free < need);
    if !short() || RELEASING.swap(true, Ordering::AcqRel) {
        return;
    }
    let release = move || {
        let mut released = 0;
        while released < MAX_IDLE_RELEASES
            && short()
            && redlnx_ml::release_least_recent_idle_model()
        {
            released += 1;
            redlnx_ml::tensorrt_rtx::release_pool();
        }
        RELEASING.store(false, Ordering::Release);
        if released > 0 {
            redlnx_common::trace_event!(
                "idle_release",
                "released={} need_mib={}",
                released,
                need >> 20
            );
        }
    };
    // The pool's trim is a Run on TensorRT-RTX.
    if redlnx_ml::spawn_onnx_inference_thread("idle-model-release", release).is_err() {
        RELEASING.store(false, Ordering::Release);
    }
}

/// The device bytes the kept base holds and the device peak of building it.
fn needs(width: usize, height: usize) -> (u64, u64) {
    let (width, height) = (width as u32, height as u32);
    (
        need::bytes(need::FRAME, width, height),
        need::bytes(need::CFA_STAGE, width, height),
    )
}

/// What the rest before a 1:1 builds, from what the quota holds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Prebuild {
    /// The whole native chain, committed and cached as the zoom's own warm
    /// pass leaves it: the first 1:1 is the display tail of a region.
    Chain,
    /// The native base alone, kept aside for the first 1:1 to commit.
    Base,
}

/// What the rest builds for `session`'s photo, if anything: the whole chain
/// when its native run fits the render part unbanded and the session cache
/// holds a base and three checkpoints more; the base alone when its build
/// fits unbanded and its frame the preview part; nothing otherwise, or with a
/// native base already there or a mask producer running. Either only when
/// the device holds the frames it keeps within the user's share of the
/// driver's budget right now: past it they page, and the next model to run
/// takes them back ([`reclaim_device_caches`]).
pub(super) fn wanted(session: &EditSession, native_long: u32) -> Option<Prebuild> {
    let (width, height) = (session.frame.width as u32, session.frame.height as u32);
    let native_base = session.current_base_max_dim == Some(native_long);
    let device_holds = |bytes| resource_budget::device_pressed(bytes) != Some(true);
    // A native base already there (a prebuild an input superseded after its
    // base) is in `cache_bytes`: the chain adds only the three checkpoints.
    let frames = if native_base { 3 } else { 4 };
    let kept = frames * need::bytes(need::FRAME, width, height);
    let chain = resource_budget::vram(Part::Render).fits(need::bytes(need::CHAIN, width, height))
        && (session.cache_budget_bytes == 0
            || session.cache_bytes() as u64 + kept <= session.cache_budget_bytes as u64)
        && device_holds(kept);
    if producing(session) {
        return None;
    }
    // A native base is already there: the chain is warmed again only when the
    // native tonescale checkpoint is not the settled edit's (work at a lower
    // tier evicts it, an edit outdates it).
    if native_base {
        let settled = session
            .tonescale
            .iter()
            .filter(|(tier, _)| *tier < native_long)
            .max_by_key(|(tier, _)| *tier)
            .map(|(_, slot)| slot.params_hash);
        let native = session
            .tonescale
            .get(native_long)
            .filter(|slot| slot.checkpoint.is_available())
            .map(|slot| slot.params_hash);
        return (chain && settled.is_some() && native != settled).then_some(Prebuild::Chain);
    }
    if chain {
        return Some(Prebuild::Chain);
    }
    let (held, build) = needs(session.frame.width, session.frame.height);
    (!slot().as_ref().is_some_and(|prebuilt| {
        prebuilt.max_dim == native_long && prebuilt.build.matches_session(session)
    }) && resource_budget::vram(Part::Render).fits(build)
        && resource_budget::vram(Part::Preview).fits(held)
        && device_holds(held))
    .then_some(Prebuild::Base)
}

fn producing(session: &EditSession) -> bool {
    [
        &session.mask_producer_status,
        &session.sky_producer_status,
        &session.depth_producer_status,
    ]
    .into_iter()
    .any(|status| {
        status
            .lock()
            .map(|status| matches!(*status, MaskProducerStatus::InFlight))
            .unwrap_or(true)
    })
}

/// MiB of the preview device part for the base about to be built; `None` when
/// the part is taken right now.
pub(super) fn hold(session: &EditSession) -> Option<Permit> {
    static RECLAIMER: Once = Once::new();
    RECLAIMER.call_once(|| resource_budget::vram(Part::Preview).register_reclaimer(reclaim));
    let (held, _) = needs(session.frame.width, session.frame.height);
    resource_budget::vram(Part::Preview).try_acquire(held)
}

pub(super) fn keep(
    build: Box<BaseBuild>,
    max_dim: u32,
    base: Arc<redlnx_render::PreviewBase>,
    held: Permit,
) {
    *slot() = Some(Prebuilt {
        build,
        max_dim,
        base,
        _held: held,
    });
}

/// The kept base when it answers a build of `max_dim` for `session` that
/// `matches` accepts; a base of another photo or state is dropped.
pub(super) fn take(
    session: &EditSession,
    max_dim: u32,
    matches: impl Fn(&redlnx_render::PreviewBase) -> bool,
) -> Option<Prebuilt> {
    let mut slot = slot();
    let usable = slot.as_ref().map(|prebuilt| {
        prebuilt.build.matches_session(session)
            && prebuilt.build.revision == session.checkpoint_context_revision
            && matches(&prebuilt.base)
    })?;
    if !usable {
        *slot = None;
        return None;
    }
    if slot
        .as_ref()
        .is_some_and(|prebuilt| prebuilt.max_dim != max_dim)
    {
        return None;
    }
    slot.take()
}
