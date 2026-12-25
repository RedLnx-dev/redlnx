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
// The panel's preview: the definition composited on a synthetic frame through
// the export's own code. No photo and no develop: the user flips the frame
// between light and dark to see an Auto ink both ways (the ink reads the
// frame's mean luma).

use serde::{Deserialize, Serialize};

use redlnx_render::color::OutputProfile;
use redlnx_render::{LinearImage, color::srgb_decode};

use super::manual_edit::encode_linear_image_jpeg;
use super::watermark::WatermarkContext;
use super::watermark_library::WatermarkDefinition;

/// Long side of the synthetic frame, and the ceiling for a requested one.
/// Placement is in fractions of the long edge, so the size changes only
/// sharpness, and one composite serves the stage and its thumbnails.
const CANVAS_LONG_EDGE: u32 = 1280;
/// Below this a rasterized mark is a smudge nothing can be told apart by.
const MIN_LONG_EDGE: u32 = 64;
const PREVIEW_JPEG_QUALITY: u8 = 90;

/// Which ground the mark is judged against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreviewGround {
    Light,
    Dark,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatermarkPreview {
    pub jpeg: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// Where each layer landed, indexed by definition layer, so the panel's
    /// handles sit on the real marks and select the layer they cover.
    pub placed: Vec<redlnx_render::watermark::PlacedLayer>,
    /// Why a layer is missing from the frame. The panel states these: a layer
    /// that silently fails to draw is the defect this feature exists to remove.
    pub notes: Vec<String>,
}

/// The frame: a flat ground with a soft vertical ramp, so an outline and a
/// semi-transparent mark are both readable and the mean luma stays on the
/// intended side of the Auto-ink threshold.
fn canvas(ground: PreviewGround, aspect: f32, long_edge: u32) -> LinearImage {
    let width = long_edge.clamp(MIN_LONG_EDGE, CANVAS_LONG_EDGE);
    let height =
        ((width as f32 / aspect.max(0.2)).round() as u32).clamp(MIN_LONG_EDGE.min(width), width);
    let (base, span) = match ground {
        PreviewGround::Light => (0.92_f32, -0.10_f32),
        PreviewGround::Dark => (0.14_f32, 0.10_f32),
    };
    let pixels = (0..width * height)
        .map(|index| {
            let y = (index / width) as f32 / height as f32;
            [srgb_decode((base + span * y).clamp(0.0, 1.0)); 3]
        })
        .collect();
    LinearImage {
        width,
        height,
        pixels,
    }
}

/// Composite `definition` on the synthetic frame. Tokens expand against sample
/// metadata: the panel shows the shape of the text, and only an export knows a
/// real photo's values.
#[tauri::command]
pub async fn watermark_preview(
    definition: WatermarkDefinition,
    ground: PreviewGround,
    aspect: Option<f32>,
    long_edge: Option<u32>,
) -> Result<WatermarkPreview, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut image = canvas(
            ground,
            aspect.unwrap_or(1.5),
            long_edge.unwrap_or(CANVAS_LONG_EDGE),
        );
        let exif = sample_exif();
        let ctx = WatermarkContext {
            photo: None,
            exif: &exif,
            source_stem: "DSCF1234",
            date: "2026-08-10",
        };
        let editor = definition.resolve_partial(&ctx);
        let mut placed =
            redlnx_render::watermark::apply(&mut image, &editor.spec, OutputProfile::Srgb);
        for layer in &mut placed {
            layer.index = editor
                .sources
                .get(layer.index)
                .copied()
                .unwrap_or(layer.index);
        }
        Ok(WatermarkPreview {
            jpeg: encode_linear_image_jpeg(&image, PREVIEW_JPEG_QUALITY)?,
            width: image.width,
            height: image.height,
            placed,
            notes: editor.notes,
        })
    })
    .await
    .map_err(|error| format!("watermark preview task panicked: {error}"))?
}

fn sample_exif() -> redlnx_common::ExifMetadata {
    let mut exif = redlnx_common::ExifMetadata::default();
    exif.raw_tags
        .insert("Copyright".to_string(), "Your Name".to_string());
    exif
}
