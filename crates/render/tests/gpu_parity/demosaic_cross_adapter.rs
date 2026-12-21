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
// CPU↔GPU gate of the two CFA stages of the resident export chain: Bayer RCD
// (`demosaic_rcd_gpu`) and X-Trans Markesteijn (`demosaic_markesteijn_gpu`).
// Included at the root of the `gpu_parity` target.
//
// Unlike the per-pixel and fixed-stencil ops, a demosaic picks an
// interpolation direction per pixel by comparing gradients; when the two sides
// are an ulp apart, CPU, RADV and NVIDIA may resolve the tie differently and
// the pixel lands a visible distance away. Such branch flips are inherent to
// another float order and say nothing about correctness, so a whole-frame
// `max <= tol` at the ulp class cannot hold on a second adapter.
//
// The gate is on the distribution instead:
//
//   - p99 and p99.9, tight, over the population only float order touches
//     (what a diffuse transcription error moves);
//   - the count and ppm of samples above the ordinary class (what a spreading
//     defect moves and an isolated tie does not);
//   - a ceiling on the extreme, catching a corrupted read or a dropped pass
//     while admitting one flipped direction.
//
// Bounds are properties of the algorithm: nothing keys on the adapter name or
// skips a vendor. Measured values of both adapters that ran this file sit at
// the constants.
//
// The bounds are portable across adapters on the gate's own input. They are not
// claims about arbitrary signal: on real frames flip magnitudes form a
// continuum down through the threshold, which is why real-frame figures are
// recorded at each constant for re-pointing the contract at another plane.

/// The bound on a class only float order reaches: tight and measured, where a
/// diffuse transcription error shows up.
struct OrdinaryBound {
    p99: f32,
    p999: f32,
    max: f32,
}

/// The bound on a class of directional flips: how many and how far, never a
/// quantile (inside a magnitude-cut class quantiles collapse onto the extreme).
struct FlipBound {
    /// Flips per million samples: a kernel choosing directions wrongly
    /// multiplies the count by orders of magnitude; one tie resolving the other
    /// way on a new adapter does not.
    ppm: f64,
    /// Safety ceiling. Sized over the worst flip measured and far under the O(1)
    /// a dropped pass or a corrupted read reaches on a plane bounded to [0,1].
    max: f32,
}

fn assert_ordinary(family: &str, pop: &Population, bound: &OrdinaryBound) {
    let stats = pop.stats();
    let label = pop.label;
    assert!(
        stats.p99 <= bound.p99,
        "{family} {label}: p99={:.3e} over the measured bound {:.1e} — a p99 \
         moves only when the whole population does",
        stats.p99,
        bound.p99
    );
    assert!(
        stats.p999 <= bound.p999,
        "{family} {label}: p99.9={:.3e} over the measured bound {:.1e} — a \
         tail this wide is a spreading defect, not a coin toss",
        stats.p999,
        bound.p999
    );
    assert!(
        stats.max <= bound.max,
        "{family} {label}: max={:.3e} over the measured bound {:.1e} — no \
         float order reaches here, and a flip would have been classed as one",
        stats.max,
        bound.max
    );
}

fn assert_flips(family: &str, pop: &Population, bound: &FlipBound) {
    let stats = pop.stats();
    let label = pop.label;
    assert!(
        stats.ppm <= bound.ppm,
        "{family} {label}: {} samples above {:.0e} = {:.2} ppm \
         of the frame, over the measured bound {:.2} ppm — this many is a kernel \
         choosing directions wrongly, not a tie resolving the other way",
        stats.over_threshold,
        pop.threshold,
        stats.ppm,
        bound.ppm
    );
    assert!(
        stats.max <= bound.max,
        "{family} {label}: max={:.3e} over the safety ceiling {:.1e} — a \
         single flipped direction cannot reach here",
        stats.max,
        bound.max
    );
}

// ------------------------------------------------------ Bayer RCD CFA stage --
//
// The export's CFA ingress (`demosaic_rcd_gpu`). Its CPU reference is tiled
// 112² and this arm is full-frame: BORDER covers each tile's read halo, but at
// every tile seam the CPU port reads the zeros of its per-tile scratch, and the
// outermost BORDER of the frame is written by the PPG border pass instead of
// RCD. Hence interior and fringe are reported separately: only the interior is
// pure float order.

