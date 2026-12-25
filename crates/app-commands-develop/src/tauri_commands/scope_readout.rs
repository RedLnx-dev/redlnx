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
// Transport of the scopes read-out: one latest-wins slot the webview pulls,
// plus the demand the webview declares.
//
// Pull, not push: Tauri's `ChannelDataIpcQueue` `send` returns before the
// webview fetches (see `render_frame_channel`), so with a blocked UI thread
// a megabyte of buckets per frame would pile up. The slot holds only the
// newest read-out; an unread one is overwritten.
//
// The demand says which scope is visible: the waveform is 1 MB of the 1.1 MB
// total, so nothing undrawn is binned or shipped.
//
// The body is raw bytes with a fixed prefix: a `Vec<u32>` through serde-JSON
// costs several bytes of text per bucket.

use std::sync::Mutex;

use redlnx_render::scope_readout::{ScopeDemand, ScopeReadout};
use tauri::ipc::Response;
use tauri::{AppHandle, Emitter, State};

use crate::state::AppState;

/// Pixels the CPU producer may visit. The device bins every pixel; the CPU
/// path serves the compressed fallback and platforms without a live surface,
/// where a full pass measured 13.5-246 ms against well under 1 ms on device.
pub const CPU_SAMPLE_BUDGET: u64 = 64 * 1024;

/// ```text
/// 0..4    magic       b"RLXS"
/// 4..6    version     u16
/// 6..8    flags       u16   bit0 histogram, bit1 waveform, bit2 vectorscope
/// 8..12   width       u32   sample the buckets were binned from
/// 12..16  height      u32
/// 16..24  generation  u64
/// 24..32  coherence   u64
/// 32..40  pixels      u64
/// 40..46  tier, quality, primaries, transfer, white, range (u8 each)
/// 46      histogram includes an RGB black sample (u8)
/// 48..56  histogram bins, waveform columns/bins, vectorscope size (u16)
/// 64..                buckets, little-endian u32, in flag order:
///                       histogram   4 * 256
///                       waveform    4*columns*bins
///                       vectorscope size*size
/// ```
/// The photo id does not travel: the slot is cleared on every photo swap and
/// close, so a read-out that survives to a reader belongs to the open photo.
/// The generation travels because a reader must be able to ignore a read-out
/// older than the frame it already drew.
pub const READOUT_MAGIC: [u8; 4] = *b"RLXS";
pub const READOUT_VERSION: u16 = 3;
pub const READOUT_PREFIX_LEN: usize = 64;

pub struct PendingReadout {
    pub readout: ScopeReadout,
}

/// What the panel wants, and the newest buckets it has not read yet.
#[derive(Default)]
pub struct ScopeReadoutState {
    demand: Mutex<ScopeDemand>,
    pending: Mutex<Option<PendingReadout>>,
    pub tap: redlnx_render::presenter::scopes::ScopeTap,
}

impl ScopeReadoutState {
    pub fn attach_notifier(&self, app: AppHandle) {
        self.tap.set_notifier(std::sync::Arc::new(
            move |generation, coherence_id, quality| {
                let _ = app.emit(
                    "scope-readout://ready",
                    ScopeReadyPayload {
                        generation,
                        coherence_id,
                        quality: quality as u8,
                    },
                );
            },
        ));
    }

    pub fn demand(&self) -> ScopeDemand {
        self.demand.lock().map(|held| *held).unwrap_or_default()
    }

    fn set_demand(&self, demand: ScopeDemand) {
        if let Ok(mut held) = self.demand.lock() {
            *held = demand;
        }
    }

    /// Latest-wins: an unread read-out is dropped, never queued. A scope
    /// describes the newest pixels; an older one has no reader.
    pub fn publish(&self, pending: PendingReadout) {
        if let Ok(mut slot) = self.pending.lock() {
            let replace = slot
                .as_ref()
                .is_none_or(|current| pending.readout.supersedes(&current.readout));
            if replace {
                *slot = Some(pending);
            }
        }
    }

    pub fn clear(&self) {
        self.tap.clear();
        if let Ok(mut slot) = self.pending.lock() {
            *slot = None;
        }
    }

