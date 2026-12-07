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
// Diagnostic capture of the exact CPU path leading into the AI-denoise seam.
// It observes normalized CFA and camera-linear pixels without entering the
// product render, changing defaults, or selecting behavior through environment.

use redlnx_common::DevelopSettings;
use redlnx_core::RawLinearFrame;

use crate::LinearImage;
use crate::operators::{demosaic, highlights, hotpixels};

pub struct CurrentSeamCapture {
    pub pre_demosaic: RawLinearFrame,
    pub camera_linear: LinearImage,
    pub highlight_headroom: f32,
    pub demosaic_method: demosaic::DemosaicMethod,
}

pub fn capture_current_seam(
    frame: &RawLinearFrame,
    adjustments: &DevelopSettings,
) -> crate::Result<CurrentSeamCapture> {
    let mut raw = frame.clone();
    if crate::operators::pipeline_core::dng_opcode::has_stage2_work(&raw, false) {
        crate::operators::pipeline_core::dng_opcode::apply_stage2(&mut raw, false);
    }

    let raw_ca_enabled = crate::op_table::raw_pre_demosaic_would_mutate(&raw, adjustments);
    if !raw_ca_enabled {
        apply_hotpixels(&mut raw);
    }
    let rebuild_highlights = highlights::would_mutate(adjustments.hl_recon_mode);
    let highlight_headroom = if rebuild_highlights {
        highlights::apply_if_enabled(&mut raw, adjustments.hl_recon_mode)
    } else {
        1.0
    };
    if raw_ca_enabled {
        crate::op_table::run_raw_pre_demosaic(&mut raw, adjustments);
        apply_hotpixels(&mut raw);
    }

    let demosaic_method =
        demosaic::resolved_method(&raw, demosaic::DemosaicIntent::Reference, None).ok_or_else(
            || crate::RenderError::Pipeline("diagnostic frame has no CFA".to_string()),
        )?;
    let mut camera_linear =
        demosaic::demosaic_to_camera_linear(&raw, demosaic::DemosaicIntent::Reference, None)?;
    if highlight_headroom > 1.0 {
        camera_linear.pixels.iter_mut().for_each(|pixel| {
            pixel[0] *= highlight_headroom;
            pixel[1] *= highlight_headroom;
            pixel[2] *= highlight_headroom;
        });
    }
    crate::operators::pipeline_core::dng_opcode::apply_stage3(&mut camera_linear, &raw, false);

    Ok(CurrentSeamCapture {
        pre_demosaic: raw,
        camera_linear,
        highlight_headroom,
        demosaic_method,
    })
}

fn apply_hotpixels(frame: &mut RawLinearFrame) {
    let fixes = hotpixels::detect(frame);
    if !fixes.is_empty() {
        hotpixels::apply_fixes(frame, &fixes);
    }
}