const RCD_BAYER_PATTERN: &str = "RGGB";
const RCD_WB: [f32; 4] = [2.1, 1.0, 1.5, f32::NAN];
const RCD_CAM_TO_XYZ: [[f32; 4]; 3] = [
    [1.0065111, 0.44159356, 0.01945548, 0.0],
    [0.34699893, 1.005157, -0.3350132, 0.0],
    [0.023373617, -0.14973979, 1.7745401, 0.0],
];

/// Ramp plus a per-pixel checker: structured enough that the interpolation
/// directions must disagree, smooth enough that no output lands on a clamp.
fn cfa_structured_plane(w: usize, h: usize) -> Vec<f32> {
    (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let ramp = (x + y) as f32 / (w + h) as f32;
            let checker = ((x * 3 + y * 5) % 7) as f32 / 7.0;
            let block = ((x / 16 + y / 16) % 4) as f32 / 4.0;
            (0.10 + 0.55 * ramp + 0.22 * checker + 0.10 * block).clamp(0.03, 0.97)
        })
        .collect()
}

/// The same plane with the danger zone punched through it: hard clip at both
/// ends and the smallest positive float, exercising every `eps` guard, every
/// `max(0)` and every gradient comparison that can tie.
fn cfa_danger_plane(w: usize, h: usize) -> Vec<f32> {
    let mut plane = cfa_structured_plane(w, h);
    for (i, value) in plane.iter_mut().enumerate() {
        match i % 17 {
            0 => *value = 0.0,
            1 => *value = 1.0,
            2 => *value = f32::EPSILON,
            _ => {}
        }
    }
    plane
}

fn rcd_frame(w: usize, h: usize, plane: Vec<f32>) -> redlnx_core::RawLinearFrame {
    rcd_frame_in(w, h, RCD_BAYER_PATTERN, plane)
}

fn rcd_frame_in(w: usize, h: usize, pattern: &str, plane: Vec<f32>) -> redlnx_core::RawLinearFrame {
    redlnx_core::RawLinearFrame::new_synthetic_cfa_for_test(
        w,
        h,
        pattern,
        plane,
        RCD_CAM_TO_XYZ,
        RCD_WB,
        "Sony",
    )
}

/// `TILEVALID = DT_RCD_TILESIZE - 2*RCD_BORDER` (demosaic_bayer_rcd.rs), the
/// stride the CPU port's tiles advance by.
const RCD_TILE_VALID: usize = 112 - 2 * 10;
/// The band around a tile seam the port's per-tile scratch fringe reaches into.
/// BORDER is 10; the two extra columns are the halo the RCD steps read past it.
const RCD_FRINGE_BAND: usize = 12;
/// The outermost ring the PPG border pass owns instead of RCD (`RCD_BORDER`).
const RCD_PPG_RING: usize = 10;

fn rcd_seam_free(w: usize, h: usize, x: usize, y: usize) -> bool {
    let clear = |v: usize, extent: usize| {
        (RCD_FRINGE_BAND..RCD_TILE_VALID - RCD_FRINGE_BAND).contains(&(v % RCD_TILE_VALID))
            && (RCD_FRINGE_BAND..extent - RCD_FRINGE_BAND).contains(&v)
    };
    clear(x, w) && clear(y, h)
}

/// Which piece of the CPU reference's geometry a pixel belongs to. Printed for
/// the argmax so a red says what to look at before it says how big it was.
fn rcd_tag(w: usize, h: usize, x: usize, y: usize) -> &'static str {
    if x < RCD_PPG_RING || y < RCD_PPG_RING || x + RCD_PPG_RING >= w || y + RCD_PPG_RING >= h {
        "ppg-ring"
    } else if rcd_seam_free(w, h, x, y) {
        "seam-free"
    } else {
        "tile-fringe"
    }
}

