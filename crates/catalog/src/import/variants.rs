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

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use chrono::DateTime;
use redlnx_common::DevelopSettings;
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::collateral_path::{CollateralPlacement, photo_folder, photo_sidecar_path};
use crate::error::Result;
use crate::history_file::HistoryAssetRef;
use crate::photo_variant_file::{
    PhotoVariantChange, PhotoVariantEvent, PhotoVariantOrigin, append_photo_variant_events,
};

use super::map::VariantCarrierRow;

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct VariantCarrierReport {
    pub written: usize,
    pub deferred: usize,
}

#[derive(FromRow)]
struct ProjectedVariantRow {
    photo_path: String,
    content_fingerprint: Option<Vec<u8>>,
    variant_id: Uuid,
    kind: String,
    label: Option<String>,
    sort_order: i64,
    external_image_id: i64,
    external_global_id: Option<String>,
    observed_touch_seconds: Option<i64>,
    baseline_metadata: Option<serde_json::Value>,
    adjustments: Option<serde_json::Value>,
    master_adjustments: Option<serde_json::Value>,
}

pub(super) fn emit_imported_photo_variants(
    rows: &[VariantCarrierRow],
    source_id: Uuid,
    placement: &CollateralPlacement,
) -> Result<VariantCarrierReport> {
    let mut by_carrier: SidecarBatches = BTreeMap::new();
    for row in rows {
        let asset = HistoryAssetRef {
            content_fingerprint: None,
            raw_path_hint: row.photo_path.clone(),
        };
        let event = PhotoVariantEvent::imported(
            asset.clone(),
            row.variant_id,
            row.occurred_at,
            PhotoVariantChange::Create {
                kind: row.kind.to_string(),
                label: row.label.clone(),
                sort_order: row.sort_order,
                adjustments: row.adjustments.clone(),
                origin: PhotoVariantOrigin {
                    source: "lrcat".to_string(),
                    catalog_source_id: Some(source_id),
                    external_image_id: Some(row.external_image_id),
                    external_global_id: Some(row.external_global_id.clone()),
                    rating: row.rating,
                    color_label: row.color_label.clone(),
                    pick_status: row.pick_status,
                },
                render_version: None,
            },
        )?;
        stage(&mut by_carrier, &row.photo_path, placement, event)?;
    }
    flush(by_carrier)
}

/// Events waiting to be appended, keyed by sidecar path and carrying the photo
/// folder they came from: a folder that is not mounted right now defers instead
/// of writing collateral for media nobody can see.
type SidecarBatches = BTreeMap<PathBuf, (PathBuf, Vec<PhotoVariantEvent>)>;

fn stage(
    batches: &mut SidecarBatches,
    photo_path: &str,
    placement: &CollateralPlacement,
    event: PhotoVariantEvent,
) -> Result<()> {
    let photo_path = Path::new(photo_path);
    let folder = photo_folder(photo_path)?.to_path_buf();
    let carrier = photo_sidecar_path(photo_path, placement)?;
    batches
        .entry(carrier)
        .or_insert_with(|| (folder, Vec::new()))
        .1
        .push(event);
    Ok(())
}

fn flush(batches: SidecarBatches) -> Result<VariantCarrierReport> {
    let mut report = VariantCarrierReport::default();
    for (carrier, (folder, events)) in batches {
        if !folder.is_dir() {
            report.deferred += events.len();
            continue;
        }
        report.written += append_photo_variant_events(&carrier, &events)?.events_written;
    }
    Ok(report)
}

pub(super) async fn emit_projected_photo_variants(
    pool: &PgPool,
    source_id: Uuid,
    placement: &CollateralPlacement,
) -> Result<VariantCarrierReport> {
    emit_projected_photo_variants_for_assets(pool, source_id, &[], placement).await
}

