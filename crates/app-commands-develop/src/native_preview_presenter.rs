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
// Owns the main-window native preview surface and the latest display-ready frame.
// The swapchain spans the physical window while clip/scissor confines drawing
// to the viewer beneath the transparent WebView.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use redlnx_common::resource_budget::{self, Part, Permit, need};
use redlnx_render::frame_context::FrameRegion;
use redlnx_render::gpu::context::{self, ResidentSlot};
use redlnx_render::presenter::display::{
    self, ClipRect, ClippingWarning, ImagePlacement, OverlayDraw, SurfaceConfig, SurfaceDraw,
    SurfaceDrawOutcome, ViewerBackdrop,
};
use redlnx_render::presenter::dither::DitherMode;
use redlnx_render::presenter::{
    DisplayFrameSource, FrameSource, PresentReason, PresentedGpuFrame, PreviewFrameKey,
    PreviewTier, TransportCounters, transport_counters,
};
use redlnx_render::soft_proof::{ProofTable, SoftProof};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, WebviewWindow};
#[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
use wgpu::SurfaceTargetUnsafe;

#[cfg(target_os = "linux")]
use crate::linux_photo_surface::PhotoSurface;
use crate::state::AppState;
use crate::tauri_commands::develop_frame_payload::{self, RouteFacts, RoutingReason};

/// Above this share of the canvas a regional question is not worth asking: the
/// whole-frame refine covers it and the region would save a sliver. The
/// presented tier's own dimensions round, so a pan of a few pixels can put the
/// visible rectangle at 99.9% of the canvas without a real zoom.
const REGION_MAX_VISIBLE_FRACTION: f64 = 0.9;

/// Each side of a regional question grows by this fraction of the visible
/// rectangle, so a short pan stays inside developed pixels. During a pan the
/// leading side of each axis takes three quarters of that axis' band.
const REGION_GUARD_DIVISOR: u32 = 8;

/// During a pan, a region developed without its tier's canvas checkpoints is
/// followed by the whole canvas at that tier once the region develops at least
/// this share of it, or once the regions at that density have together
/// developed a whole canvas. The cost follows the developed area, so the whole
/// canvas costs at most three such regions, or no more than the pan already
/// spent, and the pans after it ask for none.
const PAN_WHOLE_FRAME_SHARE: f64 = 1.0 / 3.0;

/// Region layers kept behind the front one; the oldest goes first.
const REGION_HISTORY: usize = 2;

/// Stripe of a clipping or gamut mark, in CSS pixels, as `ClippingFilter.svelte`
/// draws it on the compressed route.
const MARK_STRIPE: f64 = 4.0;

/// Longest side of the copy of the photo its out-of-gamut share is counted on.
const GAMUT_SAMPLE: u32 = 512;

/// Whether a chain developing `width`×`height` pixels fits the render part
/// and the room the driver reports.
pub(crate) fn region_chain_fits(width: u32, height: u32) -> bool {
    let bytes = need::bytes(need::CHAIN, width, height);
    resource_budget::vram(Part::Render).fits(bytes)
        && resource_budget::device_room().is_none_or(|room| bytes <= room)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct NativeViewport {
    css_x: f64,
    css_y: f64,
    css_w: f64,
    css_h: f64,
    dpr: f64,
    zoom: f64,
    pan_x: f64,
    pan_y: f64,
    /// Photo dimensions as the viewer knows them: the aspect the demand formula
    /// needs before any frame arrives, so the first render tier is already
    /// bounded by the screen.
    frame_w: u32,
    frame_h: u32,
    surface_w: u32,
    surface_h: u32,
    preview_rotation_degrees: f32,
    preview_crop: Option<NativePreviewCrop>,
    /// The crop of the edit, on the oriented frame. The render cuts it from
    /// the whole scaled base, so the canvas holds only that window of it.
    applied_crop: Option<NativePreviewCrop>,
    preview_geometry_active: bool,
    viewer_background: NativeViewerBackdrop,
    viewer_rect: Option<NativeViewerRect>,
    compare: CompareView,
    clipping: ClippingWarning,
}

/// How the viewer composes the parked baseline with the edit.
#[derive(Clone, Copy, Debug, PartialEq)]
enum CompareView {
    Off,
    Before,
    /// Baseline before the split, edit after it: left/right, or top/bottom
    /// when `vertical`. The split is a fraction of the viewer pane width
    /// (height), so it stays put under zoom and pan.
    Split {
        at: f64,
        vertical: bool,
    },
    /// The edit in the viewport's own pane and `pane` beside it: the baseline
    /// at the same zoom and pan, or the reference photo fitted whole.
    Side {
        pane: NativeViewerRect,
        reference: bool,
    },
}

impl CompareView {
    fn shows_edit(self) -> bool {
        self != Self::Before
    }

    fn shows_baseline(self) -> bool {
        match self {
            Self::Off => false,
            Self::Before | Self::Split { .. } => true,
            Self::Side { reference, .. } => !reference,
        }
    }
}

impl Default for NativeViewport {
    fn default() -> Self {
        Self {
            css_x: 0.0,
            css_y: 0.0,
            css_w: 1.0,
            css_h: 1.0,
            dpr: 1.0,
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
            frame_w: 1,
            frame_h: 1,
            surface_w: 1,
            surface_h: 1,
            preview_rotation_degrees: 0.0,
            preview_crop: None,
            applied_crop: None,
            preview_geometry_active: false,
            viewer_background: NativeViewerBackdrop {
                key: ViewerBackground::Charcoal,
                color: ViewerBackdrop::from_srgb8([40, 40, 42]),
            },
            viewer_rect: None,
            compare: CompareView::Off,
            clipping: ClippingWarning::default(),
        }
    }
}

impl NativeViewport {
    /// Pixels of the presented buffer per logical pixel, as the compositor is
    /// told: whole, and known to Wayland alone.
    fn buffer_scale(&self) -> u32 {
        if cfg!(target_os = "linux") {
            self.dpr.round().max(1.0) as u32
        } else {
            1
        }
    }

    /// The surface's size, in whole multiples of [`Self::buffer_scale`]. The two
    /// come from one viewport, so they change together with the monitor.
    fn buffer_size(&self) -> (u32, u32) {
        let scale = self.buffer_scale();
        (
            self.surface_w.next_multiple_of(scale),
            self.surface_h.next_multiple_of(scale),
        )
    }

    fn clip(&self) -> ClipRect {
        let rect = self.viewer_rect.unwrap_or(NativeViewerRect {
            x: self.css_x,
            y: self.css_y,
            width: self.css_w,
            height: self.css_h,
        });
        let dpr = self.dpr.max(0.1);
        let surface_w = self.surface_w.max(1) as f64;
        let surface_h = self.surface_h.max(1) as f64;
        let x0 = (rect.x * dpr).round().clamp(0.0, surface_w - 1.0);
        let y0 = (rect.y * dpr).round().clamp(0.0, surface_h - 1.0);
        let x1 = ((rect.x + rect.width) * dpr)
            .round()
            .clamp(x0 + 1.0, surface_w);
        let y1 = ((rect.y + rect.height) * dpr)
            .round()
            .clamp(y0 + 1.0, surface_h);
        ClipRect {
            x: x0 as u32,
            y: y0 as u32,
            width: (x1 - x0).max(1.0) as u32,
            height: (y1 - y0).max(1.0) as u32,
        }
    }

    /// Physical pixels the longest edge of a `frame_w x frame_h` photo covers
    /// under the current fit/zoom/DPR. Both the presented tier and the tier the
    /// render session may build derive from it, so they cannot disagree.
    fn demand_for(&self, frame_w: u32, frame_h: u32) -> u32 {
        let placement = self.placement(frame_w, frame_h);
        placement.width.max(placement.height)
    }

    /// The applied crop the edit canvas holds. The live crop tool renders
    /// crop-neutral and frames the whole canvas itself (`preview_crop`).
    fn canvas_crop(&self) -> Option<NativePreviewCrop> {
        self.applied_crop.filter(|_| self.preview_crop.is_none())
    }

    /// Physical pixels the longest edge of the edit canvas covers: the frame,
    /// or its applied crop window, fitted to the pane. Comparable with the
    /// long side of an edit canvas.
    fn canvas_demand(&self) -> u32 {
        let (w, h) = match self.canvas_crop() {
            Some(crop) => crop.window(self.frame_w, self.frame_h),
            None => (self.frame_w, self.frame_h),
        };
        self.demand_for(w, h)
    }

    /// Long side of the whole frame drawn at the scale that makes the applied
    /// crop window cover `canvas_demand`: the whole-frame tier the render
    /// session scales the base to before cutting the crop. Equal to
    /// `canvas_demand` without a crop.
    fn base_demand(&self) -> u32 {
        let Some(crop) = self.canvas_crop() else {
            return self.demand_for(self.frame_w, self.frame_h);
        };
        let placement = self.crop_placement(self.frame_w, self.frame_h, crop);
        placement.width.max(placement.height)
    }

    fn placement(&self, frame_w: u32, frame_h: u32) -> ImagePlacement {
        let dpr = self.dpr.max(0.1);
        let rect_w = (self.css_w * dpr).max(1.0);
        let rect_h = (self.css_h * dpr).max(1.0);
        let fit = (rect_w / frame_w.max(1) as f64).min(rect_h / frame_h.max(1) as f64);
        let draw_w = frame_w.max(1) as f64 * fit * self.zoom.max(0.05);
        let draw_h = frame_h.max(1) as f64 * fit * self.zoom.max(0.05);
        let center_x = self.css_x * dpr + rect_w / 2.0 + self.pan_x * dpr;
        let center_y = self.css_y * dpr + rect_h / 2.0 + self.pan_y * dpr;
        ImagePlacement {
            x: (center_x - draw_w / 2.0).round() as i32,
            y: (center_y - draw_h / 2.0).round() as i32,
            width: draw_w.round().max(1.0) as u32,
            height: draw_h.round().max(1.0) as u32,
        }
    }

    fn draw_placement(&self, frame_w: u32, frame_h: u32) -> ImagePlacement {
        match self.preview_crop {
            Some(crop) => self.crop_placement(frame_w, frame_h, crop),
            None => self.placement(frame_w, frame_h),
        }
    }

    /// The whole frame placed so that its `crop` window fills the pane.
    fn crop_placement(
        &self,
        frame_w: u32,
        frame_h: u32,
        crop: NativePreviewCrop,
    ) -> ImagePlacement {
        let dpr = self.dpr.max(0.1);
        let rect_w = (self.css_w * dpr).max(1.0);
        let rect_h = (self.css_h * dpr).max(1.0);
        let frame_w = frame_w.max(1) as f64;
        let frame_h = frame_h.max(1) as f64;
        let crop_w = frame_w * (crop.right - crop.left);
        let crop_h = frame_h * (crop.bottom - crop.top);
        let fit = (rect_w / crop_w).min(rect_h / crop_h);
        let draw_w = frame_w * fit * self.zoom.max(0.05);
        let draw_h = frame_h * fit * self.zoom.max(0.05);
        let center_x = self.css_x * dpr + rect_w / 2.0 + self.pan_x * dpr;
        let center_y = self.css_y * dpr + rect_h / 2.0 + self.pan_y * dpr;
        let crop_center_x = (crop.left + crop.right) * draw_w / 2.0;
        let crop_center_y = (crop.top + crop.bottom) * draw_h / 2.0;
        ImagePlacement {
            x: (center_x - crop_center_x).round() as i32,
            y: (center_y - crop_center_y).round() as i32,
            width: draw_w.round().max(1.0) as u32,
            height: draw_h.round().max(1.0) as u32,
        }
    }

    /// Surface-space scissor of the baseline side of a split.
    fn split_clip(&self, at: f64, vertical: bool) -> ClipRect {
        let dpr = self.dpr.max(0.1);
        if vertical {
            let y = ((self.css_y + at * self.css_h) * dpr).round().max(0.0);
            return ClipRect {
                x: 0,
                y: 0,
                width: self.surface_w.max(1),
                height: y as u32,
            };
        }
        let x = ((self.css_x + at * self.css_w) * dpr).round().max(0.0);
        ClipRect {
            x: 0,
            y: 0,
            width: x as u32,
            height: self.surface_h.max(1),
        }
    }

    /// The same view laid out in `pane`: a side-by-side pane has the size of
    /// the edit's, so zoom and pan carry over as they are.
    fn in_pane(&self, pane: NativeViewerRect) -> Self {
        Self {
            css_x: pane.x,
            css_y: pane.y,
            css_w: pane.width,
            css_h: pane.height,
            compare: CompareView::Off,
            ..*self
        }
    }

    /// The view the baseline is drawn in: its own pane side by side, else the
    /// edit's.
    fn baseline_view(&self) -> Self {
        // The edit's crop is not the baseline's: the baseline canvas carries
        // its own extent.
        let view = Self {
            applied_crop: None,
            ..*self
        };
        match self.compare {
            CompareView::Side { pane, .. } => view.in_pane(pane),
            _ => view,
        }
    }

    /// Surface-space scissor of this view's pane inside the viewer.
    fn pane_clip(&self) -> ClipRect {
        let own = Self {
            viewer_rect: None,
            ..*self
        }
        .clip();
        intersect_clip(own, self.clip()).unwrap_or(ClipRect {
            width: 0,
            height: 0,
            ..own
        })
    }

    fn clear_preview_geometry(&mut self) {
        self.preview_rotation_degrees = 0.0;
        self.preview_crop = None;
        self.preview_geometry_active = false;
    }

    /// The visible rectangle of the canvas in canvas pixels, or `None` when
    /// there is no regional question to ask: the whole canvas is visible, the
    /// viewer geometry is rotated or framed by the crop tool (a region cut
    /// before those transforms would not map back to what the viewer sees), or
    /// the intersection is empty.
    fn visible_canvas_rect(&self, canvas: (u32, u32)) -> Option<FrameRegion> {
        let region = self.canvas_intersection(canvas)?;
        let canvas_area = f64::from(canvas.0) * f64::from(canvas.1);
        let visible_area = f64::from(region.width) * f64::from(region.height);
        (visible_area <= canvas_area * REGION_MAX_VISIBLE_FRACTION).then_some(region)
    }

    fn canvas_intersection(&self, canvas: (u32, u32)) -> Option<FrameRegion> {
        if canvas.0 == 0 || canvas.1 == 0 {
            return None;
        }
        if self.preview_rotation_degrees != 0.0 || self.preview_crop.is_some() {
            return None;
        }
        let placement = self.draw_placement(canvas.0, canvas.1);
        let clip = self.clip();
        let x0 = placement.x.max(clip.x as i32);
        let y0 = placement.y.max(clip.y as i32);
        let x1 = (placement.x + placement.width as i32).min((clip.x + clip.width) as i32);
        let y1 = (placement.y + placement.height as i32).min((clip.y + clip.height) as i32);
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let width = placement.width.max(1) as f64;
        let height = placement.height.max(1) as f64;
        let fraction =
            |edge: i32, origin: i32, span: f64| ((edge - origin) as f64 / span).clamp(0.0, 1.0);
        let fx0 = fraction(x0, placement.x, width);
        let fy0 = fraction(y0, placement.y, height);
        let fx1 = fraction(x1, placement.x, width);
        let fy1 = fraction(y1, placement.y, height);
        let px0 = (fx0 * canvas.0 as f64).floor().clamp(0.0, canvas.0 as f64) as u32;
        let py0 = (fy0 * canvas.1 as f64).floor().clamp(0.0, canvas.1 as f64) as u32;
        let px1 = (fx1 * canvas.0 as f64).ceil().clamp(0.0, canvas.0 as f64) as u32;
        let py1 = (fy1 * canvas.1 as f64).ceil().clamp(0.0, canvas.1 as f64) as u32;
        if px1 <= px0 || py1 <= py0 {
            return None;
        }
        let region = FrameRegion::new(px0, py0, px1 - px0, py1 - py0);
        region.validated(canvas).ok()
    }
}

/// The viewport's regional demand: the visible canvas rectangle in that
/// canvas' pixels, which the render session maps onto the tier it develops.
/// The revision identifies the viewport edge in diagnostics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ViewportRegionRequest {
    pub canvas: (u32, u32),
    pub region: FrameRegion,
    pub visible: FrameRegion,
    pub viewport_revision: u64,
    requested_at: Instant,
    /// The side each axis' guard band leads on (see [`pan_lead`]).
    lead: (i8, i8),
    /// Asked by the second window: its frame is parked for that window and
    /// never reaches the viewer.
    pub second: bool,
}

