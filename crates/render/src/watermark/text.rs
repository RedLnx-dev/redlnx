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
// A string in, a coverage mask out; the caller inks it.
//
// The face is the caller's, resolved upstream where the machine's fonts are
// known. Without one — or with bytes `ab_glyph` refuses — the embedded face
// answers, so a definition made on another box still renders: the UI's
// Instrument Sans SemiBold (SIL OFL 1.1, licence alongside the asset).

use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};

const FONT_BYTES: &[u8] = include_bytes!("../../assets/fonts/InstrumentSans-SemiBold.ttf");

/// Glyph advances and outlines scale linearly with px size, so one measurement
/// here converts exactly into the size that hits a requested width.
const MEASURE_PX: f32 = 64.0;

/// Trimmed to the inked box, so margins refer to what is visible.
pub struct CoverageMask {
    pub width: u32,
    pub height: u32,
    pub alpha: Vec<f32>,
}

impl CoverageMask {
    fn empty() -> Self {
        Self {
            width: 0,
            height: 0,
            alpha: Vec::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }

    #[inline]
    fn at(&self, x: u32, y: u32) -> f32 {
        self.alpha[(y as usize) * (self.width as usize) + (x as usize)]
    }

    /// Max coverage under a disc of `radius`: the legibility outline.
    pub fn dilate(&self, radius: u32) -> Self {
        if self.is_empty() || radius == 0 {
            return self.clone_shape();
        }
        let pad = radius as i32;
        let width = self.width + radius * 2;
        let height = self.height + radius * 2;
        let mut alpha = vec![0.0_f32; (width as usize) * (height as usize)];
        let radius_sq = (radius * radius) as i32;
        for y in 0..height as i32 {
            for x in 0..width as i32 {
                let mut best = 0.0_f32;
                for dy in -pad..=pad {
                    for dx in -pad..=pad {
                        if dx * dx + dy * dy > radius_sq {
                            continue;
                        }
                        let sx = x - pad + dx;
                        let sy = y - pad + dy;
                        if sx < 0 || sy < 0 || sx >= self.width as i32 || sy >= self.height as i32 {
                            continue;
                        }
                        best = best.max(self.at(sx as u32, sy as u32));
                    }
                }
                alpha[(y as usize) * (width as usize) + (x as usize)] = best;
            }
        }
        Self {
            width,
            height,
            alpha,
        }
    }

    fn clone_shape(&self) -> Self {
        Self {
            width: self.width,
            height: self.height,
            alpha: self.alpha.clone(),
        }
    }
}

/// Rasterize `text` to an inked width of `target_width` px in `font`, or in the
/// embedded face when there is none. Nothing to draw returns an empty mask.
pub fn rasterize(text: &str, target_width: u32, font: Option<&[u8]>) -> CoverageMask {
    let trimmed = text.trim();
    if trimmed.is_empty() || target_width == 0 {
        return CoverageMask::empty();
    }
    let Ok(font) = font
        .and_then(|bytes| FontRef::try_from_slice(bytes).ok())
        .map_or_else(|| FontRef::try_from_slice(FONT_BYTES), Ok)
    else {
        return CoverageMask::empty();
    };
    let measured = advance_width(&font, trimmed, MEASURE_PX);
    if measured <= 0.0 {
        return CoverageMask::empty();
    }
    let px = (MEASURE_PX * target_width as f32 / measured).max(1.0);
    draw(&font, trimmed, px)
}

fn advance_width(font: &FontRef, text: &str, px: f32) -> f32 {
    let scaled = font.as_scaled(PxScale::from(px));
    let mut width = 0.0_f32;
    let mut previous = None;
    for ch in text.chars() {
        let id = scaled.glyph_id(ch);
        if let Some(prev) = previous {
            width += scaled.kern(prev, id);
        }
        width += scaled.h_advance(id);
        previous = Some(id);
    }
    width
}

fn draw(font: &FontRef, text: &str, px: f32) -> CoverageMask {
    let scaled = font.as_scaled(PxScale::from(px));
    let ascent = scaled.ascent();
    let line_height = scaled.height().ceil().max(1.0);
    let width = advance_width(font, text, px).ceil().max(1.0);
    // Glyphs may overhang their advance; clipping would only show up on a font
    // change.
    let pad = (px * 0.5).ceil();
    let canvas_w = (width + pad * 2.0) as u32;
    let canvas_h = (line_height + pad * 2.0) as u32;
    let mut alpha = vec![0.0_f32; (canvas_w as usize) * (canvas_h as usize)];

    let mut pen_x = pad;
    let baseline_y = pad + ascent;
    let mut previous = None;
    for ch in text.chars() {
        let id = scaled.glyph_id(ch);
        if let Some(prev) = previous {
            pen_x += scaled.kern(prev, id);
        }
        let glyph = id.with_scale_and_position(PxScale::from(px), point(pen_x, baseline_y));
        pen_x += scaled.h_advance(id);
        previous = Some(id);
        let Some(outlined) = font.outline_glyph(glyph) else {
            continue;
        };
        let bounds = outlined.px_bounds();
        outlined.draw(|gx, gy, coverage| {
            let x = bounds.min.x as i32 + gx as i32;
            let y = bounds.min.y as i32 + gy as i32;
            if x < 0 || y < 0 || x >= canvas_w as i32 || y >= canvas_h as i32 {
                return;
            }
            let slot = &mut alpha[(y as usize) * (canvas_w as usize) + (x as usize)];
            *slot = slot.max(coverage);
        });
    }

    trim(CoverageMask {
        width: canvas_w,
        height: canvas_h,
        alpha,
    })
}

fn trim(mask: CoverageMask) -> CoverageMask {
    let (mut min_x, mut min_y) = (u32::MAX, u32::MAX);
    let (mut max_x, mut max_y) = (0_u32, 0_u32);
    for y in 0..mask.height {
        for x in 0..mask.width {
            if mask.at(x, y) <= 0.0 {
                continue;
            }
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    }
    if min_x == u32::MAX {
        return CoverageMask::empty();
    }
    let width = max_x - min_x + 1;
    let height = max_y - min_y + 1;
    let mut alpha = Vec::with_capacity((width as usize) * (height as usize));
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            alpha.push(mask.at(x, y));
        }
    }
    CoverageMask {
        width,
        height,
        alpha,
    }
}
