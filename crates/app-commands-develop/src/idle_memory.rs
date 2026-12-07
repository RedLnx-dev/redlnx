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
// What the develop keeps warm goes back once the user stops using it: the
// photo it left, the models, the device caches. Memory pressure reclaims the
// same caches for a waiter; this lets them go at rest too, so an app left in
// the library or alone sits near its startup footprint.

use std::time::Duration;

use redlnx_app::governor::{Activity, governor};
use redlnx_common::resource_budget::{Part, vram};
use tauri::{AppHandle, Manager};

use crate::state::AppState;

/// Develop closed: past this the last photo's session, the develop models and
/// the device caches go. Within it, reopening finds them warm.
const LIBRARY_MARGIN: Duration = Duration::from_secs(30);
/// No input at all, develop open or not: the app was left alone and keeps
/// nothing, search included.
const AWAY_MARGIN: Duration = Duration::from_secs(300);
const TICK: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Rest {
    Working,
    Library,
    Away,
}

pub fn spawn(app: AppHandle) {
    std::thread::Builder::new()
        .name("idle-memory".to_string())
        .spawn(move || {
            let mut released = Rest::Working;
            loop {
                std::thread::sleep(TICK);
                let rest = rest(&app.state::<AppState>());
                if rest == Rest::Working {
                    released = Rest::Working;
                } else if rest > released {
                    release(&app.state::<AppState>(), rest);
                    released = rest;
                }
            }
        })
        .map_err(|error| tracing::error!(%error, "idle memory thread failed"))
        .ok();
}

fn rest(state: &AppState) -> Rest {
    let status = governor().status();
    // A running job keeps what it uses; once it ends the rest counts again.
    if status.foreground || status.active_jobs > 0 || status.activity == Activity::Active {
        return Rest::Working;
    }
    let idle = Duration::from_secs(status.idle_seconds);
    // A photo swap closes one session before the next is in place, holding
    // the navigation turn throughout: the develop is still open then.
    let develop = develop_open(state) || state.develop_navigation.try_turn().is_none();
    if idle >= AWAY_MARGIN {
        Rest::Away
    } else if idle >= LIBRARY_MARGIN && !develop {
        Rest::Library
    } else {
        Rest::Working
    }
}

fn develop_open(state: &AppState) -> bool {
    state
        .render_session
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_some()
}

fn release(state: &AppState, rest: Rest) {
    // An open holds the navigation turn from its decode until its session is
    // in place, so with the turn and no session the develop is truly closed.
    let left = state.develop_navigation.try_turn().and_then(|_turn| {
        (!develop_open(state))
            .then(|| {
                state
                    .manual_edit
                    .0
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .take()
            })
            .flatten()
    });
    let session = left.is_some();
    drop(left);
    let keep: &[&str] = match rest {
        Rest::Away => &[],
        _ => &[redlnx_ml::SEARCH_MODEL_FAMILY],
    };
    let models = redlnx_ml::release_idle_models(keep);
    // A need of zero empties the caches that hold memory for their own sake
    // (planes, prebuilt bases, idle denoise sessions); the model reclaimers
    // give a session up only for a real need, and models went above.
    for part in [Part::Render, Part::Preview, Part::Onnx] {
        vram(part).reclaim(0);
    }
    // TensorRT-RTX keeps the released sessions' memory in its own pool until
    // a Run asks for it back. Only at rest: under pressure the trim would
    // slow the mask that waits.
    redlnx_ml::tensorrt_rtx::release_pool();
    #[cfg(feature = "gpu")]
    drop(redlnx_render::gpu::context::pause_for_external_compute());
    redlnx_common::trace_event!(
        "idle_release",
        "away={} session={} models={}",
        rest == Rest::Away,
        session,
        models
    );
}
