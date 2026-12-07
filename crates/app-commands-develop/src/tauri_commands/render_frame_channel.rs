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
// Raw transport for the develop preview frames: the versioned binary envelope
// and the one registered Tauri `Channel` every frame is pushed through.
//
// A `Channel<T>` taken as a command argument is rebuilt per invocation with a
// fresh message index (tauri 2.11.5, `ipc/channel.rs`), so frames sent over
// separate invocations all carry `index: 0` and the JS side buffers all but
// the first. The channel is therefore handed over once by
// `subscribe_render_frames` and kept for the webview's life.
//
// Bytes and metadata travel in the same message, so they cannot race.
//
// `Channel::send` returns once the body is queued, not consumed, so the sink
// keeps its own bound: one envelope in flight until acked, plus one
// latest-wins pending slot. Frames coalesce while the webview is behind.
//
// Each ack names its subscription and the body's ordinal in it, so an ack from
// a page replaced by a reload cannot free the new page's frame. The webview
// counts received bodies, so the ordinal survives a malformed envelope.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use tauri::State;
use tauri::ipc::{Channel, InvokeResponseBody};

use crate::state::AppState;

/// Envelope prefix, little-endian throughout:
///
/// ```text
/// 0..4   magic       b"RLXF"
/// 4..6   version     u16
/// 6..8   reserved    u16 (0)
/// 8..12  header_len  u32
/// 12..16 body_len    u32
/// 16..                header JSON (UTF-8, header_len bytes)
/// ...                 JPEG body (body_len bytes)
/// ```
pub const FRAME_ENVELOPE_MAGIC: [u8; 4] = *b"RLXF";
pub const FRAME_ENVELOPE_VERSION: u16 = 1;
pub const FRAME_ENVELOPE_PREFIX_LEN: usize = 16;

/// The metadata half of a frame envelope: JSON, being a few hundred bytes; the
/// JPEG body is never serialized.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameEnvelopeHeader {
    pub photo_id: String,
    pub generation: u64,
    pub full_res: bool,
    pub max_dim: u32,
    pub routing_reason: String,
    /// Provisional denoise: a deferred pass will replace this frame at the same
    /// tier. The client holds its first paint on it rather than fading to a
    /// frame it is about to swap.
    pub nr_pending: bool,
    #[serde(default)]
    pub provisional: bool,
}

pub fn encode_frame_envelope(header: &FrameEnvelopeHeader, jpeg: &[u8]) -> Result<Vec<u8>, String> {
    let header_json = serde_json::to_vec(header)
        .map_err(|error| format!("frame header encode failed: {error}"))?;
    let header_len = u32::try_from(header_json.len())
        .map_err(|_| "frame header exceeds the envelope length field".to_string())?;
    let body_len = u32::try_from(jpeg.len())
        .map_err(|_| "frame body exceeds the envelope length field".to_string())?;
    if body_len == 0 {
        return Err("frame body is empty".to_string());
    }
    let mut out = Vec::with_capacity(FRAME_ENVELOPE_PREFIX_LEN + header_json.len() + jpeg.len());
    out.extend_from_slice(&FRAME_ENVELOPE_MAGIC);
    out.extend_from_slice(&FRAME_ENVELOPE_VERSION.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&header_len.to_le_bytes());
    out.extend_from_slice(&body_len.to_le_bytes());
    out.extend_from_slice(&header_json);
    out.extend_from_slice(jpeg);
    Ok(out)
}

/// What became of one frame handed to the sink.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameSend {
    /// Handed to the channel; the webview owes exactly one ack for it.
    Sent,
    /// A body was still in flight: this envelope took the pending slot and
    /// dropped whatever waited there. Not an error: the render actor is
    /// latest-wins, and so is the slot.
    Coalesced,
}

