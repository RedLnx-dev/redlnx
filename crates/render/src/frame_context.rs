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
// The frame contract carried beside `DevelopSettings`: the native extent the
// buffer was sampled from, the stage canvas the geometry plan resolves against,
// and the buffer's region in that canvas. Producers (`PreviewBase`/
// `RenderContext`) hand it to consumers (geometry row, GPU planner) so none
// inverts a pipe ratio to recover a native size.
//
// Density stays in `DetailScale`; the frame exposes no second long edge.
//
// `region` is currently the whole canvas at (0,0). The geometry plan always
// resolves on the canvas, never the region, so a region is never treated as a
// new photograph.

use crate::operators::orientation;

/// The buffer's rectangle inside the stage canvas. Full-frame buffers are the
/// whole canvas at origin (0,0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameRegion {
    pub x0: u32,
    pub y0: u32,
    pub width: u32,
    pub height: u32,
}

impl FrameRegion {
    pub const fn full(canvas: (u32, u32)) -> Self {
        Self {
            x0: 0,
            y0: 0,
            width: canvas.0,
            height: canvas.1,
        }
    }

    pub const fn new(x0: u32, y0: u32, width: u32, height: u32) -> Self {
        Self {
            x0,
            y0,
            width,
            height,
        }
    }

    pub const fn extent(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub const fn origin(&self) -> (u32, u32) {
        (self.x0, self.y0)
    }

    pub const fn is_full_canvas(&self, canvas: (u32, u32)) -> bool {
        self.x0 == 0 && self.y0 == 0 && self.width == canvas.0 && self.height == canvas.1
    }

    /// Whether `inner` lies inside this rectangle (both on the same canvas).
    pub const fn contains(&self, inner: &FrameRegion) -> bool {
        inner.x0 >= self.x0
            && inner.y0 >= self.y0
            && inner.x0 as u64 + inner.width as u64 <= self.x0 as u64 + self.width as u64
            && inner.y0 as u64 + inner.height as u64 <= self.y0 as u64 + self.height as u64
    }

    /// Whether the rectangle is a usable region of `canvas`. Overhang, empty or
    /// `u32` wrap is refused whole, never clamped into a partial render.
    pub fn validated(self, canvas: (u32, u32)) -> Result<Self, RegionError> {
        if canvas.0 == 0 || canvas.1 == 0 {
            return Err(RegionError::EmptyCanvas);
        }
        if self.width == 0 || self.height == 0 {
            return Err(RegionError::ZeroExtent);
        }
        let x1 = self
            .x0
            .checked_add(self.width)
            .ok_or(RegionError::Overflow)?;
        let y1 = self
            .y0
            .checked_add(self.height)
            .ok_or(RegionError::Overflow)?;
        if x1 > canvas.0 || y1 > canvas.1 {
            return Err(RegionError::OutsideCanvas);
        }
        Ok(self)
    }
}

/// Why a rectangle is not a usable buffer region. Every variant refuses the
/// request whole: the caller keeps the full-frame route.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionError {
    /// The canvas has no pixels, so nothing can be a region of it.
    EmptyCanvas,
    /// Width or height is zero: an empty buffer is not a region.
    ZeroExtent,
    /// `x0 + width` or `y0 + height` wraps `u32`.
    Overflow,
    /// The rectangle ends past the canvas on either axis.
    OutsideCanvas,
}

/// The frame a chain pass operates on. Built once by the producer; consumed by
/// the geometry row and the GPU planner.
#[derive(Clone, Copy, Debug)]
pub struct FrameContext {
    /// Native extent the buffer was sampled from, before EXIF orientation.
    /// `None` (tool paths) falls back to inverting the pipe ratio downstream.
    native: Option<(u32, u32)>,
    /// Extent of the stage canvas the geometry plan is resolved against. A ROI
    /// render keeps the full canvas here and narrows `region` instead.
    canvas: (u32, u32),
    /// The buffer rectangle inside `canvas`.
    region: FrameRegion,
}

impl FrameContext {
    /// A full-frame pass: the buffer covers the whole canvas.
    pub const fn full_frame(native: Option<(u32, u32)>, canvas: (u32, u32)) -> Self {
        Self {
            native,
            canvas,
            region: FrameRegion::full(canvas),
        }
    }

    /// No frame facts (tool/legacy callers): native unknown, empty canvas.
    pub const fn unknown() -> Self {
        Self {
            native: None,
            canvas: (0, 0),
            region: FrameRegion::new(0, 0, 0, 0),
        }
    }

    /// Narrow the buffer to a sub-rectangle of the same canvas; a rectangle
    /// that does not fit is refused. The geometry plan still resolves against
    /// `canvas`, and a full-frame-only consumer must treat the result as
    /// unsupported, not flatten it.
    pub fn with_region(self, region: FrameRegion) -> Result<Self, RegionError> {
        Ok(Self {
            region: region.validated(self.canvas)?,
            ..self
        })
    }

    pub const fn native(&self) -> Option<(u32, u32)> {
        self.native
    }

    pub const fn canvas(&self) -> (u32, u32) {
        self.canvas
    }

    pub const fn region(&self) -> FrameRegion {
        self.region
    }

    /// Buffer extent (the region), which is what the pixels actually occupy.
    pub const fn extent(&self) -> (u32, u32) {
        self.region.extent()
    }

    pub const fn is_full_frame(&self) -> bool {
        self.region.is_full_canvas(self.canvas)
    }

    /// Native extent in the Transform's coordinates: orientations 5..=8
    /// transpose the buffer, so the crop reads the transposed pair.
    pub fn oriented_native(&self, exif_orientation: Option<u16>) -> Option<(u32, u32)> {
        self.native.map(|(width, height)| {
            orientation::display_dimensions(width, height, exif_orientation.unwrap_or(1))
        })
    }
}

impl Default for FrameContext {
    fn default() -> Self {
        Self::unknown()
    }
}

#[cfg(test)]
#[path = "frame_context_tests.rs"]
mod tests;
