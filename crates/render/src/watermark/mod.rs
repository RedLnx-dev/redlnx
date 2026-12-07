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
// Export watermark: layers composited on a copy of the finished image just
// before the encoder. Not a develop operator: no `op_table` row, no preview, no
// develop golden.
//
// Blending happens in the output profile's encoded domain (50% linear lands at
// ~80% encoded). Untouched pixels are never read back, so an export without a
// mark is bit-identical. Colour inputs are sRGB. Every Auto ink reads the frame
// as it arrived, so a layer's colour never depends on the layer before it.

pub mod text;

use std::sync::Arc;

use crate::color::{OutputProfile, srgb_decode};
use crate::pipeline::LinearImage;

/// Serialized: the watermark library stores placements as they are, and the wire
/// tokens (`bottom_right`) match the recipe file's frozen vocabulary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WatermarkAnchor {
    TopLeft,
    TopCenter,
    TopRight,
    MiddleLeft,
    Center,
    MiddleRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

impl WatermarkAnchor {
    fn horizontal(self) -> Align {
        match self {
            Self::TopLeft | Self::MiddleLeft | Self::BottomLeft => Align::Start,
            Self::TopCenter | Self::Center | Self::BottomCenter => Align::Middle,
            Self::TopRight | Self::MiddleRight | Self::BottomRight => Align::End,
        }
    }

    fn vertical(self) -> Align {
        match self {
            Self::TopLeft | Self::TopCenter | Self::TopRight => Align::Start,
            Self::MiddleLeft | Self::Center | Self::MiddleRight => Align::Middle,
            Self::BottomLeft | Self::BottomCenter | Self::BottomRight => Align::End,
        }
    }
}

#[derive(Clone, Copy)]
enum Align {
    Start,
    Middle,
    End,
}

/// Default gap from the anchored edge, in fractions of the long edge.
pub const DEFAULT_OFFSET: f32 = 0.03;

/// `offset` and `scale` are fractions of the image's long edge, so the mark sits
/// identically at every output size. `offset` runs from the anchor: inward on
/// an edge-aligned axis, signed from the centre on a centred one.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WatermarkPlacement {
    #[serde(default = "default_anchor")]
    pub anchor: WatermarkAnchor,
    #[serde(default = "default_offset")]
    pub offset: [f32; 2],
    #[serde(default = "default_opacity")]
    pub opacity: f32,
    #[serde(default = "default_scale")]
    pub scale: f32,
}

fn default_anchor() -> WatermarkAnchor {
    WatermarkAnchor::BottomRight
}

fn default_offset() -> [f32; 2] {
    WatermarkPlacement::snap_offset(default_anchor())
}

fn default_opacity() -> f32 {
    1.0
}

fn default_scale() -> f32 {
    0.15
}

impl Default for WatermarkPlacement {
    fn default() -> Self {
        Self {
            anchor: default_anchor(),
            offset: default_offset(),
            opacity: default_opacity(),
            scale: default_scale(),
        }
    }
}

impl WatermarkPlacement {
    /// The offset that puts a layer on an anchor: the default gap on an
    /// edge-aligned axis, zero on a centred one. Every snap goes through here; a
    /// free drag writes its own offset.
    pub fn snap_offset(anchor: WatermarkAnchor) -> [f32; 2] {
        let axis = |align| match align {
            Align::Middle => 0.0,
            Align::Start | Align::End => DEFAULT_OFFSET,
        };
        [axis(anchor.horizontal()), axis(anchor.vertical())]
    }
}

/// sRGB `[0, 1]`. `Auto` picks black-on-light / white-on-dark from the frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WatermarkInk {
    Auto,
    Fixed([f32; 3]),
}

/// Straight (non-premultiplied) sRGB + alpha.
#[derive(Debug, Clone, PartialEq)]
pub struct WatermarkImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<[u8; 4]>,
}

