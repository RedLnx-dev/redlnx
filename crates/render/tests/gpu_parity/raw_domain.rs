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
// The raw domain before the demosaic: the opposed highlight rebuild
// (`highlights_p0_gpu`), against the CPU operator, measured on a CFA plane
// (one channel per photosite, so an RGB diff would compare non-existent colours).
//
// Where the arms differ:
//   * the chroma estimate is a float reduction; the device keeps the CPU's
//     order within a row and re-associates only at row boundaries;
//   * WGSL has no cbrt, so `refavg` runs a Newton refinement; the rebuild
//     cubes its result.
// Clip masks, dilation and the `max` headroom are integer or order-free and
// bit-identical.

use redlnx_render::gpu::spatial::highlights_p0_gpu;

use super::harness;

const P0_BAYER_PATTERN: &str = "RGGB";
const P0_WB: [f32; 4] = [2.1, 1.0, 1.5, f32::NAN];
const P0_CAM_TO_XYZ: [[f32; 4]; 3] = [
    [1.0065111, 0.44159356, 0.01945548, 0.0],
    [0.34699893, 1.005157, -0.3350132, 0.0],
    [0.023373617, -0.14973979, 1.7745401, 0.0],
];

fn p0_frame(w: usize, h: usize, plane: Vec<f32>) -> redlnx_core::RawLinearFrame {
    redlnx_core::RawLinearFrame::new_synthetic_cfa_for_test(
        w,
        h,
        P0_BAYER_PATTERN,
        plane,
        P0_CAM_TO_XYZ,
        P0_WB,
        "Sony",
    )
}

/// The fourth Bayer slot is green, the fold both arms apply.
fn colour_at(cfa: &rawler::CFA, row: usize, col: usize) -> usize {
    match cfa.color_at(row, col) {
        3 => 1,
        other => other,
    }
}

/// A base well above `0.2 * clip` (so the apron around a clipped blob feeds the
/// chroma estimate) and well below it elsewhere, plus the two clipped regions.
fn clipped_plane(w: usize, h: usize, cfa: &rawler::CFA) -> Vec<f32> {
    let mut plane = vec![0.0_f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let ramp = (x + y) as f32 / (w + h) as f32;
            let grain = ((x * 5 + y * 3) % 11) as f32 / 11.0;
            let mut v = 0.30 + 0.42 * ramp + 0.05 * grain;
            if (40..90).contains(&y) && (40..100).contains(&x) {
                v = 1.0;
            }
            if (112..160).contains(&y) && (60..130).contains(&x) {
                v = match colour_at(cfa, y, x) {
                    0 => 1.0,
                    1 => 0.995,
                    _ => 0.62,
                };
            }
            plane[y * w + x] = v.clamp(0.0, 1.0);
        }
    }
    plane
}

/// Parity is not enough: absolute golden baked from this arm on the box named
/// in the run log, at the tolerance measured there; a second adapter needs a
/// re-bake, never a wider tolerance.
#[test]
fn highlights_p0_gpu_absolute_golden() {
    let ctx = harness::require_gpu();
    let (w, h) = (192usize, 192usize);
    let probe = p0_frame(2, 2, vec![0.0; 4]);
    let cfa = probe.cfa().expect("synthetic CFA").clone();
    let plane = clipped_plane(w, h, &cfa);
    let frame = p0_frame(w, h, plane.clone());
    let (gpu_plane, headroom, clipped) =
        highlights_p0_gpu::rebuild_plane(ctx, &plane, &frame).expect("gpu p0");
    assert_eq!(
        clipped, P0_GPU_GOLDEN_CLIPPED,
        "the golden plane's clipped tally"
    );

    // One site per rebuild behaviour: the two opposing channels in the neutral
    // core, both blob corners (`refavg` mixes clipped and unclipped
    // neighbours), the headroom's green source, and an untouched photosite the
    // headroom still scales.
    let sites = [
        60 * w + 61,
        61 * w + 61,
        112 * w + 61,
        113 * w + 62,
        130 * w + 91,
        95 * w + 70,
    ];
    for (k, &idx) in sites.iter().enumerate() {
        println!(
            "[gpu-parity] p0 gpu golden[{k}] = {:.8}  (headroom {headroom:.8})",
            gpu_plane[idx]
        );
    }
    let golden = harness::golden_for(
        P0_GPU_GOLDEN,
        &[(wgpu::Backend::Metal, P0_METAL_GPU_GOLDEN)],
    );
    for (k, (&idx, want)) in sites.iter().zip(golden.iter()).enumerate() {
        let got = gpu_plane[idx];
        let d = (got - want).abs();
        assert!(
            d <= P0_GPU_GOLDEN_TOL,
            "p0 gpu golden site {k}: got {got} expect {want} (Δ{d:.3e}, tol {P0_GPU_GOLDEN_TOL:.1e})"
        );
    }
    let d = (headroom - P0_GPU_GOLDEN_HEADROOM).abs();
    assert!(
        d <= P0_GPU_GOLDEN_TOL,
        "p0 gpu golden headroom: got {headroom} expect {P0_GPU_GOLDEN_HEADROOM} (Δ{d:.3e})"
    );
}

