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
// One render result has one transport; Rust owns eligibility and fallback.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

#[cfg(feature = "gpu")]
use tauri::Emitter;
use tauri::{AppHandle, Manager};

use crate::state::AppState;
use crate::tauri_commands::render_frame_channel::FrameEnvelopeHeader;

/// Keeps the compressed-route JPEG for the second window while that window is
/// open. Zero allocations and zero locks while the second window is closed.
static SECOND_WINDOW_OPEN: AtomicBool = AtomicBool::new(false);

struct CompressedSlot {
    photo_id: String,
    edit: Option<(Vec<u8>, u32, u32)>,
    baseline: Option<(Vec<u8>, u32, u32)>,
}

static COMPRESSED_SECOND: Mutex<Option<CompressedSlot>> = Mutex::new(None);

pub fn set_second_window_open(open: bool) {
    SECOND_WINDOW_OPEN.store(open, Ordering::Release);
    if !open {
        *COMPRESSED_SECOND
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
    }
}

pub fn latest_compressed_frame(photo_id: &str, before: bool) -> Option<(Vec<u8>, u32, u32)> {
    let guard = COMPRESSED_SECOND
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let slot = guard.as_ref().filter(|slot| slot.photo_id == photo_id)?;
    let chosen = if before {
        slot.baseline.as_ref().or(slot.edit.as_ref())
    } else {
        slot.edit.as_ref()
    };
    chosen.cloned()
}

fn store_compressed_for_second(
    photo_id: &str,
    baseline: bool,
    bytes: &[u8],
    width: u32,
    height: u32,
) {
    if !SECOND_WINDOW_OPEN.load(Ordering::Acquire) {
        return;
    }
    let mut guard = COMPRESSED_SECOND
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let slot = match guard.as_mut() {
        Some(slot) if slot.photo_id == photo_id => slot,
        _ => guard.insert(CompressedSlot {
            photo_id: photo_id.to_string(),
            edit: None,
            baseline: None,
        }),
    };
    let entry = Some((bytes.to_vec(), width, height));
    if baseline {
        slot.baseline = entry;
    } else {
        slot.edit = entry;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoutingReason {
    #[cfg(feature = "gpu")]
    PresenterUnavailable,
    #[cfg(feature = "gpu")]
    SurfaceUnsupported,
    #[cfg(feature = "gpu")]
    PresenterPending,
    #[cfg(feature = "gpu")]
    UnsupportedBackend,
    UnsupportedPlatform,
    #[cfg(feature = "gpu")]
    NativeFailedRetryCompressed,
}

impl RoutingReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            #[cfg(feature = "gpu")]
            Self::PresenterUnavailable => "presenter-unavailable",
            #[cfg(feature = "gpu")]
            Self::SurfaceUnsupported => "surface-unsupported",
            #[cfg(feature = "gpu")]
            Self::PresenterPending => "presenter-pending",
            #[cfg(feature = "gpu")]
            Self::UnsupportedBackend => "unsupported-backend",
            Self::UnsupportedPlatform => "unsupported-platform",
            #[cfg(feature = "gpu")]
            Self::NativeFailedRetryCompressed => "native-failed",
        }
    }
}

/// The facts that decide the transport of the photo. An open Scopes panel is
/// not among them: scopes are served by their own buckets
/// (`redlnx_render::scope_readout`), not through the photo transport.
#[cfg(feature = "gpu")]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RouteFacts {
    pub active: bool,
}

#[cfg(feature = "gpu")]
pub fn route(
    platform_supported: bool,
    presenter_ready: bool,
    facts: &RouteFacts,
) -> Result<(), RoutingReason> {
    if !platform_supported {
        return Err(RoutingReason::UnsupportedPlatform);
    }
    if !facts.active || !presenter_ready {
        return Err(RoutingReason::PresenterUnavailable);
    }
    Ok(())
}

pub enum DevelopFramePayload {
    #[cfg(feature = "gpu")]
    NativeResident {
        frame: redlnx_render::presenter::DisplayReadyGpuFrame,
        /// Display CM requested; the presenter resolves the monitor matrix per
        /// draw so a window move does not keep the old monitor's profile.
        cm_enabled: bool,
    },
    #[cfg(feature = "gpu")]
    NativeHost {
        image: redlnx_render::pipeline::LinearImage,
        cm_enabled: bool,
        /// The primaries the display tail closed `image` on.
        display_profile: redlnx_render::color::OutputProfile,
        source_quad: Option<[[f32; 2]; 4]>,
    },
    Compressed {
        bytes: Vec<u8>,
        reason: RoutingReason,
    },
}

/// What one render result's transport achieved. Collateral is admitted for
/// every `Ok` variant and refused for the error: a frame withheld for an
/// invisible tier was produced and cached, a failed or stale one never existed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameDelivered {
    #[cfg(feature = "gpu")]
    Presented,
    #[cfg(feature = "gpu")]
    WithheldByTier,
    Compressed,
}

