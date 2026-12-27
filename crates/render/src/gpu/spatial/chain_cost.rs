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
#![cfg(feature = "render-audit")]
//
// Diagnostic calibration for comparing historical CPU and GPU chain timings.
// It describes the measured RTX 4070/Ryzen 3800X stack and feeds architecture
// audits only; capability, context and admission own product routing.
//
// Every constant is a measured value per megapixel. Unless a row names another
// run, the source is an export matrix (RTX 4070 / Vulkan,
// Ryzen 3800X 16 threads, release-fast, medians of 3, full-res jpg q92) on
// X-Trans 39.8 MP (Fuji X-H2) and Bayer 49.8 MP (Sony A1); each constant
// quotes its measured band. The model keeps the extreme that favours the CPU
// (cheapest CPU row, slowest transfer, costliest execution): a wrong CPU pick
// costs nothing extra, a wrong GPU pick costs the work plus the bus.
//
// Not modelled, with the direction each errs in:
// - Fixed per-run and per-dispatch cost (buffer creation, submission,
//   map_async): on a small frame the card reads cheaper than it is.
// - Parameter dependence (NR radii with the auto-ISO seed, clarity with its
//   bands): constants come from one mid-strength edit, so heavier edits cost
//   more on the CPU than modelled.
// - The develop-time detail scale, which shrinks NR / defringe radii on a
//   preview-sized frame: there the CPU is cheaper per pixel than modelled.

use super::chain::ChainOpKind;

/// One op of a planned run as the cost model sees it: its kind plus the single
/// engagement fact that changes what it moves — whether it runs a host pass
/// over whole pixels, and so reads the frame back mid-run. The Auto Lateral CA
/// estimate does and manual terms do not; the dehaze veil does and haze
/// removal does not.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ChainOpCost {
    pub(crate) kind: ChainOpKind,
    pub(crate) host_frame_pass: bool,
    pub(crate) extra_upload_planes: f32,
    pub(crate) cpu_multiplier: f32,
}

/// The resident frame in 4 B/px planes: RGB + pad = 16 B/px.
const FRAME_PLANES: f32 = 4.0;

/// One frame up, at the slowest `gpu_upload` measured on a single-chain arm
/// (six samples, 3.15..4.49 ms/MP for the same 16 B/px frame and card).
const UPLOAD_MS_PER_MP: f32 = 4.49;

/// One 4 B/px plane down, a quarter of the slowest readback measured on a
/// single-chain arm (samples 1.30..1.53 ms/MP per plane). The samples include
/// both the map-wait and the host repack, as the caller pays both. Readback is
/// the slower direction: ~2.6 GB/s against ~3.6 GB/s up.
const READBACK_MS_PER_MP_PER_PLANE: f32 = 1.53;

/// The execution of a run on the card, as a fraction of the CPU time of the
/// same ops. Measured on eight chains — `gpu_ops` minus the reduction
/// readbacks it contains, over the CPU rows the run replaced: 0.25 and 0.34
/// for NR+lens CA+defringe (X-Trans, Bayer), 0.17..0.22 for clarity+dehaze.
/// The model carries the worst of them.
const GPU_EXECUTION_FRACTION: f32 = 0.35;

/// CPU milliseconds per megapixel: the measured develop row over the frame's
/// megapixels, keeping the cheapest arm that engages the op (an op cheaper on
/// the CPU than modelled would be sent to the card at a loss). Capture
/// sharpening is per iteration (the payload carries the iteration count);
/// output sharpening is measured after its crop.
///
/// `Sharpen`, `Vignette` and `PostLut` never repay their own transport: their
/// constants only decide whether they are worth adding to a run that already
/// paid the bus. `StarvedChroma` and `Dehaze` are worth the break they avoid,
/// and so are the curve rows, between the CAM ODT and the look LUTs.
///
/// `LensProfile` has no row of its own: it runs the same remap as
/// `lens_distortion_ca` (`lens::apply_profile` → `apply_resolved_with_auto_scale` →
/// `remap_distortion_ca`) and carries its number; the pointwise de-vignette is
/// free in the model. Pointwise bridge rows carry zero until measured, so they
/// keep a profitable run whole without adding profit of their own.
fn cpu_ms_per_mp(kind: ChainOpKind) -> f32 {
    match kind {
        // Unmeasured, not a measured zero: a mask row spans every local
        // operator and LocalCurves scales with its selection layers, so no
        // per-MP figure describes them. With a device present the mask row is
        // never a CPU candidate.
        ChainOpKind::Masks
        | ChainOpKind::CurveDomain
        | ChainOpKind::LocalCurves
        | ChainOpKind::LensBlur
        | ChainOpKind::Retouch
        | ChainOpKind::Anamorphic
        | ChainOpKind::ProMist
        | ChainOpKind::DarkOrton
        | ChainOpKind::Crisp
        | ChainOpKind::LightWrap => 0.0,
        // AA100 CPU: 2762 ms / 24 MP (Sony), 4757 / 39.81 MP (Fuji),
        // release-fast on the RTX 4070 host. Round the cheaper 115.1 down.
        ChainOpKind::DemosaicSharpen => 110.0,
        ChainOpKind::CaptureSharpen => 4.70,
        ChainOpKind::Nr => 11.11,
        ChainOpKind::LensProfile | ChainOpKind::LensCa => 4.74,
        ChainOpKind::LensManualVignette
        | ChainOpKind::FilmNegative
        | ChainOpKind::WhiteBalance
        | ChainOpKind::CameraProfile
        | ChainOpKind::ProfileLightness
        | ChainOpKind::VibranceSaturation
        | ChainOpKind::Hsl
        | ChainOpKind::Calibration
        | ChainOpKind::Colorist
        | ChainOpKind::ColorGrading
        | ChainOpKind::PointColor
        | ChainOpKind::FilmSimulation
        | ChainOpKind::Orientation
        | ChainOpKind::Transform => 0.0,
        ChainOpKind::Soften => 15.93,
        ChainOpKind::Bloom => 6.37,
        ChainOpKind::Halation => 12.74,
        ChainOpKind::Grain => 13.75,
        ChainOpKind::OutputSharpen => 4.08,
        ChainOpKind::Vignette => 1.19,
        ChainOpKind::PostLut => 2.49,
        ChainOpKind::ProfileCurve | ChainOpKind::PointCurves => 0.93,
        ChainOpKind::ToneCurve => 2.13,
        ChainOpKind::StarvedChroma => 7.73,
        ChainOpKind::Defringe => 3.60,
        ChainOpKind::Clarity => 20.02,
        ChainOpKind::Dehaze => 17.42,
        ChainOpKind::ContrastEqualizer => 108.3,
        ChainOpKind::Sharpen => 6.23,
        ChainOpKind::ToneLog => 6.90,
        // Unmeasured CPU EIGF + zone-weight pass: zero, like the bridge rows.
        ChainOpKind::ChromaMap => 0.0,
        ChainOpKind::CamOdt => 19.94,
    }
}