pub(crate) async fn emit_projected_photo_variants_for_assets(
    pool: &PgPool,
    source_id: Uuid,
    asset_ids: &[Uuid],
    placement: &CollateralPlacement,
) -> Result<VariantCarrierReport> {
    let rows: Vec<ProjectedVariantRow> = sqlx::query_as(
        "SELECT raw.path AS photo_path, raw.content_fingerprint, v.id AS variant_id, \
                v.kind, v.label, \
                row_number() OVER (PARTITION BY a.id ORDER BY (v.kind = 'master') DESC, \
                    cas.external_image_id) - 1 AS sort_order, \
                cas.external_image_id, cas.external_global_id, cas.observed_touch_seconds, \
                cas.baseline_metadata, d.adjustments, master_develop.adjustments AS master_adjustments \
         FROM catalog_asset_source cas \
         JOIN asset a ON a.id = cas.asset_id \
         JOIN variant v ON v.id = cas.variant_id \
         JOIN LATERAL (SELECT f.path, f.content_fingerprint FROM file f \
              WHERE f.asset_id = a.id AND f.kind IN ('raw', 'dng', 'jpeg', 'other') \
              ORDER BY (f.id = a.primary_file_id) DESC, f.path LIMIT 1) raw ON true \
         LEFT JOIN develop d ON d.variant_id = v.id \
         LEFT JOIN LATERAL (SELECT md.adjustments FROM variant mv \
              LEFT JOIN develop md ON md.variant_id = mv.id \
              WHERE mv.asset_id = a.id AND mv.kind = 'master' ORDER BY mv.id LIMIT 1) \
              master_develop ON true \
         WHERE cas.source_id = $1 AND cas.variant_id IS NOT NULL \
           AND (cardinality($2::uuid[]) = 0 OR cas.asset_id = ANY($2)) \
           AND EXISTS (SELECT 1 FROM variant copy WHERE copy.asset_id = a.id \
                       AND copy.kind <> 'master' AND copy.deleted_ts IS NULL) \
         ORDER BY raw.path, sort_order",
    )
    .bind(source_id)
    .bind(asset_ids)
    .fetch_all(pool)
    .await?;
    let mut by_carrier: SidecarBatches = BTreeMap::new();
    for row in rows {
        let asset = HistoryAssetRef {
            content_fingerprint: row
                .content_fingerprint
                .as_deref()
                .map(redlnx_common::fingerprint::tag_fingerprint),
            raw_path_hint: row.photo_path.clone(),
        };
        let metadata = row.baseline_metadata.unwrap_or_default();
        let event = PhotoVariantEvent::imported(
            asset.clone(),
            row.variant_id,
            row.observed_touch_seconds
                .and_then(|seconds| DateTime::from_timestamp(seconds, 0))
                .unwrap_or_else(|| DateTime::from_timestamp(0, 0).expect("unix epoch")),
            PhotoVariantChange::Create {
                kind: row.kind,
                label: row.label,
                sort_order: row.sort_order.min(i32::MAX as i64) as i32,
                adjustments: envelope_adjustments(row.adjustments)
                    .or_else(|| envelope_adjustments(row.master_adjustments))
                    .unwrap_or_default(),
                origin: PhotoVariantOrigin {
                    source: "lrcat".to_string(),
                    catalog_source_id: Some(source_id),
                    external_image_id: Some(row.external_image_id),
                    external_global_id: row.external_global_id,
                    rating: metadata
                        .get("rating")
                        .and_then(serde_json::Value::as_i64)
                        .map(|value| value as i32),
                    color_label: metadata
                        .get("label")
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_string),
                    pick_status: metadata
                        .get("pickStatus")
                        .and_then(serde_json::Value::as_i64)
                        .map(|value| value as i32),
                },
                render_version: None,
            },
        )?;
        stage(&mut by_carrier, &row.photo_path, placement, event)?;
    }
    tokio::task::spawn_blocking(move || flush(by_carrier))
        .await
        .map_err(|error| {
            crate::error::CatalogError::Invalid(format!(
                "photo variant import task failed: {error}"
            ))
        })?
}

fn envelope_adjustments(value: Option<serde_json::Value>) -> Option<DevelopSettings> {
    let value = value?;
    let mut adjustments: DevelopSettings =
        serde_json::from_value(value.get("adjustments")?.clone()).ok()?;
    if !super::develop_fallback::saved_in_redlnx(&value) {
        super::develop_fallback::constrain_imported_crop(&mut adjustments);
    }
    Some(adjustments)
}
