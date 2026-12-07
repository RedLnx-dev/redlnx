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
// The scene-clustering seam. Look extraction must be conditioned on the scene
// (a wedding's warmth is not averaged with
// a landscape's cool), but the scene model is an ONNX runtime dependency that
// cannot run in unit tests, so clustering goes through this trait: the real run
// uses the multi-axis scene classifier, tests inject a trivial labeler.

use image::DynamicImage;

/// Maps a finished image to a cluster key (the scene it belongs to). Errors are
/// returned as strings — this is a diagnostic/scaffold path, not a hot API.
pub trait SceneLabeler {
    fn label(&self, img: &DynamicImage) -> Result<String, String>;
}

/// Real labeler: keys by the native event axis (`"event:wedding"`), the
/// alter-ego's canonical look keying (by-name `(axis, value)`, never the
/// projected `SceneType`). A flat model has no native axes, so it falls back to
/// the projected scene label, which the writer maps to the event axis.
pub struct SceneClassifierLabeler<'a> {
    classifier: &'a redlnx_ml::SceneClassifier,
}

impl<'a> SceneClassifierLabeler<'a> {
    pub fn new(classifier: &'a redlnx_ml::SceneClassifier) -> Self {
        Self { classifier }
    }
}

impl SceneLabeler for SceneClassifierLabeler<'_> {
    fn label(&self, img: &DynamicImage) -> Result<String, String> {
        let (classification, axes) = self
            .classifier
            .classify_with_axes(img)
            .map_err(|e| format!("scene classify: {e}"))?;
        if let Some(event) = axes.and_then(|a| a.prediction.event) {
            return Ok(super::native_key(super::LOOK_AXIS_EVENT, &event));
        }
        Ok(redlnx_ml::scene_labels::scene_label_for_type(classification.scene).to_string())
    }
}

/// Test/utility labeler that returns a fixed key (single-cluster runs).
pub struct FixedLabeler(pub String);

impl SceneLabeler for FixedLabeler {
    fn label(&self, _img: &DynamicImage) -> Result<String, String> {
        Ok(self.0.clone())
    }
}