/// Absolute golden of the GPU arm (parity alone is not enough, and the CPU
/// golden's tolerance is not this arm's). Baked on the adapter named at the
/// constant; the tolerance is the spread measured between the adapters that
/// ran it, re-measured before admitting another.
#[test]
fn demosaic_rcd_gpu_absolute_golden() {
    let ctx = harness::require_gpu();
    let (w, h) = (256usize, 256usize);
    let plane = cfa_structured_plane(w, h);
    let frame = rcd_frame(w, h, plane.clone());
    let cfa = frame.cfa().expect("synthetic CFA").clone();
    let gpu = spatial::demosaic_rcd_gpu::demosaic_image(
        ctx,
        &plane,
        w as u32,
        h as u32,
        &cfa,
        frame.wb_coeffs(),
    )
    .expect("gpu demosaic");

    // Two interior blocks and one inside the PPG ring, so the golden covers
    // both halves of the stage.
    let sites = [128 * w + 128, 128 * w + 129, 200 * w + 77, 3 * w + 3];
    for (k, &idx) in sites.iter().enumerate() {
        let p = gpu.pixels[idx];
        println!(
            "[gpu-parity] rcd gpu golden[{k}] = [{:.6}, {:.6}, {:.6}]",
            p[0], p[1], p[2]
        );
    }
    for (k, (&idx, expected)) in sites.iter().zip(RCD_GPU_GOLDEN.iter()).enumerate() {
        for (c, want) in expected.iter().enumerate() {
            let got = gpu.pixels[idx][c];
            let d = (got - want).abs();
            assert!(
                d <= RCD_GPU_GOLDEN_TOL,
                "rcd gpu golden site {k} ch{c}: got {got} expect {want} \
                 (delta {d:.3e}, tol {RCD_GPU_GOLDEN_TOL:.1e})"
            );
        }
    }
}

/// CPU↔GPU on the danger plane in two populations with two causes: the interior
/// away from tile seams (float order and tied gradients) and the fringe (the CPU
/// port's per-tile scratch and PPG ring). The CPU golden is untouched.
#[test]
fn demosaic_rcd_cpu_parity() {
    rcd_cpu_gpu_parity(256, 256, RCD_BAYER_PATTERN);
}

/// The same contract at an odd width, in all four CFA phases. The packed
/// half-width planes the diagonal steps share index a row by `ceil(w/2)`: at an
/// odd width `idx/2` lands every other row on the neighbouring column, and only
/// the phases whose red/blue sit on even columns of odd rows read it there, so
/// RGGB alone would pass a broken kernel (darktable 976ad65).
#[test]
fn demosaic_rcd_odd_width_every_phase_cpu_parity() {
    for pattern in ["RGGB", "BGGR", "GRBG", "GBRG"] {
        rcd_cpu_gpu_parity(257, 256, pattern);
    }
}

fn rcd_cpu_gpu_parity(w: usize, h: usize, pattern: &str) {
    let ctx = harness::require_gpu();
    let plane = cfa_danger_plane(w, h);
    let frame = rcd_frame_in(w, h, pattern, plane.clone());
    let cfa = frame.cfa().expect("synthetic CFA").clone();
    println!("[gpu-parity] rcd {w}x{h} {pattern}");

    let cpu = LinearImage {
        width: w as u32,
        height: h as u32,
        pixels: redlnx_render::operators::demosaic_bayer_rcd::demosaic(&frame, &cfa),
    };
    let gpu = spatial::demosaic_rcd_gpu::demosaic_image(
        ctx,
        &plane,
        w as u32,
        h as u32,
        &cfa,
        frame.wb_coeffs(),
    )
    .expect("gpu demosaic");

    // Two axes, four classes: geometry says whose difference it is (float
    // order, or the CPU's tile scratch and PPG ring), magnitude what kind
    // (rounding, or a decision that went the other way). This keeps every bound
    // tight while tolerating an isolated flip anywhere.
    let classes = [
        "interior-ordinary",
        "interior-flip",
        "fringe-ordinary",
        "fringe-flip",
    ];
    let populations = split(&cpu, &gpu, &classes, FLOAT_CLASS, |x, y, delta| {
        usize::from(!rcd_seam_free(w, h, x, y)) * 2 + usize::from(delta > FLOAT_CLASS)
    });
    for pop in &populations {
        pop.report("rcd", "cpu", "gpu", |x, y| rcd_tag(w, h, x, y));
        report_decades("rcd", pop);
        report_outliers("rcd", pop, "cpu", "gpu", |x, y| rcd_tag(w, h, x, y));
    }
    assert_ordinary("rcd", &populations[0], &RCD_INTERIOR_ORDINARY);
    assert_flips("rcd", &populations[1], &RCD_INTERIOR_FLIP);
    assert_ordinary("rcd", &populations[2], &RCD_FRINGE_ORDINARY);
    assert_flips("rcd", &populations[3], &RCD_FRINGE_FLIP);
}