impl ViewportRegionRequest {
    /// The question grown by the guard band on each side, clamped to the
    /// canvas, when that region developed at `target_long` density fits the
    /// device; unchanged otherwise. `visible` keeps the viewport's rectangle.
    pub(crate) fn guarded(self, target_long: u32) -> Self {
        let r = self.region;
        let band = |len: u32, lead: i8| {
            let pad = len / REGION_GUARD_DIVISOR;
            match lead {
                1 => (pad / 2, pad + pad / 2),
                -1 => (pad + pad / 2, pad / 2),
                _ => (pad, pad),
            }
        };
        let (left, right) = band(r.width, self.lead.0);
        let (top, bottom) = band(r.height, self.lead.1);
        let x = r.x0.saturating_sub(left);
        let y = r.y0.saturating_sub(top);
        let right = (r.x0 + r.width).saturating_add(right).min(self.canvas.0);
        let bottom = (r.y0 + r.height).saturating_add(bottom).min(self.canvas.1);
        let region = FrameRegion::new(x, y, right - x, bottom - y);
        let long = u64::from(self.canvas.0.max(self.canvas.1));
        let scaled = |n| (u64::from(n) * u64::from(target_long)).div_ceil(long) as u32;
        if !region.is_full_canvas(self.canvas)
            && region_chain_fits(scaled(region.width), scaled(region.height))
        {
            Self { region, ..self }
        } else {
            self
        }
    }

