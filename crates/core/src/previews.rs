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

use std::path::{Path, PathBuf};
use std::sync::Arc;

use image::DynamicImage;

use crate::preview_store::{self, Tier};

pub const THUMB_MAX_DIM: u32 = 360;
pub const DEFAULT_VIEWER_MAX_DIM: u32 = 1440;
pub const MAX_VIEWER_MAX_DIM: u32 = 2048;
pub const MIN_ONNX_MAX_DIM: u32 = 256;
pub const MAX_ONNX_MAX_DIM: u32 = 518;
pub const DEFAULT_WEBP_QUALITY: f32 = 80.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewPurpose {
    Grid,
    Import,
    Filmstrip,
    Suggestion,
    Cull,
    Viewer { max_dim: u32 },
    FullZoom,
    Tier1,
    OnnxInput { max_dim: u32 },
}

impl PreviewPurpose {
    pub fn max_dimension(self) -> Option<u32> {
        match self {
            Self::Grid | Self::Import | Self::Filmstrip | Self::Suggestion | Self::Cull => {
                Some(THUMB_MAX_DIM)
            }
            Self::Viewer { max_dim } => Some(max_dim.clamp(1024, MAX_VIEWER_MAX_DIM)),
            Self::FullZoom | Self::Tier1 => None,
            Self::OnnxInput { max_dim } => Some(max_dim.clamp(MIN_ONNX_MAX_DIM, MAX_ONNX_MAX_DIM)),
        }
    }

    fn store_tier(self) -> Option<Tier> {
        match self {
            Self::Grid | Self::Import | Self::Filmstrip | Self::Suggestion | Self::Cull => {
                Some(Tier::Thumb)
            }
            Self::Viewer { .. } => Some(Tier::Large),
            Self::FullZoom | Self::Tier1 | Self::OnnxInput { .. } => None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PreviewStoreSource<'a> {
    pub root: &'a Path,
    pub asset_id: &'a str,
    pub quality: f32,
    pub large_cap_bytes: u64,
}

#[derive(Debug, Clone, Copy)]
pub struct PreviewSource<'a> {
    pub path: &'a Path,
    pub store: Option<PreviewStoreSource<'a>>,
}

impl<'a> PreviewSource<'a> {
    pub fn new(path: &'a Path) -> Self {
        Self { path, store: None }
    }

