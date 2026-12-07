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
// Horizontal band geometry for a device stage whose scratch does not fit its
// declared need at full frame: the X-Trans Markesteijn arm, whose band peaks
// at 136 B/px, and the Bayer RCD arm when the device's room does not hold its
// whole stage.
//
// The shape is darktable's own GPU tiling (demosaic.c:621-637): rows derived
// from the memory the device offers, snapped to the mosaic period, overlapping
// by the method's border, so each band computes `overlap` rows it does not
// write and every written row sees the same neighbourhood a full-frame run
// would. The budget is the stage's fixed need within the render part, as
// darktable's tiling starts from its fixed OpenCL share. Nothing here is tuned
// to one card.

/// The X-Trans mosaic period. Band origins land on it (the step keeps its
/// multiple), which is what darktable's `vsnapper` buys; it is not what makes
/// the phase right — the kernels index the pattern by frame row, not band row.
const MOSAIC_PERIOD: u32 = 6;

/// Rows a band computes on, and where it starts in the frame. The rows it
/// writes are `[y0 + overlap, y0 + height - overlap)`; the frame's own first
/// and last `overlap` rows belong to the border pass instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Band {
    pub y0: u32,
    pub height: u32,
}

/// Smallest band worth running: one mosaic period of written rows. Also the
/// smallest frame the plan applies to at all.
pub(crate) fn floor_height(overlap: u32) -> u32 {
    2 * overlap + MOSAIC_PERIOD
}

fn snap(rows: u32) -> u32 {
    rows - rows % MOSAIC_PERIOD
}

/// Tallest band that fits `budget` once the frame-resident buffers are paid
/// for, and the floor when the budget holds no more than those: they cannot
/// band and are taken whole either way, so a short budget shortens the band
/// and never sends the stage to the CPU. A device that then refuses an
/// allocation fails the stage, which the caller recovers on the CPU.
pub(crate) fn fit(
    budget: u64,
    width: u32,
    height: u32,
    frame_bytes_per_pixel: u64,
    band_bytes_per_pixel: u64,
    overlap: u32,
) -> u32 {
    let frame = u64::from(width) * u64::from(height) * frame_bytes_per_pixel;
    let room = budget.saturating_sub(frame);
    let rows = room / (band_bytes_per_pixel * u64::from(width)).max(1);
    if rows >= u64::from(height) {
        return height;
    }
    snap(rows as u32).max(floor_height(overlap))
}

/// The bands covering `height`, in order. The last one is pulled up against the
/// bottom edge rather than shortened, so every band carries a full overlap and
/// the written rows stay contiguous.
pub(crate) fn bands(height: u32, band_height: u32, overlap: u32) -> Vec<Band> {
    let band = band_height.min(height);
    debug_assert!(band > 2 * overlap, "a band must write at least one row");
    let step = band - 2 * overlap;
    let mut out = Vec::new();
    let mut y0 = 0;
    loop {
        if y0 + band >= height {
            out.push(Band {
                y0: height - band,
                height: band,
            });
            return out;
        }
        out.push(Band { y0, height: band });
        y0 += step;
    }
}
