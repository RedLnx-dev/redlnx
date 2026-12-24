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
// GPU gate of the wgpu spatial ops (feature `gpu`), and their CPU↔GPU parity.
//
// Two suites in one target. The GPU path is judged against itself: absolute
// goldens, GPU goldens captured from the GPU (`harness::assert_gpu_golden`) and
// device contracts. Tests that compare with a CPU operator end in `_cpu_parity`,
// so a filter can leave them out: the everyday test run does, and they run
// before a release.
//
// Rules:
// - the adapter is required: no adapter ⇒ fail with a clear message, never a
//   green skip;
// - tolerances are declared per input class and measured at the port (see the
//   constants); byte identity is not the target (f32 op order differs);
// - every assert prints the measured p99/max.
//
// As the only target the GPU gate builds, this file also carries one
// non-parity contract: an allocation the device refuses is an `Err`, not a
// panic (`allocation_failure_is_an_error_not_a_panic`).
//
// Run on a machine with a GPU adapter:
// `cargo test -p redlnx-render --test gpu_parity`.

#![cfg(feature = "gpu")]
// Test fixtures build adjustments field by field.
#![allow(clippy::field_reassign_with_default)]

mod active_routing;
mod auto_white_balance;
mod cam_odt_output_gamut;
mod chroma_contrast;
mod clarity_preemption;
mod color_nr_native_detail;
mod colour_perpixel;
mod contrast_equalizer;
mod curve_rows;
mod demosaic_sharpen;
mod geometry;
mod glow;
mod grain;
mod highlight_tail;
mod highlights_minus;
mod mask_layers;
mod masks;
mod nr_preemption;
mod output_profile_tail;
mod presenter_golden;
mod preview_pipeline;
mod raw_ca_routing;
mod raw_domain;
mod retouch;
mod scopes;
mod sharpen_family;
mod skin_tone;
mod starved_chroma;
mod tail_perpixel;
mod tonescale_checkpoint;

use std::path::{Path, PathBuf};

use redlnx_common::{CameraProfile, ColorNoiseReduction, DevelopSettings, NoiseReduction};
use redlnx_render::color::OutputProfile;
use redlnx_render::gpu::context::{self, GpuContext};
use redlnx_render::gpu::spatial;
use redlnx_render::gpu::spatial::cam_odt_gpu;
use redlnx_render::gpu::spatial::chain::{self, ChainOpKind, EconomicCtx};
use redlnx_render::gpu::spatial::chroma_scale_gpu;
use redlnx_render::gpu::spatial::clarity_bands;
use redlnx_render::gpu::spatial::tone_log_gpu;
use redlnx_render::operators::basic::dehaze::{self, DehazeParams};
use redlnx_render::operators::basic::local_contrast_bands::{self, LocalContrastBandsParams};
use redlnx_render::operators::basic::white_balance as white_balance_cpu;
use redlnx_render::operators::colour::camera_profile;
use redlnx_render::operators::colour::camera_profile_presets::CameraProfileBaseline;
use redlnx_render::operators::colour::chroma_lever::{self, ChromaScaleParams};
use redlnx_render::operators::colour::tone_curve_lut::UnifiedToneCurve;
use redlnx_render::operators::colour::tone_curve_unified::ToneCurveParams;
use redlnx_render::operators::detail::DetailScale;
use redlnx_render::operators::detail::defringe as defringe_cpu;
use redlnx_render::operators::detail::noise_reduction as nr_cpu;
use redlnx_render::operators::detail::sharpening::{self as sharpen_cpu, SharpeningParams};
use redlnx_render::operators::geometry::lens as lens_cpu;
use redlnx_render::operators::lens as lens_vignette_cpu;
use redlnx_render::pipeline::{LinearImage, RenderContext};

// Reuse each box's existing real-RAW parity assets. A relative path names a
// fixture under the folder `REDLNX_FIXTURES_DIR` points at, outside the repo.
const FIXTURES_DIR_VAR: &str = "REDLNX_FIXTURES_DIR";
#[cfg(target_os = "windows")]
const BAYER_RAW: &str = "pairing_lightroom_redlnx_smoke/RAW_IMAGES/DSC02019.ARW";
#[cfg(not(target_os = "windows"))]
const BAYER_RAW: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../target/lane-out/ml-inference-performance/bayer-ab/raws/DSC05487.ARW"
);
#[cfg(target_os = "windows")]
const XTRANS_RAW: &str = "CAMERE VARIE/FOTOXH2PELLICOLE/DAN24026.RAF";
#[cfg(not(target_os = "windows"))]
const XTRANS_RAW: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../target/lane-out/linux-macos-adaptive-resources/fixtures/fuji-xh2-cc0.RAF"
);
const XTRANS_CLIPPED_RAW: &str = "pairing_lightroom_redlnx_smoke/RAW_IMAGES/DSCF3611.RAF";

mod harness {
    use super::*;