/// The NR Bayer admission reads the device tally in place of the CPU's.
#[test]
fn highlights_p0_clipped_tally_cpu_parity() {
    let ctx = harness::require_gpu();
    let (w, h) = (192usize, 192usize);
    let probe = p0_frame(2, 2, vec![0.0; 4]);
    let cfa = probe.cfa().expect("synthetic CFA").clone();
    let plane = clipped_plane(w, h, &cfa);
    let frame = p0_frame(w, h, plane.clone());
    let (_, _, clipped) = highlights_p0_gpu::rebuild_plane(ctx, &plane, &frame).expect("gpu p0");
    let cpu = redlnx_render::operators::highlights::apply_with_outcome(
        &mut frame.clone(),
        redlnx_render::operators::highlights::HlReconMode::Opposed,
    );
    assert!(cpu.clipped > 0, "the golden plane must clip");
    assert_eq!(clipped, cpu.clipped, "clipped tally");
}

/// The arm is deterministic on one adapter, so the tolerance covers only the
/// eight decimals these values were transcribed at.
const P0_GPU_GOLDEN_TOL: f32 = 1.0e-7;
/// Clipped photosites the device counts on the golden plane.
const P0_GPU_GOLDEN_CLIPPED: usize = 5520;
const P0_GPU_GOLDEN: [f32; 6] = [
    0.96776927, 0.64517957, 0.609857, 0.61980045, 0.61980045, 0.31677777,
];
/// Metal, in IEEE math: site 1 rounds one ulp from the shared golden.
const P0_METAL_GPU_GOLDEN: [f32; 6] = [
    0.96776927, 0.64517945, 0.609857, 0.61980045, 0.61980045, 0.31677777,
];
const P0_GPU_GOLDEN_HEADROOM: f32 = 1.6315299;

#[test]
#[ignore = "requires the local X-Trans RAW; compares the native CFA plane"]
fn highlights_p0_xtrans_real_raw_matches_cpu_with_existing_bounds_cpu_parity() {
    use redlnx_render::operators::{highlights, hotpixels};
    let Some([xtrans_raw, clipped_raw]) = harness::fixtures([
        ("X-Trans", crate::XTRANS_RAW),
        ("clipped X-Trans", crate::XTRANS_CLIPPED_RAW),
    ]) else {
        return;
    };
    let ctx = harness::require_gpu();
    let raw = redlnx_core::RawProcessor::new()
        .extract_raw_linear_frame(&xtrans_raw)
        .expect("decode X-Trans fixture");
    let values = |frame: &redlnx_core::RawLinearFrame| -> Vec<f32> {
        (0..frame.height)
            .flat_map(|y| (0..frame.width).map(move |x| frame.raw_value(x, y).unwrap()))
            .collect()
    };
    let clipped = redlnx_core::RawProcessor::new()
        .extract_raw_linear_frame(&clipped_raw)
        .expect("decode clipped X-Trans fixture from the original resident port");
    for (label, mut raw) in [("DAN24026", raw), ("DSCF3611", clipped)] {
        let input = values(&raw);
        let fixes = hotpixels::detect(&raw);
        hotpixels::apply_fixes(&mut raw, &fixes);
        let corrected = values(&raw);
        let (gpu_corrected, hot) = redlnx_render::gpu::spatial::ops::hotpixels::apply_plane(
            ctx,
            &input,
            raw.width as u32,
            raw.height as u32,
            raw.cfa().unwrap(),
        )
        .unwrap();
        assert_eq!(hot.fixes, fixes.len());
        assert_eq!(gpu_corrected, corrected);
        let (actual, headroom, clipped) =
            highlights_p0_gpu::rebuild_plane(ctx, &gpu_corrected, &raw).unwrap();
        let outcome = highlights::apply_with_outcome(&mut raw, highlights::HlReconMode::Opposed);
        assert_eq!(clipped, outcome.clipped, "{label} clipped tally");
        let expected_headroom = outcome.headroom;
        if label == "DSCF3611" {
            assert!(
                expected_headroom > 1.0,
                "must exercise recovered highlight headroom"
            );
        }
        let expected = values(&raw);
        let mut deltas: Vec<f32> = expected
            .iter()
            .zip(&actual)
            .map(|(a, b)| (a - b).abs())
            .collect();
        deltas.sort_unstable_by(f32::total_cmp);
        let p99 = deltas[deltas.len() * 99 / 100];
        let max = *deltas.last().unwrap();
        let headroom_delta = (headroom - expected_headroom).abs();
        println!(
            "X-Trans p0 {label}: p99={p99:e} max={max:e} headroom_delta={headroom_delta:e} headroom={headroom} hotpixel_fixes={}",
            hot.fixes
        );
        // X-Trans bounds measured for the original resident port.
        assert!(p99 <= 1.0e-7 && max <= 1.0e-6 && headroom_delta <= 1.0e-6);
    }
}