/// Baked from this arm on AMD Radeon 780M / RADV / Vulkan; the two interior
/// sites agree with the CPU port's own golden block to six decimals, and NVIDIA
/// RTX 4070 / Vulkan reproduces all four inside the tolerance below.
const RCD_GPU_GOLDEN: [[f32; 3]; 4] = [
    [0.437857, 0.533418, 0.468362],
    [0.433079, 0.533217, 0.470619],
    [0.501078, 0.586130, 0.523970],
    [0.213826, 0.200731, 0.200731],
];
/// Sized on the CPU↔GPU spread measured away from a tile seam (2.4e-7 on the
/// structured plane): a second adapter contracts its FMAs differently and lands
/// in that class, a regression does not.
const RCD_GPU_GOLDEN_TOL: f32 = 2e-6;

/// Away from a tile seam the arms run the same arithmetic in a different order.
/// Measured on this plane: RADV/Vulkan max 9.5e-7; NVIDIA/Vulkan p99 1.19e-7,
/// p99.9 1.79e-7, max 1.01e-6 over 101 568 samples. Real signal runs hotter and
/// the ceiling is not a claim about it: 4.53e-6 over a full 4928x3264 Bayer DNG
/// frame, 4.17e-7 over a 2046² danger crop of the same file.
const RCD_INTERIOR_ORDINARY: OrdinaryBound = OrdinaryBound {
    p99: 5e-7,
    p999: 5e-7,
    max: 2e-6,
};
/// No adapter tips a gradient in the interior of this plane; the allowance is
/// headroom so a third adapter tipping one tie does not fail. The operator is not
/// flip-free: that full 4928x3264 DNG frame has 4 flips in 26.2 M
/// interior samples (0.08 ppm, largest 9.2e-4); a 2046² danger crop has none.
const RCD_INTERIOR_FLIP: FlipBound = FlipBound {
    ppm: 100.0,
    max: 2e-1,
};
/// The fringe is the band around each CPU tile seam plus the outer ring the PPG
/// border pass owns. Its ordinary body matches across adapters (p99 1.19e-7,
/// p99.9 1.79e-7 on NVIDIA and RADV), but its extreme is ~4× the interior's
/// (4.47e-6 vs 1.01e-6): the ring runs a different pass. Adapter drift on an
/// ordinary class is a few per cent, so the factor-of-two ceiling is headroom.
/// Real signal: 7.87e-6 over that full DNG frame, 3.52e-6 over a 2046²
/// danger crop.
const RCD_FRINGE_ORDINARY: OrdinaryBound = OrdinaryBound {
    p99: 5e-7,
    p999: 5e-7,
    max: 8e-6,
};
/// NVIDIA tips 5 of 95 040 fringe samples (25.4 ppm of the frame), all in the
/// PPG ring and all at exactly 7.320e-3: one border-pass branch resolved the
/// other way. RADV tipped none (max 5.2e-6). Real signal is lower: 3.8 ppm on
/// that DNG frame, largest 2.6e-3.
///
/// A wrong index base, misaligned seam or broken ring hits the ~30 000-sample
/// ring wholesale (five-figure ppm). The bound is 4× the worst measured density
/// and three decades under the smallest structural failure.
const RCD_FRINGE_FLIP: FlipBound = FlipBound {
    ppm: 100.0,
    max: 2e-1,
};

// -------------------------------------------- X-Trans Markesteijn CFA stage --
//
// The export's other CFA kernel (`demosaic_markesteijn_gpu`). Its CPU reference
// is tiled 122² and this arm is banded, and the tilings do not line up:
// darktable's green1/green3 walk cannot step above or left of its tile, so the
// CPU takes a different red/blue pair partner in a few rows at each tile origin.
// That difference is bounded; the populations below are split by class
// instead, because the directional ties sit wherever the gradients tie, inside
// the tile as readily as at its origin.

const XTRANS_PATTERN: &str = "GGBGGRGGRGGBRBGBRGGGRGGBGGBGGRBRGRBG";
const XTRANS_WB: [f32; 4] = [1.6291391, 1.0, 2.566225, f32::NAN];

fn xtrans_frame(w: usize, h: usize, plane: Vec<f32>) -> redlnx_core::RawLinearFrame {
    redlnx_core::RawLinearFrame::new_synthetic_cfa_for_test(
        w,
        h,
        XTRANS_PATTERN,
        plane,
        RCD_CAM_TO_XYZ,
        XTRANS_WB,
        "Fujifilm",
    )
}

/// `TS - 2*PAD_TILE` (demosaic_xtrans_dt.rs), the valid stride of the CPU port's
/// tiles.
const MARKESTEIJN_TILE_VALID: usize = 122 - 2 * 12;
/// A pair-partner difference at a tile origin reaches PAD_TILE rows into the
/// valid region, so the seam-free window drops twice that from each end.
const MARKESTEIJN_FRINGE_BAND: usize = 24;