    /// Same question, ignoring which viewport edge asked it.
    fn same_region(self, other: Self) -> bool {
        self.canvas == other.canvas && self.region == other.region
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NativePreviewCrop {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

/// What the second window shows of the open photo: its size in physical pixels,
/// with the zoom and the pan of a [`NativeViewport`] of that size.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SecondView {
    pub width: f64,
    pub height: f64,
    pub zoom: f64,
    pub pan_x: f64,
    pub pan_y: f64,
}

impl SecondView {
    pub fn validate(self) -> Result<Self, String> {
        let finite = [self.width, self.height, self.zoom, self.pan_x, self.pan_y]
            .into_iter()
            .all(f64::is_finite);
        if !finite || self.width < 1.0 || self.height < 1.0 || self.zoom <= 0.0 {
            return Err("invalid second window view".to_string());
        }
        Ok(self)
    }

    /// The same view on a smaller pane.
    fn scaled(self, scale: f64) -> Self {
        Self {
            width: (self.width * scale).max(1.0),
            height: (self.height * scale).max(1.0),
            zoom: self.zoom,
            pan_x: self.pan_x * scale,
            pan_y: self.pan_y * scale,
        }
    }

    /// This view of the photo `main` shows, as a viewport of its own.
    fn viewport(self, main: &NativeViewport) -> NativeViewport {
        NativeViewport {
            css_x: 0.0,
            css_y: 0.0,
            css_w: self.width,
            css_h: self.height,
            dpr: 1.0,
            zoom: self.zoom,
            pan_x: self.pan_x,
            pan_y: self.pan_y,
            surface_w: self.width.round() as u32,
            surface_h: self.height.round() as u32,
            viewer_rect: None,
            compare: CompareView::Off,
            clipping: ClippingWarning::default(),
            ..*main
        }
    }
}

/// A picture of the open photo for the second window.
pub struct SecondPicture {
    pub jpeg: Vec<u8>,
    /// The photograph on screen in its native pixels: the canvas, or the crop
    /// window the crop tool holds.
    pub native: (f64, f64),
    /// The part of it the picture holds: left, top, right and bottom, as
    /// fractions.
    pub part: [f64; 4],
    /// Whether the frames hold a pixel for each of the picture's.
    pub sharp: bool,
}

/// The pass developed for the second window, kept after it ended: the same
/// question is not asked twice of one edit.
struct SecondPass {
    generation: u64,
    coherence_id: u64,
    canvas: (u32, u32),
    visible: FrameRegion,
}

impl NativePreviewCrop {
    pub fn validate(self) -> Result<Self, String> {
        if [self.left, self.top, self.right, self.bottom]
            .into_iter()
            .all(f64::is_finite)
            && self.left >= 0.0
            && self.top >= 0.0
            && self.right <= 1.0
            && self.bottom <= 1.0
            && self.left < self.right
            && self.top < self.bottom
        {
            Ok(self)
        } else {
            Err("invalid native preview crop".to_string())
        }
    }

    /// The window's size in the pixels of a `frame_w x frame_h` frame.
    fn window(self, frame_w: u32, frame_h: u32) -> (u32, u32) {
        let span = |frame: u32, from: f64, to: f64| {
            ((f64::from(frame) * (to - from)).round() as u32).max(1)
        };
        (
            span(frame_w, self.left, self.right),
            span(frame_h, self.top, self.bottom),
        )
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
enum ViewMode {
    Ordinary,
    Baseline,
    Split,
    SplitTb,
    Side,
    Reference,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
enum ViewerBackground {
    White,
    Pearl,
    Silver,
    Grey,
    Graphite,
    Charcoal,
    Carbon,
    Black,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct NativeViewerBackdrop {
    key: ViewerBackground,
    color: ViewerBackdrop,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ViewerBackdropFact {
    key: ViewerBackground,
    rgba: [u8; 4],
}

impl ViewerBackdropFact {
    fn validate(self) -> Result<NativeViewerBackdrop, String> {
        if self.rgba[3] != u8::MAX {
            return Err("native preview backdrop must be opaque".to_string());
        }
        Ok(NativeViewerBackdrop {
            key: self.key,
            color: ViewerBackdrop::from_srgb8([self.rgba[0], self.rgba[1], self.rgba[2]]),
        })
    }
}

/// The clipped pixels the viewer marks ([`ClippingWarning`]).
#[derive(Clone, Copy, Debug, Default, Deserialize)]
struct ClippingFact {
    highlights: bool,
    shadows: bool,
}

/// The transparent viewer includes padding outside the photo's fit rectangle.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
struct NativeViewerRect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl NativeViewerRect {
    fn is_valid(self) -> bool {
        [self.x, self.y, self.width, self.height]
            .iter()
            .all(|v| v.is_finite())
            && self.width > 0.0
            && self.height > 0.0
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeViewportCommand {
    active: bool,
    css_x: f64,
    css_y: f64,
    css_width: f64,
    css_height: f64,
    frame_width: u32,
    frame_height: u32,
    dpr: f64,
    fit: String,
    zoom: f64,
    pan_x: f64,
    pan_y: f64,
    surface_width: u32,
    surface_height: u32,
    #[serde(default)]
    preview_rotation_degrees: f64,
    #[serde(default)]
    preview_crop: Option<NativePreviewCrop>,
    #[serde(default)]
    applied_crop: Option<NativePreviewCrop>,
    #[serde(default)]
    preview_geometry_active: bool,
    mode: ViewMode,
    #[serde(default)]
    split_position: f64,
    /// The pane beside the edit in the side-by-side and reference views.
    #[serde(default)]
    compare_rect: Option<NativeViewerRect>,
    viewer_backdrop: ViewerBackdropFact,
    #[serde(default)]
    viewer_rect: Option<NativeViewerRect>,
    #[serde(default)]
    clipping: ClippingFact,
}

struct SurfaceState {
    surface: wgpu::Surface<'static>,
    config: SurfaceConfig,
    configured_size: Option<(u32, u32)>,
    /// Consecutive failed configures; while non-zero every draw configures
    /// before it acquires.
    configure_failures: u32,
}

/// Consecutive failed configures after which the session falls back to the
/// compressed route. Each attempt drains the GPU inside `Surface::configure`,
/// so a persistent failure is not retried on every frame; the next photo, a
/// resize or re-entering Develop retries native.
const CONFIGURE_FAILURE_LIMIT: u32 = 3;

impl SurfaceState {
    fn configure_first(&self, size: (u32, u32)) -> bool {
        self.configure_failures > 0 || self.configured_size != Some(size)
    }

    /// Records a draw; a configure failure past the limit becomes a
    /// session-downgrading refusal.
    fn record(&mut self, outcome: SurfaceDrawOutcome, size: (u32, u32)) -> SurfaceDrawOutcome {
        match outcome {
            SurfaceDrawOutcome::Presented => {
                self.configured_size = Some(size);
                self.configure_failures = 0;
                outcome
            }
            SurfaceDrawOutcome::Refused(PresentReason::SurfaceConfigure) => {
                self.configure_failures = self.configure_failures.saturating_add(1);
                if self.configure_failures < CONFIGURE_FAILURE_LIMIT {
                    return outcome;
                }
                if self.configure_failures == CONFIGURE_FAILURE_LIMIT {
                    tracing::warn!(
                        target: "redlnx_app::presenter",
                        "native presenter surface configure failed {} times in a row; compressed until the next photo or resize",
                        self.configure_failures
                    );
                }
                SurfaceDrawOutcome::Refused(PresentReason::SurfaceValidation)
            }
            SurfaceDrawOutcome::Refused(_) => outcome,
        }
    }
}

struct CurrentFrame {
    /// The full-canvas frame the viewer is composed on. Every presented frame
    /// is display-ready for the same key. Shared with the readbacks, which run
    /// outside the slot's lock.
    base: Arc<PresentedGpuFrame>,
    /// Region refinements of `base`, cut from the same revision. Drawn over
    /// the base in the same pass; never a photograph of their own.
    refinements: RegionLayers,
    /// Whether display CM was requested. The matrix is resolved at draw time,
    /// so a parked frame repainted on another monitor gets that monitor's
    /// profile.
    cm_enabled: bool,
}

/// The front layer is part of the displayed frame. Older layers are optional
/// preview-cache allocations, evictable while the front layer stays drawable.
/// All layers share one density: the grain differs between densities, so the
/// view never shows two side by side.
#[derive(Default)]
struct RegionLayers {
    latest: Option<PresentedGpuFrame>,
    history: Vec<(PresentedGpuFrame, Permit)>,
}

impl RegionLayers {
    fn frames(&self) -> impl DoubleEndedIterator<Item = &PresentedGpuFrame> {
        self.history
            .iter()
            .map(|(frame, _)| frame)
            .chain(&self.latest)
    }

    /// Make `frame` the front layer. The previous front stays behind it when
    /// it has the density of `frame`, shows pixels `frame` does not cover and
    /// the preview pool has room; otherwise it is returned. Layers of another
    /// density are dropped.
    fn push(&mut self, frame: PresentedGpuFrame) -> Option<PresentedGpuFrame> {
        let (canvas, region) = (frame.key().canvas, frame.key().region);
        let previous = self.latest.replace(frame)?;
        let superseded = |frame: &PresentedGpuFrame| {
            frame.key().canvas != canvas || region.contains(&frame.key().region)
        };
        self.history.retain(|(frame, _)| !superseded(frame));
        if superseded(&previous) {
            return Some(previous);
        }
        if self.history.len() == REGION_HISTORY {
            drop(self.history.remove(0));
        }
        let pool = resource_budget::vram(Part::Preview);
        let bytes = previous.device_bytes();
        if pool.fits(bytes)
            && resource_budget::device_pressed(0) != Some(true)
            && let Some(held) = pool.try_acquire(bytes)
        {
            self.history.push((previous, held));
            return None;
        }
        Some(previous)
    }

    fn facts(&self) -> Vec<TierFact> {
        self.frames()
            .map(|frame| TierFact::from_key(frame.key()))
            .collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NativeHostState {
    WindowsReady,
    MacOsReady,
    Pending,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    ReadyWayland,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    UnsupportedBackend,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Failed,
    UnsupportedPlatform,
}

impl Default for NativeHostState {
    fn default() -> Self {
        if cfg!(target_os = "windows") {
            Self::WindowsReady
        } else if cfg!(target_os = "linux") {
            Self::Pending
        } else if cfg!(target_os = "macos") {
            Self::MacOsReady
        } else {
            Self::UnsupportedPlatform
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) struct HostTransition {
    pub republish_latest: bool,
}

/// What the broker knows about one tier, resident or just arrived. Decisions
/// use real dimensions, not the tier enum. `coherence_id` is the render
/// session's edit id: two tiers with the same id render the same edit state at
/// different resolutions, so the resident one may be reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TierFact {
    coherence_id: u64,
    tier: PreviewTier,
    width: u32,
    height: u32,
    canvas: (u32, u32),
    region: FrameRegion,
    /// Long side of the base the canvas was cut from (`PreviewFrameKey`).
    base_long: u32,
}

impl TierFact {
    fn from_key(key: &PreviewFrameKey) -> Self {
        Self {
            coherence_id: key.coherence_id,
            tier: key.tier,
            width: key.width,
            height: key.height,
            canvas: key.canvas,
            region: key.region,
            base_long: key.base_long,
        }
    }

    /// Physical pixels the long side of this canvas's base needs in `viewport`:
    /// the canvas as drawn, scaled by how much of its base it holds. Exact for
    /// a crop, a constrained crop and a straighten fit alike, since the render
    /// measured both sides.
    fn base_demand(self, viewport: &NativeViewport) -> u32 {
        let shown = u64::from(viewport.demand_for(self.canvas.0, self.canvas.1));
        let canvas_long = u64::from(self.long_side().max(1));
        let base_long = u64::from(self.base_long.max(self.long_side()));
        u32::try_from(shown * base_long / canvas_long).unwrap_or(u32::MAX)
    }

    /// The density the viewer actually sees: a region refinement is judged by
    /// the canvas it was cut from, never by the small buffer.
    fn long_side(self) -> u32 {
        self.canvas.0.max(self.canvas.1)
    }

    fn is_full_canvas(self) -> bool {
        self.region.is_full_canvas(self.canvas)
    }

    /// Whether this frame covers `region` of its canvas at `demand` density.
    fn covers_region(self, region: FrameRegion, demand: u32) -> bool {
        (self.long_side() >= demand || self.tier == PreviewTier::Full)
            && region.x0 >= self.region.x0
            && region.y0 >= self.region.y0
            && region.x0 + region.width <= self.region.x0 + self.region.width
            && region.y0 + region.height <= self.region.y0 + self.region.height
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DemandClass {
    Progressive,
    Refine(u32),
}

impl DemandClass {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Progressive => "progressive",
            Self::Refine(_) => "refine",
        }
    }

    const fn target_long(self) -> u32 {
        match self {
            Self::Progressive => crate::tauri_commands::render_session::IDLE_MAX_DIM,
            Self::Refine(target) => target,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PendingDemand {
    class: DemandClass,
    suppression_reported: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ViewportDecision {
    IgnoredStale,
    RedrawOnly,
    RouteTransition,
    DemandEscalationIssued,
    DemandAlreadyPending,
    DemandCleared,
}

impl ViewportDecision {
    const fn should_republish(self) -> bool {
        matches!(self, Self::RouteTransition | Self::DemandEscalationIssued)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FrameDemandDecision {
    Unchanged,
    Satisfied,
}

/// One unresolved quality class may request one republish. Frame arrivals can
/// satisfy it, but only a viewport edge can arm it.
#[derive(Default)]
struct DemandDebt {
    pending: Option<PendingDemand>,
}

impl DemandDebt {
    fn observe_viewport(
        &mut self,
        viewport: &NativeViewport,
        resident: TierFact,
    ) -> (ViewportDecision, bool) {
        if resident.tier == PreviewTier::Thumbnail {
            return (ViewportDecision::RedrawOnly, false);
        }
        let demand = viewport.canvas_demand();
        if resident.long_side() >= demand {
            return if self.pending.take().is_some() {
                (ViewportDecision::DemandCleared, true)
            } else {
                (ViewportDecision::RedrawOnly, false)
            };
        }

        let class = demand_class(viewport, viewport.base_demand());
        match self.pending.as_mut() {
            Some(pending) if pending.class == class => {
                let report = !pending.suppression_reported;
                pending.suppression_reported = true;
                (ViewportDecision::DemandAlreadyPending, report)
            }
            _ => {
                self.pending = Some(PendingDemand {
                    class,
                    suppression_reported: false,
                });
                (ViewportDecision::DemandEscalationIssued, true)
            }
        }
    }

    fn observe_frame(&mut self, viewport: &NativeViewport, frame: TierFact) -> FrameDemandDecision {
        let demand = viewport.canvas_demand();
        if frame.long_side() >= demand {
            return if self.pending.take().is_some() {
                FrameDemandDecision::Satisfied
            } else {
                FrameDemandDecision::Unchanged
            };
        }

        FrameDemandDecision::Unchanged
    }

    fn clear(&mut self) -> Option<PendingDemand> {
        self.pending.take()
    }
}

/// Presentation demand is the physical pixels the image covers on the surface.
/// Long sides are comparable because every tier of one photo shares its aspect.
struct PresentationBroker;

impl PresentationBroker {
    /// The tier policy: the smallest tier that covers the demand wins; when
    /// none covers it, the largest. In fit view this keeps a finished full
    /// render from replacing (and uploading over) a coherent 2048 on the device.
    ///
    /// Ties go to the candidate: a re-render at the same dimensions (the
    /// denoise-plane refine) is a better version of the tier and must replace it.
    fn prefers_candidate(
        viewport: &NativeViewport,
        resident: TierFact,
        candidate: TierFact,
    ) -> bool {
        if resident.coherence_id != candidate.coherence_id {
            return true;
        }
        let demand = viewport.demand_for(candidate.width, candidate.height);
        let covers = |fact: TierFact| fact.long_side() >= demand;
        match (covers(resident), covers(candidate)) {
            (true, true) => candidate.long_side() <= resident.long_side(),
            (true, false) => false,
            (false, true) => true,
            (false, false) => candidate.long_side() >= resident.long_side(),
        }
    }
}

/// Cost of the one upload a present pays. `None` in a report means no bytes
/// crossed the bus for that frame.
#[derive(Clone, Copy, Debug)]
pub struct UploadCost {
    pub us: u128,
    pub bytes: u64,
}

/// What a present request did. `WithheldByTier`: the surface already carries a
/// coherent tier covering the viewport, so nothing is uploaded, drawn or
/// presented, and no `presented` event fires.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentDisposition {
    Presented,
    WithheldByTier,
    /// A region refinement arrived with no coherent full-canvas base under it.
    /// Nothing is drawn or replaced until the full frame arrives.
    WithheldNoBase,
    /// A frame developed for the second window was parked beside the viewer's.
    SecondParked,
}

#[derive(Default)]
struct OwnerState {
    surface: Option<SurfaceState>,
    window: Option<WebviewWindow>,
    /// Where Linux presents, while the host shows it.
    #[cfg(target_os = "linux")]
    photo_surface: Option<PhotoSurface>,
    native_host: NativeHostState,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    ready_republish_issued: bool,
    viewport: NativeViewport,
    /// What the draws proof the photo with; it outlives the photos.
    proof: Option<Arc<SoftProof>>,
    /// What the second window shows of the open photo, while it does.
    second: Option<SecondView>,
    second_pass: Option<SecondPass>,
    /// The frame parked for the second window.
    second_fact: Option<TierFact>,
    route_facts: RouteFacts,
    photo_id: Option<String>,
    last_key: Option<PreviewFrameKey>,
    resident_fact: Option<TierFact>,
    /// The region refinements currently composed over the base, front last.
    refinement_facts: Vec<TierFact>,
    /// The last regional question issued for the current viewport, so the same
    /// pan edge does not re-ask while its render is in flight.
    last_region_ask: Option<ViewportRegionRequest>,
    demand_debt: DemandDebt,
    downgrade: Option<RoutingReason>,
    viewport_revision: u64,
    viewport_changed_at: Option<Instant>,
    /// The parked baseline's whole canvas and its region refinements.
    baseline_fact: Option<TierFact>,
    baseline_refinement_facts: Vec<TierFact>,
    /// The last regional question issued for the baseline in this view.
    last_baseline_ask: Option<ViewportRegionRequest>,
    region_in_flight: Option<RegionInFlight>,
    /// The way the last viewport moved the visible rectangle.
    pan_lead: (i8, i8),
    /// The density a pan escalated to the whole canvas, until that pass
    /// reaches the backend.
    whole_frame_expected: Option<u32>,
    /// The canvas shares the regions at a density developed without its
    /// canvas checkpoints, summed since the last whole-canvas frame.
    pan_spent: Option<(u32, f64)>,
}

/// What a pan edge deferred during a region render asks once it ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ViewportFollowUp {
    /// The region of the view, as any viewport edge.
    Region,
    /// The whole canvas at the view's density (see [`PAN_WHOLE_FRAME_SHARE`]).
    WholeFrame,
}

/// The region render the session is developing, from the backend to its
/// terminal. One at a time: a newer region render replaces it.
struct RegionInFlight {
    request: ViewportRegionRequest,
    /// It refines the before/after baseline, not the edit.
    baseline: bool,
    generation: u64,
    /// A viewport edge deferred while it ran; asked again at its terminal.
    pending: bool,
    presented_at: Option<Instant>,
    /// The view's density when it started.
    demand: u32,
    /// A whole-canvas pass a pan escalated to: kept while the density holds.
    whole: bool,
    /// The share of its start canvas it develops without the tier's canvas
    /// checkpoints, when it starts before them.
    developed_share: Option<f64>,
}

impl RegionInFlight {
    fn intersects_view(&self, state: &OwnerState) -> bool {
        let view = if self.baseline {
            if !state.viewport.compare.shows_baseline() {
                return false;
            }
            state.viewport.baseline_view()
        } else {
            if !state.viewport.compare.shows_edit() {
                return false;
            }
            state.viewport
        };
        if self.whole && view.canvas_demand() != self.demand {
            return false;
        }
        let r = self.request.region;
        route_is_current(state)
            && !view.preview_geometry_active
            && view
                .canvas_intersection(self.request.canvas)
                .is_some_and(|v| regions_intersect(v, r))
    }
}

/// The before/after baseline: a whole canvas and the region refinements cut
/// from the same baseline render. `revision` names the render the baseline
/// came from; a refinement of another revision never lands on it.
struct BaselineFrame {
    base: PresentedGpuFrame,
    refinements: RegionLayers,
    revision: u64,
}

/// Which parked frames the viewer still lacks for the view it was told about.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParkedCompareFrames {
    baseline: bool,
    reference: bool,
}

pub struct PresenterOwner {
    inner: Mutex<OwnerState>,
    current: ResidentSlot<CurrentFrame>,
    /// The baseline frame of the before/after view, kept beside the edit so a
    /// toggle is a redraw. Locked after `current` when both are held.
    baseline: ResidentSlot<BaselineFrame>,
    /// The catalog photo of the reference view, locked after `baseline`. It
    /// belongs to no photo session: it stays while the photos change.
    reference: ResidentSlot<PresentedGpuFrame>,
    /// The frame developed for the second window at the density it shows the
    /// photo at; the viewer never draws it.
    second: ResidentSlot<(PresentedGpuFrame, Permit)>,
    next_viewport_revision: AtomicU64,
    /// The generation of the region render in flight once it no longer
    /// intersects the view, read lock-free by its abort check; 0 (no render
    /// generation) while it is visible.
    obsolete_region: AtomicU64,
    overlay_animation_generation: AtomicU64,
    overlay_animation_active: AtomicBool,
}

impl Default for PresenterOwner {
    fn default() -> Self {
        Self {
            inner: Mutex::new(OwnerState::default()),
            current: ResidentSlot::new(),
            baseline: ResidentSlot::new(),
            reference: ResidentSlot::new(),
            second: ResidentSlot::new(),
            next_viewport_revision: AtomicU64::new(0),
            obsolete_region: AtomicU64::new(0),
            overlay_animation_generation: AtomicU64::new(0),
            overlay_animation_active: AtomicBool::new(false),
        }
    }
}

#[derive(Clone, Copy, Debug)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) struct ViewportTelemetry {
    pub css_x: f64,
    pub css_y: f64,
    pub css_width: f64,
    pub css_height: f64,
    pub dpr: f64,
    pub surface_width: u32,
    pub surface_height: u32,
}

pub struct PresentReport {
    pub disposition: PresentDisposition,
    pub submit_us: u128,
    pub upload: Option<UploadCost>,
    pub requested_tier: PreviewTier,
    pub presented_tier: PreviewTier,
    pub counters: TransportCounters,
    pub source: FrameSource,
    pub adapter: String,
    pub backend: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeWbRoi {
    // Decimal strings retain the complete u64 key through JavaScript/JSON.
    pub generation: String,
    pub coherence_id: String,
    pub canvas: [u32; 2],
    pub center: [u32; 2],
    pub rgba: Vec<u8>,
}

impl PresenterOwner {
    pub fn attach_main_window(&self, window: WebviewWindow) {
        if window.label() != "main" {
            return;
        }
        // Posted to the event loop: outside the lock, like every window call.
        #[cfg(target_os = "windows")]
        let transparency = window
            .as_ref()
            .set_background_color(Some(tauri::webview::Color(0, 0, 0, 0)));
        let mut state = self.lock();
        #[cfg(target_os = "windows")]
        if let Err(error) = transparency {
            tracing::warn!("native preview WebView transparency unavailable: {error}");
            state.downgrade = Some(RoutingReason::PresenterUnavailable);
        }
        state.window = Some(window);
    }

    pub fn begin_photo(&self, photo_id: &str) {
        let mut state = self.lock();
        clear_current(&mut state, &self.current, "begin-photo");
        self.clear_baseline(&mut state);
        self.clear_second(&mut state);
        state.viewport.clear_preview_geometry();
        state.photo_id = Some(photo_id.to_string());
        state.last_key = None;
        state.downgrade = None;
        if let Some(surface) = state.surface.as_mut() {
            surface.configure_failures = 0;
        }
    }

    pub fn close(&self) {
        self.end_overlay_animation();
        let mut state = self.lock();
        clear_current(&mut state, &self.current, "close");
        self.clear_baseline(&mut state);
        self.clear_second(&mut state);
        state.surface = None;
        state.photo_id = None;
        state.last_key = None;
        state.downgrade = None;
    }

    pub fn detach_main_window(&self) {
        self.end_overlay_animation();
        self.current.clear();
        let mut state = self.lock();
        self.clear_baseline(&mut state);
        self.clear_second(&mut state);
        reset_demand_debt(&mut state, "detach");
        state.surface = None;
        state.window = None;
        #[cfg(target_os = "linux")]
        {
            state.photo_surface = None;
        }
        state.photo_id = None;
        state.last_key = None;
        state.resident_fact = None;
        state.refinement_facts.clear();
        state.last_region_ask = None;
    }

    pub fn route(&self) -> Result<(), RoutingReason> {
        let routable = |state: &OwnerState| {
            state.downgrade.is_none()
                && develop_frame_payload::route(true, true, &state.route_facts).is_ok()
                && platform_route(state.native_host).is_ok()
        };
        let (state, ready) = self.ensure_surface(self.lock(), routable);
        if let Some(reason) = state.downgrade {
            return Err(reason);
        }
        develop_frame_payload::route(true, true, &state.route_facts)?;
        platform_route(state.native_host)?;
        develop_frame_payload::route(true, ready, &state.route_facts)
    }

    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) fn transition_native_host(&self, next: NativeHostState) -> HostTransition {
        let mut state = self.lock();
        let previous = state.native_host;
        state.native_host = next;
        let republish_latest = previous == NativeHostState::Pending
            && next == NativeHostState::ReadyWayland
            && !state.ready_republish_issued;
        if republish_latest {
            state.ready_republish_issued = true;
        }
        HostTransition { republish_latest }
    }

    /// The surface to present on. The swapchain of the one in use goes first: with
    /// `None` the host is about to destroy it.
    #[cfg(target_os = "linux")]
    pub(crate) fn set_photo_surface(&self, photo_surface: Option<PhotoSurface>) {
        let mut state = self.lock();
        state.surface = None;
        state.photo_surface = photo_surface;
    }

    /// After the window changed size. A frame no draw replaces keeps the old one
    /// and would stick out of a smaller window: it is taken off the screen.
    #[cfg(target_os = "linux")]
    pub(crate) fn unmap_stale_photo(&self) {
        let mut state = self.lock();
        if (state.surface.is_none() || !route_is_current(&state))
            && let Some(photo_surface) = state.photo_surface.as_mut()
        {
            photo_surface.unmap();
        }
    }

    pub fn disable(&self) {
        let mut state = self.lock();
        state.downgrade = Some(RoutingReason::NativeFailedRetryCompressed);
        reset_demand_debt(&mut state, "downgrade");
        state.resident_fact = None;
        state.refinement_facts.clear();
        state.last_region_ask = None;
        self.current.clear();
        self.clear_baseline(&mut state);
        self.clear_second(&mut state);
    }

    pub fn present_with_cm(
        &self,
        source_frame: DisplayFrameSource,
        cm_enabled: bool,
        scope_tap: &redlnx_render::presenter::scopes::ScopeTap,
        scope_demand: redlnx_render::scope_readout::ScopeDemand,
    ) -> Result<PresentReport, PresentReason> {
        let (mut state, ready) = self.ensure_surface(self.lock(), |state| {
            key_is_current(state, source_frame.key())
                && route_is_current(state)
                && state.downgrade.is_none()
        });
        if !key_is_current(&state, source_frame.key()) {
            return Err(PresentReason::KeyStale);
        }
        if !route_is_current(&state) {
            return Err(PresentReason::RouteChanged);
        }
        if state.downgrade.is_some() || !ready {
            return Err(PresentReason::NativeDisabledThisSession);
        }
        let Some(ctx) = context::current() else {
            return Err(PresentReason::NoGpuContext);
        };
        let key = source_frame.key().clone();
        let source = source_frame.source();
        let candidate = TierFact::from_key(&key);
        if state
            .second_pass
            .as_ref()
            .is_some_and(|pass| pass.generation == key.generation)
        {
            return self.park_second(&ctx, &mut state, source_frame);
        }
        if !candidate.is_full_canvas() {
            return self.present_refinement(
                &ctx,
                &mut state,
                source_frame,
                cm_enabled,
                scope_tap,
                scope_demand,
            );
        }
        if let Some(resident) = state.resident_fact
            && !PresentationBroker::prefers_candidate(&state.viewport, resident, candidate)
        {
            self.current.map(|resident| {
                scope_tap.request(resident.base.scope_tap(), scope_demand);
            });
            observe_frame_demand(&mut state, candidate, resident, "candidate-withheld");
            // Accounted for, not shown: the key advances so a later frame is
            // still judged against the newest render this session has seen.
            state.last_key = Some(key);
            return Ok(PresentReport {
                disposition: PresentDisposition::WithheldByTier,
                submit_us: 0,
                upload: None,
                requested_tier: candidate.tier,
                presented_tier: resident.tier,
                counters: if source == FrameSource::Resident {
                    transport_counters(source, false)
                } else {
                    TransportCounters {
                        present_upload: 0,
                        ..transport_counters(source, true)
                    }
                },
                source,
                adapter: ctx.adapter_name.clone(),
                backend: ctx.backend.clone(),
            });
        }
        let started = std::time::Instant::now();
        let (frame, upload) = presented_on_device(&ctx, source_frame, started)?;
        // A committed geometry gesture leaves the old resident texture in its
        // live surface pose until replacement pixels arrive. Clear that pose
        // immediately before the replacement draw, never a frame earlier.
        if !state.viewport.preview_geometry_active {
            state.viewport.clear_preview_geometry();
        }
        // A new full-canvas frame replaces both layers: the old refinement was
        // cut from the previous base's pixels, even at the same coherence.
        let current = CurrentFrame {
            base: Arc::new(frame),
            refinements: RegionLayers::default(),
            cm_enabled,
        };
        state.refinement_facts.clear();
        state.last_region_ask = None;
        state.pan_spent = None;
        if state
            .second_fact
            .is_some_and(|fact| fact.coherence_id != candidate.coherence_id)
        {
            self.clear_second(&mut state);
        }
        match self.draw_with_baseline(&ctx, &mut state, &current) {
            SurfaceDrawOutcome::Presented => {
                let submit_us = started.elapsed().as_micros();
                scope_tap.request(current.base.scope_tap(), scope_demand);
                state.last_key = Some(key);
                if let Some(active) = state
                    .region_in_flight
                    .as_mut()
                    .filter(|active| active.whole)
                {
                    active.presented_at = Some(Instant::now());
                }
                observe_frame_demand(&mut state, candidate, candidate, "candidate-presented");
                state.resident_fact = Some(candidate);
                self.current.park(current);
                Ok(PresentReport {
                    disposition: PresentDisposition::Presented,
                    submit_us,
                    upload,
                    requested_tier: candidate.tier,
                    presented_tier: candidate.tier,
                    counters: transport_counters(source, source == FrameSource::HostUpload),
                    source,
                    adapter: ctx.adapter_name.clone(),
                    backend: ctx.backend.clone(),
                })
            }
            SurfaceDrawOutcome::Refused(reason) => {
                apply_present_refusal(&mut state, &self.current, reason);
                Err(reason)
            }
        }
    }

    /// Park the before/after baseline beside the edit and draw it when the
    /// compare view is showing. The edit's tier facts, key and scopes stay
    /// those of the edit: the baseline never becomes the resident photograph.
    /// A region refinement lands only on the whole baseline canvas of the same
    /// `revision`; otherwise it is withheld.
    pub fn present_baseline(
        &self,
        source_frame: DisplayFrameSource,
        revision: u64,
    ) -> Result<PresentReport, PresentReason> {
        let same_photo = |state: &OwnerState| {
            state.photo_id.as_deref() == Some(source_frame.key().photo_id.as_str())
        };
        let (mut state, ready) = self.ensure_surface(self.lock(), |state| {
            same_photo(state) && route_is_current(state) && state.downgrade.is_none()
        });
        if !same_photo(&state) {
            return Err(PresentReason::KeyStale);
        }
        if !route_is_current(&state) {
            return Err(PresentReason::RouteChanged);
        }
        if state.downgrade.is_some() || !ready {
            return Err(PresentReason::NativeDisabledThisSession);
        }
        let Some(ctx) = context::current() else {
            return Err(PresentReason::NoGpuContext);
        };
        let candidate = TierFact::from_key(source_frame.key());
        let source = source_frame.source();
        let region = !candidate.is_full_canvas();
        if region
            && !self
                .baseline
                .map(|parked| {
                    parked.revision == revision
                        && baseline_refinement_fits(parked.base.key(), source_frame.key())
                })
                .unwrap_or(false)
        {
            return Ok(withheld_region_report(&ctx, source, candidate));
        }
        let started = std::time::Instant::now();
        let (frame, upload) = presented_on_device(&ctx, source_frame, started)?;
        if region {
            let Some(mut parked) = self.baseline.take() else {
                return Ok(withheld_region_report(&ctx, source, candidate));
            };
            drop(parked.refinements.push(frame));
            state.baseline_refinement_facts = parked.refinements.facts();
            self.baseline.park(parked);
        } else {
            self.baseline.park(BaselineFrame {
                base: frame,
                refinements: RegionLayers::default(),
                revision,
            });
            state.baseline_fact = Some(candidate);
            state.baseline_refinement_facts.clear();
            state.last_baseline_ask = None;
        }
        if state.viewport.compare.shows_baseline()
            && let Some(SurfaceDrawOutcome::Refused(reason)) = self.draw_visible(&ctx, &mut state)
        {
            apply_present_refusal(&mut state, &self.current, reason);
            return Err(reason);
        }
        if region
            && state.viewport.compare.shows_baseline()
            && let Some(active) = state.region_in_flight.as_mut()
        {
            active.presented_at = Some(Instant::now());
        }
        Ok(PresentReport {
            disposition: PresentDisposition::Presented,
            submit_us: started.elapsed().as_micros(),
            upload,
            requested_tier: candidate.tier,
            presented_tier: candidate.tier,
            counters: transport_counters(source, source == FrameSource::HostUpload),
            source,
            adapter: ctx.adapter_name.clone(),
            backend: ctx.backend.clone(),
        })
    }

    /// Park the reference view's catalog photo (`None` clears it) and redraw
    /// when the reference view is showing.
    pub(crate) fn set_reference(&self, frame: Option<DisplayFrameSource>) -> Result<(), String> {
        let Some(frame) = frame else {
            self.reference.clear();
            return Ok(());
        };
        let state = self.lock();
        let ctx = context::current().ok_or("native preview GPU unavailable")?;
        let (frame, _) = presented_on_device(&ctx, frame, std::time::Instant::now())
            .map_err(|reason| format!("reference upload refused: {reason:?}"))?;
        self.reference.park(frame);
        let shows_reference = |state: &OwnerState| {
            matches!(
                state.viewport.compare,
                CompareView::Side {
                    reference: true,
                    ..
                }
            ) && route_is_current(state)
        };
        let (mut state, ready) = self.ensure_surface(state, shows_reference);
        if shows_reference(&state) && ready {
            let _ = self.draw_visible(&ctx, &mut state);
        }
        Ok(())
    }

    /// The compare frames the current view would draw and does not hold.
    pub(crate) fn parked_compare_frames(&self) -> ParkedCompareFrames {
        ParkedCompareFrames {
            baseline: self.baseline.map(|_| ()).is_some(),
            reference: self.reference.map(|_| ()).is_some(),
        }
    }

    fn clear_baseline(&self, state: &mut OwnerState) {
        self.baseline.clear();
        state.baseline_fact = None;
        state.baseline_refinement_facts.clear();
        state.last_baseline_ask = None;
    }

    fn clear_second(&self, state: &mut OwnerState) {
        self.second.clear();
        state.second_fact = None;
        state.second_pass = None;
    }

    /// Keep a frame developed for the second window beside the viewer's, which
    /// neither draws nor counts it. Without room on the device it is dropped.
    fn park_second(
        &self,
        ctx: &redlnx_render::gpu::context::GpuContext,
        state: &mut OwnerState,
        source_frame: DisplayFrameSource,
    ) -> Result<PresentReport, PresentReason> {
        let candidate = TierFact::from_key(source_frame.key());
        let source = source_frame.source();
        let (frame, _) = presented_on_device(ctx, source_frame, Instant::now())?;
        let parked = resource_budget::vram(Part::Preview)
            .try_acquire(frame.device_bytes())
            .map(|held| {
                state.second_fact = Some(candidate);
                self.second.park((frame, held));
            })
            .is_some();
        Ok(PresentReport {
            disposition: if parked {
                PresentDisposition::SecondParked
            } else {
                PresentDisposition::WithheldByTier
            },
            submit_us: 0,
            upload: None,
            requested_tier: candidate.tier,
            presented_tier: candidate.tier,
            counters: transport_counters(source, false),
            source,
            adapter: ctx.adapter_name.clone(),
            backend: ctx.backend.clone(),
        })
    }

    /// Set what the second window shows of the open photo, `None` while it
    /// shows none. Returns whether the session has more pixels to develop for
    /// it.
    pub fn set_second_view(&self, view: Option<SecondView>) -> bool {
        let mut state = self.lock();
        state.second = view;
        if view.is_none() {
            self.clear_second(&mut state);
            return false;
        }
        second_region_ask(&state).is_some()
    }

    /// The question the second window's view poses, with the density it needs
    /// of the whole photo.
    pub(crate) fn second_region_request(&self) -> Option<(ViewportRegionRequest, u32)> {
        second_region_ask(&self.lock())
    }

    /// `view` of `photo_id` as the second window shows it: the edit, or the
    /// before when `before_requested` holds, inside `crop` while the crop tool
    /// holds the whole canvas. No side is longer than `limit`. `None` when no
    /// frame of the photo is parked. Blocks on the readback, on handles of its
    /// own, so no present waits for it.
    pub fn second_picture(
        &self,
        photo_id: &str,
        view: SecondView,
        before_requested: bool,
        crop: Option<NativePreviewCrop>,
        limit: u32,
    ) -> Result<Option<SecondPicture>, String> {
        let (main, proof) = {
            let state = self.lock();
            if state.photo_id.as_deref() != Some(photo_id) {
                return Ok(None);
            }
            (state.viewport, state.proof.clone())
        };
        let front = |layers: &RegionLayers| layers.latest.as_ref().map(PresentedGpuFrame::share);
        let before = before_requested
            .then(|| {
                self.baseline
                    .map(|parked| (Arc::new(parked.base.share()), front(&parked.refinements)))
            })
            .flatten();
        let showing_before = before.is_some();
        let fits: fn(&PreviewFrameKey, &PreviewFrameKey) -> bool = if showing_before {
            baseline_refinement_fits
        } else {
            refinement_fits_base
        };
        let edit = || {
            self.current.map(|current| {
                let second = self.second.map(|(frame, _)| frame.share());
                let refinement = second
                    .filter(|frame| refinement_fits_base(current.base.key(), frame.key()))
                    .or_else(|| front(&current.refinements));
                (Arc::clone(&current.base), refinement)
            })
        };
        let Some((base, refinement)) = before
            .or_else(edit)
            .filter(|(base, _)| base.key().photo_id == photo_id)
        else {
            return Ok(None);
        };

        let canvas = base.key().canvas;
        let canvas_long = canvas.0.max(canvas.1);
        let scale = (f64::from(limit) / view.width.max(view.height)).min(1.0);
        let mut viewport = view.scaled(scale).viewport(&main);
        // The crop tool develops the whole canvas. A canvas already cut to the
        // crop, still parked as the tool opens, is not cut again; after a crop
        // commits, `main.applied_crop` frames the outgoing whole canvas until
        // the cropped frame replaces it. The before holds its own framing. The
        // tool's canvas can reach past the frame: it alone carries the photo's
        // footprint, and the live crop is already in its fractions.
        let tool_canvas = base.source_quad().is_some();
        let whole = tool_canvas
            || (base.key().base_long == canvas_long
                && same_photograph(canvas, (main.frame_w, main.frame_h)));
        let effective_crop = if showing_before {
            None
        } else if tool_canvas {
            crop
        } else {
            crop.or(main.applied_crop)
        };
        if whole && viewport.preview_crop.is_none() {
            viewport.preview_crop = effective_crop;
        }
        let placement = viewport.draw_placement(canvas.0, canvas.1);
        let window = viewport.preview_crop.map_or([0.0, 0.0, 1.0, 1.0], |crop| {
            [crop.left, crop.top, crop.right, crop.bottom]
        });
        let edge = |origin: i32, span: u32, at: f64| {
            (f64::from(origin) + f64::from(span) * at).round() as i32
        };
        let photo = [
            edge(placement.x, placement.width, window[0]),
            edge(placement.y, placement.height, window[1]),
            edge(placement.x, placement.width, window[2]),
            edge(placement.y, placement.height, window[3]),
        ];
        let shown = [
            photo[0].max(0),
            photo[1].max(0),
            photo[2].min(viewport.surface_w as i32),
            photo[3].min(viewport.surface_h as i32),
        ];
        if shown[2] <= shown[0] || shown[3] <= shown[1] {
            return Ok(None);
        }
        let (width, height) = ((shown[2] - shown[0]) as u32, (shown[3] - shown[1]) as u32);
        // The picture holds the photograph alone: its corner is the origin.
        viewport.css_x = -f64::from(shown[0]);
        viewport.css_y = -f64::from(shown[1]);
        viewport.surface_w = width;
        viewport.surface_h = height;

        let ctx = context::current().ok_or("native preview GPU unavailable")?;
        let long = placement.width.max(placement.height);
        // The display pass samples bilinearly, which aliases a photo shown
        // smaller than its frame.
        let base = if canvas_long > long {
            Arc::new(base.fitted(&ctx, long)?)
        } else {
            base
        };
        // A webview shows the picture, so it goes out in sRGB whatever the
        // monitor.
        let screen = ScreenTransform {
            monitor: None,
            proof: proof.as_deref(),
        };
        let layers = RegionLayers {
            latest: refinement,
            history: Vec::new(),
        };
        let overlays = frame_layers(&viewport, &base, &layers, fits, None, false, screen);
        let sharp = base.key().tier == PreviewTier::Full
            || canvas_long >= long
            || (!overlays.is_empty()
                && layers.latest.as_ref().is_some_and(|layer| {
                    let fact = TierFact::from_key(layer.key());
                    let visible = viewport
                        .canvas_intersection(fact.canvas)
                        .unwrap_or(FrameRegion::full(fact.canvas));
                    fact.covers_region(visible, long)
                }));
        let draw = SurfaceDraw {
            source_quad: base.source_quad(),
            placement: viewport.draw_placement(canvas.0, canvas.1),
            clip: ClipRect {
                x: 0,
                y: 0,
                width,
                height,
            },
            surface_width: width,
            surface_height: height,
            rotation_degrees: viewport.preview_rotation_degrees,
            dither: DitherMode::InterleavedGradient,
            cm: screen.cm(&base),
            backdrop: Some(ViewerBackdrop::from_srgb8([10, 10, 10])),
            clipping: ClippingWarning::default(),
            proof: screen.proof(&base),
            stripe: MARK_STRIPE as u32,
        };
        let rgba = display::render_offscreen_format_layered(
            &ctx,
            base.image(),
            &overlays,
            wgpu::TextureFormat::Rgba8Unorm,
            &draw,
        )?;
        let mut rgb = Vec::with_capacity(rgba.len() / 4 * 3);
        for pixel in rgba.as_chunks::<4>().0 {
            rgb.extend_from_slice(&pixel[..3]);
        }
        let jpeg = redlnx_core::preview_jpeg::encode_rgb8(&rgb, width, height, 88)
            .map_err(|error| format!("second window JPEG encode failed: {error}"))?;

        let main_long = main.frame_w.max(main.frame_h);
        let base_long = base.key().base_long.max(canvas_long).max(1);
        let native = if main_long > 1 {
            f64::from(main_long) / f64::from(base_long)
        } else {
            1.0
        };
        let span = |from: i32, to: i32| f64::from((to - from).max(1));
        let at = |edge: i32, from: i32, to: i32| f64::from(edge - from) / span(from, to);
        Ok(Some(SecondPicture {
            jpeg,
            native: (
                f64::from(canvas.0) * native * (window[2] - window[0]),
                f64::from(canvas.1) * native * (window[3] - window[1]),
            ),
            part: [
                at(shown[0], photo[0], photo[2]),
                at(shown[1], photo[1], photo[3]),
                at(shown[2], photo[0], photo[2]),
                at(shown[3], photo[1], photo[3]),
            ],
            sharp,
        }))
    }

    /// Forget a baseline that no longer matches the before the viewer wants,
    /// so turning the view back on never flashes the previous one.
    pub(crate) fn drop_baseline(&self) {
        let mut state = self.lock();
        self.clear_baseline(&mut state);
    }

    /// Draw the parked edit as the compare view composes it; `None` when no
    /// edit frame is parked.
    fn draw_visible(
        &self,
        ctx: &redlnx_render::gpu::context::GpuContext,
        state: &mut OwnerState,
    ) -> Option<SurfaceDrawOutcome> {
        self.current
            .map(|current| self.draw_with_baseline(ctx, state, current))
    }

    fn draw_with_baseline(
        &self,
        ctx: &redlnx_render::gpu::context::GpuContext,
        state: &mut OwnerState,
        current: &CurrentFrame,
    ) -> SurfaceDrawOutcome {
        self.baseline
            .map(|baseline| {
                self.reference
                    .map(|reference| {
                        draw_current(ctx, state, current, Some(baseline), Some(reference))
                    })
                    .unwrap_or_else(|| draw_current(ctx, state, current, Some(baseline), None))
            })
            .unwrap_or_else(|| {
                self.reference
                    .map(|reference| draw_current(ctx, state, current, None, Some(reference)))
                    .unwrap_or_else(|| draw_current(ctx, state, current, None, None))
            })
    }

    /// Present a region refinement over the coherent base it was cut from.
    /// Without a full-canvas base of the same photo, coherence and canvas the
    /// frame is withheld and the previous view stays.
    fn present_refinement(
        &self,
        ctx: &redlnx_render::gpu::context::GpuContext,
        state: &mut OwnerState,
        source_frame: DisplayFrameSource,
        cm_enabled: bool,
        scope_tap: &redlnx_render::presenter::scopes::ScopeTap,
        scope_demand: redlnx_render::scope_readout::ScopeDemand,
    ) -> Result<PresentReport, PresentReason> {
        let key = source_frame.key().clone();
        let source = source_frame.source();
        let candidate = TierFact::from_key(&key);
        let Some(base_key) = self.current.map(|current| current.base.key().clone()) else {
            return Ok(withheld_region_report(ctx, source, candidate));
        };
        if !refinement_fits_base(&base_key, &key) {
            return Ok(withheld_region_report(ctx, source, candidate));
        }
        let started = std::time::Instant::now();
        let (frame, upload) = presented_on_device(ctx, source_frame, started)?;
        let Some(mut current) = self.current.take() else {
            return Ok(withheld_region_report(ctx, source, candidate));
        };
        let discarded = current.refinements.push(frame);
        current.cm_enabled = cm_enabled;
        match self.draw_with_baseline(ctx, state, &current) {
            SurfaceDrawOutcome::Presented => {
                let submit_us = started.elapsed().as_micros();
                scope_tap.request(current.base.scope_tap(), scope_demand);
                redlnx_common::trace_event!(
                    "present_region",
                    "present-region photo_id={} coherence={} canvas={}x{} region={}x{}+{}+{} density_long={} upload_bytes={}",
                    key.photo_id,
                    key.coherence_id,
                    key.canvas.0,
                    key.canvas.1,
                    key.region.width,
                    key.region.height,
                    key.region.x0,
                    key.region.y0,
                    candidate.long_side(),
                    upload.map_or(0, |cost| cost.bytes)
                );
                state.last_key = Some(key);
                state.refinement_facts = current.refinements.facts();
                if let Some(active) = state.region_in_flight.as_mut() {
                    active.presented_at = Some(Instant::now());
                }
                observe_frame_demand(state, candidate, candidate, "region-presented");
                self.current.park(current);
                Ok(PresentReport {
                    disposition: PresentDisposition::Presented,
                    submit_us,
                    upload,
                    requested_tier: candidate.tier,
                    presented_tier: candidate.tier,
                    counters: transport_counters(source, source == FrameSource::HostUpload),
                    source,
                    adapter: ctx.adapter_name.clone(),
                    backend: ctx.backend.clone(),
                })
            }
            SurfaceDrawOutcome::Refused(reason) => {
                // Restore the previous view without the refinement; the failed
                // layer is never half-composed. The ask is released so the next
                // viewport edge can retry instead of being suppressed.
                current.refinements.latest =
                    discarded.or_else(|| current.refinements.history.pop().map(|(frame, _)| frame));
                state.refinement_facts = current.refinements.facts();
                self.current.park(current);
                state.last_region_ask = None;
                apply_present_refusal(state, &self.current, reason);
                Err(reason)
            }
        }
    }

    /// Physical pixels the longest edge of the whole photo needs right now,
    /// at the scale its applied crop window is shown (`base_demand`), or
    /// `None` when the viewer does not own the screen and there is no viewport
    /// fact to bound a render with. The render session reads this to refuse
    /// building a tier nobody can see (`develop_refine_plan`).
    pub fn presentation_demand(&self) -> Option<u32> {
        let state = self.lock();
        if !state.route_facts.active {
            return None;
        }
        if self.overlay_animation_active.load(Ordering::Acquire) {
            // Layout motion reuses the resident texture. Reporting zero here
            // prevents a frame that happens to finish mid-resize from arming a
            // full render from transient geometry; the settle edge evaluates
            // the final viewport once.
            return Some(0);
        }
        // The resident canvas carries the measured base/canvas ratio, which
        // covers a straighten fit the edit's crop fractions do not show; the
        // larger of the two keeps a stale resident from lowering the demand.
        let viewport = &state.viewport;
        let measured = state
            .resident_fact
            .filter(|_| viewport.preview_crop.is_none())
            .map_or(0, |resident| resident.base_demand(viewport));
        Some(viewport.base_demand().max(measured))
    }

    /// `presentation_demand` for the parked baseline: its own canvas and base,
    /// in the pane it is shown in. `None` when no baseline canvas is resident.
    pub(crate) fn baseline_presentation_demand(&self) -> Option<u32> {
        let state = self.lock();
        let base = state.baseline_fact?;
        Some(base.base_demand(&state.viewport.baseline_view()))
    }

    /// The regional question this viewport poses for the resident base, if any.
    /// The render session carries it in the internal deferred snapshot exactly
    /// like `refine_max_dim`; `None` keeps the whole-frame route.
    pub(crate) fn viewport_region_request(&self) -> Option<ViewportRegionRequest> {
        let state = self.lock();
        if !route_is_current(&state)
            || !state.viewport.compare.shows_edit()
            || self.overlay_animation_active.load(Ordering::Acquire)
        {
            return None;
        }
        let resident = state.resident_fact?;
        let demand = state.viewport.canvas_demand();
        region_ask(&state, resident, demand)
    }

    /// The regional question this view poses for the parked baseline: its
    /// visible rectangle at a density the baseline canvas and its refinement
    /// do not cover. `None` when the baseline is not on screen.
    pub(crate) fn baseline_region_request(&self) -> Option<ViewportRegionRequest> {
        let state = self.lock();
        if self.overlay_animation_active.load(Ordering::Acquire) {
            return None;
        }
        baseline_region_ask(&state)
    }

    /// Whether the view shows the edit at all (the before alone does not).
    pub(crate) fn compare_shows_edit(&self) -> bool {
        self.lock().viewport.compare.shows_edit()
    }

    /// Record the region render `generation` reaching the backend. Returns
    /// whether its region is visible for `photo`; one that is not is marked
    /// obsolete and does not run.
    pub(crate) fn begin_region(
        &self,
        request: ViewportRegionRequest,
        generation: u64,
        baseline: bool,
        photo: &str,
    ) -> bool {
        let mut state = self.lock();
        if request.second {
            let resident = state
                .resident_fact
                .filter(|_| state.photo_id.as_deref() == Some(photo) && state.second.is_some());
            state.second_pass = resident.map(|resident| SecondPass {
                generation,
                coherence_id: resident.coherence_id,
                canvas: request.canvas,
                visible: request.visible,
            });
            self.obsolete_region.store(
                if resident.is_some() { 0 } else { generation },
                Ordering::Release,
            );
            return resident.is_some();
        }
        state.whole_frame_expected = None;
        let active = RegionInFlight {
            request,
            generation,
            baseline,
            pending: false,
            presented_at: None,
            demand: state.viewport.canvas_demand(),
            whole: false,
            developed_share: None,
        };
        let visible = state.photo_id.as_deref() == Some(photo) && active.intersects_view(&state);
        self.obsolete_region
            .store(if visible { 0 } else { generation }, Ordering::Release);
        state.region_in_flight = Some(active);
        visible
    }

    /// Record a whole-canvas pass `generation` reaching the backend. The one a
    /// pan escalated to ([`ViewportFollowUp::WholeFrame`]) is kept through the
    /// pan edges after it, like a region in flight, while the density holds.
    pub(crate) fn begin_whole_frame(&self, generation: u64, photo: &str) {
        let mut state = self.lock();
        let Some(demand) = state.whole_frame_expected.take() else {
            return;
        };
        let Some(resident) = state
            .resident_fact
            .filter(|_| state.photo_id.as_deref() == Some(photo))
        else {
            return;
        };
        let canvas = FrameRegion::new(0, 0, resident.canvas.0, resident.canvas.1);
        let active = RegionInFlight {
            request: ViewportRegionRequest {
                canvas: resident.canvas,
                region: canvas,
                visible: canvas,
                viewport_revision: state.viewport_revision,
                requested_at: Instant::now(),
                lead: (0, 0),
                second: false,
            },
            generation,
            baseline: false,
            pending: false,
            presented_at: None,
            demand,
            whole: true,
            developed_share: None,
        };
        let visible = active.intersects_view(&state);
        self.obsolete_region
            .store(if visible { 0 } else { generation }, Ordering::Release);
        state.region_in_flight = Some(active);
    }

    /// The region render `generation` develops `share` of its start canvas
    /// without the tier's canvas checkpoints.
    pub(crate) fn note_uncached_region(&self, generation: u64, share: f64) {
        let mut state = self.lock();
        if let Some(active) = state
            .region_in_flight
            .as_mut()
            .filter(|active| active.generation == generation)
        {
            active.developed_share = Some(share);
        }
    }

    /// Whether the region render `generation` left the view.
    pub(crate) fn region_obsolete(&self, generation: u64) -> bool {
        self.obsolete_region.load(Ordering::Acquire) == generation
    }

    /// The region render `generation` develops the visible rectangle without
    /// its guard band; it is obsolete at once if that left the view.
    pub(crate) fn use_visible_region(&self, generation: u64) {
        let mut state = self.lock();
        let Some(mut active) = state
            .region_in_flight
            .take_if(|active| active.generation == generation)
        else {
            return;
        };
        active.request.region = active.request.visible;
        if !active.intersects_view(&state) {
            self.obsolete_region.store(generation, Ordering::Release);
        }
        state.region_in_flight = Some(active);
    }

    /// The newest viewport is already in the presenter. Resolve its demand
    /// after presentation, when the newly covered pixels are known.
    fn defer_viewport(&self, state: &mut OwnerState) -> bool {
        if let Some(active) = state.region_in_flight.as_mut()
            && !self.region_obsolete(active.generation)
        {
            active.pending = true;
            return true;
        }
        false
    }

    /// Close the region render `terminal` ended. Returns what a viewport edge
    /// deferred while it ran still asks, now that the newly covered pixels are
    /// known.
    pub(crate) fn finish_region(
        &self,
        terminal: &redlnx_engine::render_session::RenderTerminal,
    ) -> Option<ViewportFollowUp> {
        let mut state = self.lock();
        // A pass that brought no frame may be asked again.
        if terminal.outcome != redlnx_engine::render_session::RenderOutcome::Emitted {
            state
                .second_pass
                .take_if(|pass| pass.generation == terminal.generation);
        }
        let active = state
            .region_in_flight
            .take_if(|active| active.generation == terminal.generation)?;
        redlnx_common::trace_event!(
            "region_lifecycle",
            "generation={} revision={} requested={:?} kept={} outcome={:?} out_of_view={} time_to_present_us={:?} whole={} uncached_share={:?}",
            terminal.generation,
            active.request.viewport_revision,
            active.request.region,
            active.pending,
            terminal.outcome,
            self.region_obsolete(active.generation),
            active
                .presented_at
                .map(|at| at.duration_since(active.request.requested_at).as_micros()),
            active.whole,
            active.developed_share
        );
        let emitted = terminal.outcome == redlnx_engine::render_session::RenderOutcome::Emitted;
        let spent = match active.developed_share {
            Some(share) if emitted && !active.baseline => {
                let before = state
                    .pan_spent
                    .filter(|&(demand, _)| demand == active.demand)
                    .map_or(0.0, |(_, spent)| spent);
                state.pan_spent = Some((active.demand, before + share));
                before + share
            }
            _ => 0.0,
        };
        if !active.pending
            || terminal.outcome != redlnx_engine::render_session::RenderOutcome::Emitted
        {
            return None;
        }
        if baseline_region_ask(&state).is_some() {
            return Some(ViewportFollowUp::Region);
        }
        let demand = state.viewport.canvas_demand();
        let owed = state.viewport.compare.shows_edit()
            && state.resident_fact.is_some_and(|resident| {
                resident.long_side() < demand
                    && (region_ask(&state, resident, demand).is_some()
                        || state.demand_debt.pending.is_some())
            });
        if !owed {
            return None;
        }
        if !active.baseline
            && active.demand == demand
            && (active
                .developed_share
                .is_some_and(|share| share >= PAN_WHOLE_FRAME_SHARE)
                || spent >= 1.0)
        {
            state.whole_frame_expected = Some(demand);
            state.pan_spent = None;
            return Some(ViewportFollowUp::WholeFrame);
        }
        Some(ViewportFollowUp::Region)
    }

    pub(crate) fn reclaim_region_history(&self) {
        // Device recovery may invoke reclaimers while a presenter operation
        // owns the surface. A release worker must never wait on that operation.
        let Ok(mut state) = self.inner.try_lock() else {
            return;
        };
        if let Some(mut frame) = self.current.take() {
            frame.refinements.history.clear();
            state.refinement_facts = frame.refinements.facts();
            self.current.park(frame);
        }
        if let Some(mut frame) = self.baseline.take() {
            frame.refinements.history.clear();
            state.baseline_refinement_facts = frame.refinements.facts();
            self.baseline.park(frame);
        }
    }

    /// A 15×15 display-RGB ROI of the frame actually parked under the viewer.
    /// This is a bounded display pass, not a render-session request or a full
    /// surface readback; region refinement is used only where it is visible.
    pub(crate) fn wb_display_roi(
        &self,
        photo_id: &str,
        x: f64,
        y: f64,
    ) -> Result<NativeWbRoi, String> {
        let state = self.lock();
        if !route_is_current(&state)
            || state.viewport.compare != CompareView::Off
            || state.photo_id.as_deref() != Some(photo_id)
            || state.viewport.preview_geometry_active
            || state.viewport.preview_crop.is_some()
            || state.viewport.preview_rotation_degrees != 0.0
            || !x.is_finite()
            || !y.is_finite()
            || !(0.0..=1.0).contains(&x)
            || !(0.0..=1.0).contains(&y)
        {
            return Err("native white balance preview unavailable in this view".into());
        }
        let ctx = context::current().ok_or("native preview GPU unavailable")?;
        self.current
            .map(|current| {
                if current.base.key().photo_id != photo_id {
                    return Err("native preview belongs to another photo".into());
                }
                let base = current.base.image();
                // Sample the same layered frame the surface composites, also
                // where the patch straddles the refinement's edge.
                let refined = || {
                    visible_refinements(
                        &current.base,
                        &current.refinements,
                        &state.viewport,
                        refinement_fits_base,
                    )
                };
                let key = refined()
                    .next_back()
                    .map_or_else(|| current.base.key(), |frame| frame.key());
                let canvas = key.canvas;
                if canvas.0 < 15 || canvas.1 < 15 {
                    return Err("native preview too small for a 15×15 loupe".into());
                }
                let center = [
                    (x * f64::from(canvas.0 - 1)).round() as u32,
                    (y * f64::from(canvas.1 - 1)).round() as u32,
                ];
                if center[0] < 7
                    || center[1] < 7
                    || center[0] + 7 >= canvas.0
                    || center[1] + 7 >= canvas.1
                {
                    return Err("move inside the image for a complete preview patch".into());
                }
                let full = ImagePlacement {
                    x: 0,
                    y: 0,
                    width: canvas.0,
                    height: canvas.1,
                };
                // The photo's own colours: no proof and no clipping marks.
                let screen = ScreenTransform {
                    monitor: current.cm_enabled.then(crate::display_cm::resolve),
                    proof: None,
                };
                let overlays: Vec<_> = refined()
                    .map(|frame| {
                        let key = frame.key();
                        screen.layer(frame, region_placement(full, key.canvas, key.region), None)
                    })
                    .collect();
                let draw = SurfaceDraw {
                    source_quad: current.base.source_quad(),
                    placement: full,
                    clip: ClipRect {
                        x: 0,
                        y: 0,
                        width: canvas.0,
                        height: canvas.1,
                    },
                    surface_width: canvas.0,
                    surface_height: canvas.1,
                    rotation_degrees: 0.0,
                    dither: DitherMode::InterleavedGradient,
                    cm: screen.cm(&current.base),
                    backdrop: Some(state.viewport.viewer_background.color),
                    clipping: ClippingWarning::default(),
                    proof: None,
                    stripe: 1,
                };
                let rgba = display::render_roi_format_layered(
                    &ctx,
                    base,
                    &overlays,
                    wgpu::TextureFormat::Rgba8Unorm,
                    &draw,
                    (center[0] - 7, center[1] - 7),
                    (15, 15),
                )?;
                Ok(NativeWbRoi {
                    generation: key.generation.to_string(),
                    coherence_id: key.coherence_id.to_string(),
                    canvas: [canvas.0, canvas.1],
                    center,
                    rgba,
                })
            })
            .ok_or_else(|| "no native preview presented".to_string())?
    }

    pub(crate) fn wb_frame_matches(
        &self,
        photo_id: &str,
        x: f64,
        y: f64,
        generation: u64,
        coherence_id: u64,
    ) -> bool {
        let state = self.lock();
        if !route_is_current(&state)
            || state.viewport.compare != CompareView::Off
            || state.photo_id.as_deref() != Some(photo_id)
            || state.viewport.preview_geometry_active
            || state.viewport.preview_crop.is_some()
            || state.viewport.preview_rotation_degrees != 0.0
            || !x.is_finite()
            || !y.is_finite()
            || !(0.0..=1.0).contains(&x)
            || !(0.0..=1.0).contains(&y)
        {
            return false;
        }
        self.current
            .map(|current| {
                let selected = visible_refinements(
                    &current.base,
                    &current.refinements,
                    &state.viewport,
                    refinement_fits_base,
                )
                .next_back()
                .map_or_else(|| current.base.key(), |frame| frame.key());
                selected.photo_id == photo_id
                    && selected.generation == generation
                    && selected.coherence_id == coherence_id
            })
            .unwrap_or(false)
    }

    pub fn request_current_scope(
        &self,
        tap: &redlnx_render::presenter::scopes::ScopeTap,
        demand: redlnx_render::scope_readout::ScopeDemand,
    ) {
        let Some(_ctx) = context::current() else {
            return;
        };
        self.current.map(|current| {
            tap.request(current.base.scope_tap(), demand);
        });
    }

    /// Proof the presented photo from here on, or stop, and repaint it.
    pub(crate) fn set_soft_proof(&self, proof: Option<SoftProof>) {
        self.lock().proof = proof.map(Arc::new);
        self.repaint_current();
    }

    /// The share of the photo on screen that the proof's gamut warning marks;
    /// `None` with the warning off or no photo parked. Blocks on the readback.
    pub(crate) fn out_of_gamut(&self) -> Result<Option<f32>, String> {
        let Some(proof) = self.lock().proof.clone() else {
            return Ok(None);
        };
        let Some(base) = self.current.map(|current| Arc::clone(&current.base)) else {
            return Ok(None);
        };
        let ctx = context::current().ok_or("native preview GPU unavailable")?;
        let image = base
            .download_fitted(&ctx, &[GAMUT_SAMPLE])?
            .pop()
            .ok_or("nothing read back")?;
        Ok(proof.out_of_gamut(&image.pixels, base.display_profile()))
    }

    /// Re-present the resident frame: its proof changed, or GTK/WebKit has
    /// painted the Wayland host (presentation is event-driven, so host damage
    /// schedules a present).
    pub(crate) fn repaint_current(&self) -> bool {
        let (mut state, ready) = self.ensure_surface(self.lock(), route_is_current);
        if !route_is_current(&state) || !ready {
            return false;
        }
        let Some(ctx) = context::current() else {
            return false;
        };
        self.draw_visible(&ctx, &mut state) == Some(SurfaceDrawOutcome::Presented)
    }

    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) fn begin_overlay_animation(&self) -> u64 {
        self.overlay_animation_active.store(true, Ordering::Release);
        self.overlay_animation_generation
            .fetch_add(1, Ordering::Relaxed)
            + 1
    }

    pub(crate) fn end_overlay_animation(&self) {
        self.overlay_animation_active
            .store(false, Ordering::Release);
        self.overlay_animation_generation
            .fetch_add(1, Ordering::Relaxed);
    }

    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) fn finish_overlay_animation(&self) -> bool {
        self.end_overlay_animation();
        let mut state = self.lock();
        if !route_is_current(&state) {
            return false;
        }
        let Some(resident) = state.resident_fact else {
            return false;
        };
        observe_viewport_demand(&mut state, resident, "overlay-settle").should_republish()
    }

    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) fn overlay_animation_is_current(&self, generation: u64) -> bool {
        self.overlay_animation_active.load(Ordering::Acquire)
            && self.overlay_animation_generation.load(Ordering::Relaxed) == generation
    }

    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) fn viewport_telemetry(&self) -> ViewportTelemetry {
        let viewport = self.lock().viewport;
        ViewportTelemetry {
            css_x: viewport.css_x,
            css_y: viewport.css_y,
            css_width: viewport.css_w,
            css_height: viewport.css_h,
            dpr: viewport.dpr,
            surface_width: viewport.surface_w,
            surface_height: viewport.surface_h,
        }
    }

    fn claim_viewport(&self) -> u64 {
        self.next_viewport_revision.fetch_add(1, Ordering::Relaxed) + 1
    }

    fn set_viewport(
        &self,
        revision: u64,
        command: NativeViewportCommand,
    ) -> Result<ViewportDecision, String> {
        let entered = Instant::now();
        let viewer_background = command.viewer_backdrop.validate()?;
        let preview_crop = command
            .preview_crop
            .map(NativePreviewCrop::validate)
            .transpose()?;
        let applied_crop = command
            .applied_crop
            .map(NativePreviewCrop::validate)
            .transpose()?;
        if command.fit != "contain"
            || command.viewer_rect.is_some_and(|rect| !rect.is_valid())
            || !command.css_x.is_finite()
            || !command.css_y.is_finite()
            || !command.css_width.is_finite()
            || !command.css_height.is_finite()
            || !command.dpr.is_finite()
            || !command.zoom.is_finite()
            || !command.pan_x.is_finite()
            || !command.pan_y.is_finite()
            || !command.preview_rotation_degrees.is_finite()
            || !command.split_position.is_finite()
            || command.css_width <= 0.0
            || command.css_height <= 0.0
            || command.dpr <= 0.0
            || command.zoom <= 0.0
            || command.frame_width == 0
            || command.frame_height == 0
            || command.surface_width == 0
            || command.surface_height == 0
        {
            return Err("invalid native preview viewport".to_string());
        }
        let at = command.split_position.clamp(0.0, 1.0);
        let compare = match command.mode {
            ViewMode::Ordinary => CompareView::Off,
            ViewMode::Baseline => CompareView::Before,
            ViewMode::Split => CompareView::Split {
                at,
                vertical: false,
            },
            ViewMode::SplitTb => CompareView::Split { at, vertical: true },
            ViewMode::Side | ViewMode::Reference => CompareView::Side {
                pane: command
                    .compare_rect
                    .filter(|rect| rect.is_valid())
                    .ok_or("side-by-side view without a valid pane")?,
                reference: command.mode == ViewMode::Reference,
            },
        };
        let mut state = self.lock();
        if revision < state.viewport_revision {
            return Ok(ViewportDecision::IgnoredStale);
        }
        state.viewport_revision = revision;
        state.viewport_changed_at = Some(Instant::now());
        let previous = state.viewport;
        let before = state.route_facts;
        let was_ordinary = route_is_current(&state);
        state.route_facts = RouteFacts {
            active: command.active,
        };
        state.viewport = NativeViewport {
            css_x: command.css_x,
            css_y: command.css_y,
            css_w: command.css_width,
            css_h: command.css_height,
            dpr: command.dpr,
            zoom: command.zoom,
            pan_x: command.pan_x,
            pan_y: command.pan_y,
            frame_w: command.frame_width,
            frame_h: command.frame_height,
            surface_w: command.surface_width.max(1),
            surface_h: command.surface_height.max(1),
            preview_rotation_degrees: command.preview_rotation_degrees as f32,
            preview_crop,
            applied_crop,
            preview_geometry_active: command.preview_geometry_active,
            viewer_background,
            viewer_rect: command.viewer_rect,
            compare,
            clipping: ClippingWarning {
                highlights: command.clipping.highlights,
                shadows: command.clipping.shadows,
            },
        };
        state.pan_lead = pan_lead(&previous, &state.viewport);
        let resized = (previous.surface_w, previous.surface_h)
            != (state.viewport.surface_w, state.viewport.surface_h);
        let rearmed = resized && rearm_after_configure_failures(&mut state);
        let ordinary = route_is_current(&state);
        if let Some(active) = &state.region_in_flight
            && !active.intersects_view(&state)
        {
            self.obsolete_region
                .store(active.generation, Ordering::Release);
        }
        let route_changed = before != state.route_facts || rearmed;
        if route_changed {
            reset_demand_debt(&mut state, "route-transition");
        }
        if !ordinary {
            if was_ordinary {
                clear_current(&mut state, &self.current, "route-transition");
                self.clear_baseline(&mut state);
            }
        } else {
            let surface_was_missing = state.surface.is_none();
            let (relocked, ready) = self.ensure_surface(state, route_is_current);
            state = relocked;
            // A newer viewport ran while the window handle was resolved; it
            // saw this route as its `before`, so the transition stays ours.
            if state.viewport_revision != revision {
                return Ok(if route_changed {
                    ViewportDecision::RouteTransition
                } else {
                    ViewportDecision::IgnoredStale
                });
            }
            if ready && surface_was_missing {
                clear_presenter_surface(&mut state);
            }
            // The transparent WebKit popup can damage the native surface on DOM
            // changes that leave the geometry alone (a sidebar widget opening).
            // The UI publishes a viewport on those, so an identical viewport is
            // still a repaint request.
            if ready && let Some(ctx) = context::current() {
                let started = std::time::Instant::now();
                let _ = self.draw_visible(&ctx, &mut state);
                // `wait_ms`: from the viewport's arrival to the draw, the
                // presenter lock and the surface included.
                redlnx_common::trace_event!(
                    "viewport_redraw",
                    "revision={} zoom={:.3} pan={:.1},{:.1} wait_ms={:.2} draw_ms={:.2}",
                    revision,
                    state.viewport.zoom,
                    state.viewport.pan_x,
                    state.viewport.pan_y,
                    started.duration_since(entered).as_secs_f64() * 1e3,
                    started.elapsed().as_secs_f64() * 1e3
                );
            }
        }
        if route_changed {
            return Ok(ViewportDecision::RouteTransition);
        }
        let baseline_asks = ordinary && self.baseline_region_edge(&mut state);
        let edit = self.edit_viewport_decision(&mut state, ordinary);
        let decision = if baseline_asks {
            ViewportDecision::DemandEscalationIssued
        } else {
            edit
        };
        Ok(
            if decision == ViewportDecision::DemandEscalationIssued
                && self.defer_viewport(&mut state)
            {
                ViewportDecision::DemandAlreadyPending
            } else {
                decision
            },
        )
    }

    /// Whether this viewport poses a new regional question for the baseline.
    fn baseline_region_edge(&self, state: &mut OwnerState) -> bool {
        if self.overlay_animation_active.load(Ordering::Acquire) {
            return false;
        }
        let Some(ask) = baseline_region_ask(state) else {
            state.last_baseline_ask = None;
            return false;
        };
        let same = state
            .last_baseline_ask
            .is_some_and(|last| last.same_region(ask));
        state.last_baseline_ask = Some(ask);
        !same
    }

    fn edit_viewport_decision(&self, state: &mut OwnerState, ordinary: bool) -> ViewportDecision {
        let edit_visible = state.viewport.compare.shows_edit();
        let Some(resident) = state.resident_fact.filter(|_| ordinary && edit_visible) else {
            return ViewportDecision::RedrawOnly;
        };
        if self.overlay_animation_active.load(Ordering::Acquire) {
            return ViewportDecision::RedrawOnly;
        }
        let demand = state.viewport.canvas_demand();
        // What the viewer actually sees: the base, or a same-revision region
        // refinement that covers the visible rectangle at the demanded density.
        let effective = effective_coverage(state, resident, demand);
        if !effective.is_full_canvas() && effective.tier == PreviewTier::Full {
            state.last_region_ask = None;
            state.demand_debt.clear();
            return ViewportDecision::RedrawOnly;
        }
        if effective.long_side() >= demand {
            state.last_region_ask = None;
            return observe_viewport_demand(state, effective, "viewport-edge");
        }
        if let Some(ask) = region_ask(state, resident, demand) {
            let same = state
                .last_region_ask
                .is_some_and(|last| last.same_region(ask));
            state.last_region_ask = Some(ask);
            if same {
                log_region_transition(state, ask, resident, "region-pending");
                return ViewportDecision::DemandAlreadyPending;
            }
            state.demand_debt.clear();
            log_region_transition(state, ask, resident, "region-edge");
            return ViewportDecision::DemandEscalationIssued;
        }
        observe_viewport_demand(state, resident, "viewport-edge")
    }

    fn lock(&self) -> MutexGuard<'_, OwnerState> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    fn ensure_surface<'a>(
        &'a self,
        state: MutexGuard<'a, OwnerState>,
        _wants: impl Fn(&OwnerState) -> bool,
    ) -> (MutexGuard<'a, OwnerState>, bool) {
        let ready = state.surface.is_some();
        (state, ready)
    }

    /// AppKit hands out the view's layer on the main thread only, so the
    /// surface is born there, with the lock released for the same reason as
    /// on the other platforms, and adopted once the lock is retaken.
    #[cfg(target_os = "macos")]
    fn ensure_surface<'a>(
        &'a self,
        state: MutexGuard<'a, OwnerState>,
        wants: impl Fn(&OwnerState) -> bool,
    ) -> (MutexGuard<'a, OwnerState>, bool) {
        let creatable = |state: &OwnerState| {
            state.surface.is_none()
                && wants(state)
                && platform_route(state.native_host).is_ok()
                && state.window.is_some()
        };
        let window = match state.window.clone() {
            Some(window) if creatable(&state) => window,
            _ => {
                let ready = state.surface.is_some();
                return (state, ready);
            }
        };
        drop(state);
        let surface = macos_surface(window);
        let mut state = self.lock();
        if !creatable(&state) {
            let ready = state.surface.is_some();
            return (state, ready);
        }
        let ready = match (surface, context::current()) {
            (Ok(surface), Some(ctx)) => adopt_surface(&mut state, &ctx, surface),
            (Ok(_), None) => {
                state.downgrade = Some(RoutingReason::PresenterUnavailable);
                false
            }
            (Err(error), _) => {
                tracing::warn!("native presenter surface unavailable: {error}");
                state.downgrade = Some(RoutingReason::PresenterUnavailable);
                false
            }
        };
        (state, ready)
    }

    /// Create the missing surface when `wants` holds; returns the guard and
    /// whether a surface exists. Off the main thread tauri-runtime-wry answers
    /// `window_handle` from the event loop (`window_getter!`), and that loop
    /// takes this lock (close, detach), so the handle is resolved with the lock
    /// released and every condition is checked again once it is retaken.
    #[cfg(target_os = "windows")]
    fn ensure_surface<'a>(
        &'a self,
        state: MutexGuard<'a, OwnerState>,
        wants: impl Fn(&OwnerState) -> bool,
    ) -> (MutexGuard<'a, OwnerState>, bool) {
        let creatable = |state: &OwnerState| {
            state.surface.is_none()
                && wants(state)
                && platform_route(state.native_host).is_ok()
                && state.window.is_some()
        };
        let window = match state.window.clone() {
            Some(window) if creatable(&state) => window,
            _ => {
                let ready = state.surface.is_some();
                return (state, ready);
            }
        };
        drop(state);
        let target = unsafe { SurfaceTargetUnsafe::from_display_and_window(&window, &window) };
        let mut state = self.lock();
        if !creatable(&state) {
            let ready = state.surface.is_some();
            return (state, ready);
        }
        let ready = create_surface(&mut state, target);
        (state, ready)
    }

    /// Create the missing surface when `wants` holds; returns the guard and
    /// whether a surface exists. The host gives the Wayland surface to present
    /// on, so no handle is asked of the event loop and the lock is kept.
    #[cfg(target_os = "linux")]
    fn ensure_surface<'a>(
        &'a self,
        mut state: MutexGuard<'a, OwnerState>,
        wants: impl Fn(&OwnerState) -> bool,
    ) -> (MutexGuard<'a, OwnerState>, bool) {
        if state.surface.is_some() || !wants(&state) || platform_route(state.native_host).is_err() {
            let ready = state.surface.is_some();
            return (state, ready);
        }
        let (Some(window), Some(photo_surface)) = (&state.window, &state.photo_surface) else {
            return (state, false);
        };
        let target = unsafe { SurfaceTargetUnsafe::from_display_and_window(window, photo_surface) };
        let ready = create_surface(&mut state, target);
        (state, ready)
    }
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn create_surface(
    state: &mut OwnerState,
    target: Result<SurfaceTargetUnsafe, wgpu::rwh::HandleError>,
) -> bool {
    let Some(ctx) = context::current() else {
        if context::is_initialized() && !context::external_compute_paused() {
            state.downgrade = Some(RoutingReason::PresenterUnavailable);
        }
        return false;
    };
    let target = match target {
        Ok(target) => target,
        Err(error) => {
            tracing::warn!("native presenter window handle unavailable: {error:?}");
            state.downgrade = Some(RoutingReason::PresenterUnavailable);
            return false;
        }
    };
    // SAFETY: OwnerState drops `surface` before its owned `window` clone.
    let surface = match unsafe { ctx.instance.create_surface_unsafe(target) } {
        Ok(surface) => surface,
        Err(error) => {
            tracing::warn!("native presenter surface unavailable: {error:?}");
            state.downgrade = Some(RoutingReason::PresenterUnavailable);
            return false;
        }
    };
    adopt_surface(state, &ctx, surface)
}

/// Checks and configures a freshly created surface; shared by every platform
/// that creates one.
#[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
fn adopt_surface(
    state: &mut OwnerState,
    ctx: &context::GpuContext,
    surface: wgpu::Surface<'static>,
) -> bool {
    if !ctx.adapter.is_surface_supported(&surface) {
        tracing::warn!(
            "native presenter adapter incompatible adapter={} backend={}",
            ctx.adapter_name,
            ctx.backend
        );
        state.downgrade = Some(RoutingReason::SurfaceUnsupported);
        return false;
    }
    let caps = surface.get_capabilities(&ctx.adapter);
    let Some(config) = display::choose_surface_config(&caps) else {
        tracing::warn!("native presenter capability refused: {caps:?}");
        state.downgrade = Some(RoutingReason::SurfaceUnsupported);
        return false;
    };
    if !surface_alpha_allowed(state.native_host, config.alpha_mode) {
        tracing::warn!("native presenter requires Opaque alpha on Windows: {caps:?}");
        state.downgrade = Some(RoutingReason::SurfaceUnsupported);
        return false;
    }
    if let Err(error) = display::ensure_pipeline(ctx, config.format) {
        tracing::warn!("native presenter unavailable: {error}");
        state.downgrade = Some(RoutingReason::PresenterUnavailable);
        return false;
    }
    tracing::info!(
        target: "redlnx_app::presenter",
        "native presenter ready adapter={} backend={} format={:?} present={:?} alpha={:?}",
        ctx.adapter_name,
        ctx.backend,
        config.format,
        config.present_mode,
        config.alpha_mode
    );
    state.surface = Some(SurfaceState {
        surface,
        config,
        configured_size: None,
        configure_failures: 0,
    });
    true
}

/// Lifts the downgrade left by repeated configure failures so native is tried
/// again; true when it did.
fn rearm_after_configure_failures(state: &mut OwnerState) -> bool {
    let Some(surface) = state.surface.as_mut() else {
        return false;
    };
    if surface.configure_failures < CONFIGURE_FAILURE_LIMIT {
        return false;
    }
    surface.configure_failures = 0;
    if state.downgrade == Some(RoutingReason::NativeFailedRetryCompressed) {
        state.downgrade = None;
    }
    true
}

fn demand_class(viewport: &NativeViewport, demand: u32) -> DemandClass {
    let native_long = viewport.frame_w.max(viewport.frame_h);
    let target =
        crate::tauri_commands::render_session::viewport_refine_max_dim(native_long, demand);
    if target > native_long.min(crate::tauri_commands::render_session::IDLE_MAX_DIM) {
        DemandClass::Refine(target)
    } else {
        DemandClass::Progressive
    }
}

fn key_is_current(state: &OwnerState, candidate: &PreviewFrameKey) -> bool {
    if state.photo_id.as_deref() != Some(candidate.photo_id.as_str()) {
        return false;
    }
    match &state.last_key {
        None => true,
        Some(current) if candidate.generation > current.generation => true,
        Some(current) if candidate.generation == current.generation => {
            tier_rank(candidate.tier) >= tier_rank(current.tier)
        }
        Some(_) => false,
    }
}

fn route_is_current(state: &OwnerState) -> bool {
    state.downgrade.is_none()
        && platform_route(state.native_host).is_ok()
        && develop_frame_payload::route(true, true, &state.route_facts).is_ok()
}

fn platform_route(host: NativeHostState) -> Result<(), RoutingReason> {
    match host {
        NativeHostState::WindowsReady
        | NativeHostState::MacOsReady
        | NativeHostState::ReadyWayland => Ok(()),
        NativeHostState::Pending => Err(RoutingReason::PresenterPending),
        NativeHostState::UnsupportedBackend => Err(RoutingReason::UnsupportedBackend),
        NativeHostState::Failed => Err(RoutingReason::PresenterUnavailable),
        NativeHostState::UnsupportedPlatform => Err(RoutingReason::UnsupportedPlatform),
    }
}

#[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
fn surface_alpha_allowed(host: NativeHostState, alpha: wgpu::CompositeAlphaMode) -> bool {
    host != NativeHostState::WindowsReady || alpha == wgpu::CompositeAlphaMode::Opaque
}

/// Create the window's surface on the AppKit main thread.
#[cfg(target_os = "macos")]
fn macos_surface(window: WebviewWindow) -> Result<wgpu::Surface<'static>, String> {
    use wgpu::rwh::{HasWindowHandle, RawWindowHandle};
    let (sender, receiver) = std::sync::mpsc::channel();
    let build = {
        let window = window.clone();
        move || {
            let built = (|| {
                let ctx =
                    context::current().ok_or_else(|| "GPU context unavailable".to_string())?;
                let ns_view = match window
                    .window_handle()
                    .map_err(|e| format!("{e:?}"))?
                    .as_raw()
                {
                    RawWindowHandle::AppKit(handle) => handle.ns_view,
                    other => return Err(format!("unexpected window handle {other:?}")),
                };
                // SAFETY: OwnerState drops `surface` before its owned `window` clone.
                let target =
                    unsafe { SurfaceTargetUnsafe::from_display_and_window(&window, &window) }
                        .map_err(|e| format!("{e:?}"))?;
                let surface = unsafe { ctx.instance.create_surface_unsafe(target) }
                    .map_err(|e| format!("{e:?}"))?;
                sink_metal_layers(ns_view);
                Ok(surface)
            })();
            let _ = sender.send(built);
        }
    };
    if objc2::MainThreadMarker::new().is_some() {
        build();
    } else {
        window
            .run_on_main_thread(build)
            .map_err(|e| e.to_string())?;
    }
    receiver.recv().map_err(|e| e.to_string())?
}

/// The Metal layer is added on top of the view's sublayers, above the WebView
/// that draws the UI over the photo; push it beneath them.
#[cfg(target_os = "macos")]
fn sink_metal_layers(ns_view: std::ptr::NonNull<std::ffi::c_void>) {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject};
    let Some(metal) = AnyClass::get(c"CAMetalLayer") else {
        return;
    };
    // SAFETY: `ns_view` is the window's live NSView and this runs on the main
    // thread; every message is NSView, CALayer or NSArray API with its
    // documented signature.
    unsafe {
        let view: &AnyObject = ns_view.cast::<AnyObject>().as_ref();
        let root: *mut AnyObject = msg_send![view, layer];
        let Some(root) = root.as_ref() else {
            return;
        };
        let sublayers: *mut AnyObject = msg_send![root, sublayers];
        let Some(sublayers) = sublayers.as_ref() else {
            return;
        };
        let count: usize = msg_send![sublayers, count];
        for index in 0..count {
            let layer: *mut AnyObject = msg_send![sublayers, objectAtIndex: index];
            let Some(layer) = layer.as_ref() else {
                continue;
            };
            let is_metal: bool = msg_send![layer, isKindOfClass: metal];
            if is_metal {
                let _: () = msg_send![layer, setZPosition: -1.0f64];
            }
        }
    }
}

pub const fn should_downgrade_session(reason: PresentReason) -> bool {
    match reason {
        PresentReason::KeyStale
        | PresentReason::RouteChanged
        | PresentReason::SurfaceTransient
        | PresentReason::SurfaceConfigure => false,
        PresentReason::NoGpuContext
        | PresentReason::SurfaceUnavailable
        | PresentReason::SurfaceLostTwice
        | PresentReason::SurfaceValidation
        | PresentReason::PipelineUnavailable
        | PresentReason::DeviceLost
        | PresentReason::OutOfMemory
        | PresentReason::FormatUnsupported
        | PresentReason::CostRefused
        | PresentReason::NativeDisabledThisSession => true,
    }
}

/// A region refinement with no coherent base to sit on is withheld, not drawn:
/// the report accounts for the transport and names the reason.
fn withheld_region_report(
    ctx: &redlnx_render::gpu::context::GpuContext,
    source: FrameSource,
    candidate: TierFact,
) -> PresentReport {
    redlnx_common::trace_event!(
        "present_withheld",
        "present-region withheld=no-base canvas={}x{} region={}x{}+{}+{}",
        candidate.canvas.0,
        candidate.canvas.1,
        candidate.region.width,
        candidate.region.height,
        candidate.region.x0,
        candidate.region.y0
    );
    PresentReport {
        disposition: PresentDisposition::WithheldNoBase,
        submit_us: 0,
        upload: None,
        requested_tier: candidate.tier,
        presented_tier: candidate.tier,
        counters: TransportCounters {
            present_upload: 0,
            ..transport_counters(source, false)
        },
        source,
        adapter: ctx.adapter_name.clone(),
        backend: ctx.backend.clone(),
    }
}

fn apply_present_refusal<T: Send + 'static>(
    state: &mut OwnerState,
    current: &ResidentSlot<T>,
    reason: PresentReason,
) {
    if !should_downgrade_session(reason) {
        return;
    }
    state.downgrade = Some(RoutingReason::NativeFailedRetryCompressed);
    reset_demand_debt(state, "present-refused");
    state.resident_fact = None;
    current.clear();
}

fn tier_rank(tier: PreviewTier) -> u8 {
    match tier {
        PreviewTier::Thumbnail => 0,
        PreviewTier::Progressive2048 => 1,
        PreviewTier::Full => 2,
    }
}

/// Whether two full canvases are the same photograph at two densities. A
/// region is cut from the refine tier's canvas while the base it refines is
/// usually a lower tier of the same edit; the tier downscale rounds the short
/// side, so the aspects agree within that rounding and never beyond it.
fn same_photograph(a: (u32, u32), b: (u32, u32)) -> bool {
    let (aw, ah) = (u64::from(a.0), u64::from(a.1));
    let (bw, bh) = (u64::from(b.0), u64::from(b.1));
    aw > 0
        && ah > 0
        && bw > 0
        && bh > 0
        && (aw * bh).abs_diff(bw * ah) <= aw.max(ah).max(bw).max(bh)
}

/// Whether the region refinement `key` may be composed over `base`: the same
/// photo and revision, a full-canvas base, and the same photograph whatever
/// density each of the two was developed at.
fn refinement_fits_base(base: &PreviewFrameKey, key: &PreviewFrameKey) -> bool {
    base.photo_id == key.photo_id
        && base.coherence_id == key.coherence_id
        && base.is_full_canvas()
        && same_photograph(base.canvas, key.canvas)
}

/// Place `region` of `canvas` inside the full-canvas placement. The same
/// geometric solution as the base draw: the region is a piece of the canvas,
/// never a new photograph, so its fractions scale with the canvas placement.
fn region_placement(
    full: ImagePlacement,
    canvas: (u32, u32),
    region: FrameRegion,
) -> ImagePlacement {
    if canvas.0 == 0 || canvas.1 == 0 {
        return full;
    }
    let x0 = full.x as f64 + full.width as f64 * region.x0 as f64 / canvas.0 as f64;
    let y0 = full.y as f64 + full.height as f64 * region.y0 as f64 / canvas.1 as f64;
    let x1 =
        full.x as f64 + full.width as f64 * (region.x0 + region.width) as f64 / canvas.0 as f64;
    let y1 =
        full.y as f64 + full.height as f64 * (region.y0 + region.height) as f64 / canvas.1 as f64;
    ImagePlacement {
        x: x0.round() as i32,
        y: y0.round() as i32,
        width: (x1.round() - x0.round()).max(1.0) as u32,
        height: (y1.round() - y0.round()).max(1.0) as u32,
    }
}

/// Whether a region refinement has anything to add over `base` in this view.
/// A view the base already covers is drawn from the base alone: the denser
/// region minified onto it would stand out as a patch of another density's
/// sharpening and noise reduction. The refinement stays resident for the zoom
/// back in.
/// Whether `base` is drawn larger than its own pixels, so a refinement adds
/// detail. Judged on the base's own extent: a cropped canvas has another
/// aspect than the photo frame.
fn refinement_visible(viewport: &NativeViewport, base: (u32, u32)) -> bool {
    viewport.demand_for(base.0, base.1) > base.0.max(base.1)
}

/// The refinements the surface composes over `base`, densest and newest
/// last. The loupe and its key validation read the same selection, so they
/// agree with the surface at a region boundary.
fn visible_refinements<'a>(
    base: &'a PresentedGpuFrame,
    refinements: &'a RegionLayers,
    viewport: &NativeViewport,
    fits: fn(&PreviewFrameKey, &PreviewFrameKey) -> bool,
) -> impl DoubleEndedIterator<Item = &'a PresentedGpuFrame> {
    let mut visible = [None; REGION_HISTORY + 1];
    if refinement_visible(viewport, base.key().canvas) {
        for (slot, frame) in visible.iter_mut().zip(refinements.frames().filter(|frame| {
            let key = frame.key();
            fits(base.key(), key)
                && viewport
                    .canvas_intersection(key.canvas)
                    .is_some_and(|view| regions_intersect(view, key.region))
        })) {
            *slot = Some(frame);
        }
        visible.sort_by_key(|entry| {
            entry.map(|frame| {
                let key = frame.key();
                (key.canvas.0.max(key.canvas.1), key.generation)
            })
        });
    }
    visible.into_iter().flatten()
}

/// The side the visible rectangle moved to on the canvas, per axis (-1, 0,
/// +1): where a region's guard band leads. A zoom, a resize or another photo
/// leads nowhere.
fn pan_lead(previous: &NativeViewport, next: &NativeViewport) -> (i8, i8) {
    let canvas = (next.frame_w, next.frame_h);
    if previous.zoom != next.zoom
        || (previous.frame_w, previous.frame_h) != canvas
        || (previous.surface_w, previous.surface_h) != (next.surface_w, next.surface_h)
    {
        return (0, 0);
    }
    let (Some(a), Some(b)) = (
        previous.canvas_intersection(canvas),
        next.canvas_intersection(canvas),
    ) else {
        return (0, 0);
    };
    // Twice the centre, to stay in integers.
    let lead = |a0: u32, a_len: u32, b0: u32, b_len: u32| {
        (2 * u64::from(b0) + u64::from(b_len)).cmp(&(2 * u64::from(a0) + u64::from(a_len))) as i8
    };
    (
        lead(a.x0, a.width, b.x0, b.width),
        lead(a.y0, a.height, b.y0, b.height),
    )
}

fn regions_intersect(a: FrameRegion, b: FrameRegion) -> bool {
    a.x0 < b.x0 + b.width
        && b.x0 < a.x0 + a.width
        && a.y0 < b.y0 + b.height
        && b.y0 < a.y0 + a.height
}

/// What takes a frame to the screen, by the primaries it is closed on: the
/// soft proof, then the monitor's matrix.
#[derive(Clone, Copy)]
struct ScreenTransform<'a> {
    monitor: Option<crate::display_cm::DisplayCmResolution>,
    proof: Option<&'a SoftProof>,
}

impl<'a> ScreenTransform<'a> {
    fn cm(self, frame: &PresentedGpuFrame) -> Option<[[f32; 3]; 3]> {
        crate::display_cm::frame_matrix(self.monitor, frame.display_profile())
    }

    fn proof(self, frame: &PresentedGpuFrame) -> Option<&'a ProofTable> {
        self.proof?.table(frame.display_profile())
    }

    fn layer(
        self,
        frame: &'a PresentedGpuFrame,
        placement: ImagePlacement,
        clip: Option<ClipRect>,
    ) -> OverlayDraw<'a> {
        OverlayDraw {
            frame: frame.image(),
            placement,
            clip,
            cm: self.cm(frame),
            proof: self.proof(frame),
        }
    }
}

