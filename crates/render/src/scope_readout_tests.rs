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
// A scope is a measurement: every pixel must land in exactly one bucket, the
// one the definition says. A dropped or misplaced pixel only skews the plot and
// nothing else notices. The bucket definitions pinned here are the drawing
// contract.

use super::*;

const ALL: ScopeDemand = ScopeDemand {
    histogram: true,
    waveform: true,
    vectorscope: true,
};

/// A frame whose every pixel encodes to `[r, g, b]` after the sRGB OETF, built
/// by inverting the transfer so the test states its intent in 8-bit terms.
fn solid(width: u32, height: u32, [r, g, b]: [u8; 3]) -> LinearImage {
    let decode = crate::color::srgb_decode;
    LinearImage {
        width,
        height,
        pixels: vec![
            [
                decode(f32::from(r) / 255.0),
                decode(f32::from(g) / 255.0),
                decode(f32::from(b) / 255.0),
            ];
            (width * height) as usize
        ],
    }
}

fn sum(counts: &[u32]) -> u64 {
    counts.iter().map(|count| u64::from(*count)).sum()
}

#[test]
fn the_histogram_counts_every_pixel_once_per_channel_in_its_own_bin() {
    let readout = ScopeReadout::of(&solid(8, 5, [10, 20, 30]), None, ALL, 1);
    assert_eq!(readout.pixels_covered, 40);
    let histogram = readout.histogram.expect("histogram demanded");
    for channel in [&histogram.r, &histogram.g, &histogram.b, &histogram.luma] {
        assert_eq!(sum(channel), 40);
    }
    assert_eq!(histogram.r[10], 40);
    assert_eq!(histogram.g[20], 40);
    assert_eq!(histogram.b[30], 40);
}

#[test]
fn every_srgb_code_boundary_has_one_shared_classification() {
    for (index, threshold) in srgb_code_thresholds().iter().copied().enumerate() {
        assert_eq!(linear_to_srgb_code(threshold.next_down()), index as u8);
        assert_eq!(linear_to_srgb_code(threshold), index as u8 + 1);
        assert_eq!(linear_to_srgb_code(threshold.next_up()), index as u8 + 1);
    }
}
