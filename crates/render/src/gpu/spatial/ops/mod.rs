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
// GPU implementations of spatial develop operators live here.
// Dispatch, residency, shared buffers, and shaders remain owned by the parent module.

pub mod auto_white_balance;
pub mod bayer_ca;
pub mod bloom;
pub mod calibration;
pub mod cam_matrix;
pub mod cam_odt;
pub mod camera_profile;
pub mod capture_sharpen;
pub mod chroma_scale;
pub mod clarity;
pub mod color_grading;
pub mod colorist;
mod colour_shader;
pub(super) mod colour_stack;
pub mod contrast_equalizer;
pub mod contrast_texture;
pub mod curves;
pub mod dcp;
pub mod defringe;
pub mod dehaze;
pub mod demosaic_markesteijn;
pub mod demosaic_rcd;
pub mod demosaic_reduced;
pub mod demosaic_sharpen;
pub mod dng_opcode;
pub(crate) mod film_negative;
pub mod film_simulation;
mod glow;
pub mod grain;
pub mod halation;
pub mod highlights_p0;
pub mod hotpixels;
pub mod hsl;
pub mod lens;
pub mod lens_blur;
pub mod lens_vignette;
pub mod local_curves;
pub mod masks;
pub mod moire;
pub mod native_point_color;
pub mod nr;
pub mod orientation;
pub mod output_sharpen;
pub mod post_lut;
pub(crate) mod print_window;
pub(crate) mod raw_corrections;
pub mod resample;
pub mod retouch;
mod retouch_fill;
pub mod sharpen;
pub mod soften;
pub mod starved_chroma;
pub mod tone_log;
pub mod transform;
pub mod vibrance_saturation;
pub mod vignette;
pub mod white_balance;

pub(super) fn warm(ctx: &crate::gpu::context::GpuContext) {
    bayer_ca::warm(ctx);
    hotpixels::warm(ctx);
    cam_odt::warm(ctx);
    calibration::warm(ctx);
    camera_profile::warm(ctx);
    chroma_scale::warm(ctx);
    colour_stack::warm(ctx);
    color_grading::warm(ctx);
    contrast_equalizer::warm(ctx);
    curves::warm(ctx);
    dng_opcode::warm(ctx);
    film_simulation::warm(ctx);
    grain::warm(ctx);
    masks::warm(ctx);
    moire::warm(ctx);
    native_point_color::warm(ctx);
    glow::warm(ctx);
    hsl::warm(ctx);
    lens_vignette::warm(ctx);
    lens_blur::warm(ctx);
    local_curves::warm(ctx);
    orientation::warm(ctx);
    post_lut::warm(ctx);
    resample::warm(ctx);
    retouch::warm(ctx);
    retouch_fill::warm(ctx);
    soften::warm(ctx);
    starved_chroma::warm(ctx);
    diffusion::warm(ctx);
    light_wrap::warm(ctx);
    tone_log::warm(ctx);
    transform::warm(ctx);
    vibrance_saturation::warm(ctx);
    vignette::warm(ctx);
    white_balance::warm(ctx);
}

pub(crate) mod anamorphic;
pub(crate) mod diffusion;
pub(crate) mod light_wrap;