    /// The adapter gate: fails when missing, and the run prints which adapter
    /// executed.
    pub fn require_gpu() -> &'static GpuContext {
        let ctx = context::try_init().expect(
            "GPU parity REQUIRES a wgpu adapter (DX12/Vulkan) on this box — \
             refusing to skip-green without one",
        );
        println!(
            "[gpu-parity] adapter: {} (backend {})",
            ctx.adapter_name, ctx.backend
        );
        ctx
    }

    /// Picks the tolerance measured on the executing adapter.
    ///
    /// Tolerances were measured on an RTX 4070 / DX12; a driver with a different
    /// float order lands above them computing the same result (Radeon 780M
    /// under RADV/Vulkan sits one ulp off on the ops below). Keyed on the
    /// adapter, not the OS, because the driver is the cause; an unmeasured
    /// adapter keeps `tight` and fails until its own floor is measured.
    ///
    /// A tolerance is a floor plus half an ulp at the magnitude the floor arises
    /// at, so a 1-ulp regression still fails.
    pub fn adapter_floor(ctx: &GpuContext, tight: f32, radv: f32) -> f32 {
        if ctx.adapter_name.contains("RADV") {
            radv
        } else {
            tight
        }
    }

    /// Resolves per-box RAWs: an absolute path as is, a relative one under
    /// `REDLNX_FIXTURES_DIR`. An unset variable or a missing RAW is an explicit
    /// skip (`None`). Check this before the GPU gate, so a box with the fixture
    /// but no adapter still fails.
    pub fn fixtures<const N: usize>(fixtures: [(&str, &str); N]) -> Option<[PathBuf; N]> {
        let dir = std::env::var_os(FIXTURES_DIR_VAR);
        let mut present = true;
        let paths = fixtures.map(|(label, path)| {
            let path = Path::new(path);
            let resolved = match &dir {
                _ if path.is_absolute() => path.to_path_buf(),
                Some(dir) => Path::new(dir).join(path),
                None => {
                    eprintln!(
                        "[gpu-parity] SKIP: {FIXTURES_DIR_VAR} unset, {label} needs {}",
                        path.display()
                    );
                    present = false;
                    return PathBuf::new();
                }
            };
            if !resolved.exists() {
                eprintln!(
                    "[gpu-parity] SKIP: real-RAW fixture missing for {label}: {}",
                    resolved.display()
                );
                present = false;
            }
            resolved
        });
        present.then_some(paths)
    }

    /// p99 + max of the per-channel absolute difference between two buffers.
    pub fn diff_stats(a: &LinearImage, b: &LinearImage) -> (f32, f32) {
        assert_eq!((a.width, a.height), (b.width, b.height), "dims must match");
        let mut diffs: Vec<f32> = a
            .pixels
            .iter()
            .zip(b.pixels.iter())
            .flat_map(|(pa, pb)| (0..3).map(move |c| (pa[c] - pb[c]).abs()))
            .collect();
        diffs.sort_by(|x, y| x.total_cmp(y));
        let max = *diffs.last().unwrap_or(&0.0);
        let p99 = diffs[((diffs.len() as f64 * 0.99) as usize).min(diffs.len() - 1)];
        (p99, max)
    }

    /// A GPU golden's relative tolerance. Float order across drivers, adapters
    /// and branch ties moves the sixth significant digit; a changed formula, a
    /// dropped pass, a swapped channel or a shifted pixel moves the fifth.
    pub const GPU_GOLDEN_REL: f64 = 1e-5;

    /// First and second moment of a buffer, each sample weighted by its
    /// position in the flattened buffer (channel included), in f64: one pair
    /// that moves when a value, its channel or its position does.
    pub fn digest(values: impl IntoIterator<Item = f32>) -> [f64; 2] {
        let (mut first, mut second, mut count) = (0.0_f64, 0.0_f64, 0_usize);
        for (index, value) in values.into_iter().enumerate() {
            let value = f64::from(value);
            let weight = 1.0 + (index % 97) as f64 / 97.0;
            first += weight * value;
            second += weight * value * value;
            count += 1;
        }
        assert!(count > 0, "a golden of an empty buffer pins nothing");
        [first / count as f64, second / count as f64]
    }

    /// The golden of the backend running the test: `shared`, unless a measured
    /// difference on that backend is declared in `overrides`. A shared golden
    /// also proves that the adapters agree, so it stays the default; an
    /// override is captured only after `just parity` was read on that backend.
    pub fn golden_for<T: Copy>(shared: T, overrides: &[(wgpu::Backend, T)]) -> T {
        let backend = require_gpu().adapter_info.backend;
        overrides
            .iter()
            .find(|(candidate, _)| *candidate == backend)
            .map_or(shared, |(_, golden)| *golden)
    }

    /// [`GPU_GOLDEN_REL`] for one sampled value of a site golden.
    pub fn gpu_site_tolerance(want: f32) -> f32 {
        (GPU_GOLDEN_REL * f64::from(want.abs()).max(1e-3)) as f32
    }

    pub fn image_values(image: &LinearImage) -> impl Iterator<Item = f32> + '_ {
        image.pixels.iter().flatten().copied()
    }

    /// The GPU arm against its golden. The measured pair is printed in the
    /// constant's syntax, so a deliberate GPU change re-captures it by pasting.
    pub fn assert_gpu_golden(label: &str, values: impl IntoIterator<Item = f32>, golden: [f64; 2]) {
        let measured = digest(values);
        println!("[gpu-golden] {label}: {measured:?}");
        for (moment, (got, want)) in measured.into_iter().zip(golden).enumerate() {
            let tolerance = GPU_GOLDEN_REL * want.abs().max(1e-3);
            assert!(
                (got - want).abs() <= tolerance,
                "{label}: GPU golden moment {moment} moved: measured {measured:?}, golden \
                 {golden:?} (tol {GPU_GOLDEN_REL:e} relative)"
            );
        }
    }

    /// Run CPU vs GPU on clones of `input` and assert the declared
    /// tolerances, printing the measured stats either way.
    pub fn assert_parity(
        ctx: &GpuContext,
        label: &str,
        input: &LinearImage,
        params: &LocalContrastBandsParams,
        tol_p99: f32,
        tol_max: f32,
    ) {
        let mut cpu = input.clone();
        local_contrast_bands::apply(&mut cpu, params, DetailScale::NATIVE);
        let mut gpu = input.clone();
        clarity_bands::apply_linear(ctx, &mut gpu, params, DetailScale::NATIVE).expect("gpu apply");
        // Guard against a dead op passing trivially: the CPU reference must
        // move pixels for an active slider on real signal.
        let (moved_p99, moved_max) = diff_stats(input, &cpu);
        assert!(
            moved_max > 0.0,
            "{label}: CPU reference was a no-op — the parity would be vacuous"
        );
        let (p99, max) = diff_stats(&cpu, &gpu);
        println!(
            "[gpu-parity] {label} tex={:+.2} clar={:+.2} :: p99={p99:.3e} max={max:.3e} \
             (tol {tol_p99:.1e}/{tol_max:.1e}; cpu-op moved p99={moved_p99:.3e} max={moved_max:.3e})",
            params.texture, params.clarity
        );
        assert!(
            p99 <= tol_p99 && max <= tol_max,
            "{label}: CPU↔GPU parity out of tolerance: p99={p99:.3e} (tol {tol_p99:.1e}), \
             max={max:.3e} (tol {tol_max:.1e})"
        );
    }
}

// ---------------------------------------------------------------- inputs --

fn img(pixels: Vec<[f32; 3]>, width: u32) -> LinearImage {
    let height = pixels.len() as u32 / width;
    LinearImage {
        width,
        height,
        pixels,
    }
}

/// Hard step edge (the taper/guided halo danger zone).
fn hard_edge(w: usize, h: usize) -> LinearImage {
    let mut px = vec![[0.30f32, 0.30, 0.30]; w * h];
    for row in px.chunks_mut(w) {
        for p in &mut row[w / 2..] {
            *p = [0.70, 0.70, 0.70];
        }
    }
    img(px, w as u32)
}

/// Smooth diagonal ramp (a≈1 guided pass-through zone).
fn gradient_ramp(w: usize, h: usize) -> LinearImage {
    let mut px = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let v = 0.1 + 0.8 * (x + y) as f32 / (w + h - 2) as f32;
            px.push([v, v * 0.9, v * 0.8]);
        }
    }
    img(px, w as u32)
}

/// Flat field + fine sub-τ noise (τ_tex = 0.12; amplitude 0.02 ≪ τ): the
/// edge-mask protection zone where a mask drift would show first.
fn flat_subtau_noise(w: usize, h: usize) -> LinearImage {
    let mut seed: u64 = 0x5EED_CAFE;
    let mut px = Vec::with_capacity(w * h);
    for _ in 0..w * h {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let r = ((seed >> 40) as f32) / (1u64 << 24) as f32; // [0,1)
        let v = 0.45 + (r - 0.5) * 0.04;
        px.push([v, v, v]);
    }
    img(px, w as u32)
}

