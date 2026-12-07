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
// GPU ports of the spatial operators (wgpu compute, WGSL), one op per `ops`
// module: the develop rows, and the RAW-domain CFA stage (`ops::highlights_p0`
// + `ops::demosaic_rcd` + `ops::cam_matrix`) that produces the frame they run on.
//
// - Residency: an op takes `(ctx, &GpuImage, params)` and mutates the
//   RGBA32F storage buffer in place, so a chain of ops pays one upload and
//   one readback (`GpuImage::upload` / `download_into`).
// - Math: each port mirrors its CPU operator (the reference), primitive by
//   primitive; parity is tolerance-based (f32 order differs), locked by
//   `crates/render/tests/gpu_parity/`.
// - Activation: ops run only after `context::try_init` at app startup
//   (`context::current` never initializes), so CPU golden tests stay
//   bit-exact; a CPU fallback is logged.

#[cfg(feature = "render-audit")]
pub mod architecture_audit;
mod band;
pub mod chain;
mod chain_cost;
#[cfg(feature = "render-audit")]
pub mod fixed_cost;
mod middle_tail;
pub mod ops;
pub(crate) mod plumbing;

pub use ops::bloom as bloom_gpu;
pub use ops::calibration as calibration_gpu;
pub use ops::cam_matrix as cam_matrix_gpu;
pub use ops::cam_odt as cam_odt_gpu;
pub use ops::camera_profile as camera_profile_gpu;
pub use ops::capture_sharpen as capture_sharpen_gpu;
pub use ops::chroma_scale as chroma_scale_gpu;
pub use ops::clarity as clarity_bands;
pub use ops::color_grading as color_grading_gpu;
pub use ops::colorist as colorist_gpu;
pub use ops::contrast_equalizer as contrast_equalizer_gpu;
pub use ops::curves as curves_gpu;
pub use ops::defringe as defringe_gpu;
pub use ops::dehaze as dehaze_gpu;
pub use ops::demosaic_markesteijn as demosaic_markesteijn_gpu;
pub use ops::demosaic_rcd as demosaic_rcd_gpu;
pub use ops::demosaic_reduced as demosaic_reduced_gpu;
pub use ops::film_simulation as film_simulation_gpu;
pub use ops::grain as grain_gpu;
pub use ops::halation as halation_gpu;
pub use ops::highlights_p0 as highlights_p0_gpu;
pub use ops::hsl as hsl_gpu;
pub use ops::lens as lens_gpu;
pub use ops::lens_vignette as lens_vignette_gpu;
pub use ops::nr as nr_gpu;
pub use ops::orientation as orientation_gpu;
pub use ops::output_sharpen as output_sharpen_gpu;
pub use ops::post_lut as post_lut_gpu;
pub use ops::resample as resample_gpu;
pub use ops::retouch as retouch_gpu;
pub use ops::sharpen as sharpen_gpu;
pub use ops::soften as soften_gpu;
pub use ops::starved_chroma as starved_chroma_gpu;
pub use ops::tone_log as tone_log_gpu;
pub use ops::transform as transform_gpu;
pub use ops::vibrance_saturation as vibrance_saturation_gpu;
pub use ops::vignette as vignette_gpu;
pub use ops::white_balance as white_balance_gpu;

pub use plumbing::{
    BufferAllocationLabelSnapshot, BufferAllocationSnapshot, GpuImage, GpuPlane, ReadbackSplit,
    TransferSnapshot, TransferTotals, buffer_allocation_snapshot, create_buffer_checked,
    transfer_snapshot,
};

/// Compile the shared spatial pipelines after the application has initialized
/// a GPU context. Startup owns this cost so the first interactive edit stays
/// responsive; absence of a context leaves the CPU fallback unchanged.
pub fn warm_pipelines() -> bool {
    let Some(context) = crate::gpu::context::current() else {
        return false;
    };
    let _ = plumbing::pipelines(&context);
    ops::warm(&context);
    // The presenter's terminal display pass joins the warm set so the first
    // slider never compiles WGSL, and the scopes kernel with it so opening the
    // panel does not compile one on the frame being looked at.
    crate::presenter::display::warm(&context);
    crate::presenter::scopes::warm(&context);
    // The sensor denoise kernels compile here too: a shader the driver refuses
    // surfaces at start-up, not as a silent CPU stitch on the first NR.
    #[cfg(feature = "ai-denoise")]
    crate::cfa_denoise::warm(&context);
    true
}