/// One frame and its visible refinements as overlays laid out in `viewport`,
/// confined to `clip` when given.
fn frame_layers<'a>(
    viewport: &NativeViewport,
    base: &'a PresentedGpuFrame,
    refinements: &'a RegionLayers,
    fits: fn(&PreviewFrameKey, &PreviewFrameKey) -> bool,
    clip: Option<ClipRect>,
    with_base: bool,
    screen: ScreenTransform<'a>,
) -> Vec<OverlayDraw<'a>> {
    let placement = viewport.draw_placement(base.image().width, base.image().height);
    // A refinement is drawn over its base in the same pass, placed in the
    // base's on-screen canvas rectangle whatever its density. The live viewer
    // rotation turns the whole canvas about its centre, which a region sub-quad
    // would not follow, so the refinement waits for the settled geometry.
    let refined = visible_refinements(base, refinements, viewport, fits).map(|frame| {
        let key = frame.key();
        screen.layer(
            frame,
            region_placement(placement, key.canvas, key.region),
            clip,
        )
    });
    let whole = with_base.then(|| screen.layer(base, placement, clip));
    whole.into_iter().chain(refined).collect()
}

fn baseline_layers<'a>(
    view: &NativeViewport,
    baseline: &'a BaselineFrame,
    clip: Option<ClipRect>,
    screen: ScreenTransform<'a>,
) -> Vec<OverlayDraw<'a>> {
    frame_layers(
        view,
        &baseline.base,
        &baseline.refinements,
        baseline_refinement_fits,
        clip,
        true,
        screen,
    )
}

