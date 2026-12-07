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

//! TrainingSample dump for the predictor bench.
//!
//! A dump holds every deep-pass training sample (the rows
//! `train_adaptive_model` receives) plus the per-photo [`ImageFeatures`]:
//! `predict_style` recomputes its feature vector from them.
//! An offline bench GroupKFolds the dump per shoot and measures the full
//! fit → `predict_style` stack.
//!
//! The deep-pass sample selection is seeded, so the same catalog and filters
//! produce the same dump, byte for byte.

use std::path::Path;

use redlnx_common::{DevelopSettings, ImageFeatures, SceneType};
use redlnx_engine::adaptive_model::{ClusterSampleMetadata, EditProvenance, TrainingSample};
use serde::{Deserialize, Serialize};

/// Format marker so a bench binary never silently mis-reads an older dump.
pub const SAMPLE_DUMP_VERSION: u32 = 1;

/// One mined training sample, with everything the predictor bench needs to
/// fit the model (the [`TrainingSample`] fields) and to evaluate the facade
/// (`image_features`, which `predict_style` conditions on).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DumpedSample {
    pub raw_path: String,
    /// Regression feature row (`feature_vector_with_context`), as trained on.
    pub feature_row: Vec<f32>,
    /// The photographer's actual develop settings — the bench target.
    pub adjustments: DevelopSettings,
    pub scene: Option<SceneType>,
    pub capture_time_seconds: Option<i64>,
    /// Event/shoot key (S12 scope) — the GroupKFold group.
    pub event_id: Option<String>,
    pub genre: Option<String>,
    pub axis_scores: Vec<(String, String, f32)>,
    pub provenance: Option<EditProvenance>,
    pub sample_weight: f32,
    /// Full image features for facade evaluation (`predict_style` input).
    pub image_features: ImageFeatures,
}

/// The dump file: a version marker plus the samples in mining order.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SampleDump {
    pub version: u32,
    pub samples: Vec<DumpedSample>,
}

impl DumpedSample {
    /// Rebuild the exact [`TrainingSample`] the mining produced.
    pub fn to_training_sample(&self) -> TrainingSample {
        let sample = TrainingSample::new(
            self.feature_row.clone(),
            self.adjustments.clone(),
            self.scene,
        )
        .with_cluster_metadata(ClusterSampleMetadata::new(
            self.capture_time_seconds,
            self.event_id.clone(),
        ))
        .with_axis_scores(self.axis_scores.clone())
        .with_sample_weight(self.sample_weight)
        .with_white_points(&self.image_features)
        .with_light(&self.image_features);
        match self.provenance.clone() {
            Some(provenance) => sample.with_provenance(provenance),
            None => sample,
        }
    }
}

/// Read a dump, refusing an unknown format version.
pub fn read_sample_dump(path: &Path) -> Result<SampleDump, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let dump: SampleDump = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if dump.version != SAMPLE_DUMP_VERSION {
        return Err(format!(
            "sample dump version {} unsupported (expected {})",
            dump.version, SAMPLE_DUMP_VERSION
        ));
    }
    Ok(dump)
}