fn markesteijn_seam_free(x: usize, y: usize) -> bool {
    let clear = |v: usize| {
        (MARKESTEIJN_FRINGE_BAND..MARKESTEIJN_TILE_VALID - MARKESTEIJN_FRINGE_BAND)
            .contains(&(v % MARKESTEIJN_TILE_VALID))
            && v >= MARKESTEIJN_FRINGE_BAND
    };
    clear(x) && clear(y)
}

fn markesteijn_tag(x: usize, y: usize) -> &'static str {
    if markesteijn_seam_free(x, y) {
        "seam-free"
    } else {
        "tile-origin-band"
    }
}

/// Absolute golden of the GPU arm (parity alone is not enough, and the CPU
/// golden's tolerance is not this arm's). Baked on the adapter named at the
/// constant; the tolerance is the spread measured between the adapters that
/// ran it, re-measured before admitting another.
#[test]
fn demosaic_markesteijn_gpu_absolute_golden() {
    let ctx = harness::require_gpu();
    let (w, h) = (264usize, 264usize);
    let plane = cfa_structured_plane(w, h);
    let frame = xtrans_frame(w, h, plane.clone());
    let cfa = frame.cfa().expect("synthetic CFA").clone();
    let gpu = spatial::demosaic_markesteijn_gpu::demosaic_image(
        ctx, &plane, w as u32, h as u32, &cfa, None,
    )
    .expect("gpu demosaic");

    // Three sites in the Markesteijn body, one inside the VNG border ring.
    let sites = [132 * w + 132, 132 * w + 133, 61 * w + 47, 4 * w + 9];
    for (k, &idx) in sites.iter().enumerate() {
        let p = gpu.pixels[idx];
        println!(
            "[gpu-parity] markesteijn gpu golden[{k}] = [{:.6}, {:.6}, {:.6}]",
            p[0], p[1], p[2]
        );
    }
    for (k, (&idx, expected)) in sites.iter().zip(MARKESTEIJN_GPU_GOLDEN.iter()).enumerate() {
        for (c, want) in expected.iter().enumerate() {
            let got = gpu.pixels[idx][c];
            let d = (got - want).abs();
            assert!(
                d <= MARKESTEIJN_GPU_GOLDEN_TOL,
                "markesteijn gpu golden site {k} ch{c}: got {got} expect {want} \
                 (delta {d:.3e}, tol {MARKESTEIJN_GPU_GOLDEN_TOL:.1e})"
            );
        }
    }
}

/// The danger planes of the two parity gates on the device alone: RCD at the
/// gate's size and at the odd width in all four phases (the row indexing a
/// broken kernel gets wrong only there), Markesteijn at its gate's size.
#[test]
fn demosaic_danger_planes_gpu_golden() {
    let ctx = harness::require_gpu();
    let rcd = [
        (256, RCD_BAYER_PATTERN),
        (257, "RGGB"),
        (257, "BGGR"),
        (257, "GRBG"),
        (257, "GBRG"),
    ];
    for ((w, pattern), golden) in rcd.into_iter().zip(RCD_DANGER_GPU_GOLDEN) {
        let h = 256;
        let plane = cfa_danger_plane(w, h);
        let frame = rcd_frame_in(w, h, pattern, plane.clone());
        let cfa = frame.cfa().expect("synthetic CFA").clone();
        let gpu = spatial::demosaic_rcd_gpu::demosaic_image(
            ctx,
            &plane,
            w as u32,
            h as u32,
            &cfa,
            frame.wb_coeffs(),
        )
        .expect("gpu demosaic");
        let label = format!("rcd {w}x{h} {pattern}");
        harness::assert_gpu_golden(&label, harness::image_values(&gpu), golden);
    }
    let (w, h) = (264usize, 264usize);
    let plane = cfa_danger_plane(w, h);
    let frame = xtrans_frame(w, h, plane.clone());
    let cfa = frame.cfa().expect("synthetic CFA").clone();
    let gpu = spatial::demosaic_markesteijn_gpu::demosaic_image(
        ctx, &plane, w as u32, h as u32, &cfa, None,
    )
    .expect("gpu demosaic");
    harness::assert_gpu_golden(
        "markesteijn 264x264",
        harness::image_values(&gpu),
        MARKESTEIJN_DANGER_GPU_GOLDEN,
    );
}