impl WatermarkImage {
    /// Any raster format `image` reads. Vector formats are not supported.
    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        let decoded = image::load_from_memory(bytes)
            .map_err(|error| format!("watermark image decode failed: {error}"))?
            .into_rgba8();
        let (width, height) = decoded.dimensions();
        if width == 0 || height == 0 {
            return Err("watermark image is empty".to_string());
        }
        Ok(Self {
            width,
            height,
            pixels: decoded.pixels().map(|pixel| pixel.0).collect(),
        })
    }

    fn resized(&self, width: u32, height: u32) -> image::RgbaImage {
        let mut source = image::RgbaImage::new(self.width, self.height);
        for (index, pixel) in self.pixels.iter().enumerate() {
            source.as_mut()[index * 4..index * 4 + 4].copy_from_slice(pixel);
        }
        image::imageops::resize(
            &source,
            width.max(1),
            height.max(1),
            image::imageops::FilterType::Lanczos3,
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum WatermarkArt {
    /// Tokens are expanded upstream, where EXIF and settings live. `font` holds
    /// the resolved face's bytes; `None` (also a face missing on this machine)
    /// is the embedded one.
    Text {
        text: String,
        font: Option<Arc<Vec<u8>>>,
        ink: WatermarkInk,
        outline: bool,
    },
    Image(WatermarkImage),
}

#[derive(Debug, Clone, PartialEq)]
pub struct WatermarkLayer {
    pub art: WatermarkArt,
    pub placement: WatermarkPlacement,
}

/// The whole mark for one export: layers drawn bottom-up.
#[derive(Debug, Clone, PartialEq)]
pub struct WatermarkSpec {
    pub layers: Vec<WatermarkLayer>,
}

struct RasterMark {
    width: u32,
    height: u32,
    /// `[r, g, b, a]`, rgb in the output profile's encoded domain.
    pixels: Vec<[f32; 4]>,
}

/// Where a layer landed, in image pixels, for the panel's drag handle. A layer
/// that drew nothing has no entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlacedLayer {
    pub index: usize,
    pub x: i64,
    pub y: i64,
    pub width: u32,
    pub height: u32,
}

/// Composite in place. Nothing to draw leaves the buffer untouched.
pub fn apply(
    image: &mut LinearImage,
    spec: &WatermarkSpec,
    profile: OutputProfile,
) -> Vec<PlacedLayer> {
    if image.width == 0 || image.height == 0 || spec.layers.is_empty() {
        return Vec::new();
    }
    let auto_fill = spec
        .layers
        .iter()
        .any(|layer| {
            matches!(
                &layer.art,
                WatermarkArt::Text {
                    ink: WatermarkInk::Auto,
                    ..
                }
            )
        })
        .then(|| auto_fill_for(image, profile));
    spec.layers
        .iter()
        .enumerate()
        .filter_map(|(index, layer)| {
            apply_layer(image, layer, profile, auto_fill).map(|(x, y, width, height)| PlacedLayer {
                index,
                x,
                y,
                width,
                height,
            })
        })
        .collect()
}

fn apply_layer(
    image: &mut LinearImage,
    layer: &WatermarkLayer,
    profile: OutputProfile,
    auto_fill: Option<[f32; 3]>,
) -> Option<(i64, i64, u32, u32)> {
    let opacity = layer.placement.opacity.clamp(0.0, 1.0);
    if opacity <= 0.0 {
        return None;
    }
    let long_edge = image.width.max(image.height) as f32;
    let target = (layer.placement.scale.clamp(0.0, 1.0) * long_edge).round() as u32;
    if target == 0 {
        return None;
    }
    let mark = rasterize(&layer.art, profile, target, auto_fill)?;
    let offset = [
        (layer.placement.offset[0].clamp(-1.0, 1.0) * long_edge).round() as i64,
        (layer.placement.offset[1].clamp(-1.0, 1.0) * long_edge).round() as i64,
    ];
    let origin = origin_for(
        layer.placement.anchor,
        image.width,
        image.height,
        mark.width,
        mark.height,
        offset,
    );
    composite(image, &mark, origin, opacity, profile);
    Some((origin.0, origin.1, mark.width, mark.height))
}

fn rasterize(
    art: &WatermarkArt,
    profile: OutputProfile,
    target: u32,
    auto_fill: Option<[f32; 3]>,
) -> Option<RasterMark> {
    match art {
        WatermarkArt::Image(logo) => {
            let long = logo.width.max(logo.height) as f32;
            if long <= 0.0 {
                return None;
            }
            let factor = target as f32 / long;
            let width = ((logo.width as f32 * factor).round() as u32).max(1);
            let height = ((logo.height as f32 * factor).round() as u32).max(1);
            let resized = logo.resized(width, height);
            let pixels = resized
                .pixels()
                .map(|pixel| {
                    let [r, g, b, a] = pixel.0;
                    let encoded = srgb_to_profile_encoded(
                        [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0],
                        profile,
                    );
                    [encoded[0], encoded[1], encoded[2], a as f32 / 255.0]
                })
                .collect();
            Some(RasterMark {
                width,
                height,
                pixels,
            })
        }
        WatermarkArt::Text {
            text,
            font,
            ink,
            outline,
        } => {
            let mask = text::rasterize(text, target, font.as_deref().map(Vec::as_slice));
            if mask.is_empty() {
                return None;
            }
            let halo =
                outline.then(|| mask.dilate(((mask.height as f32 / 60.0).round() as u32).max(1)));
            let (width, height) = match &halo {
                Some(dilated) => (dilated.width, dilated.height),
                None => (mask.width, mask.height),
            };
            let offset_x = (width - mask.width) / 2;
            let offset_y = (height - mask.height) / 2;
            let (fill, rim) = ink_colours(ink, profile, auto_fill);
            let mut pixels = vec![[0.0_f32; 4]; (width as usize) * (height as usize)];
            if let Some(dilated) = &halo {
                for y in 0..height {
                    for x in 0..width {
                        let alpha = dilated.alpha[(y as usize) * (width as usize) + (x as usize)];
                        if alpha <= 0.0 {
                            continue;
                        }
                        pixels[(y as usize) * (width as usize) + (x as usize)] =
                            [rim[0], rim[1], rim[2], alpha];
                    }
                }
            }
            for y in 0..mask.height {
                for x in 0..mask.width {
                    let alpha = mask.alpha[(y as usize) * (mask.width as usize) + (x as usize)];
                    if alpha <= 0.0 {
                        continue;
                    }
                    let slot = &mut pixels
                        [((y + offset_y) as usize) * (width as usize) + (x + offset_x) as usize];
                    // Two semi-transparent inks of opposite colour grey out.
                    *slot = [
                        fill[0] * alpha + slot[0] * (1.0 - alpha),
                        fill[1] * alpha + slot[1] * (1.0 - alpha),
                        fill[2] * alpha + slot[2] * (1.0 - alpha),
                        slot[3].max(alpha),
                    ];
                }
            }
            Some(RasterMark {
                width,
                height,
                pixels,
            })
        }
    }
}

fn ink_colours(
    ink: &WatermarkInk,
    profile: OutputProfile,
    auto_fill: Option<[f32; 3]>,
) -> ([f32; 3], [f32; 3]) {
    let fill = match ink {
        WatermarkInk::Fixed(colour) => *colour,
        WatermarkInk::Auto => auto_fill.unwrap_or([1.0, 1.0, 1.0]),
    };
    (
        srgb_to_profile_encoded(fill, profile),
        srgb_to_profile_encoded(contrasting(fill), profile),
    )
}

/// `Auto` reads the whole frame, not the mark's box: the box is not known until
/// the mark is sized, and it keeps a burst from flipping ink midway.
fn auto_fill_for(image: &LinearImage, profile: OutputProfile) -> [f32; 3] {
    if mean_encoded_luma(image, profile) > 0.5 {
        [0.0, 0.0, 0.0]
    } else {
        [1.0, 1.0, 1.0]
    }
}

fn contrasting(colour: [f32; 3]) -> [f32; 3] {
    let luma = 0.2126 * colour[0] + 0.7152 * colour[1] + 0.0722 * colour[2];
    if luma > 0.5 {
        [0.0, 0.0, 0.0]
    } else {
        [1.0, 1.0, 1.0]
    }
}

fn mean_encoded_luma(image: &LinearImage, profile: OutputProfile) -> f32 {
    if image.pixels.is_empty() {
        return 0.5;
    }
    // Prime stride: walks rows and columns unevenly, so a regular pattern in
    // the frame cannot alias into the average.
    let stride = 97.max(image.pixels.len() / 200_000);
    let mut total = 0.0_f64;
    let mut count = 0_u32;
    for pixel in image.pixels.iter().step_by(stride) {
        let luma = 0.2126 * profile.oetf(pixel[0])
            + 0.7152 * profile.oetf(pixel[1])
            + 0.0722 * profile.oetf(pixel[2]);
        total += luma as f64;
        count += 1;
    }
    if count == 0 {
        return 0.5;
    }
    (total / count as f64) as f32
}

fn srgb_to_profile_encoded(srgb: [f32; 3], profile: OutputProfile) -> [f32; 3] {
    if profile.is_srgb() {
        return [
            srgb[0].clamp(0.0, 1.0),
            srgb[1].clamp(0.0, 1.0),
            srgb[2].clamp(0.0, 1.0),
        ];
    }
    let linear = [
        srgb_decode(srgb[0].clamp(0.0, 1.0)),
        srgb_decode(srgb[1].clamp(0.0, 1.0)),
        srgb_decode(srgb[2].clamp(0.0, 1.0)),
    ];
    let converted = crate::color::mat3_mul_vec3(&profile.srgb_to_output(), linear);
    [
        profile.oetf(converted[0]),
        profile.oetf(converted[1]),
        profile.oetf(converted[2]),
    ]
}

/// A mark larger than the frame anchors at 0 rather than off-canvas.
fn origin_for(
    anchor: WatermarkAnchor,
    image_w: u32,
    image_h: u32,
    mark_w: u32,
    mark_h: u32,
    offset: [i64; 2],
) -> (i64, i64) {
    let x = axis(
        anchor.horizontal(),
        image_w as i64,
        mark_w as i64,
        offset[0],
    );
    let y = axis(anchor.vertical(), image_h as i64, mark_h as i64, offset[1]);
    (x, y)
}

/// The mark stays inside the frame: a displacement that would push it out is
/// clamped, never allowed to write off-canvas or wrap to the far edge.
fn axis(align: Align, extent: i64, mark: i64, offset: i64) -> i64 {
    let free = extent - mark;
    if free <= 0 {
        return 0;
    }
    match align {
        Align::Start => offset.clamp(0, free),
        Align::Middle => (free / 2 + offset).clamp(0, free),
        Align::End => (free - offset).clamp(0, free),
    }
}

fn composite(
    image: &mut LinearImage,
    mark: &RasterMark,
    origin: (i64, i64),
    opacity: f32,
    profile: OutputProfile,
) {
    let image_w = image.width as i64;
    let image_h = image.height as i64;
    for my in 0..mark.height as i64 {
        let dy = origin.1 + my;
        if dy < 0 || dy >= image_h {
            continue;
        }
        for mx in 0..mark.width as i64 {
            let dx = origin.0 + mx;
            if dx < 0 || dx >= image_w {
                continue;
            }
            let source = mark.pixels[(my as usize) * (mark.width as usize) + (mx as usize)];
            let alpha = source[3] * opacity;
            if alpha <= 0.0 {
                continue;
            }
            let slot = &mut image.pixels[(dy as usize) * (image.width as usize) + (dx as usize)];
            for channel in 0..3 {
                let base = profile.oetf(slot[channel]);
                slot[channel] = profile.eotf(base * (1.0 - alpha) + source[channel] * alpha);
            }
        }
    }
}