/// Maze-like 2px ripple (the X-Trans vermicelli scale): exercises the
/// edge-mask guard + the σ3 texture band together.
fn maze_pattern(w: usize, h: usize) -> LinearImage {
    let mut px = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let ripple = if ((x / 2) + (y / 2)) % 2 == 0 {
                0.04
            } else {
                -0.04
            };
            let v = 0.45 + ripple;
            px.push([v, v, v]);
        }
    }
    img(px, w as u32)
}

fn pointwise_structured(w: usize, h: usize) -> LinearImage {
    let mut pixels = Vec::with_capacity(w * h);
    for y in 0..h {
        let fy = y as f32 / (h - 1) as f32;
        for x in 0..w {
            let fx = x as f32 / (w - 1) as f32;
            pixels.push([
                0.02 + 1.8 * fx * fx,
                0.01 + 0.9 * fy,
                0.03 + 1.2 * (1.0 - fx) * (0.2 + 0.8 * fy),
            ]);
        }
    }
    img(pixels, w as u32)
}

const CAMERA_PROFILE_GPU_TOL: f32 = 1e-5;

fn pointwise_chain_adjustments() -> DevelopSettings {
    let mut adj = DevelopSettings::default();
    adj.lens_corrections
        .chromatic_aberration
        .remove_chromatic_aberration = false;
    adj.lens_corrections.manual.vignette_amount = -80.0;
    adj.lens_corrections.manual.vignette_midpoint = 25.0;
    adj.temperature = 3200;
    adj.tint = 75;
    adj.camera_profile = CameraProfile::AdobeLandscape;
    adj
}

/// The three pointwise rows, planned as one run and executed on the device.
fn pointwise_chain_gpu(
    ctx: &GpuContext,
    input: &LinearImage,
    adj: &DevelopSettings,
) -> LinearImage {
    let runs = chain::plan_economic(adj, &chain_econ_ctx(input, 1.0));
    assert_eq!(runs.len(), 1);
    assert_eq!(
        runs[0].kinds(),
        vec![
            ChainOpKind::LensManualVignette,
            ChainOpKind::WhiteBalance,
            ChainOpKind::CameraProfile,
        ]
    );
    let mut gpu = input.clone();
    chain::execute_run(ctx, &mut gpu, &runs[0]).expect("pointwise chain execute");
    gpu
}

#[test]
fn pointwise_chain_ops_composed_gpu_golden() {
    let ctx = harness::require_gpu();
    let input = pointwise_structured(96, 64);
    let gpu = pointwise_chain_gpu(ctx, &input, &pointwise_chain_adjustments());
    harness::assert_gpu_golden(
        "pointwise-chain",
        harness::image_values(&gpu),
        POINTWISE_CHAIN_GPU_GOLDEN,
    );
}

const POINTWISE_CHAIN_GPU_GOLDEN: [f64; 2] = [0.8340062652038153, 1.0848842299909047];

#[test]
fn pointwise_chain_ops_composed_cpu_parity() {
    let ctx = harness::require_gpu();
    let input = pointwise_structured(96, 64);
    let adj = pointwise_chain_adjustments();

    let mut cpu = input.clone();
    lens_vignette_cpu::apply(&mut cpu, &adj.lens_corrections.manual);
    white_balance_cpu::apply(&mut cpu, 3200, 75, 5600.0, -8.0);
    camera_profile::apply_baseline_preset(&mut cpu, CameraProfileBaseline::Landscape);

    let gpu = pointwise_chain_gpu(ctx, &input, &adj);
    let (p99, max) = harness::diff_stats(&cpu, &gpu);
    println!("[gpu-pointwise-chain] p99={p99:.6e} max={max:.6e}");
    assert!(p99 <= CAMERA_PROFILE_GPU_TOL && max <= 3.0 * CAMERA_PROFILE_GPU_TOL);
}

// ------------------------------------------------------------ tolerances --
//
// Measured on RTX 4070 / Vulkan, texture/clarity at full range on every input
// below. Worst: synthetics p99 2.4e-6 / max 2.5e-6 (maze plane); real RAWs
// (ARW 2048) p99 3.9e-7 / max 1.9e-6. The CPU↔GPU delta is the box3
// accumulator (f64 running window on CPU vs f32 tap sums on GPU) plus pass-order
// rounding. Declared at ~5× the measured worst.
//
// The maze plane is the stiff one: it sits at low guide variance, where the
// clarity fit `a = var/(var + eps)` has slope `1/eps` and amplifies the
// accumulator difference. It moves when CLARITY_GUIDE_EPS moves; its 2.4e-6 is
// four orders below the 8-bit quantum.
const SYNTH_TOL_P99: f32 = 1e-5;
const SYNTH_TOL_MAX: f32 = 1e-5;

// NR: the exact-conv path is tap-order-identical to the CPU (ULP class); the
// σ>10 chroma box3 path (the smoothness-100 synthetic at native scale; preview
// scales keep σ ≤ 10) pays the same accumulator gap as clarity. Measured on RTX
// 4070 / Vulkan: synthetics p99 1.2e-7 / max 4.8e-7; real RAWs (ARW+RAF,
// 1280/2048) p99 6.0e-8 / max 2.4e-7. Declared at ~4× the measured worst.
const NR_SYNTH_TOL_P99: f32 = 5e-7;
const NR_SYNTH_TOL_MAX: f32 = 2e-6;

/// Full-range slider combos: texture is two-sided by design; clarity is
/// solo-positive in the product (the dispatch clamps < 0), so its full
/// range is +1.0. The zero-axis combos pin each band alone.
const COMBOS: [(f32, f32); 4] = [(1.0, 1.0), (-1.0, 1.0), (1.0, 0.0), (0.0, 1.0)];