pub struct DevelopFrameDelivery<'a> {
    pub photo_id: &'a str,
    pub generation: u64,
    pub coherence_id: u64,
    pub width: u32,
    pub height: u32,
    pub full_res: bool,
    pub max_dim: u32,
    /// The canvas/region this frame covers when it refines an already-presented
    /// full canvas (`None` = whole-frame).
    pub region: Option<crate::tauri_commands::render_session::PreviewRegion>,
    /// The denoise of this frame is provisional; a deferred pass will replace
    /// it at the same tier. Travels to the client on both transports so the
    /// first paint can wait for the settled frame instead of popping.
    pub nr_pending: bool,
    pub provisional: bool,
    /// The before/after baseline, parked beside the edit, with the revision of
    /// the baseline render it belongs to (see `DevelopFrame`).
    pub baseline: Option<u64>,
    pub payload: DevelopFramePayload,
}

#[cfg(feature = "gpu")]
#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct NativePresentedPayload {
    photo_id: String,
    generation: u64,
    width: u32,
    height: u32,
    effective: &'static str,
    nr_pending: bool,
    provisional: bool,
    /// The frame refines only a rectangle of the canvas; the rest of the photo
    /// stays at the density of the base under it.
    region: bool,
    /// The presented pixels are at the photo's native density.
    native: bool,
    baseline: bool,
}

/// A frame the presenter kept off the screen (its tier is no longer the
/// visible one). Only the refine indicator listens: the view is unchanged.
#[cfg(feature = "gpu")]
#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct NativeWithheldPayload {
    photo_id: String,
    generation: u64,
}

pub fn deliver(
    app: &AppHandle,
    delivery: DevelopFrameDelivery<'_>,
) -> Result<FrameDelivered, String> {
    let DevelopFrameDelivery {
        photo_id,
        generation,
        coherence_id,
        width,
        height,
        full_res,
        max_dim,
        region,
        nr_pending,
        provisional,
        baseline,
        payload,
    } = delivery;
    let tier = if full_res { "full" } else { "progressive" };
    // The viewer lays the photo out from the presented extent: a region is a
    // piece of its canvas, so it reports the canvas, never its own buffer.
    #[cfg(feature = "gpu")]
    let canvas = region.map_or((width, height), |region| region.canvas);
    match payload {
        #[cfg(feature = "gpu")]
        DevelopFramePayload::NativeResident { frame, cm_enabled } => deliver_native(
            app,
            photo_id,
            generation,
            coherence_id,
            width,
            height,
            canvas,
            region.is_some(),
            full_res,
            nr_pending,
            provisional,
            baseline,
            redlnx_render::presenter::DisplayFrameSource::Resident(frame),
            cm_enabled,
        ),
        #[cfg(feature = "gpu")]
        DevelopFramePayload::NativeHost {
            image,
            cm_enabled,
            display_profile,
            source_quad,
        } => {
            use redlnx_render::presenter::frame::{
                DisplayReadyHostFrame, PreviewFrameKey, PreviewTier,
            };
            let key = PreviewFrameKey::full(
                photo_id.to_string(),
                generation,
                coherence_id,
                if provisional {
                    PreviewTier::Thumbnail
                } else if full_res {
                    PreviewTier::Full
                } else {
                    PreviewTier::Progressive2048
                },
                width,
                height,
            );
            let key = match region {
                Some(region) => key.with_region(region.canvas, region.region),
                None => key,
            };
            let frame = DisplayReadyHostFrame::new(image, key)
                .map_err(|reason| format!("native host frame refused: {reason:?}"))?
                .with_source_quad(source_quad)
                .with_display_profile(display_profile);
            deliver_native(
                app,
                photo_id,
                generation,
                coherence_id,
                width,
                height,
                canvas,
                region.is_some(),
                full_res,
                nr_pending,
                provisional,
                baseline,
                redlnx_render::presenter::DisplayFrameSource::Host(frame),
                cm_enabled,
            )
        }
        DevelopFramePayload::Compressed { bytes, reason } => {
            store_compressed_for_second(photo_id, baseline.is_some(), &bytes, width, height);
            let header = FrameEnvelopeHeader {
                photo_id: photo_id.to_string(),
                generation,
                full_res,
                max_dim,
                routing_reason: reason.as_str().to_string(),
                nr_pending,
                provisional,
            };
            let sent = app
                .state::<AppState>()
                .frame_sink
                .send_frame(&header, &bytes);
            redlnx_common::trace_event!(
                "present",
                "present requested=native effective=compressed reason={} adapter=n/a backend=n/a source=compressed generation={} tier={} dimensions={}x{} submit_us=0 full_readback=1 present_upload=0 jpeg_encode=1 channel_frames={} browser_decode={}",
                reason.as_str(),
                generation,
                tier,
                width,
                height,
                u8::from(sent.is_ok()),
                u8::from(sent.is_ok())
            );
            if let Err(error) = &sent {
                tracing::error!(
                    target: "redlnx_app::edit_cost",
                    "frame-channel-drop generation={generation} bytes={} error={error}",
                    bytes.len()
                );
            }
            sent.map(|_| FrameDelivered::Compressed)
                .map_err(|error| error.to_string())
        }
    }
}