fn draw_current(
    ctx: &redlnx_render::gpu::context::GpuContext,
    state: &mut OwnerState,
    current: &CurrentFrame,
    baseline: Option<&BaselineFrame>,
    reference: Option<&PresentedGpuFrame>,
) -> SurfaceDrawOutcome {
    let Some(surface) = state.surface.as_mut() else {
        return SurfaceDrawOutcome::Refused(PresentReason::SurfaceUnavailable);
    };
    let viewport = &state.viewport;
    let screen = ScreenTransform {
        // Resolved per draw: the monitor can change under a parked frame.
        monitor: current.cm_enabled.then(crate::display_cm::resolve),
        proof: state.proof.as_deref(),
    };
    // Until the baseline arrives a view that overlays it keeps showing the
    // edit; side by side the baseline pane stays empty instead.
    let compare = match (viewport.compare, baseline) {
        (CompareView::Before | CompareView::Split { .. }, None) => CompareView::Off,
        (compare, _) => compare,
    };
    let edit_layers = |clip, with_base| {
        frame_layers(
            viewport,
            &current.base,
            &current.refinements,
            refinement_fits_base,
            clip,
            with_base,
            screen,
        )
    };
    let mut overlays = Vec::new();
    let (base, placement, source_quad) = match (compare, baseline) {
        (CompareView::Before, Some(baseline)) => {
            overlays.extend(
                baseline_layers(viewport, baseline, None, screen)
                    .into_iter()
                    .skip(1),
            );
            (
                &baseline.base,
                viewport.draw_placement(baseline.base.image().width, baseline.base.image().height),
                None,
            )
        }
        (CompareView::Split { at, vertical }, Some(baseline)) => {
            overlays.extend(edit_layers(None, false));
            overlays.extend(baseline_layers(
                viewport,
                baseline,
                Some(viewport.split_clip(at, vertical)),
                screen,
            ));
            (
                &*current.base,
                viewport.draw_placement(current.base.image().width, current.base.image().height),
                current.base.source_quad(),
            )
        }
        (
            CompareView::Side {
                pane,
                reference: shows_reference,
            },
            _,
        ) => {
            // The base pass only lays the backdrop over the whole viewer; each
            // pane then draws its own photograph inside its own scissor.
            let other = viewport.in_pane(pane);
            let other_clip = Some(other.pane_clip());
            if shows_reference {
                if let Some(reference) = reference {
                    let fitted = NativeViewport {
                        zoom: 1.0,
                        pan_x: 0.0,
                        pan_y: 0.0,
                        preview_crop: None,
                        ..other
                    };
                    overlays.push(screen.layer(
                        reference,
                        fitted.draw_placement(reference.image().width, reference.image().height),
                        other_clip,
                    ));
                }
            } else if let Some(baseline) = baseline {
                overlays.extend(baseline_layers(&other, baseline, other_clip, screen));
            }
            overlays.extend(edit_layers(Some(viewport.pane_clip()), true));
            (&*current.base, ImagePlacement::NONE, None)
        }
        _ => {
            overlays.extend(edit_layers(None, false));
            (
                &*current.base,
                viewport.draw_placement(current.base.image().width, current.base.image().height),
                current.base.source_quad(),
            )
        }
    };
    let (buffer_width, buffer_height) = viewport.buffer_size();
    let draw = SurfaceDraw {
        source_quad,
        placement,
        clip: viewport.clip(),
        surface_width: buffer_width,
        surface_height: buffer_height,
        rotation_degrees: viewport.preview_rotation_degrees,
        dither: DitherMode::InterleavedGradient,
        cm: screen.cm(base),
        backdrop: Some(viewport.viewer_background.color),
        clipping: viewport.clipping,
        proof: screen.proof(base),
        stripe: (MARK_STRIPE * viewport.dpr).round() as u32,
    };
    let size = (draw.surface_width, draw.surface_height);
    let configure_first = surface.configure_first(size);
    #[cfg(target_os = "linux")]
    if let Some(photo_surface) = state.photo_surface.as_mut() {
        photo_surface.prepare_frame(viewport.buffer_scale());
    }
    let outcome = display::draw_to_surface_layered(
        ctx,
        &surface.surface,
        &mut surface.config,
        base.image(),
        &overlays,
        &draw,
        configure_first,
    );
    surface.record(outcome, size)
}