/// What one ack released.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameAck {
    /// The freed slot was taken by the pending envelope.
    SentPending,
    /// Nothing was waiting; the sink is idle.
    Idle,
    /// The ack names no body currently in flight: a duplicate, an ack of a
    /// subscription that a reload replaced, or a wrong ordinal. Nothing sent,
    /// nothing freed.
    Stale,
}

/// Names one body handed to one webview. `subscription` is issued by the
/// backend at register time and `index` counts the bodies actually dispatched
/// inside it, from 1. A refused send consumes no index: the webview counts what
/// it receives, and the two sides must agree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameDelivery {
    pub subscription: u64,
    pub index: u64,
}

/// The subscription a `register` opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameSubscription {
    pub id: u64,
    /// `true` when it replaced a live one (a webview reload).
    pub replaced: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameSinkCounters {
    pub sent: u64,
    pub coalesced: u64,
    pub acked: u64,
    pub pending: bool,
    pub subscription: u64,
    /// Ordinal of the body the webview owes an ack for.
    pub in_flight: Option<u64>,
}

/// `channel: None` = the webview never subscribed (or its reload dropped the
/// old one before the new `subscribe_render_frames` landed): a frame pushed at
/// that moment is an error, never a silent drop.
///
/// Invariant: `pending.is_some()` implies `in_flight.is_some()`. Nothing is
/// ever queued behind an idle channel, so a drained pending cannot resurface
/// later.
#[derive(Default)]
struct SinkState {
    channel: Option<Channel<InvokeResponseBody>>,
    subscription: u64,
    next_index: u64,
    in_flight: Option<FrameDelivery>,
    pending: Option<Vec<u8>>,
    backpressure_logged: bool,
}

#[derive(Default)]
pub struct FrameSink {
    state: Mutex<SinkState>,
    sent: AtomicU64,
    coalesced: AtomicU64,
    acked: AtomicU64,
}

/// Send on the live channel and take the in-flight slot. A refused send leaves
/// the slot free and the index unspent: otherwise later frames would wait for
/// an ack that never comes and the webview's count would drift.
fn dispatch(state: &mut SinkState, envelope: Vec<u8>) -> Result<(), String> {
    let outcome = {
        let channel = state.channel.as_ref().ok_or_else(|| {
            "no frame channel subscribed — the frame has nowhere to go".to_string()
        })?;
        channel.send(InvokeResponseBody::Raw(envelope))
    };
    outcome.map_err(|error| format!("frame channel send failed: {error}"))?;
    state.in_flight = Some(FrameDelivery {
        subscription: state.subscription,
        index: state.next_index,
    });
    state.next_index += 1;
    Ok(())
}

impl FrameSink {
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, SinkState>, String> {
        self.state
            .lock()
            .map_err(|_| "frame sink poisoned".to_string())
    }

    pub fn counters(&self) -> FrameSinkCounters {
        let (pending, subscription, in_flight) = self
            .lock()
            .map(|state| {
                (
                    state.pending.is_some(),
                    state.subscription,
                    state.in_flight.map(|delivery| delivery.index),
                )
            })
            .unwrap_or((false, 0, None));
        FrameSinkCounters {
            sent: self.sent.load(Ordering::Relaxed),
            coalesced: self.coalesced.load(Ordering::Relaxed),
            acked: self.acked.load(Ordering::Relaxed),
            pending,
            subscription,
            in_flight,
        }
    }

    /// Install `channel` as the live sink under a fresh subscription id. Both
    /// slots reset: they belong to the replaced document, whose late acks are
    /// stale.
    pub fn register(
        &self,
        channel: Channel<InvokeResponseBody>,
    ) -> Result<FrameSubscription, String> {
        let mut state = self.lock()?;
        state.subscription += 1;
        state.next_index = 1;
        state.in_flight = None;
        state.pending = None;
        state.backpressure_logged = false;
        Ok(FrameSubscription {
            id: state.subscription,
            replaced: state.channel.replace(channel).is_some(),
        })
    }