#[cfg(feature = "gpu")]
#[allow(clippy::too_many_arguments)]
fn deliver_native(
    app: &AppHandle,
    photo_id: &str,
    generation: u64,
    coherence_id: u64,
    width: u32,
    height: u32,
    canvas: (u32, u32),
    regional: bool,
    full_res: bool,
    nr_pending: bool,
    provisional: bool,
    baseline: Option<u64>,
    frame: redlnx_render::presenter::DisplayFrameSource,
    cm_enabled: bool,
) -> Result<FrameDelivered, String> {
    use crate::native_preview_presenter::PresentDisposition;

    let tier = if full_res { "full" } else { "progressive" };
    let state = app.state::<AppState>();
    let demand = state.scopes.demand();
    let presented = if let Some(revision) = baseline {
        state.native_preview.present_baseline(frame, revision)
    } else {
        state
            .native_preview
            .present_with_cm(frame, cm_enabled, &state.scopes.tap, demand)
    };
    match presented {
        Ok(report) => {
            if report.disposition == PresentDisposition::SecondParked {
                let _ = app.emit_to("second", "second-window://refined", photo_id);
                return Ok(FrameDelivered::WithheldByTier);
            }
            let withheld = matches!(
                report.disposition,
                PresentDisposition::WithheldByTier | PresentDisposition::WithheldNoBase
            );
            redlnx_common::trace_event!(
                "present",
                "present requested=native effective={} reason={} adapter={} backend={} source={} generation={} coherence={} tier={} requested_tier={} presented_tier={} upload_bytes={} upload_us={} scope_submit_async=1 dimensions={}x{} submit_us={} full_readback={} present_upload={} jpeg_encode={} channel_frames={} browser_decode={}",
                if withheld {
                    "native-withheld"
                } else {
                    "native"
                },
                if withheld { "tier-not-visible" } else { "none" },
                report.adapter,
                report.backend,
                report.source.as_str(),
                generation,
                coherence_id,
                tier,
                report.requested_tier.as_str(),
                report.presented_tier.as_str(),
                report.upload.map_or(0, |cost| cost.bytes),
                report.upload.map_or(0, |cost| cost.us),
                width,
                height,
                report.submit_us,
                report.counters.full_readback,
                report.counters.present_upload,
                report.counters.jpeg_encode,
                report.counters.channel_frames,
                report.counters.browser_decode
            );
            if withheld {
                // Nothing reaches the screen, but the pass is over: a footer
                // announcing it would otherwise wait for the next edit.
                let _ = app.emit(
                    "native-preview://withheld",
                    NativeWithheldPayload {
                        photo_id: photo_id.to_string(),
                        generation,
                    },
                );
                return Ok(FrameDelivered::WithheldByTier);
            }
            app.emit(
                "native-preview://presented",
                NativePresentedPayload {
                    photo_id: photo_id.to_string(),
                    generation,
                    width: canvas.0,
                    height: canvas.1,
                    effective: "native",
                    nr_pending,
                    provisional,
                    region: regional,
                    native: full_res,
                    baseline: baseline.is_some(),
                },
            )
            .map(|()| FrameDelivered::Presented)
            .map_err(|error| error.to_string())
        }
        Err(reason) => {
            let downgrade = crate::native_preview_presenter::should_downgrade_session(reason);
            if downgrade {
                state.native_preview.disable();
            }
            tracing::warn!(
                target: "redlnx_app::presenter",
                "present requested=native effective={} reason={reason:?} adapter=unavailable backend=unavailable source=unavailable generation={generation} tier={tier} dimensions={width}x{height} submit_us=0 full_readback=0 present_upload=0 jpeg_encode=0 channel_frames=0 browser_decode=0",
                if downgrade { "compressed" } else { "dropped-stale" },
            );
            if downgrade {
                super::render_session::republish_latest(&state);
            }
            Err(format!("native present failed: {reason:?}"))
        }
    }
}

pub fn encode_fallback_q85(
    image: &redlnx_render::pipeline::LinearImage,
) -> Result<Vec<u8>, String> {
    super::manual_edit::encode_linear_image_jpeg(image, 85)
}

pub fn admits_collateral(delivered: &Result<FrameDelivered, String>) -> bool {
    delivered.is_ok()
}