/// Take a display-ready frame onto the device, uploading a host frame.
fn presented_on_device(
    ctx: &redlnx_render::gpu::context::GpuContext,
    source_frame: DisplayFrameSource,
    started: std::time::Instant,
) -> Result<(PresentedGpuFrame, Option<UploadCost>), PresentReason> {
    match source_frame {
        DisplayFrameSource::Resident(frame) => Ok((
            frame.into_presented().ok_or(PresentReason::DeviceLost)?,
            None,
        )),
        DisplayFrameSource::Host(frame) => {
            let bytes = std::mem::size_of_val(frame.image().pixels.as_slice()) as u64;
            let uploaded = frame.upload(ctx).map_err(|_| PresentReason::OutOfMemory)?;
            Ok((
                uploaded,
                Some(UploadCost {
                    us: started.elapsed().as_micros(),
                    bytes,
                }),
            ))
        }
    }
}

fn clear_current(
    state: &mut OwnerState,
    current: &ResidentSlot<CurrentFrame>,
    cause: &'static str,
) {
    reset_demand_debt(state, cause);
    state.resident_fact = None;
    state.refinement_facts.clear();
    state.region_in_flight = None;
    state.whole_frame_expected = None;
    state.pan_spent = None;
    state.last_region_ask = None;
    state.viewport.clear_preview_geometry();
    current.clear();
    clear_presenter_surface(state);
}