fn danger_zone_inputs() -> [(&'static str, LinearImage); 4] {
    [
        ("hard-edge 256x64", hard_edge(256, 64)),
        ("gradient 256x64", gradient_ramp(256, 64)),
        ("flat+subtau-noise 128x128", flat_subtau_noise(128, 128)),
        ("maze 128x128", maze_pattern(128, 128)),
    ]
}

/// Texture/clarity on the device over the danger-zone planes; one golden per
/// plane covers its four slider combinations.
#[test]
fn synthetic_danger_zone_gpu_golden() {
    let ctx = harness::require_gpu();
    let goldens = harness::golden_for(
        DANGER_ZONE_GPU_GOLDEN,
        &[(wgpu::Backend::Metal, DANGER_ZONE_METAL_GPU_GOLDEN)],
    );
    for ((label, input), golden) in danger_zone_inputs().iter().zip(goldens) {
        let mut values = Vec::new();
        for (texture, clarity) in COMBOS {
            let mut gpu = input.clone();
            clarity_bands::apply_linear(
                ctx,
                &mut gpu,
                &LocalContrastBandsParams { texture, clarity },
                DetailScale::NATIVE,
            )
            .expect("gpu apply");
            values.extend(harness::image_values(&gpu));
        }
        harness::assert_gpu_golden(label, values, golden);
    }
}

const DANGER_ZONE_GPU_GOLDEN: [[f64; 2]; 4] = [
    [0.7472206549540462, 0.4341841578901626],
    [0.6716684358239996, 0.3496984441104101],
    [0.6729234658969809, 0.30415273780071755],
    [0.6786927148728922, 0.3258566650216087],
];

// The maze plane amplifies the float differences by `1/eps` (see SYNTH_TOL_P99).
// Metal, in IEEE math, moves it 1.4e-5 from the CPU, far below the 8-bit quantum.
const DANGER_ZONE_METAL_GPU_GOLDEN: [[f64; 2]; 4] = [
    DANGER_ZONE_GPU_GOLDEN[0],
    DANGER_ZONE_GPU_GOLDEN[1],
    DANGER_ZONE_GPU_GOLDEN[2],
    [0.678690863170968, 0.32585197345652556],
];

#[test]
fn synthetic_danger_zone_cpu_parity() {
    let ctx = harness::require_gpu();
    for (label, input) in &danger_zone_inputs() {
        for (texture, clarity) in COMBOS {
            harness::assert_parity(
                ctx,
                label,
                input,
                &LocalContrastBandsParams { texture, clarity },
                SYNTH_TOL_P99,
                SYNTH_TOL_MAX,
            );
        }
    }
}

// ------------------------------------------------------------------- NR --

fn nr(luminance: i32, detail: i32, contrast: i32) -> NoiseReduction {
    NoiseReduction {
        luminance,
        luminance_detail: detail,
        luminance_contrast: contrast,
        smoothness: 0,
    }
}

fn cnr(amount: i32, detail: i32, smoothness: i32) -> ColorNoiseReduction {
    ColorNoiseReduction {
        amount,
        detail,
        smoothness,
    }
}

/// Flat grey + alternating luma speckle + period-3 chroma speckle (the same
/// class as the CPU operator's own `noisy()` fixture) — luma AND chroma NR
/// both have real signal, plus linear >1 highlights (danger zone).
fn nr_noisy(w: usize, h: usize) -> LinearImage {
    let mut px = vec![[0.0_f32; 3]; w * h];
    for (i, p) in px.iter_mut().enumerate() {
        let n = if i % 2 == 0 { 0.06 } else { -0.06 };
        let cn = if i % 3 == 0 { 0.05 } else { -0.04 };
        *p = [0.5 + n + cn, 0.5 + n, 0.5 + n - cn];
        if i % 97 == 0 {
            *p = [3.1, 2.45, 2.05]; // scene-linear highlight, must not clamp
        }
    }
    img(px, w as u32)
}

// -------------------------------------------------------------- sharpen --

/// Step edge + fine ripple (the sharpen oracle's own fixture class) with
/// scene-linear >1 highlights — soft-threshold and halo danger zones.
fn sharpen_edge_ripple(w: usize, h: usize) -> LinearImage {
    let mut px = vec![[0.0_f32; 3]; w * h];
    for y in 0..h {
        for x in 0..w {
            let base = if x >= w / 2 { 0.60_f32 } else { 0.20 };
            let v = base + 0.008 * (x as f32 * 1.3).sin();
            px[y * w + x] = [v, v, v];
            if (x + y) % 113 == 0 {
                px[y * w + x] = [3.1, 2.45, 2.05];
            }
        }
    }
    img(px, w as u32)
}

// ------------------------------------------------------------- defringe --

/// Grey field + thin violet fringe stripes on a hard luminance edge (the
/// fringe) + a large flat violet block + a flat green block (legitimate
/// colour, edge-gate protection zone) + >1 linear highlights.
fn defringe_scene(w: usize, h: usize) -> LinearImage {
    let mut px = vec![[0.45_f32, 0.45, 0.45]; w * h];
    for y in 0..h {
        for x in 0..w {
            let p = &mut px[y * w + x];
            if x >= w / 2 {
                *p = [0.85, 0.85, 0.85]; // hard luminance edge at w/2
            }
            if x == w / 2 || x == w / 2 + 1 {
                *p = [0.62, 0.38, 0.78]; // thin violet fringe on the edge
            }
            if x == w / 4 {
                *p = [0.42, 0.68, 0.35]; // thin green fringe column
            }
            // Flat saturated blocks well away from edges (must be protected).
            if x > w / 8 && x < w / 5 && y > h / 8 && y < h / 3 {
                *p = [0.55, 0.30, 0.70];
            }
            if x > (3 * w) / 4 && y > (2 * h) / 3 {
                *p = [0.30, 0.65, 0.28];
            }
            if (x + y) % 127 == 0 {
                *p = [3.1, 2.45, 2.05];
            }
        }
    }
    img(px, w as u32)
}

fn dfr(p_amt: f32, g_amt: f32, p_on: bool, g_on: bool) -> redlnx_common::DefringeSettings {
    redlnx_common::DefringeSettings {
        purple_amount: p_amt,
        purple_hue_low: 30.0,
        purple_hue_high: 70.0,
        green_amount: g_amt,
        green_hue_low: 40.0,
        green_hue_high: 60.0,
        enable_purple: p_on,
        enable_green: g_on,
        automatic: false,
    }
}

// ----------------------------------------------------------------- lens --

fn lens_man(distortion: f32) -> redlnx_common::ManualLensCorrections {
    redlnx_common::ManualLensCorrections {
        distortion,
        distortion_midpoint: 50.0,
        vignette_amount: 0.0,
        vignette_midpoint: 50.0,
        horizontal_perspective: 0.0,
        vertical_perspective: 0.0,
        aspect_ratio: 0.0,
        scale: 100.0,
        rotation: 0.0,
        center_x: 0.0,
        center_y: 0.0,
    }
}

fn lens_caset(r: f32, b: f32, auto: bool) -> redlnx_common::ChromaticAberrationSettings {
    redlnx_common::ChromaticAberrationSettings {
        red_cyan: r,
        blue_yellow: b,
        green_magenta: 0.0,
        fringe_threshold: 50.0,
        defringe_radius: 2.0,
        remove_chromatic_aberration: auto,
    }
}

// ---------------------------------------------------------------- chain --
//
// Chain-residency gates: the CPU reference is the same row operators in
// pipeline order; the GPU side is plan_* + execute_run (one upload, resident
// sequence, one readback). Tolerances are composed per input class from the
// measured worst.
//
// A chain feeds each member the previous member's GPU output, so upstream
// ULP/geometric deltas (the lens warp's ∇I·ULP(coord) bound) land on the next
// op's input. Smooth ops only compound ULPs (NR+lensCA on ARW@2048: p99 7.6e-7 /
// max 8.5e-6). Defringe ends in hard gates (MIN_SAT, band edges, edge gate): a
// borderline pixel can flip in or out of the desaturation, a desat-sized step
// (~1e-2 on scene-linear speculars). Full econ chain ARW@2048: p99 8.2e-7,
// diffs >1e-4 = 1.19 ppm, max 9.7e-3. So the econ RAW gate is composite: tight
// p99 + a ppm bound on gate flips + a step ceiling. Clarity+dehaze has no hard
// per-pixel gate: plain p99/max.
//
// Measured before the Lab detector (RTX 4070, Vulkan): econ synth
// (rings+fringe+noise 256x160) p99 2.4e-6 / max 3.8e-5; econ RAW (ARW+RAF,
// 1280/2048) worst p99 2.5e-6 / flips 1.79 ppm / max 9.7e-3; clarity+dehaze
// synth p99 3.6e-7 / max 1.9e-6; clarity+dehaze RAW worst p99 1.2e-6 / max
// 1.7e-5. The Lab synthetic-chain budget and its isolated port check follow.
const CHAIN_ECON_SYNTH_TOL_P99: f32 = 1e-5;
// NR/lens input drift up to 5.2e-5 grows to 2.25e-4 across the Lab fringe boundary.
// The same-input defringe check below isolates the port from that propagated error.
const CHAIN_ECON_SYNTH_TOL_MAX: f32 = 3e-4;

/// Engaged economic-run edit: NR + manual lens distortion/CA + defringe,
/// with WB / manual vignette / camera profile at their exact identities so
/// the whole run is one contiguous chain.
fn chain_econ_adjustments() -> DevelopSettings {
    let mut adj = DevelopSettings::default();
    // Tests the economic rows, not the camera baseline: pin the flat profile
    // (`default()` resolves to the shaped Standard baseline).
    adj.camera_profile = CameraProfile::AdobeNeutral;
    adj.noise_reduction = nr(60, 30, 20);
    adj.color_noise_reduction = cnr(50, 20, 30);
    adj.lens_corrections.manual = lens_man(40.0);
    adj.lens_corrections.chromatic_aberration = lens_caset(30.0, -20.0, false);
    adj.lens_corrections.defringe = dfr(100.0, 100.0, true, true);
    adj
}

fn chain_econ_ctx(image: &LinearImage, detail_scale: f32) -> EconomicCtx<'static> {
    EconomicCtx {
        demosaic_sharpen: false,
        lens_profile: None,
        detail_scale,
        frame: redlnx_render::frame_context::FrameContext::full_frame(
            None,
            (image.width, image.height),
        ),
        camera_make: None,
        camera_model: None,
        iso: None,
        sensor_to_buffer: None,
        as_shot_cct: 5600.0,
        as_shot_tint: -8.0,
        capture_white: None,
        camera_hue_sat: None,
        exif_orientation: None,
        starved_chroma: None,
    }
}

