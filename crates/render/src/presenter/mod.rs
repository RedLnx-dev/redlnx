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
//! Terminal presenter for Manual Edit frames: a typed contract plus the
//! offscreen display pipeline (CM matrix → sRGB OETF → dither → 8-bit) shared
//! by the on-screen surface and its goldens.
//!
//! It renders with the one `GpuContext`, ports no operator and does not own the
//! JPEG fallback: `to_srgb_u8` stays as is for export.
//!
//! The OETF runs here exactly once: the target is UNORM non-sRGB, so the dither
//! offset is in code values. An sRGB-capable surface must not re-apply gamma.

pub mod display;
pub mod dither;
pub mod frame;
pub mod scopes;

/// Prepend the shared display transform to a shader source. WGSL has no
/// include; this concatenation keeps the surface draw and the scopes read-out on
/// one transform.
fn display_transform_wgsl(body: &str) -> String {
    format!("{}\n{body}", include_str!("display_transform.wgsl"))
}

pub use frame::{
    DisplayFrameSource, DisplayReadyGpuFrame, DisplayReadyHostFrame, FrameSource, PresentReason,
    PresentedGpuFrame, PreviewBackend, PreviewFrameKey, PreviewTier, ScopeTapFrame,
    TerminalStageProof, TransportCounters, transport_counters,
};

/// Which backend a session may use next. Native failure downgrades this for
/// the whole session (no retry storm); nothing here reads env.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackendCapability {
    pub native_allowed: bool,
}

impl BackendCapability {
    /// The resolver: native when the capability says so AND a context exists.
    /// Every other case resolves to the compressed fallback with its reason.
    pub fn resolve(&self) -> (PreviewBackend, Option<PresentReason>) {
        if !self.native_allowed {
            return (
                PreviewBackend::CompressedFrame,
                Some(PresentReason::NativeDisabledThisSession),
            );
        }
        if crate::gpu::context::current().is_none() {
            return (
                PreviewBackend::CompressedFrame,
                Some(PresentReason::NoGpuContext),
            );
        }
        (PreviewBackend::NativeGpu, None)
    }

    /// A native failure before present downgrades the session atomically:
    /// loud reason, immediate compressed fallback, no retry loop.
    pub fn downgrade(&mut self, _reason: PresentReason) -> PresentReason {
        self.native_allowed = false;
        PresentReason::NativeDisabledThisSession
    }
}