/// The probe lattice of `starved_chroma` as a fraction of a plane: it reads
/// back one f32 per stride, which is where its reduction cost lives.
const STARVED_PROBE_STRIDE: f32 = crate::operators::detail::starved_chroma::PROBE_STRIDE as f32;

/// Every 4 B lane the dehaze ambient estimate reads back: a probe count fixed
/// by the estimate, times the lanes one probe packs.
const AMBIENT_LANES: f32 = (crate::operators::basic::dehaze::AMBIENT_PROBES
    * super::ops::dehaze::AMBIENT_PROBE_LANES) as f32;

/// 4 B/px planes an op reads back mid-run for its global reduction, on top of
/// the run's final readback. A host frame pass reads all four; the probed
/// reductions read their lattice, and the dehaze probe count is fixed, so its
/// share shrinks as the frame grows.
fn reduction_planes(op: &ChainOpCost, mp: f32) -> f32 {
    match op.kind {
        // Its mean edge reduces on the device: nothing crosses to the host.
        ChainOpKind::Defringe => 0.0,
        // One f32 per PROBE_STRIDE pixels: the probed lattice, not a plane.
        ChainOpKind::StarvedChroma => 1.0 / STARVED_PROBE_STRIDE,
        ChainOpKind::Dehaze if op.host_frame_pass => FRAME_PLANES,
        ChainOpKind::Dehaze => (AMBIENT_LANES / (mp * 1_000_000.0)).min(FRAME_PLANES),
        ChainOpKind::ToneLog => 1.0,
        // The chroma map consumes the EV plane on the device; nothing reads back.
        ChainOpKind::ChromaMap => 0.0,
        ChainOpKind::LensCa if op.host_frame_pass => FRAME_PLANES,
        _ => 0.0,
    }
}

fn cpu_ms(ops: &[ChainOpCost], mp: f32) -> f32 {
    ops.iter()
        .map(|op| cpu_ms_per_mp(op.kind) * op.cpu_multiplier)
        .sum::<f32>()
        * mp
}

/// What the run moves over the bus: a frame upload unless already resident,
/// operator-owned input planes, the frame down, and global-reduction planes.
fn transport_ms(ops: &[ChainOpCost], mp: f32, upload_already_paid: bool) -> f32 {
    let planes_down = FRAME_PLANES + ops.iter().map(|op| reduction_planes(op, mp)).sum::<f32>();
    let frame_upload = if upload_already_paid {
        0.0
    } else {
        UPLOAD_MS_PER_MP
    };
    let extra_upload = ops.iter().map(|op| op.extra_upload_planes).sum::<f32>()
        * (UPLOAD_MS_PER_MP / FRAME_PLANES);
    (frame_upload + extra_upload + planes_down * READBACK_MS_PER_MP_PER_PLANE) * mp
}

fn gpu_ms(ops: &[ChainOpCost], mp: f32, upload_already_paid: bool) -> f32 {
    transport_ms(ops, mp, upload_already_paid) + GPU_EXECUTION_FRACTION * cpu_ms(ops, mp)
}

/// Historical calibration verdict for architecture audits.
pub(crate) fn diagnostic_gpu_is_faster(
    ops: &[ChainOpCost],
    pixels: usize,
    upload_already_paid: bool,
) -> bool {
    let mp = pixels as f32 / 1_000_000.0;
    cpu_ms(ops, mp) > gpu_ms(ops, mp, upload_already_paid)
}