/// The CPU reference of the economic run: the same row operators, in row
/// order, each asserted non-vacuous on this input.
fn chain_econ_cpu_reference(input: &LinearImage, adj: &DevelopSettings) -> LinearImage {
    let scale = DetailScale::from_factor(1.0);
    let mut cpu = input.clone();
    nr_cpu::apply_scaled_iso(
        &mut cpu,
        &adj.noise_reduction,
        &adj.color_noise_reduction,
        scale,
        None,
        None,
        None,
        None,
    );
    let after_nr = cpu.clone();
    let (nr_p99, nr_max) = harness::diff_stats(input, &after_nr);
    assert!(nr_max > 0.0, "chain econ: NR row was a no-op (vacuous)");
    lens_cpu::apply(
        &mut cpu,
        &adj.lens_corrections.manual,
        &adj.lens_corrections.chromatic_aberration,
    );
    let after_lens = cpu.clone();
    let (_, lens_max) = harness::diff_stats(&after_nr, &after_lens);
    assert!(lens_max > 0.0, "chain econ: lens row was a no-op (vacuous)");
    defringe_cpu::apply_row(&mut cpu, &adj.lens_corrections.defringe, false, scale);
    let (_, dfr_max) = harness::diff_stats(&after_lens, &cpu);
    assert!(
        dfr_max > 0.0,
        "chain econ: defringe row was a no-op (vacuous)"
    );
    println!(
        "[gpu-chain] econ cpu rows moved: nr p99={nr_p99:.3e} max={nr_max:.3e} \
         lens max={lens_max:.3e} defringe max={dfr_max:.3e}"
    );
    cpu
}

/// Rings + hard fringe columns + fine speckle: every member of the economic
/// chain has real signal (NR the speckle, the warp the rings/edges, defringe
/// the violet/green columns).
fn chain_econ_scene(w: usize, h: usize) -> LinearImage {
    let mut scene = defringe_scene(w, h);
    for (i, p) in scene.pixels.iter_mut().enumerate() {
        let n = if i % 2 == 0 { 0.03 } else { -0.03 };
        p[0] = (p[0] + n).max(0.0);
        p[1] = (p[1] + n).max(0.0);
        p[2] = (p[2] + n).max(0.0);
    }
    scene
}

/// A resident frame is adoptable only while it holds the pixels its owner
/// expects. `advance` mutates the device copy op by op, so a run failing
/// partway leaves a half-processed frame while the caller's image is untouched;
/// re-parking it would pass that state to the next run unnoticed. The failure is
/// injected at the readback's size guard, which fires after the ops ran.
#[test]
fn a_failed_run_does_not_leave_its_frame_resident() {
    let ctx = harness::require_gpu();
    let scene = chain_econ_scene(128, 96);
    let adj = chain_econ_adjustments();
    let plan = || chain::plan_economic(&adj, &chain_econ_ctx(&scene, 1.0));
    let frame = || spatial::GpuImage::upload(ctx, &scene).expect("resident frame upload");

    let mut covered = scene.clone();
    let mut chains = chain::PlannedChains::new(plan(), chain::ResidentLifetime::Caller);
    chains.adopt_resident(frame());
    assert!(
        chains.advance(ChainOpKind::Nr, &mut covered),
        "control arm: the economic run must be taken on a resident frame"
    );
    assert!(
        chains.take_resident().is_some(),
        "control arm: a Caller run that succeeded keeps its frame"
    );

    let mut short = scene.clone();
    short.pixels.pop();
    let before = short.pixels.clone();
    let mut chains = chain::PlannedChains::new(plan(), chain::ResidentLifetime::Caller);
    chains.adopt_resident(frame());
    assert!(
        !chains.advance(ChainOpKind::Nr, &mut short),
        "a run whose readback refused cannot report its rows as covered"
    );
    assert!(
        chains.take_resident().is_none(),
        "a failed run must invalidate the device entry it ran on"
    );
    assert_eq!(
        before, short.pixels,
        "fallback atomico: the image is intact"
    );
    assert_eq!(
        chains.last_routing_reason(),
        Some(chain::GpuRoutingReason::GpuErrorFallback)
    );
}

