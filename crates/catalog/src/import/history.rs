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

//! Optional lrcat-history preflight and canonical import stage.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use uuid::Uuid;

use crate::collateral_path::{CollateralPlacement, photo_sidecar_path};
use crate::error::{CatalogError, Result};
use crate::history::{HistoryTarget, load_source_history_targets, project_source_history};
use crate::history_file::{
    HistorySource, HistoryStep, HistoryStepInput, append_history_steps, decode_staged_steps,
    encode_staged_steps,
};

pub const HISTORY_CONFIRM_STEPS: u64 = 1_000_000;
pub const HISTORY_CONFIRM_SOURCE_BYTES: u64 = 1024 * 1024 * 1024;

#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LrcatImportOptions {
    #[serde(default)]
    pub include_history: bool,
    #[serde(default)]
    pub confirm_large_history: bool,
}

#[derive(Debug, Clone, Copy, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LrcatHistoryPreflight {
    pub available: bool,
    pub steps: u64,
    pub images: u64,
    pub stored_bytes: u64,
    pub big_data_steps: u64,
    pub threshold_steps: u64,
    pub threshold_bytes: u64,
    pub requires_confirmation: bool,
}

#[derive(Debug, Clone, Copy, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LrcatHistoryImportReport {
    pub scanned_steps: u64,
    pub stored_bytes: u64,
    pub decoded_bytes: u64,
    pub steps_written: usize,
    pub carrier_files: usize,
    pub carrier_bytes: u64,
    pub projected_steps: usize,
}

pub fn inspect_lrcat_history(path: &Path) -> Result<LrcatHistoryPreflight> {
    let summary = redlnx_interop::lrcat::inspect_history(path).map_err(CatalogError::LrcatRead)?;
    Ok(preflight(summary))
}

pub(crate) fn inspect_lrcat_history_for_images(
    path: &Path,
    image_ids: &[i64],
) -> Result<LrcatHistoryPreflight> {
    let summary = redlnx_interop::lrcat::inspect_history_for_images(path, image_ids)
        .map_err(CatalogError::LrcatRead)?;
    Ok(preflight(summary))
}

pub(crate) fn enforce_confirmation(
    preflight: LrcatHistoryPreflight,
    options: LrcatImportOptions,
) -> Result<()> {
    if preflight.requires_confirmation && !options.confirm_large_history {
        return Err(CatalogError::HistoryConfirmationRequired {
            steps: preflight.steps,
            stored_bytes: preflight.stored_bytes,
        });
    }
    Ok(())
}

pub(crate) async fn import_source_history(
    pool: &sqlx::PgPool,
    lrcat_path: &Path,
    source_id: Uuid,
    expected: LrcatHistoryPreflight,
    placement: &CollateralPlacement,
) -> Result<LrcatHistoryImportReport> {
    let targets = load_source_history_targets(pool, source_id).await?;
    let image_ids: Vec<i64> = targets.keys().copied().collect();
    let path = lrcat_path.to_path_buf();
    let placement = placement.clone();
    let staged =
        tokio::task::spawn_blocking(move || stage_history(&path, source_id, &targets, &placement))
            .await
            .map_err(|error| {
                CatalogError::Invalid(format!("history import task failed: {error}"))
            })??;
    if staged.scan.steps != expected.steps || staged.scan.stored_bytes != expected.stored_bytes {
        return Err(CatalogError::Invalid(format!(
            "Lightroom history changed after preflight: expected {} steps/{} bytes, read {} steps/{} bytes",
            expected.steps, expected.stored_bytes, staged.scan.steps, staged.scan.stored_bytes
        )));
    }
    let targets = load_source_history_targets(pool, source_id).await?;
    if targets.len() != image_ids.len() {
        return Err(CatalogError::Invalid(
            "catalog source identity changed during history import".to_string(),
        ));
    }
    let projection =
        project_source_history(pool, source_id, &staged.carrier_paths, &targets).await?;
    Ok(LrcatHistoryImportReport {
        scanned_steps: staged.scan.steps,
        stored_bytes: staged.scan.stored_bytes,
        decoded_bytes: staged.scan.decoded_bytes,
        steps_written: staged.steps_written,
        carrier_files: projection.files,
        carrier_bytes: staged.carrier_bytes,
        projected_steps: projection.steps,
    })
}

struct StagedHistory {
    scan: redlnx_interop::lrcat::LrcatHistoryScan,
    carrier_paths: Vec<PathBuf>,
    steps_written: usize,
    carrier_bytes: u64,
}

struct CarrierStager {
    temp: tempfile::TempDir,
    spools: HashMap<PathBuf, PathBuf>,
}

impl CarrierStager {
    fn new() -> Result<Self> {
        Ok(Self {
            temp: tempfile::tempdir()?,
            spools: HashMap::new(),
        })
    }

    fn push(&mut self, carrier: PathBuf, steps: &[HistoryStep]) -> Result<()> {
        let next = self.spools.len();
        let spool = self
            .spools
            .entry(carrier)
            .or_insert_with(|| self.temp.path().join(format!("{next}.steps")));
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(spool)?;
        file.write_all(&encode_staged_steps(steps)?)?;
        Ok(())
    }