const RCD_DANGER_GPU_GOLDEN: [[f64; 2]; 5] = [
    [0.710256605613251, 0.40287467936693105],
    [0.7096879423300063, 0.3914571725229025],
    [0.7096437671855909, 0.3915567033415895],
    [0.7097565753146193, 0.39163225956065484],
    [0.7096690661690449, 0.3914636164081086],
];
const MARKESTEIJN_DANGER_GPU_GOLDEN: [f64; 2] = [0.7071539213513939, 0.4018091042790294];

/// CPU↔GPU on the danger plane, split by class: the ordinary population (float
/// order only) and the directional flips (a tied gradient resolved the other
/// way). The CPU golden is untouched.
#[test]
fn demosaic_markesteijn_cpu_parity() {
    let ctx = harness::require_gpu();
    let (w, h) = (264usize, 264usize);
    let plane = cfa_danger_plane(w, h);
    let frame = xtrans_frame(w, h, plane.clone());
    let cfa = frame.cfa().expect("synthetic CFA").clone();

    let cpu = LinearImage {
        width: w as u32,
        height: h as u32,
        pixels: redlnx_render::operators::demosaic_xtrans_dt::demosaic_1pass(&frame, &cfa),
    };
    let gpu = spatial::demosaic_markesteijn_gpu::demosaic_image(
        ctx, &plane, w as u32, h as u32, &cfa, None,
    )
    .expect("gpu demosaic");

    let populations = split(
        &cpu,
        &gpu,
        &["ordinary", "flip"],
        FLOAT_CLASS,
        |_, _, delta| usize::from(delta > FLOAT_CLASS),
    );
    for pop in &populations {
        pop.report("markesteijn", "cpu", "gpu", markesteijn_tag);
        report_decades("markesteijn", pop);
        report_outliers("markesteijn", pop, "cpu", "gpu", markesteijn_tag);
    }
    assert_ordinary("markesteijn", &populations[0], &MARKESTEIJN_ORDINARY);
    assert_flips("markesteijn", &populations[1], &MARKESTEIJN_FLIP);
}

/// Baked from this arm on AMD Radeon 780M / RADV / Vulkan; NVIDIA RTX 4070 /
/// Vulkan reproduces all four sites inside the tolerance below.
const MARKESTEIJN_GPU_GOLDEN: [[f32; 3]; 4] = [
    [0.553447, 0.563571, 0.512632],
    [0.453725, 0.438899, 0.483490],
    [0.282959, 0.328051, 0.394643],
    [0.218304, 0.270685, 0.218304],
];
/// Sized on the CPU-vs-GPU spread measured on the RADV adapter (3.0e-7) plus the
/// six decimals the constants above are written to: a second adapter contracts
/// its FMAs differently and lands in that class, a regression does not.
const MARKESTEIJN_GPU_GOLDEN_TOL: f32 = 2e-6;

/// The population no direction decision touches. Identical on both adapters:
/// NVIDIA/Vulkan p99 1.19e-7, p99.9 1.19e-7, max 2.980e-7 over 209 084 samples,
/// exactly RADV's whole-frame max (no tie flipped there). The ceiling is the
/// seam-free tolerance. A bound on this plane, not the operator: on real signal
/// small flips reach through the cut and this class saturates against it
/// (9.999e-6 over a full 7728x5152 X-Trans frame, 8.83e-6 over a 2046² danger crop
/// of it, 2.24e-8 over one of the suite's `XTRANS_RAW`).
const MARKESTEIJN_ORDINARY: OrdinaryBound = OrdinaryBound {
    p99: 5e-7,
    p999: 5e-7,
    max: 2e-6,
};
/// The directional flips: the gradient comparison resolved the other way and
/// the pixel averages a different set of directions. RADV: none; NVIDIA: 4
/// samples at 2 pixels of 209 088 (19.1 ppm), largest 5.734e-2 at (37,40), well
/// inside a tile, hence the cut by magnitude rather than by CPU tiling.
///
/// Real signal at the same order: 33.9 ppm over the full 7728x5152
/// X-Trans frame, 23.7 and 17.5 ppm over 2046² danger crops of it and of
/// `XTRANS_RAW`, worst flip 6.1e-3. The bound is 3× the worst measured
/// density; one affected row of the gate's frame would be 3 800 ppm.
const MARKESTEIJN_FLIP: FlipBound = FlipBound {
    ppm: 100.0,
    max: 2e-1,
};