#[test]
fn chain_economic_synthetic_cpu_parity() {
    let ctx = harness::require_gpu();
    let input = chain_econ_scene(256, 160);
    let adj = chain_econ_adjustments();
    let cpu = chain_econ_cpu_reference(&input, &adj);

    let runs = chain::plan_economic(&adj, &chain_econ_ctx(&input, 1.0));
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].len(), 3);
    let mut gpu = input.clone();
    let timings = chain::execute_run(ctx, &mut gpu, &runs[0]).expect("chain execute");
    let mut pre_adj = adj.clone();
    pre_adj.lens_corrections.defringe = dfr(0.0, 0.0, false, false);
    let pre_runs = chain::plan_economic(&pre_adj, &chain_econ_ctx(&input, 1.0));
    assert_eq!(pre_runs.len(), 1);
    assert_eq!(pre_runs[0].len(), 2);
    let mut pre_gpu = input.clone();
    chain::execute_run(ctx, &mut pre_gpu, &pre_runs[0]).expect("NR/lens prefix");
    let mut cpu_on_gpu = pre_gpu;
    defringe_cpu::apply_row(
        &mut cpu_on_gpu,
        &adj.lens_corrections.defringe,
        false,
        DetailScale::from_factor(1.0),
    );
    let (_, isolated_max) = harness::diff_stats(&cpu_on_gpu, &gpu);
    assert!(
        isolated_max <= 2e-5,
        "same-input defringe parity out of tolerance: {isolated_max:.3e}"
    );
    println!("[gpu-chain] same-input defringe max={isolated_max:.3e} (tol 2e-5)");
    let (p99, max) = harness::diff_stats(&cpu, &gpu);
    println!(
        "[gpu-chain] econ-synth NR+lensCA+defringe: p99={p99:.3e} max={max:.3e} \
         (tol {CHAIN_ECON_SYNTH_TOL_P99:.1e}/{CHAIN_ECON_SYNTH_TOL_MAX:.1e}; \
         upload {:.2}ms ops {:.2}ms readback wait {:.2}ms copy {:.2}ms)",
        timings.upload.as_secs_f64() * 1000.0,
        timings.ops.as_secs_f64() * 1000.0,
        timings.readback_wait.as_secs_f64() * 1000.0,
        timings.readback_copy.as_secs_f64() * 1000.0,
    );
    assert!(
        p99 <= CHAIN_ECON_SYNTH_TOL_P99 && max <= CHAIN_ECON_SYNTH_TOL_MAX,
        "econ chain parity out of tolerance: p99={p99:.3e}, max={max:.3e}"
    );
}

/// The develop edit that puts the USM row in a chain run: clarity+dehaze
/// engaged, sharpening at the shipped default (Amount 60), everything between
/// lc_dehaze and `sharpening` left at its identity.
fn chain_tail_sharpen_adjustments() -> DevelopSettings {
    let mut adj = DevelopSettings::default();
    // Tail-row canary, not the camera baseline: pin the flat rendering so the
    // cold-start Standard profile does not add a CameraProfile op to the plan.
    adj.camera_profile = CameraProfile::AdobeNeutral;
    adj.lens_corrections
        .chromatic_aberration
        .remove_chromatic_aberration = false;
    adj.texture = 100;
    adj.clarity = 100;
    adj.dehaze = 80;
    adj
}

/// The CPU rows the tail run stands in for, in row order, each asserted
/// non-vacuous on this input.
fn chain_tail_sharpen_cpu_reference(input: &LinearImage, adj: &DevelopSettings) -> LinearImage {
    let mut cpu = input.clone();
    local_contrast_bands::apply(
        &mut cpu,
        &LocalContrastBandsParams {
            texture: adj.texture as f32 / 100.0,
            clarity: adj.clarity as f32 / 100.0,
        },
        DetailScale::NATIVE,
    );
    let after_clarity = cpu.clone();
    let (_, cl_max) = harness::diff_stats(input, &after_clarity);
    assert!(
        cl_max > 0.0,
        "chain tail: clarity row was a no-op (vacuous)"
    );
    dehaze::apply(
        &mut cpu,
        &DehazeParams {
            amount: dehaze::slider_to_amount(adj.dehaze as f32),
        },
        DetailScale::NATIVE,
    );
    let after_dehaze = cpu.clone();
    let (_, dh_max) = harness::diff_stats(&after_clarity, &after_dehaze);
    assert!(dh_max > 0.0, "chain tail: dehaze row was a no-op (vacuous)");
    sharpen_cpu::apply_scaled(
        &mut cpu,
        &SharpeningParams::from_settings(&adj.sharpening),
        DetailScale::NATIVE,
    );
    let (_, sh_max) = harness::diff_stats(&after_dehaze, &cpu);
    assert!(
        sh_max > 0.0,
        "chain tail: sharpen row was a no-op (vacuous)"
    );
    cpu
}

// The USM inside a chain run, against the three CPU rows it stands in for. The
// kernel's own parity is pinned by SHARPEN_* on a CPU-fed buffer; this class
// adds the composition: the USM reading pixels two resident ops wrote, with no
// CPU round trip in between.
//
// Measured on RTX 4070 / Vulkan, 3 runs, deterministic to the printed digits:
// edge+ripple 256x160 p99 1.073e-6 / max 1.221e-4; maze 128x128 p99 9.224e-6 /
// max 9.418e-6. Declared at ~2.5x the measured worst. Each plane owns both
// bounds: the divergence is a property of the input.
//
// edge+ripple carries scene-linear 3.1 spikes where clarity+dehaze alone
// measures max 8.7e-5 (worst pixel 4.4638 vs 4.4639, ULP class at that
// magnitude); the USM scales it by its Amount (0.95/80 → 1.19) to 1.221e-4. Its
// p99 is 4.351e-6 with positive dehaze dividing by `t ≥ t_min`: the dehaze row
// is bit-exact on its own input but re-measures A0 on the clarity output and
// scales that drift by the recovery gain. Declared at ~2.3x.
//
// The maze plane lies in [0.41, 0.49], all at low guide variance, where the
// clarity fit `a = var/(var + eps)` has slope `1/eps`: the f64 (CPU) vs f32
// (GPU) box sums differ in `var` and reach `a` times `1/eps`. The current
// CLARITY_GUIDE_EPS gives 9.22e-6. Deterministic run to run and four orders
// below the 8-bit quantum.
const CHAIN_TAIL_SHARPEN_HIGHLIGHT_TOL_P99: f32 = 1e-5;
const CHAIN_TAIL_SHARPEN_HIGHLIGHT_TOL_MAX: f32 = 3e-4;
const CHAIN_TAIL_SHARPEN_MAZE_TOL_P99: f32 = 2.5e-5;
const CHAIN_TAIL_SHARPEN_MAZE_TOL_MAX: f32 = 2.5e-5;