/// The frame the viewer actually sees at `demand` density: the base, or a
/// region refinement of the same coherence and photograph that covers the
/// visible rectangle at that density. A refinement never upgrades coverage
/// beyond the rectangle it was cut for.
fn effective_coverage(state: &OwnerState, resident: TierFact, demand: u32) -> TierFact {
    state
        .refinement_facts
        .iter()
        .copied()
        .rev()
        .find(|&refinement| refinement_covers_view(state, resident, refinement, demand))
        .unwrap_or(resident)
}

/// Whether `refinement` answers the visible rectangle at `demand`: same
/// revision and photograph as the resident base, the rectangle measured on the
/// refinement's own canvas — it is usually denser than the base's.
fn refinement_covers_view(
    state: &OwnerState,
    resident: TierFact,
    refinement: TierFact,
    demand: u32,
) -> bool {
    refinement.coherence_id == resident.coherence_id
        && covers_view(&state.viewport, resident, refinement, demand)
}

/// Whether `refinement` of `base` answers the visible rectangle of `viewport`
/// at `demand`, measured on the refinement's own canvas.
fn covers_view(
    viewport: &NativeViewport,
    base: TierFact,
    refinement: TierFact,
    demand: u32,
) -> bool {
    same_photograph(refinement.canvas, base.canvas)
        && viewport
            .visible_canvas_rect(refinement.canvas)
            .is_some_and(|visible| refinement.covers_region(visible, demand))
}

