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

use redlnx_engine::face_parts::FacePartCandidate;

use super::FacePartSelection;

/// The faces the last detection found on a base under a lens and an
/// orientation: the people strip asks again at every remount. The weak handle
/// keeps the base's allocation, so no later base takes its address.
pub(super) struct DetectedFaces {
    pub(super) base: std::sync::Weak<redlnx_render::preview::PreviewBase>,
    pub(super) key: String,
    pub(super) candidates: Vec<FacePartCandidate>,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) provider: String,
}

static DETECTED: std::sync::Mutex<Option<DetectedFaces>> = std::sync::Mutex::new(None);

pub(super) fn detected_faces(
    base: &std::sync::Weak<redlnx_render::preview::PreviewBase>,
    key: &str,
) -> Option<DetectedFaces> {
    let found = DETECTED.lock().ok()?;
    let found = found.as_ref()?;
    (base.strong_count() > 0 && std::sync::Weak::ptr_eq(&found.base, base) && found.key == key)
        .then(|| DetectedFaces {
            base: found.base.clone(),
            key: found.key.clone(),
            candidates: found.candidates.clone(),
            width: found.width,
            height: found.height,
            provider: found.provider.clone(),
        })
}

pub(super) fn remember_faces(
    base: &std::sync::Weak<redlnx_render::preview::PreviewBase>,
    key: &str,
    response: &FacePartSelection,
) {
    if let Ok(mut found) = DETECTED.lock() {
        *found = Some(DetectedFaces {
            base: base.clone(),
            key: key.to_string(),
            candidates: response.candidates.clone(),
            width: response.width,
            height: response.height,
            provider: response.provider.clone(),
        });
    }
}