/// The clarity → dehaze → USM run on the device, plan checked.
fn chain_tail_sharpen_gpu(
    ctx: &GpuContext,
    label: &str,
    input: &LinearImage,
    adj: &DevelopSettings,
) -> (LinearImage, chain::ChainTimings) {
    let (runs, breaks) = chain::plan_export_tail(adj, &chain_econ_ctx(input, 1.0)).into_parts();
    assert!(breaks.is_empty(), "{label}: unexpected breaks: {breaks:?}");
    let run = runs.last().expect("tail run");
    assert_eq!(
        run.kinds(),
        vec![
            ChainOpKind::Clarity,
            ChainOpKind::Dehaze,
            ChainOpKind::Sharpen
        ]
    );
    let mut gpu = input.clone();
    let timings = chain::execute_run(ctx, &mut gpu, run).expect("chain execute");
    (gpu, timings)
}

#[test]
fn chain_tail_sharpen_synthetic_gpu_golden() {
    let ctx = harness::require_gpu();
    let adj = chain_tail_sharpen_adjustments();
    for ((label, input), golden) in [
        ("edge+ripple 256x160", sharpen_edge_ripple(256, 160)),
        ("maze 128x128", maze_pattern(128, 128)),
    ]
    .iter()
    .zip(harness::golden_for(
        CHAIN_TAIL_SHARPEN_GPU_GOLDEN,
        &[(wgpu::Backend::Metal, CHAIN_TAIL_SHARPEN_METAL_GPU_GOLDEN)],
    )) {
        let (gpu, _) = chain_tail_sharpen_gpu(ctx, label, input, &adj);
        harness::assert_gpu_golden(label, harness::image_values(&gpu), golden);
    }
}

const CHAIN_TAIL_SHARPEN_GPU_GOLDEN: [[f64; 2]; 2] = [
    [0.6125558294080755, 1.4133800217282255],
    [0.9486367486999864, 0.7697815620792686],
];

// The same stiff plane; Metal, in IEEE math, moves it 7e-5 from the shared golden.
const CHAIN_TAIL_SHARPEN_METAL_GPU_GOLDEN: [[f64; 2]; 2] = [
    CHAIN_TAIL_SHARPEN_GPU_GOLDEN[0],
    [0.9487035487608265, 0.7698364842225875],
];

#[test]
fn chain_tail_sharpen_synthetic_cpu_parity() {
    let ctx = harness::require_gpu();
    let adj = chain_tail_sharpen_adjustments();
    // Two populations: a structured plane (step edge + ripple + >1 highlights)
    // and the danger zone the USM's edge-mask guard exists for (the X-Trans
    // vermicelli scale). A smooth plane alone stays green through a defect.
    let inputs: [(&str, LinearImage, f32, f32); 2] = [
        (
            "edge+ripple 256x160",
            sharpen_edge_ripple(256, 160),
            CHAIN_TAIL_SHARPEN_HIGHLIGHT_TOL_P99,
            CHAIN_TAIL_SHARPEN_HIGHLIGHT_TOL_MAX,
        ),
        (
            "maze 128x128",
            maze_pattern(128, 128),
            CHAIN_TAIL_SHARPEN_MAZE_TOL_P99,
            CHAIN_TAIL_SHARPEN_MAZE_TOL_MAX,
        ),
    ];
    for (label, input, tol_p99, tol_max) in &inputs {
        let cpu = chain_tail_sharpen_cpu_reference(input, &adj);
        let (gpu, timings) = chain_tail_sharpen_gpu(ctx, label, input, &adj);
        let (p99, max) = harness::diff_stats(&cpu, &gpu);
        println!(
            "[gpu-chain] tail-sharpen {label}: p99={p99:.3e} max={max:.3e} \
             (tol {tol_p99:.1e}/{tol_max:.1e}; \
             upload {:.2}ms ops {:.2}ms readback wait {:.2}ms copy {:.2}ms)",
            timings.upload.as_secs_f64() * 1000.0,
            timings.ops.as_secs_f64() * 1000.0,
            timings.readback_wait.as_secs_f64() * 1000.0,
            timings.readback_copy.as_secs_f64() * 1000.0,
        );
        assert!(
            p99 <= *tol_p99 && max <= *tol_max,
            "{label}: tail-sharpen chain parity out of tolerance: p99={p99:.3e}, max={max:.3e}"
        );
    }
}

// Not a parity test: what the device does when it cannot serve an allocation.
// Here because this is the only target the GPU gate builds.
#[test]
fn allocation_failure_is_an_error_not_a_panic() {
    let ctx = harness::require_gpu();
    // Past any card's VRAM and the host RAM a driver could fall back to.
    // `max_buffer_size` is u64::MAX here, so no size is refused up front: the
    // allocator itself refuses, as a 4 GB card does for a 40 MP frame.
    const IMPOSSIBLE_BYTES: u64 = 48 << 30;
    let descriptor = |size: u64| wgpu::BufferDescriptor {
        label: Some("redlnx-alloc-contract"),
        size,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    };
    let err = spatial::create_buffer_checked(&ctx.device, &descriptor(IMPOSSIBLE_BYTES))
        .expect_err("an impossible allocation must come back as Err, never as a buffer");
    println!("[gpu-alloc] {err}");
    assert!(
        err.contains("redlnx-alloc-contract"),
        "the error must name the buffer that failed: {err}"
    );
    assert!(
        err.contains(&IMPOSSIBLE_BYTES.to_string()),
        "the error must name the bytes it asked for: {err}"
    );
    // Reaching here = the process survived the refusal; the run falls back to
    // its CPU rows and the next photo still gets the GPU.
    spatial::create_buffer_checked(&ctx.device, &descriptor(4096))
        .expect("the device stays usable after a refused allocation");
}

fn cam_odt_danger(w: usize, h: usize) -> LinearImage {
    const VALUES: [[f32; 3]; 16] = [
        [0.0, 0.0, 0.0],
        [1e-7, 2e-7, 4e-7],
        [0.18, 0.18, 0.18],
        [1.0, 1.0, 1.0],
        [16.0, 16.0, 16.0],
        [64.0, 64.0, 64.0],
        [16.0, 0.0, 0.0],
        [0.0, 16.0, 0.0],
        [0.0, 0.0, 16.0],
        [4.0, 0.02, 0.01],
        [0.01, 4.0, 0.02],
        [0.02, 0.01, 4.0],
        [-0.25, 0.5, 1.0],
        [1.0, -0.25, 0.5],
        [0.5, 1.0, -0.25],
        [8.0, 1.0, 12.0],
    ];
    let pixels = (0..w * h).map(|i| VALUES[i % VALUES.len()]).collect();
    img(pixels, w as u32)
}

