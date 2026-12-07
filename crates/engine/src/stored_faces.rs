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

//! The faces the people index stored for a photo, standing in for a live
//! detection: normalized to the whole EXIF-oriented photo before any crop,
//! highest score first. The app names where they come from; without a
//! source, for a photo the index has not scanned, or on a frame of another
//! shape, the consumers detect live.

use std::path::Path;
use std::sync::{Arc, RwLock};

use redlnx_ml::CullFaceDetection;

/// Aspect ratios this close read as the same frame: an embedded preview and
/// the RAW's develop differ by a few border pixels.
const SAME_FRAME: f32 = 0.005;

#[derive(Debug, Clone, PartialEq)]
pub struct StoredFace {
    pub score: f32,
    /// x, y, width, height.
    pub bbox: [f32; 4],
    /// In the ArcFace template's order: the eye on the image's left, the one
    /// on its right, the nose tip, the mouth corner on the left, the one on
    /// the right. `None` on a box the user drew.
    pub landmarks: Option<[[f32; 2]; 5]>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StoredFaces {
    /// The scanned frame's size.
    pub frame: (u32, u32),
    pub faces: Vec<StoredFace>,
}

type Source = dyn Fn(&Path) -> Option<StoredFaces> + Send + Sync;

static SOURCE: RwLock<Option<Arc<Source>>> = RwLock::new(None);

/// Where the stored faces of a photo come from.
pub fn set_source(source: impl Fn(&Path) -> Option<StoredFaces> + Send + Sync + 'static) {
    *SOURCE.write().unwrap_or_else(|error| error.into_inner()) = Some(Arc::new(source));
}

/// The photo's stored faces, when they were found on a frame of
/// `width` x `height`'s shape.
pub fn for_frame(path: &Path, width: u32, height: u32) -> Option<StoredFaces> {
    let source = SOURCE
        .read()
        .unwrap_or_else(|error| error.into_inner())
        .clone()?;
    source(path).filter(|stored| stored.fits(width, height))
}

impl StoredFaces {
    fn fits(&self, width: u32, height: u32) -> bool {
        let aspect = |(width, height): (u32, u32)| width as f32 / height.max(1) as f32;
        let (stored, frame) = (aspect(self.frame), aspect((width, height)));
        (stored / frame - 1.0).abs() <= SAME_FRAME
    }

    /// As the live detector's detections, whose points mirror the template's
    /// order.
    pub fn detections(&self) -> Vec<CullFaceDetection> {
        self.faces
            .iter()
            .map(|face| CullFaceDetection {
                score: face.score,
                bbox: face.bbox,
                landmarks: face
                    .landmarks
                    .map(|[left, right, nose, mouth_left, mouth_right]| {
                        [right, left, nose, mouth_right, mouth_left]
                    }),
            })
            .collect()
    }
}
