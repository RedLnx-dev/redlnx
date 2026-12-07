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

//! The people index's faces served to the consumers that would otherwise
//! detect them live ([`redlnx_engine::stored_faces`]): the open catalog's
//! scan of the photo by the index's detector.

use redlnx_catalog::{FaceDetection, Store};
use redlnx_engine::stored_faces::{StoredFace, StoredFaces};

use crate::command_support::{face_index_models, library::library_pool_if_open};

/// Serve the stored faces from the catalog once it is open.
pub fn serve_from_catalog() {
    redlnx_engine::stored_faces::set_source(|path| {
        let pool = library_pool_if_open()?;
        let detector = face_index_models::detector_id().ok()?;
        let path = path.to_string_lossy().to_string();
        let lookup = async move {
            let store = Store::new(pool);
            let asset_id = *store
                .asset_ids_for_paths(std::slice::from_ref(&path))
                .await
                .ok()?
                .get(&path)?;
            store.face_scan(asset_id, &detector).await.ok()?
        };
        // A thread of its own: a consumer may run inside an async context,
        // where blocking on the runtime would panic.
        let scan = std::thread::scope(|scope| {
            scope
                .spawn(|| tauri::async_runtime::block_on(lookup))
                .join()
                .ok()
                .flatten()
        })?;
        Some(StoredFaces {
            frame: (scan.frame_w.max(0) as u32, scan.frame_h.max(0) as u32),
            faces: scan
                .detections
                .into_iter()
                .filter_map(stored_face)
                .collect(),
        })
    });
}

fn stored_face(detection: FaceDetection) -> Option<StoredFace> {
    Some(StoredFace {
        score: detection.score,
        bbox: <[f32; 4]>::try_from(detection.bbox_norm.as_slice()).ok()?,
        landmarks: detection
            .landmarks_norm
            .and_then(|marks| <[f32; 10]>::try_from(marks.as_slice()).ok())
            .map(|marks| std::array::from_fn(|point| [marks[point * 2], marks[point * 2 + 1]])),
    })
}