    fn commit(self) -> Result<(Vec<PathBuf>, usize, u64)> {
        let mut entries: Vec<_> = self.spools.into_iter().collect();
        entries.sort_by(|left, right| left.0.cmp(&right.0));
        let mut paths = Vec::with_capacity(entries.len());
        let mut steps_written = 0;
        let mut carrier_bytes = 0_u64;
        for (carrier, spool) in entries {
            let steps = decode_staged_steps(&std::fs::read(spool)?)?;
            let report = append_history_steps(&carrier, &steps)?;
            steps_written += report.steps_written;
            carrier_bytes = carrier_bytes.saturating_add(report.file_bytes);
            paths.push(carrier);
        }
        Ok((paths, steps_written, carrier_bytes))
    }
}

fn stage_history(
    lrcat_path: &Path,
    source_id: Uuid,
    targets: &HashMap<i64, HistoryTarget>,
    placement: &CollateralPlacement,
) -> Result<StagedHistory> {
    let mut image_ids: Vec<i64> = targets.keys().copied().collect();
    image_ids.sort_unstable();
    let frames = super::develop_bridge::frames_by_image(
        &redlnx_interop::lrcat::load_image_index(lrcat_path).map_err(CatalogError::LrcatRead)?,
    );
    let mut stager = CarrierStager::new()?;
    let mut current_image = None;
    let mut pending = Vec::new();
    let mut parent_step_id = None;
    let scan = redlnx_interop::lrcat::scan_history_steps_for_images(
        lrcat_path,
        &image_ids,
        |source_step| {
            // Non-develop history entries (such as external editor round-trips
            // or video imports) carry an empty blob; the scan already counted
            // them for preflight parity, so skip staging without breaking the
            // parent chain.
            if source_step.settings_blob.trim().is_empty() {
                return Ok(());
            }
            if current_image != Some(source_step.image_id) {
                flush_image(current_image, &mut pending, targets, &mut stager, placement)
                    .map_err(|error| error.to_string())?;
                current_image = Some(source_step.image_id);
                parent_step_id = None;
            }
            let target = targets.get(&source_step.image_id).ok_or_else(|| {
                format!(
                    "History image {} has no imported source identity",
                    source_step.image_id
                )
            })?;
            let frame = frames
                .get(&source_step.image_id)
                .copied()
                .unwrap_or_default();
            let adjustments =
                super::develop_bridge::lrcat_develop(&source_step.settings_blob, frame).map_err(
                    |error| {
                        format!(
                            "History step {} adjustments failed to parse: {error}",
                            source_step.external_id
                        )
                    },
                )?;
            let step = HistoryStep::from_input(HistoryStepInput {
                external_step_id: Some(source_step.external_id),
                parent_step_id: parent_step_id.clone(),
                origin_source_id: Some(source_id),
                asset: target.asset.clone(),
                variant: target.variant.clone(),
                occurred_at: source_step.occurred_at,
                sequence: source_step.id_local,
                source: HistorySource::ImportLr,
                label: source_step.label,
                source_digest: source_step.digest,
                source_has_big_data: source_step.has_big_data,
                adjustments,
            })
            .map_err(|error| error.to_string())?;
            parent_step_id = Some(step.step_id.clone());
            pending.push(step);
            Ok(())
        },
    )
    .map_err(CatalogError::LrcatRead)?;
    flush_image(current_image, &mut pending, targets, &mut stager, placement)?;
    let (carrier_paths, steps_written, carrier_bytes) = stager.commit()?;
    Ok(StagedHistory {
        scan,
        carrier_paths,
        steps_written,
        carrier_bytes,
    })
}

fn flush_image(
    image_id: Option<i64>,
    pending: &mut Vec<HistoryStep>,
    targets: &HashMap<i64, HistoryTarget>,
    stager: &mut CarrierStager,
    placement: &CollateralPlacement,
) -> Result<()> {
    let Some(image_id) = image_id else {
        return Ok(());
    };
    if pending.is_empty() {
        return Ok(());
    }
    let target = targets
        .get(&image_id)
        .ok_or_else(|| CatalogError::Invalid(format!("History image {image_id} has no target")))?;
    let carrier = photo_sidecar_path(Path::new(&target.asset.raw_path_hint), placement)?;
    stager.push(carrier, pending)?;
    pending.clear();
    Ok(())
}

fn preflight(summary: redlnx_interop::lrcat::LrcatHistorySummary) -> LrcatHistoryPreflight {
    LrcatHistoryPreflight {
        available: summary.available,
        steps: summary.steps,
        images: summary.images,
        stored_bytes: summary.stored_bytes,
        big_data_steps: summary.big_data_steps,
        threshold_steps: HISTORY_CONFIRM_STEPS,
        threshold_bytes: HISTORY_CONFIRM_SOURCE_BYTES,
        requires_confirmation: summary.steps > HISTORY_CONFIRM_STEPS
            || summary.stored_bytes > HISTORY_CONFIRM_SOURCE_BYTES,
    }
}