    pub fn send_frame(
        &self,
        header: &FrameEnvelopeHeader,
        jpeg: &[u8],
    ) -> Result<FrameSend, String> {
        let envelope = encode_frame_envelope(header, jpeg)?;
        let mut state = self.lock()?;
        if state.channel.is_none() {
            return Err("no frame channel subscribed — the frame has nowhere to go".to_string());
        }
        if state.in_flight.is_some() {
            state.pending = Some(envelope);
            self.coalesced.fetch_add(1, Ordering::Relaxed);
            if !state.backpressure_logged {
                state.backpressure_logged = true;
                redlnx_common::trace_event!(
                    "frame_channel",
                    "frame-channel backpressure-start generation={} sent={} coalesced={}",
                    header.generation,
                    self.sent.load(Ordering::Relaxed),
                    self.coalesced.load(Ordering::Relaxed)
                );
            }
            return Ok(FrameSend::Coalesced);
        }
        dispatch(&mut state, envelope)?;
        self.sent.fetch_add(1, Ordering::Relaxed);
        Ok(FrameSend::Sent)
    }

    /// Free the in-flight slot and hand over the pending envelope, if any.
    /// Only the ack that names the body currently in flight does anything: an
    /// ack of a replaced subscription, a duplicate, or a wrong ordinal is
    /// `Stale` and leaves both slots exactly as they were.
    pub fn ack(&self, delivery: FrameDelivery) -> Result<FrameAck, String> {
        let mut state = self.lock()?;
        if state.in_flight != Some(delivery) {
            return Ok(FrameAck::Stale);
        }
        state.in_flight = None;
        self.acked.fetch_add(1, Ordering::Relaxed);
        let Some(envelope) = state.pending.take() else {
            if state.backpressure_logged {
                state.backpressure_logged = false;
                redlnx_common::trace_event!(
                    "frame_channel",
                    "frame-channel backpressure-end sent={} coalesced={} acked={}",
                    self.sent.load(Ordering::Relaxed),
                    self.coalesced.load(Ordering::Relaxed),
                    self.acked.load(Ordering::Relaxed)
                );
            }
            return Ok(FrameAck::Idle);
        };
        dispatch(&mut state, envelope)?;
        self.sent.fetch_add(1, Ordering::Relaxed);
        Ok(FrameAck::SentPending)
    }
}

/// Hand the webview's single `Channel` to the backend. Called once per webview
/// lifetime, before the first `open_render_session`.
#[tauri::command]
pub fn subscribe_render_frames(
    state: State<'_, AppState>,
    channel: Channel<InvokeResponseBody>,
) -> Result<u64, String> {
    let subscription = state.frame_sink.register(channel)?;
    redlnx_common::trace_event!(
        "frame_channel",
        "frame-channel {} subscription={}",
        if subscription.replaced {
            "replaced"
        } else {
            "subscribed"
        },
        subscription.id
    );
    Ok(subscription.id)
}

/// The webview owns the body it was handed; the sink may send the next one.
/// Sent from a `finally`, so a malformed envelope also frees the slot. The
/// arguments name the body: the subscription `subscribe_render_frames`
/// returned and the ordinal inside it.
#[tauri::command]
pub fn ack_render_frame(
    state: State<'_, AppState>,
    subscription_id: u64,
    delivery_index: u64,
) -> Result<(), String> {
    let delivery = FrameDelivery {
        subscription: subscription_id,
        index: delivery_index,
    };
    if state.frame_sink.ack(delivery)? == FrameAck::Stale {
        let counters = state.frame_sink.counters();
        tracing::warn!(
            target: "redlnx_app::edit_cost",
            "frame-channel ack-stale acked={}/{} live={}/{:?} sent={} coalesced={}",
            subscription_id,
            delivery_index,
            counters.subscription,
            counters.in_flight,
            counters.sent,
            counters.coalesced
        );
    }
    Ok(())
}

#[cfg(test)]
#[path = "render_frame_channel_tests.rs"]
mod tests;
