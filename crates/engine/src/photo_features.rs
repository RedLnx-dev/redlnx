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

//! One photo's features, shared by the training deep pass and style
//! application: the decoded feature source, the features read off it, then
//! the scene classification written into them.

use image::DynamicImage;
use redlnx_common::{ImageFeatures, SceneType};
use redlnx_core::{FeatureSourceBundle, RawProcessor};
use redlnx_ml::{
    MultiAxisClassification, SceneClassification, SceneClassifier,
    detect_meta_attributes_with_path, legacy_scene_scores,
};
use std::path::Path;
use std::time::Instant;

/// The photo's feature source (embedded preview, or the RAW as fallback). The
/// container read and any fallback reopen each hold a feature I/O permit.
pub fn read_feature_source(
    raw_processor: &RawProcessor,
    raw_path: &Path,
) -> Result<FeatureSourceBundle, Box<dyn std::error::Error>> {
    let (packet, container_read_seek_ms) = {
        let _io_permit = crate::feature_io::feature_io_gate().enter();
        let started = Instant::now();
        let packet = redlnx_core::preview_decoders::read_embedded_preview_packet(raw_path);
        (packet, started.elapsed().as_millis())
    };
    raw_processor.load_feature_source_after_packet_read(
        raw_path,
        packet,
        container_read_seek_ms,
        || crate::feature_io::feature_io_gate().enter(),
    )
}

/// The features read off a source, before scene inference. The
/// automatic white point is not among them: it is the photo's light
/// sequence's ([`crate::auto_white_sequences`]).
pub fn source_features(
    raw_processor: &RawProcessor,
    source: &FeatureSourceBundle,
    raw_path: &Path,
) -> ImageFeatures {
    let mut features = raw_processor.extract_features(&source.image);
    if let Err(error) = raw_processor.augment_features_with_feature_source_wb(source, &mut features)
    {
        tracing::debug!(
            path = %raw_path.display(),
            error = %error,
            "RAW metadata WB signal unavailable; using preview-derived WB features"
        );
    }
    crate::face_light::record_face_light(&source.image, &mut features);
    features.image_id = raw_path.to_string_lossy().to_string();
    features.exif = source.exif_diagnostics.metadata.clone();
    features.scene_attributes =
        detect_meta_attributes_with_path(&source.image, &features.exif, raw_path);
    features
}

/// Write one scene classification into the features; a classification below
/// the confidence threshold reads as `Generic`.
pub fn record_scene(
    features: &mut ImageFeatures,
    classification: SceneClassification,
    axes: Option<MultiAxisClassification>,
) {
    let scene = if SceneClassifier::is_confident(&classification) {
        classification.scene
    } else {
        SceneType::Generic
    };
    features.scene_type = Some(scene.into());
    features.scene_type_scores = classification
        .scores
        .iter()
        .map(|(scene, score)| ((*scene).into(), *score))
        .collect();
    features.scene_scores = legacy_scene_scores(&classification.scores);
    features.axis_scores = axes.map(|axes| axes.flatten()).unwrap_or_default();
    features.scene_attributes = classification.attributes;
}

/// Classify the scene of one image into its features. On a failed inference
/// the scene fields stay unset.
pub fn classify_scene(
    classifier: &SceneClassifier,
    image: &DynamicImage,
    features: &mut ImageFeatures,
) -> Result<(), String> {
    let (classification, axes) = classifier
        .classify_with_axes_and_attributes(image, features.scene_attributes.clone())
        .map_err(|error| error.to_string())?;
    record_scene(features, classification, axes);
    Ok(())
}