    pub fn with_store(mut self, store: PreviewStoreSource<'a>) -> Self {
        self.store = Some(store);
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewEncoding {
    WebP,
}

pub enum PreviewPixels {
    Encoded {
        bytes: Vec<u8>,
        encoding: PreviewEncoding,
    },
    DynamicImage(DynamicImage),
}

#[derive(Debug, thiserror::Error)]
pub enum PreviewError {
    #[error("no preview pixels available for {0}")]
    Decode(PathBuf),
    #[error("purpose {0:?} has no persistent preview tier")]
    NoStoreTier(PreviewPurpose),
    #[error("preview source has no store configuration")]
    NoStore,
    #[error("preview store operation failed: {0}")]
    Store(#[from] std::io::Error),
    #[error("stored preview disappeared after backfill: {0}")]
    MissingStored(PathBuf),
}

pub fn resolve(
    source: PreviewSource<'_>,
    purpose: PreviewPurpose,
) -> Result<PreviewPixels, PreviewError> {
    if let (Some(store), Some(tier)) = (source.store, purpose.store_tier()) {
        let touch = tier == Tier::Large;
        if let Some(bytes) = preview_store::read_bytes(store.root, store.asset_id, tier, touch) {
            return Ok(PreviewPixels::Encoded {
                bytes,
                encoding: PreviewEncoding::WebP,
            });
        }
        let path = backfill_store(source, purpose)?;
        let bytes = preview_store::read_bytes(store.root, store.asset_id, tier, false)
            .ok_or(PreviewError::MissingStored(path))?;
        return Ok(PreviewPixels::Encoded {
            bytes,
            encoding: PreviewEncoding::WebP,
        });
    }

    decode_source(source.path, purpose).map(PreviewPixels::DynamicImage)
}

pub fn backfill_store(
    source: PreviewSource<'_>,
    purpose: PreviewPurpose,
) -> Result<PathBuf, PreviewError> {
    let store = source.store.ok_or(PreviewError::NoStore)?;
    let tier = purpose
        .store_tier()
        .ok_or(PreviewError::NoStoreTier(purpose))?;
    if let Some(path) = preview_store::stored_path(store.root, store.asset_id, tier) {
        return Ok(path);
    }

    let image = decode_source(source.path, purpose)?;
    let path = preview_store::write_webp(store.root, store.asset_id, tier, &image, store.quality)?;
    if tier == Tier::Large {
        let written = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
        preview_store::enforce_lru_amortized(store.root, store.large_cap_bytes, written);
    }
    Ok(path)
}

/// Long side the re-encode branch decodes to. The camera preview is a
/// placeholder for the idle RedLnx tier, so it is pointless above it.
pub const CAMERA_PREVIEW_MAX_DIM: u32 = 2048;
const CAMERA_PREVIEW_QUALITY: u8 = 85;

/// What the develop screen paints while RedLnx prepares its first frame.
///
/// The container's own preview packet or nothing: no rawloader luma, sibling
/// image or full RAW decode, which cost as much as the render it must beat.
/// It is the camera's rendering, not colorimetric; the first RedLnx frame
/// replaces it.
pub enum CameraPreview {
    /// The packet's bytes exactly as they sit in the file. Offered only when
    /// the JPEG's own EXIF orientation agrees with the container's: a viewer
    /// honours that tag, so the bytes land on the picture the render produces.
    /// A RAF's embedded preview carries the tag, an ARW's does not.
    PassThrough(Arc<[u8]>),
    /// The packet decoded, rotated into the container's orientation (the one
    /// the develop render follows) and re-encoded without EXIF.
    Reencoded(Vec<u8>),
    Unavailable,
}

impl CameraPreview {
    pub fn wire_kind(&self) -> &'static str {
        match self {
            Self::PassThrough(_) => "passthrough",
            Self::Reencoded(_) => "reencoded",
            Self::Unavailable => "unavailable",
        }
    }
}

pub fn camera_preview(path: &Path) -> CameraPreview {
    let Some(packet) = crate::preview_decoders::read_embedded_preview_packet(path) else {
        return CameraPreview::Unavailable;
    };
    let declared = crate::preview_decoders::embedded_preview_orientation(&packet).unwrap_or(1);
    let container = container_orientation(path).unwrap_or(1);
    if declared == container {
        return CameraPreview::PassThrough(packet.jpeg_bytes.clone());
    }
    let decoded =
        crate::preview_decoders::decode_embedded_preview_packet(packet, CAMERA_PREVIEW_MAX_DIM);
    let Some(bundle) = decoded.bundle else {
        return CameraPreview::Unavailable;
    };
    let image = crate::raw_processor::apply_exif_orientation(bundle.image, Some(container));
    let mut out = Vec::with_capacity(1 << 18);
    let encoded =
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, CAMERA_PREVIEW_QUALITY)
            .encode_image(&image);
    match encoded {
        Ok(()) => CameraPreview::Reencoded(out),
        Err(_) => CameraPreview::Unavailable,
    }
}

fn decode_source(path: &Path, purpose: PreviewPurpose) -> Result<DynamicImage, PreviewError> {
    let cap = purpose.max_dimension();
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if ["jpg", "jpeg", "png", "webp"].contains(&extension.as_str())
        && let Ok(image) = image::open(path)
    {
        return Ok(orient_and_fit(image, path, cap, None));
    }

    if matches!(
        extension.as_str(),
        "tif" | "tiff" | "heic" | "heif" | "avif" | "jxl"
    ) {
        match crate::raw_processor::nonraw::decode_file(path) {
            Ok(decoded) => {
                let orientation = decoded.orientation_baked.then_some(1);
                return Ok(orient_and_fit(decoded.image, path, cap, orientation));
            }
            Err(error) => {
                tracing::warn!(path = %path.display(), error, "rendered preview decode failed");
                if matches!(extension.as_str(), "heic" | "heif" | "avif" | "jxl") {
                    return Err(PreviewError::Decode(path.to_path_buf()));
                }
                // Sensor TIFFs keep the existing embedded/RAW recovery chain.
            }
        }
    }

    let embedded = match cap {
        Some(max_dim) => {
            crate::preview_decoders::decode_largest_embedded_jpeg_scaled(path, max_dim)
        }
        None => {
            crate::preview_decoders::decode_largest_embedded_jpeg(path).map(|image| (image, None))
        }
    };
    if let Some((image, orientation)) = embedded {
        return Ok(orient_and_fit(image, path, cap, orientation));
    }
    if let Some(image) = crate::preview_decoders::decode_via_rawloader_luma(path) {
        return Ok(orient_and_fit(image, path, cap, None));
    }
    if let Some(image) = crate::preview_decoders::decode_sibling_image(path) {
        return Ok(orient_and_fit(image, path, cap, None));
    }
    Err(PreviewError::Decode(path.to_path_buf()))
}

/// The orientation tag of the container itself, the one the develop render
/// reads (`extract_exif_metadata(..).orientation`); anything that must land on
/// the same picture as a render asks this, not the embedded preview's tag.
///
/// The TIFF IFD0 reader answers TIFF containers from a few hundred bytes; a
/// Fuji RAF is not TIFF, so it falls through to the full EXIF extraction.
pub fn container_orientation(path: &Path) -> Option<u16> {
    crate::tiff_ifd0::read_root_short(path, crate::tiff_ifd0::TAG_ORIENTATION).or_else(|| {
        crate::raw_processor::RawProcessor::new()
            .extract_exif_metadata(path)
            .orientation
    })
}

fn orient_and_fit(
    image: DynamicImage,
    path: &Path,
    cap: Option<u32>,
    known_orientation: Option<u16>,
) -> DynamicImage {
    let orientation = known_orientation.or_else(|| container_orientation(path));
    let image = crate::raw_processor::apply_exif_orientation(image, orientation);
    match cap {
        Some(max_dim) if image.width().max(image.height()) > max_dim => {
            image.resize(max_dim, max_dim, image::imageops::FilterType::Triangle)
        }
        _ => image,
    }
}

#[cfg(test)]
#[path = "previews_tests.rs"]
mod tests;