/// The baseline's regional question, on the canvas of the parked baseline and
/// in the view it is drawn in. The rules are the edit's (`region_ask`); the
/// coverage is the baseline's own, whatever the edit holds.
fn baseline_region_ask(state: &OwnerState) -> Option<ViewportRegionRequest> {
    if !route_is_current(state) || !state.viewport.compare.shows_baseline() {
        return None;
    }
    let base = state.baseline_fact?;
    let viewport = state.viewport.baseline_view();
    // Its own canvas as drawn: the baseline may be cropped unlike the edit.
    let demand = viewport.demand_for(base.canvas.0, base.canvas.1);
    if base.long_side() >= demand
        || !matches!(
            demand_class(&viewport, base.base_demand(&viewport)),
            DemandClass::Refine(_)
        )
        || viewport.preview_geometry_active
        || viewport.preview_crop.is_some()
        || viewport.preview_rotation_degrees != 0.0
    {
        return None;
    }
    let region = viewport.visible_canvas_rect(base.canvas)?;
    if state
        .baseline_refinement_facts
        .iter()
        .any(|&refinement| covers_view(&viewport, base, refinement, demand))
    {
        return None;
    }
    Some(ViewportRegionRequest {
        canvas: base.canvas,
        region,
        visible: region,
        viewport_revision: state.viewport_revision,
        requested_at: state.viewport_changed_at.unwrap_or_else(Instant::now),
        lead: state.pan_lead,
        second: false,
    })
}

/// The question the second window's view poses, with the density it needs of the
/// whole photo: the part it shows, or the whole canvas when it shows it all.
/// `None` when a frame on the device answers it, when it was asked of this edit
/// already, and while the viewer's own question is open, which goes first.
fn second_region_ask(state: &OwnerState) -> Option<(ViewportRegionRequest, u32)> {
    let main = &state.viewport;
    if !route_is_current(state)
        || !main.compare.shows_edit()
        || main.preview_geometry_active
        || main.preview_crop.is_some()
        || main.preview_rotation_degrees != 0.0
        || baseline_region_ask(state).is_some()
    {
        return None;
    }
    let resident = state.resident_fact?;
    let refines = |view: &NativeViewport| {
        matches!(
            demand_class(view, view.base_demand()),
            DemandClass::Refine(_)
        )
    };
    let lacks =
        |fact: TierFact, demand: u32| fact.long_side() < demand && fact.tier != PreviewTier::Full;
    let main_demand = main.canvas_demand();
    if refines(main)
        && lacks(
            effective_coverage(state, resident, main_demand),
            main_demand,
        )
    {
        return None;
    }
    let view = state.second?.viewport(main);
    let demand = view.canvas_demand();
    if !refines(&view) || !lacks(resident, demand) {
        return None;
    }
    let shown = |canvas: (u32, u32)| {
        view.visible_canvas_rect(canvas)
            .unwrap_or(FrameRegion::full(canvas))
    };
    let region = shown(resident.canvas);
    let answered = state.second_fact.is_some_and(|fact| {
        fact.coherence_id == resident.coherence_id
            && same_photograph(fact.canvas, resident.canvas)
            && fact.covers_region(shown(fact.canvas), demand)
    });
    let asked = state.second_pass.as_ref().is_some_and(|pass| {
        pass.coherence_id == resident.coherence_id
            && pass.canvas == resident.canvas
            && pass.visible == region
    });
    if answered || asked {
        return None;
    }
    let request = ViewportRegionRequest {
        canvas: resident.canvas,
        region,
        visible: region,
        viewport_revision: state.viewport_revision,
        requested_at: Instant::now(),
        lead: (0, 0),
        second: true,
    };
    Some((request, view.base_demand().max(resident.base_demand(&view))))
}

/// Whether a baseline region `key` may be composed over the parked baseline
/// canvas `base`. The caller checks that both come from one baseline render.
fn baseline_refinement_fits(base: &PreviewFrameKey, key: &PreviewFrameKey) -> bool {
    base.photo_id == key.photo_id
        && base.is_full_canvas()
        && !key.is_full_canvas()
        && same_photograph(base.canvas, key.canvas)
}

fn intersect_clip(a: ClipRect, b: ClipRect) -> Option<ClipRect> {
    let x0 = a.x.max(b.x);
    let y0 = a.y.max(b.y);
    let x1 = (a.x + a.width).min(b.x + b.width);
    let y1 = (a.y + a.height).min(b.y + b.height);
    (x1 > x0 && y1 > y0).then(|| ClipRect {
        x: x0,
        y: y0,
        width: x1 - x0,
        height: y1 - y0,
    })
}

/// The regional question for this viewport, or `None` when the whole-frame
/// route is the right one: fit view, an unsettled geometry, a demand the
/// interactive tier already covers, or a visible rectangle the resident
/// refinement already answers.
fn region_ask(
    state: &OwnerState,
    resident: TierFact,
    demand: u32,
) -> Option<ViewportRegionRequest> {
    let viewport = &state.viewport;
    let class = demand_class(viewport, viewport.base_demand());
    if !matches!(class, DemandClass::Refine(_)) {
        return None;
    }
    if viewport.preview_geometry_active
        || viewport.preview_crop.is_some()
        || viewport.preview_rotation_degrees != 0.0
    {
        return None;
    }
    let region = viewport.visible_canvas_rect(resident.canvas)?;
    if !effective_coverage(state, resident, demand).is_full_canvas() {
        return None;
    }
    Some(ViewportRegionRequest {
        canvas: resident.canvas,
        region,
        visible: region,
        viewport_revision: state.viewport_revision,
        requested_at: state.viewport_changed_at.unwrap_or_else(Instant::now),
        lead: state.pan_lead,
        second: false,
    })
}

fn log_region_transition(
    state: &OwnerState,
    ask: ViewportRegionRequest,
    resident: TierFact,
    cause: &'static str,
) {
    redlnx_common::trace_event!(
        "viewport_region",
        "viewport-region photo_id={:?} revision={} canvas={}x{} region={}x{}+{}+{} resident_long={} demand={} cause={}",
        state.photo_id.as_deref().unwrap_or("none"),
        state.viewport_revision,
        ask.canvas.0,
        ask.canvas.1,
        ask.region.width,
        ask.region.height,
        ask.region.x0,
        ask.region.y0,
        resident.long_side(),
        state.viewport.canvas_demand(),
        cause
    );
}

fn observe_viewport_demand(
    state: &mut OwnerState,
    resident: TierFact,
    escalation_cause: &'static str,
) -> ViewportDecision {
    let viewport = state.viewport;
    let demand = viewport.canvas_demand();
    let pending_before = state.demand_debt.pending.map(|pending| pending.class);
    let (decision, report_transition) = state.demand_debt.observe_viewport(&viewport, resident);
    if !report_transition {
        return decision;
    }
    let class = demand_class(&viewport, viewport.base_demand());
    let (marker, class, cause) = match decision {
        ViewportDecision::DemandEscalationIssued => ("issued", class, escalation_cause),
        ViewportDecision::DemandAlreadyPending => ("suppressed-pending", class, "viewport-level"),
        ViewportDecision::DemandCleared => (
            "cleared",
            pending_before.expect("cleared demand had pending debt"),
            "resident-covers-demand",
        ),
        _ => unreachable!("only demand transitions request a marker"),
    };
    log_demand_transition(
        state,
        marker,
        class,
        demand,
        resident.long_side(),
        None,
        cause,
    );
    decision
}

fn observe_frame_demand(
    state: &mut OwnerState,
    candidate: TierFact,
    effective: TierFact,
    cause: &'static str,
) {
    let viewport = state.viewport;
    let demand = viewport.canvas_demand();
    let pending_before = state.demand_debt.pending.map(|pending| pending.class);
    let decision = if candidate.long_side() >= demand {
        state.demand_debt.observe_frame(&viewport, candidate)
    } else {
        state.demand_debt.observe_frame(&viewport, effective)
    };
    let (marker, class) = match decision {
        FrameDemandDecision::Unchanged => return,
        FrameDemandDecision::Satisfied => {
            let class = pending_before.expect("satisfied demand had pending debt");
            ("satisfied", class)
        }
    };
    log_demand_transition(
        state,
        marker,
        class,
        demand,
        state.resident_fact.map_or(0, TierFact::long_side),
        Some(candidate.long_side()),
        cause,
    );
}

fn reset_demand_debt(state: &mut OwnerState, cause: &'static str) {
    let Some(pending) = state.demand_debt.clear() else {
        return;
    };
    let demand = state.viewport.canvas_demand();
    log_demand_transition(
        state,
        "route-reset",
        pending.class,
        demand,
        state.resident_fact.map_or(0, TierFact::long_side),
        None,
        cause,
    );
}

#[allow(clippy::too_many_arguments)]
fn log_demand_transition(
    state: &OwnerState,
    decision: &'static str,
    class: DemandClass,
    demand: u32,
    resident_long: u32,
    candidate_long: Option<u32>,
    cause: &'static str,
) {
    redlnx_common::trace_event!(
        "viewport_demand",
        "viewport-demand photo_id={:?} revision={} demand_long={} target_long={} resident_long={} candidate_long={} class={} decision={} cause={}",
        state.photo_id.as_deref().unwrap_or("none"),
        state.viewport_revision,
        demand,
        class.target_long(),
        resident_long,
        candidate_long.unwrap_or(0),
        class.as_str(),
        decision,
        cause
    );
}

fn clear_presenter_surface(state: &mut OwnerState) {
    if let (Some(surface), Some(ctx)) = (state.surface.as_mut(), context::current()) {
        let _ = display::warm(&ctx);
        let (width, height) = state.viewport.buffer_size();
        #[cfg(target_os = "linux")]
        if let Some(photo_surface) = state.photo_surface.as_mut() {
            photo_surface.prepare_frame(state.viewport.buffer_scale());
        }
        let outcome =
            display::clear_surface(&ctx, &surface.surface, &mut surface.config, width, height);
        surface.record(outcome, (width, height));
    }
}

#[tauri::command]
pub async fn sample_native_wb_roi(
    app: AppHandle,
    photo_id: String,
    x: f64,
    y: f64,
) -> Result<NativeWbRoi, String> {
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<AppState>()
            .native_preview
            .wb_display_roi(&photo_id, x, y)
    })
    .await
    .map_err(|error| format!("native WB readback interrupted: {error}"))?
}

/// Park the reference view's photo: the catalog's viewer preview of
/// `asset_id`, as the library shows it. `None` clears the reference.
#[tauri::command]
pub async fn set_native_reference(app: AppHandle, asset_id: Option<String>) -> Result<(), String> {
    let Some(asset_id) = asset_id else {
        return app.state::<AppState>().native_preview.set_reference(None);
    };
    let bytes =
        crate::tauri_commands::library::library_preview_large_bytes(asset_id.clone()).await?;
    tauri::async_runtime::spawn_blocking(move || {
        let decoded = image::load_from_memory(&bytes)
            .map_err(|error| format!("reference preview decode failed: {error}"))?
            .to_rgb8();
        let (width, height) = decoded.dimensions();
        let image = redlnx_render::LinearImage {
            width,
            height,
            pixels: decoded
                .pixels()
                .map(|pixel| {
                    pixel.0.map(|channel| {
                        redlnx_render::color::srgb_decode(f32::from(channel) / 255.0)
                    })
                })
                .collect(),
        };
        let key = PreviewFrameKey::full(
            format!("reference:{asset_id}"),
            0,
            0,
            PreviewTier::Progressive2048,
            width,
            height,
        );
        let frame = redlnx_render::presenter::frame::DisplayReadyHostFrame::new(image, key)
            .map_err(|reason| format!("reference frame refused: {reason:?}"))?;
        app.state::<AppState>()
            .native_preview
            .set_reference(Some(DisplayFrameSource::Host(frame)))
    })
    .await
    .map_err(|error| format!("reference task panicked: {error}"))?
}

/// Forget the parked baseline: the before the viewer wants changed.
#[tauri::command]
pub fn drop_native_baseline(app: AppHandle) {
    app.state::<AppState>().native_preview.drop_baseline();
}

#[tauri::command]
pub async fn set_native_preview_viewport(
    app: AppHandle,
    viewport: NativeViewportCommand,
) -> Result<ParkedCompareFrames, String> {
    let revision = app.state::<AppState>().native_preview.claim_viewport();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        match state.native_preview.set_viewport(revision, viewport)? {
            ViewportDecision::RouteTransition => {
                crate::tauri_commands::render_session::republish_for_viewport_demand(&state);
            }
            ViewportDecision::DemandEscalationIssued => {
                crate::tauri_commands::render_session::refine_for_viewport_demand(&state);
            }
            _ => {}
        }
        // Which compare frames are parked: the client asks for one only when
        // the compare view has nothing to show.
        Ok(state.native_preview.parked_compare_frames())
    })
    .await
    .map_err(|error| format!("native viewport task panicked: {error}"))?
}

#[tauri::command]
pub fn redraw_native_preview_overlay(app: AppHandle) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let window = app
            .get_webview_window("main")
            .ok_or_else(|| "main WebView window is unavailable".to_string())?;
        crate::linux_wayland_preview_host::redraw_overlay(app, &window)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = app;
        Ok(())
    }
}

#[tauri::command]
pub fn set_native_preview_overlay_animation(app: AppHandle, active: bool) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let state = app.state::<AppState>();
        if !active {
            if state.native_preview.finish_overlay_animation() {
                crate::tauri_commands::render_session::refine_for_viewport_demand(&state);
            }
            return Ok(());
        }
        let generation = state.native_preview.begin_overlay_animation();
        let window = app
            .get_webview_window("main")
            .ok_or_else(|| "main WebView window is unavailable".to_string())?;
        crate::linux_wayland_preview_host::start_overlay_animation(app, &window, generation)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (app, active);
        Ok(())
    }
}

#[cfg(test)]
#[path = "native_preview_presenter_tests.rs"]
mod tests;
