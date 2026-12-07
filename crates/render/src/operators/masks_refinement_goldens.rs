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
// Frozen output of the stdlib mask-refinement oracle. Binary, soft-alpha,
// border, feather, clamped-edge, one-dimensional, and oversized-radius maps pin
// the independent reference rather than the Rust implementation.

pub(super) struct OracleCase {
    pub name: &'static str,
    pub width: usize,
    pub height: usize,
    pub expand_px: i32,
    pub border_px: usize,
    pub feather_px: usize,
    pub input: &'static [f32],
    pub expected: &'static [f32],
}

pub(super) const CASES: &[OracleCase] = &[
    OracleCase {
        name: "binary_grow",
        width: 5,
        height: 5,
        expand_px: 1,
        border_px: 0,
        feather_px: 0,
        input: &[
            0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0,
            0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        ],
        expected: &[
            0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0, 0.0, 1.0,
            1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        ],
    },
    OracleCase {
        name: "binary_shrink",
        width: 5,
        height: 5,
        expand_px: -1,
        border_px: 0,
        feather_px: 0,
        input: &[
            0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0, 0.0, 1.0,
            1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        ],
        expected: &[
            0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0,
            0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        ],
    },
    OracleCase {
        name: "binary_border",
        width: 5,
        height: 5,
        expand_px: 0,
        border_px: 1,
        feather_px: 0,
        input: &[
            0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0, 0.0, 1.0,
            1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        ],
        expected: &[
            1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 1.0, 1.0, 1.0, 1.0,
            1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
        ],
    },
    OracleCase {
        name: "soft_ordered_sequence",
        width: 5,
        height: 5,
        expand_px: -1,
        border_px: 1,
        feather_px: 1,
        input: &[
            0.0, 0.1, 0.2, 0.1, 0.0, 0.1, 0.3, 0.6, 0.3, 0.1, 0.2, 0.6, 1.0, 0.6, 0.2, 0.1, 0.3,
            0.6, 0.3, 0.1, 0.0, 0.1, 0.2, 0.1, 0.0,
        ],
        expected: &[
            0.002185319,
            0.101_074_94,
            0.102_173_51,
            0.101_074_94,
            0.002185319,
            0.101_074_94,
            0.295_664_8,
            0.297_826_5,
            0.295_664_8,
            0.101_074_94,
            0.102_173_51,
            0.297_826_5,
            0.3,
            0.297_826_5,
            0.102_173_51,
            0.101_074_94,
            0.295_664_8,
            0.297_826_5,
            0.295_664_8,
            0.101_074_94,
            0.002185319,
            0.101_074_94,
            0.102_173_51,
            0.101_074_94,
            0.002185319,
        ],
    },
    OracleCase {
        name: "edge_feather_1xn",
        width: 5,
        height: 1,
        expand_px: 0,
        border_px: 0,
        feather_px: 1,
        input: &[1.0, 0.5, 0.0, 0.0, 0.0],
        expected: &[0.994_566_2, 0.5, 0.005433771, 0.0, 0.0],
    },
    OracleCase {
        name: "radius_beyond_nx1",
        width: 1,
        height: 5,
        expand_px: 10,
        border_px: 0,
        feather_px: 0,
        input: &[0.0, 0.25, 1.0, 0.5, 0.0],
        expected: &[1.0, 1.0, 1.0, 1.0, 1.0],
    },
];
