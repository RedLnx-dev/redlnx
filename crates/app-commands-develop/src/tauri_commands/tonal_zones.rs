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
// Tonal zones editor queries. The zone profile is the render's own weighting
// over EV; the histogram is the EV plane the zones read, measured on the open
// photo's settled tonescale checkpoint. No develop chain runs for either.

use redlnx_common::TonalZoneSet;
use redlnx_render::operators::colour::chroma_lever;
use serde::Serialize;
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

use crate::state::AppState;

const PROFILE_SAMPLES: usize = 256;
const HISTOGRAM_BINS: usize = 128;
/// Long side the EV plane is measured at: a histogram, not a render.
const HISTOGRAM_LONG_SIDE: u32 = 640;

#[derive(PartialEq, Eq)]
struct HistogramKey {
    session_id: u64,
    revision: u64,
    params_hash: u64,
    dimensions: (u32, u32),
    exposure: u32,
}

struct HistogramCache {
    key: HistogramKey,
    bins: Vec<f32>,
}

static HISTOGRAM: Mutex<Option<HistogramCache>> = Mutex::new(None);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TonalZoneProfile {
    ev_min: f32,
    ev_max: f32,
    amount: Vec<f32>,
    footprints: Vec<Vec<f32>>,
}

/// What a zone set does over EV, with each zone's footprint.
#[tauri::command]
pub fn tonal_zone_profile(zones: TonalZoneSet) -> TonalZoneProfile {
    let profile = chroma_lever::zone_profile(&zones, PROFILE_SAMPLES);
    TonalZoneProfile {
        ev_min: profile.ev_min,
        ev_max: profile.ev_max,
        amount: profile.amount,
        footprints: profile.footprints,
    }
}

/// Share of the open photo at each EV the zones act on, from its settled
/// frame; empty until a frame has settled.
#[tauri::command]
pub async fn tonal_zone_histogram(app: AppHandle) -> Result<Vec<f32>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let (checkpoint, key, exposure) = {
            let guard = state
                .manual_edit
                .0
                .lock()
                .map_err(|_| "manual-edit session lock poisoned".to_string())?;
            let Some(session) = guard.as_ref() else {
                return Ok(Vec::new());
            };
            let Some(settled) = session.settled_display.as_ref() else {
                return Ok(Vec::new());
            };
            let Some(checkpoint) = session
                .tonescale
                .iter()
                .filter(|(_, slot)| slot.params_hash == settled.params_hash)
                .map(|(_, slot)| &slot.checkpoint)
                .filter(|checkpoint| checkpoint.is_available())
                .min_by_key(|checkpoint| {
                    let (width, height) = checkpoint.dimensions();
                    (checkpoint.shared_host().is_none(), width.max(height))
                })
                .cloned()
            else {
                return Ok(Vec::new());
            };
            let exposure = settled.adjustments.exposure;
            let key = HistogramKey {
                session_id: session.session_id,
                revision: session.checkpoint_context_revision,
                params_hash: settled.params_hash,
                dimensions: checkpoint.dimensions(),
                exposure: exposure.to_bits(),
            };
            (checkpoint, key, exposure)
        };
        let mut cache = HISTOGRAM
            .lock()
            .map_err(|_| "tonal histogram cache poisoned")?;
        if let Some(cached) = cache.as_ref()
            && cached.key == key
        {
            return Ok(cached.bins.clone());
        }
        let Some(image) = checkpoint.read_host_fitted(HISTOGRAM_LONG_SIDE) else {
            return Ok(Vec::new());
        };
        let bins = chroma_lever::ev_histogram(&image, exposure, HISTOGRAM_BINS);
        *cache = Some(HistogramCache {
            key,
            bins: bins.clone(),
        });
        Ok(bins)
    })
    .await
    .map_err(|error| format!("tonal zone task panicked: {error}"))?
}
