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

/// Cells along the canvas's long side.
pub(super) const GRID_LONG: u32 = 512;
/// Gaussian sigma of the near and of the wide window, as fractions of the
/// long side.
pub(super) const SIGMA_NEAR: f32 = 0.03;
pub(super) const SIGMA_WIDE: f32 = 0.12;
/// How far past the vegetation the sky is decided, as a fraction of the long
/// side.
pub(super) const REACH: f32 = 0.05;
/// A column's horizon is the lowest sure sky this far either side, and the
/// leaves are decided down to this far below it (fractions of the long
/// side): sky seen through foliage lies no lower than the sky beside it, so
/// sunlit hedges and bushes under the horizon keep the model's edge.
pub(super) const HORIZON_REACH: f32 = 0.25;
pub(super) const HORIZON_MARGIN: f32 = 0.02;
/// Half the height the band fades out over around that limit, as a fraction
/// of the long side; the fade is averaged over twice this either side.
pub(super) const HORIZON_FADE: f32 = 0.01;
/// A sure sky pixel's least weight; a sure leaf's most sky weight.
pub(super) const SURE_SKY: f32 = 0.98;
pub(super) const LEAF_SKY: f32 = 0.05;
/// A local mean's least support: the fraction of its window's pixels.
pub(super) const SUPPORT: f32 = 0.02;
/// The least leaf-to-sky colour distance (display-encoded) the band trusts.
pub(super) const CONTRAST: f32 = 0.12;
/// The band's smoothstep on the position along the leaf-to-sky line.
pub(super) const BAND_LOW: f32 = 0.25;
pub(super) const BAND_HIGH: f32 = 0.75;
/// The least sky weight a pixel beside the leaves needs to be decided.
pub(super) const BESIDE: f32 = 0.02;
/// Distance off the leaf-to-sky line, in line lengths, where the band stops
/// deciding and where it fully holds: past it the model's edge stands.
pub(super) const LINE_FAR: f32 = 0.6;
pub(super) const LINE_NEAR: f32 = 0.3;
/// Sum layers per cell (`CELL_LAYERS` in the shader); the first eight blur.
pub(super) const CELL_LAYERS: u64 = 9;
pub(super) const BLURRED_LAYERS: u32 = 8;
/// Stat layers per cell: sky colour, ground colour, known, vegetation near,
/// sure sky near, the horizon's fade.
pub(super) const STAT_LAYERS: u64 = 10;
/// How far from the sure sky, as a fraction of the long side, the band adds
/// the sky the model left out over roofs and ridges.
pub(super) const SKY_REACH: f32 = 0.02;
/// How far up, as a fraction of the long side, sky added there must reach
/// the model's sky through sky-coloured pixels. Within the render stage's
/// colour halo, so a region sees as far as the whole canvas.
pub(super) const CLIMB: f32 = 0.02;
/// The guided filter's window radius (canvas pixels) and regularization (log2
/// luminance squared, as the render stage's snap).
pub(super) const GF_RADIUS: u32 = 2;
pub(super) const GF_EPSILON: f32 = 1e-3;
/// How far (canvas pixels) a leaf's edge pixel looks for the sure sky and
/// the sure leaf whose light it mixes, and the strongest darkening (a gain,
/// -5 EV) it is held between them at.
pub(super) const HOLD_RADIUS: u32 = 4;
pub(super) const HOLD_DARK: f32 = 1.0 / 32.0;
/// Whole-canvas stats kept, most recent first.
pub(super) const KEPT: usize = 8;

/// Canvas pixels a region must be developed with around it for the band to
/// match the whole canvas's: the climb, the spread, the guided filter's two
/// windows, and the hold's sure pixels and window.
pub(in super::super) fn halo(canvas: (u32, u32)) -> u32 {
    (CLIMB * canvas.0.max(canvas.1) as f32).ceil() as u32 + 1 + 2 * GF_RADIUS + 1 + HOLD_RADIUS
}