fn cam_odt_structured(w: usize, h: usize) -> LinearImage {
    let mut pixels = Vec::with_capacity(w * h);
    for y in 0..h {
        let fy = y as f32 / (h - 1) as f32;
        for x in 0..w {
            let fx = x as f32 / (w - 1) as f32;
            pixels.push([4.0 * fx * fx, 2.0 * fy, 8.0 * (1.0 - fx) * (0.1 + 0.9 * fy)]);
        }
    }
    img(pixels, w as u32)
}

fn tone_log_params() -> tone_log_gpu::ToneLogParams {
    tone_log_gpu::ToneLogParams {
        highlights: -0.4,
        shadows: 0.3,
        whites: 0.15,
        blacks: -0.1,
        exposure_ev: 0.65,
    }
}

/// A soft zone and a hard-edged one that overlap at -1.3 EV.
fn chroma_scale_params() -> ChromaScaleParams {
    let zone = |id, center_ev, half_width_ev, transition_ev, chroma| redlnx_common::TonalZone {
        id,
        enabled: true,
        center_ev,
        half_width_ev,
        transition_ev,
        chroma,
    };
    ChromaScaleParams {
        chroma_contrast: 0.0,
        exposure_ev: 0.35,
        zones: chroma_lever::TonalZoneTable::from_set(&redlnx_common::TonalZoneSet {
            version: 1,
            zones: vec![zone(1, -3.0, 0.8, 1.5, 0.7), zone(2, 1.0, 2.5, 0.0, -0.5)],
        }),
    }
}

const CHROMA_SCALE_GPU_GOLDEN_TOL: f32 = 5e-7;
const CHROMA_SCALE_GPU_GOLDEN: [f32; 8] = [
    1.0, 1.0, 1.24696, 1.3149999, 1.3149999, 0.91559166, 0.775, 0.775,
];

#[test]
fn chroma_scale_gpu_absolute_golden() {
    let ev_map = [-8.0, -5.5, -4.25, -3.0, -2.2, -1.3, -0.4, 2.5];
    let gpu = chroma_scale_gpu::apply_planes(
        harness::require_gpu(),
        &ev_map,
        &[],
        ev_map.len() as u32,
        1,
        chroma_scale_params(),
    )
    .expect("GPU chroma scale")
    .expect("active chroma parameters produce a scale plane");
    println!("[gpu-chroma-scale] golden={gpu:?}");
    for (site, (got, want)) in gpu.iter().zip(CHROMA_SCALE_GPU_GOLDEN).enumerate() {
        let delta = (got - want).abs();
        assert!(
            delta <= CHROMA_SCALE_GPU_GOLDEN_TOL,
            "chroma scale GPU golden site {site}: got {got}, want {want}, delta={delta:.6e}"
        );
    }
}

/// Captured from the GPU arm; judged at `harness::gpu_site_tolerance`.
const TONE_LOG_GPU_GOLDEN: [[f32; 3]; 4] = [
    [0.0, 0.0, 0.11053782],
    [0.49344072, 0.0, 0.19125113],
    [0.67175704, 0.6682769, 1.4506005],
    [2.5937684, 1.2968842, 0.0],
];

#[test]
fn tone_log_gpu_absolute_golden() {
    let mut gpu = cam_odt_structured(96, 64);
    tone_log_gpu::apply_linear(harness::require_gpu(), &mut gpu, tone_log_params())
        .expect("gpu tone-log");
    let sites = [0, 48, gpu.pixels.len() / 2 + 48, gpu.pixels.len() - 1];
    println!(
        "[gpu-tone-log] golden={:?}",
        sites.map(|index| gpu.pixels[index])
    );
    for (site, (&index, expected)) in sites.iter().zip(TONE_LOG_GPU_GOLDEN).enumerate() {
        for (channel, want) in expected.into_iter().enumerate() {
            let got = gpu.pixels[index][channel];
            let delta = (got - want).abs();
            assert!(
                delta <= harness::gpu_site_tolerance(want),
                "tone-log gpu golden site {site} ch{channel}: got {got}, want {want}, delta={delta:.6e}"
            );
        }
    }
}

const CAM_ODT_GPU_GOLDEN: [[f32; 3]; 4] = [
    [0.20019582, 0.2812801, 0.7216287],
    [0.3327398, 0.2075404, 0.9125941],
    [0.85366875, 0.8648185, 0.99000555],
    [1.0, 0.9601098, 0.9010528],
];
/// Absolute GPU-arm golden, captured from the GPU and judged at
/// `harness::gpu_site_tolerance`: interpolation, the optional chroma plane,
/// shoulder, gamut compression, and the final CAM inverse all contribute to
/// these sites.
#[test]
fn cam_odt_gpu_absolute_golden() {
    let ctx = harness::require_gpu();
    let input = cam_odt_structured(96, 64);
    let chroma: Vec<f32> = (0..input.pixels.len())
        .map(|i| 0.35 + 1.3 * (i % input.width as usize) as f32 / (input.width - 1) as f32)
        .collect();
    let curve = UnifiedToneCurve::build(
        &ToneCurveParams {
            exposure_ev: 1.25,
            contrast: 0.55,
            ..ToneCurveParams::NEUTRAL
        },
        true,
    );
    let mut gpu = input;
    cam_odt_gpu::apply_linear(ctx, &mut gpu, &curve, Some(&chroma), OutputProfile::Srgb)
        .expect("gpu CAM ODT");
    let sites = [0, 15, 32 * 96 + 48, 63 * 96 + 95];
    println!(
        "[gpu-cam-odt] golden={:?}",
        sites.map(|index| gpu.pixels[index])
    );
    for (site, (&idx, expected)) in sites.iter().zip(CAM_ODT_GPU_GOLDEN.iter()).enumerate() {
        for (channel, &want) in expected.iter().enumerate() {
            let got = gpu.pixels[idx][channel];
            let delta = (got - want).abs();
            let tolerance = harness::gpu_site_tolerance(want);
            assert!(
                delta <= tolerance,
                "cam ODT gpu golden site {site} ch{channel}: got {got} expect {want} \
                 (delta {delta:.3e}, tol {tolerance:.1e})"
            );
        }
    }
}

include!("parity_distribution.rs");
include!("wysiwyg_cross_adapter.rs");
// The two CFA-stage families, included rather than a `mod` to keep their test
// names; the file reads `harness`, `LinearImage` and `spatial` from this scope.
include!("demosaic_cross_adapter.rs");
