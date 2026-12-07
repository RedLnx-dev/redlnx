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

//! Develop preview and Auto Tone for a prepared RAW merge (HDR or panorama).
//!
//! The preview is Develop's own path for a freshly imported photo: the decode
//! applies the merge normalization, the cached base is the post-demosaic
//! downscaled buffer, and `render_from_base` runs the develop chain on it.

use std::path::Path;
use std::sync::OnceLock;

use image::DynamicImage;
use redlnx_common::DevelopSettings;
use redlnx_render::color::OutputProfile;
use redlnx_render::pipeline::{resize_max_dim, to_output_u8_dithered};
use redlnx_render::{LinearImage, PreviewBase, RenderContext, render_from_base};

/// Long edge of the merge dialog preview.
pub const PREVIEW_MAX_DIM: u32 = 2048;
/// Long edge Auto Tone measures at: its searches render many times.
const MEASURE_MAX_DIM: u32 = 384;
const JPEG_QUALITY: u8 = 90;

/// Auto Tone targets on the encoded sRGB luma the user sees.
/// The median is moved only out of this band, so a well-exposed merge keeps
/// its brightness and a dark one is lifted to the band's floor.
const MID_BAND: (f32, f32) = (0.40, 0.58);
const HIGHLIGHT_CEILING: f32 = 0.92;
const SHADOW_FLOOR: f32 = 0.15;
/// The display tail already rolls the end points off near 0.96 and 0.05, so
/// Whites and Blacks only stretch a flat merge whose ends fall short of these.
const WHITE_FLOOR: f32 = 0.88;
const BLACK_CEILING: f32 = 0.08;

pub struct MergePreview {
    base: PreviewBase,
    fresh: DevelopSettings,
    auto_tone: DevelopSettings,
    /// Encoded previews by Auto Tone state: toggling it back is instant.
    jpegs: [OnceLock<Vec<u8>>; 2],
}

impl MergePreview {
    /// Decode the merged DNG once and measure Auto Tone on it.
    pub fn prepare(path: &Path) -> Result<Self, String> {
        let frame = redlnx_render::nonraw::decode_photo_frame(path, None, Default::default())
            .map_err(|e| format!("Cannot decode the merged DNG: {e}"))?;
        let exif = redlnx_core::RawProcessor::new().extract_exif_metadata(path);
        let aspect = frame.width as f64 / frame.height.max(1) as f64;
        let mut ctx = RenderContext {
            max_dimension: Some(PREVIEW_MAX_DIM),
            lens_profile: crate::lens_profile::resolve_for_source(path, &exif, aspect, None)
                .map(|(_, correction)| correction),
            ..RenderContext::from_exif(&exif)
        };
        if frame.orientation_baked() {
            ctx.exif_orientation = None;
        }
        let fresh = DevelopSettings::user_defaults();
        let base = redlnx_render::prepare_preview_base_adjusted(&frame, &ctx, &fresh)
            .map_err(|e| format!("Cannot develop the merged DNG: {e}"))?;
        let auto_tone = auto_tone(&base, &fresh)?;
        Ok(Self {
            base,
            fresh,
            auto_tone,
            jpegs: Default::default(),
        })
    }

    /// The develop settings the preview shows: a fresh import, or Auto Tone.
    pub fn adjustments(&self, auto_tone: bool) -> &DevelopSettings {
        if auto_tone {
            &self.auto_tone
        } else {
            &self.fresh
        }
    }

    fn render(&self, auto_tone: bool) -> Result<LinearImage, String> {
        render_from_base(&self.base, self.adjustments(auto_tone))
            .map_err(|e| format!("Merge preview render failed: {e}"))
    }

    pub fn render_jpeg(&self, auto_tone: bool) -> Result<Vec<u8>, String> {
        let cached = &self.jpegs[usize::from(auto_tone)];
        if let Some(bytes) = cached.get() {
            return Ok(bytes.clone());
        }
        let rgb = to_output_u8_dithered(&self.render(auto_tone)?, OutputProfile::Srgb);
        let bytes = redlnx_core::preview_jpeg::encode_rgb8(
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            JPEG_QUALITY,
        )
        .map_err(|e| format!("Merge preview encode failed: {e}"))?;
        Ok(cached.get_or_init(|| bytes).clone())
    }

    /// Library viewer and grid renditions, so the saved merge shows in the
    /// library as the dialog previewed it. The viewer tier is capped at
    /// `PREVIEW_MAX_DIM`.
    pub fn library_renditions(
        &self,
        auto_tone: bool,
        large_dim: u32,
    ) -> Result<[DynamicImage; 2], String> {
        let mut image = self.render(auto_tone)?;
        resize_max_dim(&mut image, large_dim);
        let large = DynamicImage::ImageRgb8(to_output_u8_dithered(&image, OutputProfile::Srgb));
        resize_max_dim(&mut image, redlnx_core::previews::THUMB_MAX_DIM);
        let thumb = DynamicImage::ImageRgb8(to_output_u8_dithered(&image, OutputProfile::Srgb));
        Ok([large, thumb])
    }
}