    fn take(&self) -> Option<PendingReadout> {
        let gpu = self.tap.take().map(|readout| PendingReadout { readout });
        let cpu = self.pending.lock().ok().and_then(|mut slot| slot.take());
        match (gpu, cpu) {
            (Some(gpu), Some(cpu)) if cpu.readout.supersedes(&gpu.readout) => Some(cpu),
            (Some(gpu), Some(_)) => Some(gpu),
            (Some(gpu), None) => Some(gpu),
            (None, cpu) => cpu,
        }
    }
}

#[derive(Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ScopeReadyPayload {
    generation: u64,
    coherence_id: u64,
    quality: u8,
}

fn push_u32s(out: &mut Vec<u8>, values: &[u32]) {
    out.reserve(values.len() * 4);
    #[cfg(target_endian = "little")]
    {
        // The wire is little-endian and u32 has no invalid bit patterns, so the
        // native representation is already the exact byte body. One bulk copy
        // avoids four capacity/length updates per bucket on the 1 MiB waveform.
        let bytes = unsafe {
            std::slice::from_raw_parts(values.as_ptr().cast::<u8>(), std::mem::size_of_val(values))
        };
        out.extend_from_slice(bytes);
    }
    #[cfg(target_endian = "big")]
    for value in values {
        out.extend_from_slice(&value.to_le_bytes());
    }
}

pub fn encode(pending: &PendingReadout) -> Vec<u8> {
    let readout = &pending.readout;
    let flags = u16::from(readout.histogram.is_some())
        | (u16::from(readout.waveform.is_some()) << 1)
        | (u16::from(readout.vectorscope.is_some()) << 2);
    let mut out = Vec::with_capacity(READOUT_PREFIX_LEN);
    out.extend_from_slice(&READOUT_MAGIC);
    out.extend_from_slice(&READOUT_VERSION.to_le_bytes());
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&readout.width.to_le_bytes());
    out.extend_from_slice(&readout.height.to_le_bytes());
    out.extend_from_slice(&readout.generation.to_le_bytes());
    out.extend_from_slice(&readout.coherence_id.to_le_bytes());
    out.extend_from_slice(&readout.pixels_covered.to_le_bytes());
    out.extend_from_slice(&[
        readout.source_tier as u8,
        readout.quality as u8,
        readout.domain.primaries as u8,
        readout.domain.transfer as u8,
        readout.domain.white_point as u8,
        readout.domain.range as u8,
        u8::from(readout.has_black),
        0,
    ]);
    for value in [
        readout.domain.histogram_bins,
        readout.domain.waveform_columns,
        readout.domain.waveform_bins,
        readout.domain.vectorscope_size,
    ] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out.extend_from_slice(&[0; 8]);
    if let Some(histogram) = &readout.histogram {
        for channel in [&histogram.r, &histogram.g, &histogram.b, &histogram.luma] {
            push_u32s(&mut out, channel);
        }
    }
    if let Some(waveform) = &readout.waveform {
        for channel in [
            &waveform.channels.r,
            &waveform.channels.g,
            &waveform.channels.b,
            &waveform.channels.luma,
        ] {
            push_u32s(&mut out, channel);
        }
    }
    if let Some(vectorscope) = &readout.vectorscope {
        push_u32s(&mut out, vectorscope);
    }
    out
}

#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScopeDemandCommand {
    histogram: bool,
    waveform: bool,
    vectorscope: bool,
}

/// Declare what the panel draws. Cheap, idempotent and latest-wins: the panel
/// republishes on every tab change and on open/close.
#[tauri::command]
pub fn set_scope_demand(state: State<'_, AppState>, demand: ScopeDemandCommand) {
    let demand = ScopeDemand {
        histogram: demand.histogram,
        waveform: demand.waveform,
        vectorscope: demand.vectorscope,
    };
    state.scopes.set_demand(demand);
    #[cfg(feature = "gpu")]
    state
        .native_preview
        .request_current_scope(&state.scopes.tap, demand);
}

/// Hand the newest read-out over, or an empty body when there is none: the
/// panel polls after every frame, and a frame the render gate dropped produced
/// none.
#[tauri::command]
pub fn take_scope_readout(state: State<'_, AppState>) -> Response {
    match state.scopes.take() {
        Some(pending) => Response::new(encode(&pending)),
        None => Response::new(Vec::new()),
    }
}
