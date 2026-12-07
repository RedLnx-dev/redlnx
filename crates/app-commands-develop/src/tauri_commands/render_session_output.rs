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

use super::frame::FrameRequest;
use super::{DevelopEditState, DevelopedTerminal, PreviewRegion};
use crate::tauri_commands::develop_frame_payload::{
    DevelopFramePayload, RoutingReason, encode_fallback_q85,
};
use redlnx_common::DevelopSettings;
use redlnx_engine::render_session::BackendTimings;
use redlnx_render::{LinearImage, color::OutputProfile};

impl DevelopedTerminal {
    pub(super) fn into_payload(
        self,
        edit: &DevelopEditState,
        adjustments: &DevelopSettings,
        preview_odt: OutputProfile,
        frame_region: Option<PreviewRegion>,
        native_route: Result<(), RoutingReason>,
        timings: &mut BackendTimings,
    ) -> Result<DevelopFramePayload, String> {
        let source_quad = edit
            .crop_tool
            .then(|| {
                let (width, height) = self.dimensions();
                redlnx_render::operators::geometry::transform::uncropped_source_quad(
                    width,
                    height,
                    &adjustments.transform,
                )
            })
            .flatten();
        let payload = match (self, native_route) {
            #[cfg(feature = "gpu")]
            (DevelopedTerminal::Resident(frame), Ok(())) => DevelopFramePayload::NativeResident {
                frame: frame.with_source_quad(source_quad),
                cm_enabled: edit.display_cm,
            },
            (DevelopedTerminal::Host(image), Ok(())) => DevelopFramePayload::NativeHost {
                image,
                cm_enabled: edit.display_cm,
                display_profile: preview_odt,
                source_quad,
            },
            (DevelopedTerminal::Host(image), Err(reason)) => {
                // A region is only ever developed on the native route; the JPEG
                // fallback would show the fragment as the whole photograph.
                if frame_region.is_some() {
                    return Err("regional frame reached the compressed fallback".to_string());
                }
                let display_started_at = std::time::Instant::now();
                let image =
                    crate::display_cm::apply_if_enabled(image, edit.display_cm, preview_odt);
                timings.display_cm_us = display_started_at.elapsed().as_micros();
                let encode_started_at = std::time::Instant::now();
                let bytes = encode_fallback_q85(&image)?;
                timings.jpeg_encode_us = encode_started_at.elapsed().as_micros();
                DevelopFramePayload::Compressed { bytes, reason }
            }
            #[cfg(feature = "gpu")]
            (DevelopedTerminal::Resident(_), Err(_)) => {
                return Err("resident terminal outlived its native route".to_string());
            }
        };
        Ok(payload)
    }
}

pub(super) fn host_tail(
    mut image: LinearImage,
    adjustments: &DevelopSettings,
    odt: OutputProfile,
    local_curves: Option<&redlnx_render::LocalCurveSelections>,
    operator_timings: &mut Vec<(&'static str, u128)>,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<DevelopedTerminal> {
    redlnx_render::preview::render_tonescale_tail_with_local_curves_timed_cancellable(
        &mut image,
        adjustments,
        odt,
        local_curves,
        operator_timings,
        should_abort,
    )
    .then_some(DevelopedTerminal::Host(image))
}

impl DevelopedTerminal {
    pub(super) fn scope_readout(
        &self,
        request: &FrameRequest<'_>,
        compressed: bool,
        native_density: bool,
    ) -> Option<redlnx_render::scope_readout::ScopeReadout> {
        let state = request.state;
        let cancel = request.cancel;
        let provisional = request.provisional();
        // The transport carries the request, not a frozen matrix: the native path
        // resolves the monitor profile at draw time (a window moved to another
        // monitor repaints the parked frame), and the compressed fallback below
        // applies it to the CPU pixels. The monitor transform never reaches the
        // working buffer, the pickers or an export.
        //
        // Only for a frame that will not reach a device: the native path bins
        // every pixel of the texture it presents, far cheaper.
        let demand = state.scopes.demand();
        match self {
            DevelopedTerminal::Host(image) if !provisional && compressed && !demand.is_empty() => {
                Some({
                    use redlnx_render::scope_readout::ScopeReadout;
                    let stride = ScopeReadout::stride_for(
                        image,
                        crate::tauri_commands::scope_readout::CPU_SAMPLE_BUDGET,
                    );
                    ScopeReadout::of(image, None, demand, stride).identify(
                        cancel.generation(),
                        cancel.edit_id(),
                        if native_density {
                            redlnx_render::scope_readout::ScopeSourceTier::Full
                        } else {
                            redlnx_render::scope_readout::ScopeSourceTier::Progressive
                        },
                        if native_density {
                            redlnx_render::scope_readout::ScopeQuality::Settled
                        } else {
                            redlnx_render::scope_readout::ScopeQuality::Interactive
                        },
                    )
                })
            }
            _ => None,
        }
    }
}
