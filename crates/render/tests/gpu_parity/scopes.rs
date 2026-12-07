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
// Scopes demand byte identity, not a tolerance: after the 8-bit display code
// everything is integer on both sides (`scope_readout::luma_code`,
// `vectorscope_cell`, the waveform bucket), so one count of difference is a
// pixel in the wrong bucket.
//
// Fixtures are built from exact 8-bit codes through the inverse transfer,
// keeping the only float step (sRGB OETF, `powf` vs WGSL `pow`) away from a
// rounding boundary that arbitrary linear values would eventually hit.

use redlnx_render::color::srgb_decode;
use redlnx_render::gpu::spatial::GpuImage;
use redlnx_render::pipeline::LinearImage;
use redlnx_render::presenter::scopes;
use redlnx_render::scope_readout::{ScopeDemand, ScopeReadout};

use super::harness;

const ALL: ScopeDemand = ScopeDemand {
    histogram: true,
    waveform: true,
    vectorscope: true,
};

/// Danger-zone codes: clipped white and black, near-black steps, saturated
/// primaries and secondaries on the vectorscope grid, neutrals.
const CODES: [[u8; 3]; 16] = [
    [0, 0, 0],
    [1, 1, 1],
    [2, 3, 4],
    [16, 16, 16],
    [128, 128, 128],
    [254, 254, 254],
    [255, 255, 255],
    [255, 0, 0],
    [0, 255, 0],
    [0, 0, 255],
    [0, 255, 255],
    [255, 0, 255],
    [255, 255, 0],
    [200, 100, 50],
    [17, 200, 233],
    [9, 9, 250],
];

fn coded_frame(width: u32, height: u32) -> LinearImage {
    let pixels = (0..(width * height) as usize)
        .map(|index| {
            let code = CODES[index % CODES.len()];
            [
                srgb_decode(f32::from(code[0]) / 255.0),
                srgb_decode(f32::from(code[1]) / 255.0),
                srgb_decode(f32::from(code[2]) / 255.0),
            ]
        })
        .collect();
    LinearImage {
        width,
        height,
        pixels,
    }
}

fn assert_identical(label: &str, cpu: &ScopeReadout, gpu: &ScopeReadout) {
    assert_eq!(
        (cpu.width, cpu.height, cpu.pixels_covered),
        (gpu.width, gpu.height, gpu.pixels_covered),
        "{label}: the two halves binned different samples"
    );
    let cpu_histogram = cpu.histogram.as_ref().expect("cpu histogram");
    let gpu_histogram = gpu.histogram.as_ref().expect("gpu histogram");
    assert_eq!(
        cpu_histogram, gpu_histogram,
        "{label}: histogram counts differ"
    );
    // A dead kernel would also "match" an empty reference; the counts must add
    // up to the frame on both sides.
    let total: u64 = gpu_histogram.r.iter().map(|c| u64::from(*c)).sum();
    assert_eq!(
        total, gpu.pixels_covered,
        "{label}: the device dropped or double-counted pixels"
    );
    assert_eq!(
        cpu.waveform.as_ref().expect("cpu waveform"),
        gpu.waveform.as_ref().expect("gpu waveform"),
        "{label}: waveform counts differ"
    );
    assert_eq!(
        cpu.vectorscope.as_ref().expect("cpu vectorscope"),
        gpu.vectorscope.as_ref().expect("gpu vectorscope"),
        "{label}: vectorscope counts differ"
    );
}

/// Every count a readout carries, in a fixed order.
fn counts(readout: &ScopeReadout) -> Vec<f32> {
    let histogram = readout.histogram.as_ref().expect("histogram");
    let waveform = readout.waveform.as_ref().expect("waveform");
    let bins = |c: &redlnx_render::scope_readout::ChannelBins| {
        [&c.r, &c.g, &c.b, &c.luma]
            .into_iter()
            .flatten()
            .map(|&n| n as f32)
            .collect::<Vec<_>>()
    };
    let mut values = bins(histogram);
    values.extend(bins(&waveform.channels));
    values.extend(
        readout
            .vectorscope
            .as_ref()
            .expect("vectorscope")
            .iter()
            .map(|&n| n as f32),
    );
    values
}

/// The device readouts of the three frame shapes against their GPU golden;
/// the counts must add up to the frame.
#[test]
fn device_scopes_gpu_golden() {
    let ctx = harness::require_gpu();
    for ((label, width, height), golden) in [
        ("landscape-folded", 501u32, 233u32),
        ("portrait-clamped", 171, 256),
        ("single-row", 640, 1),
    ]
    .into_iter()
    .zip(SCOPES_GPU_GOLDEN)
    {
        let frame = coded_frame(width, height);
        let resident = GpuImage::upload(ctx, &frame).expect("upload");
        let gpu = scopes::bin(ctx, &resident, ALL).expect("device scopes");
        let total: u64 = gpu
            .histogram
            .as_ref()
            .expect("gpu histogram")
            .r
            .iter()
            .map(|c| u64::from(*c))
            .sum();
        assert_eq!(
            total, gpu.pixels_covered,
            "{label}: the device dropped or double-counted pixels"
        );
        harness::assert_gpu_golden(label, counts(&gpu), golden);
    }
}

const SCOPES_GPU_GOLDEN: [[f64; 2]; 3] = [
    [5.535354579108618, 51733.33723950955],
    [3.0697906956021073, 11841.810498464572],
    [0.03035239298931307, 1.5664968957696077],
];

#[test]
fn device_scopes_match_the_cpu_reference_bucket_for_bucket_cpu_parity() {
    let ctx = harness::require_gpu();
    // Landscape wider than the bucket count (columns folded), portrait narrower
    // (bucket count clamped to width), and a single row.
    for (label, width, height) in [
        ("landscape-folded", 501u32, 233u32),
        ("portrait-clamped", 171, 256),
        ("single-row", 640, 1),
    ] {
        let frame = coded_frame(width, height);
        let cpu = ScopeReadout::of(&frame, None, ALL, 1);
        let resident = GpuImage::upload(ctx, &frame).expect("upload");
        let gpu = scopes::bin(ctx, &resident, ALL).expect("device scopes");
        assert_identical(label, &cpu, &gpu);
    }
}
