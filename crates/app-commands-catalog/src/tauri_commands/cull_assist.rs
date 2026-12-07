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
// Contextual auto-cull assist (proposals only): read the persisted cull
// evidence for a set of photos and propose soft rejects, never act. The
// proposal is the cull verdict on that evidence, series included, so both
// surfaces agree. Photos without current evidence are counted, not measured
// here, so the UI can queue the consent-gated semantic stage.

use redlnx_engine::cull::{
    CULL_EVIDENCE_SCHEMA, CullEvidence, CullReason, CullRole, FaceStatus, judge_cull_frames,
};
use serde::Serialize;
use std::path::{Path, PathBuf};

use super::library::library_pool;

/// Share of near-black pixels from which a frame counts as very dark (a
/// concert burst in the dark, a lens cap).
const VERY_DARK_SHARE: f32 = 0.5;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoCullProposal {
    pub path: String,
    pub reject: bool,
    pub reasons: Vec<CullReason>,
    pub role: CullRole,
    /// Series shared by near-duplicate frames; `None` for singles.
    pub series: Option<u32>,
    pub series_size: u32,
    pub rank: u32,
    pub subjects: u32,
    pub very_dark: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoCullAssistReport {
    pub proposals: Vec<AutoCullProposal>,
    pub scored: usize,
    pub unscored: usize,
}

#[tauri::command]
pub async fn auto_cull_assist(paths: Vec<String>) -> Result<AutoCullAssistReport, String> {
    if paths.is_empty() {
        return Err("no photos to assist".to_string());
    }
    let pool = library_pool().await?;
    let store = redlnx_catalog::Store::new(pool);
    let rows = store
        .semantic_scores_by_paths(&paths)
        .await
        .map_err(|error| error.to_string())?;
    let photos: Vec<(PathBuf, CullEvidence)> = rows
        .into_iter()
        .filter_map(|row| {
            let evidence: CullEvidence = serde_json::from_value(row.cull_evidence?).ok()?;
            (evidence.schema == CULL_EVIDENCE_SCHEMA && evidence.face_status != FaceStatus::Error)
                .then(|| (PathBuf::from(row.path), evidence))
        })
        .collect();
    let embeddings = super::processing::cull_embeddings(&store, &paths).await;
    let inputs: Vec<(&Path, &CullEvidence, Option<&[f32]>)> = photos
        .iter()
        .map(|(path, evidence)| {
            let embedding = embeddings.get(path.to_string_lossy().as_ref());
            (path.as_path(), evidence, embedding.map(Vec::as_slice))
        })
        .collect();
    let proposals: Vec<AutoCullProposal> = judge_cull_frames(&inputs)
        .into_iter()
        .zip(&photos)
        .map(|(verdict, (path, evidence))| AutoCullProposal {
            path: path.to_string_lossy().to_string(),
            reject: verdict.role == CullRole::Reject,
            very_dark: evidence.frame.shadow_clipping >= VERY_DARK_SHARE
                || verdict.reasons.contains(&CullReason::SubjectTooDark),
            reasons: verdict.reasons,
            role: verdict.role,
            series: verdict.series,
            series_size: verdict.series_size,
            rank: verdict.rank,
            subjects: verdict.subjects,
        })
        .collect();
    let scored = proposals.len();
    Ok(AutoCullAssistReport {
        unscored: paths.len().saturating_sub(scored),
        scored,
        proposals,
    })
}