/// Encoded-luma histogram of a render, read as quantiles in `[0, 1]`.
struct Luma([u32; 256], u32);

impl Luma {
    fn measure(base: &PreviewBase, adj: &DevelopSettings) -> Result<Self, String> {
        let image = render_from_base(base, adj).map_err(|e| format!("Auto Tone render: {e}"))?;
        let rgb = redlnx_render::pipeline::to_srgb_u8(&image);
        let mut histogram = [0u32; 256];
        for p in rgb.pixels() {
            let y = (54 * p[0] as u32 + 183 * p[1] as u32 + 19 * p[2] as u32) >> 8;
            histogram[y as usize] += 1;
        }
        Ok(Self(histogram, rgb.width() * rgb.height()))
    }

    fn quantile(&self, q: f32) -> f32 {
        let rank = (q * self.1 as f32) as u32;
        let mut seen = 0;
        for (bin, count) in self.0.iter().enumerate() {
            seen += count;
            if seen > rank {
                return bin as f32 / 255.0;
            }
        }
        1.0
    }
}

/// Bisect a lever whose rendered statistic rises with it, toward the value where
/// `below_target` flips.
fn bisect(
    mut lo: f32,
    mut hi: f32,
    steps: usize,
    mut below_target: impl FnMut(f32) -> Result<bool, String>,
) -> Result<f32, String> {
    for _ in 0..steps {
        let mid = 0.5 * (lo + hi);
        if below_target(mid)? {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Ok(0.5 * (lo + hi))
}

/// Auto Settings for a merge: exposure brings the median into a
/// mid-tone band, Highlights and Shadows engage only when the result clips or
/// crushes, and Whites and Blacks only stretch ends a flat merge leaves unused. Every lever is solved
/// on renders of the real develop path, so its units and response are the
/// pipeline's own. Contrast stays at its default: it would compete with the
/// end-point levers for the same statistic and make the search ambiguous.
pub fn auto_tone(base: &PreviewBase, fresh: &DevelopSettings) -> Result<DevelopSettings, String> {
    let base = base.downscaled_to(MEASURE_MAX_DIM);
    let mut adj = fresh.clone();
    let stat = |adj: &DevelopSettings, q: f32| -> Result<f32, String> {
        Ok(Luma::measure(&base, adj)?.quantile(q))
    };

    let median = stat(&adj, 0.5)?;
    let exposure = |lo: f32, hi: f32, target: f32| {
        bisect(lo, hi, 7, |v| {
            let trial = DevelopSettings {
                exposure: v,
                ..adj.clone()
            };
            stat(&trial, 0.5).map(|m| m < target)
        })
    };
    if median < MID_BAND.0 {
        adj.exposure = (exposure(0.0, 3.0, MID_BAND.0)? * 100.0).round() / 100.0;
    } else if median > MID_BAND.1 {
        adj.exposure = (exposure(-2.0, 0.0, MID_BAND.1)? * 100.0).round() / 100.0;
    }

    if stat(&adj, 0.99)? > HIGHLIGHT_CEILING {
        adj.highlights = bisect(-100.0, 0.0, 6, |v| {
            let trial = DevelopSettings {
                highlights: v.round() as i32,
                ..adj.clone()
            };
            stat(&trial, 0.99).map(|y| y < HIGHLIGHT_CEILING)
        })?
        .round() as i32;
    }
    if stat(&adj, 0.05)? < SHADOW_FLOOR {
        adj.shadows = bisect(0.0, 100.0, 6, |v| {
            let trial = DevelopSettings {
                shadows: v.round() as i32,
                ..adj.clone()
            };
            stat(&trial, 0.05).map(|y| y < SHADOW_FLOOR)
        })?
        .round() as i32;
    }
    if stat(&adj, 0.995)? < WHITE_FLOOR {
        adj.whites = bisect(0.0, 50.0, 6, |v| {
            let trial = DevelopSettings {
                whites: v.round() as i32,
                ..adj.clone()
            };
            stat(&trial, 0.995).map(|y| y < WHITE_FLOOR)
        })?
        .round() as i32;
    }
    if stat(&adj, 0.005)? > BLACK_CEILING {
        adj.blacks = bisect(-50.0, 0.0, 6, |v| {
            let trial = DevelopSettings {
                blacks: v.round() as i32,
                ..adj.clone()
            };
            stat(&trial, 0.005).map(|y| y < BLACK_CEILING)
        })?
        .round() as i32;
    }
    Ok(adj)
}
