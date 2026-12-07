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

//! Adopting a `.lrcat` that a store already holds the photos of, without
//! importing it again.
//!
//! A store built before the source registry (migrations 0020/0021) has the
//! photos, collections and keywords but no `catalog_asset_source` rows, and
//! sync, driven by those rows, plans nothing on it. Re-importing would create
//! an asset for every image the store's paths do not cover; this module writes
//! only the registry: the source row and one link per photo matched by path as
//! the import matches it.
//!
//! The baselines are the `.lrcat`'s current values, so a later divergence reads
//! as one side changed. `baseline_exif` stays NULL: the resync fills it.

use std::collections::HashMap;

use redlnx_interop::lrcat::LrcatSnapshot;
use uuid::Uuid;

use crate::error::{CatalogError, Result};

use super::map::{AssetSourceRow, ExistingAssetIdentity, media_path_key};
use super::{flags, source};

#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceAdoptionReport {
    pub source_id: Option<Uuid>,
    pub already_registered: bool,
    /// Masters and virtual copies linked to photos the store already had.
    pub linked_masters: usize,
    pub linked_virtual_copies: usize,
    /// Catalog images whose path the store does not know. They stay unlinked:
    /// a sync offers them as new photos, for the user to accept.
    pub unmatched_images: usize,
    pub develop_parse_failures: usize,
}

/// Register `lrcat_path` as a source of the photos this store already has.
/// Idempotent: an already-registered path returns without touching anything.
pub async fn adopt_lrcat_source(
    pool: &sqlx::PgPool,
    lrcat_path: &std::path::Path,
) -> Result<SourceAdoptionReport> {
    let normalized_path = crate::path_text::canonical_path_of(lrcat_path);
    if let Some(source_id) = source::find_source_by_path(pool, &normalized_path).await? {
        return Ok(SourceAdoptionReport {
            source_id: Some(source_id),
            already_registered: true,
            ..Default::default()
        });
    }

    let path = lrcat_path.to_path_buf();
    let snapshot = tokio::task::spawn_blocking(move || {
        redlnx_interop::lrcat::load_catalog_snapshot(&path).map_err(CatalogError::LrcatRead)
    })
    .await
    .map_err(|error| CatalogError::LrcatRead(error.to_string()))??;

    let existing = source::load_existing_asset_identities(pool).await?;
    let (rows, mut report) = link_rows(&snapshot, &existing);

    let source_id = Uuid::now_v7();
    let mut tx = pool.begin().await?;
    source::insert_source(
        &mut tx,
        source_id,
        &normalized_path,
        &source::source_label(lrcat_path),
    )
    .await?;
    source::insert_asset_sources(&mut tx, source_id, &rows).await?;
    tx.commit().await?;

    report.source_id = Some(source_id);
    Ok(report)
}

/// The link rows for every image whose master path the store already knows.
/// A virtual copy links to the variant that carries its copy name, the same
/// pairing the import uses; one without a match is left to the sync.
fn link_rows(
    snapshot: &LrcatSnapshot,
    existing: &HashMap<String, ExistingAssetIdentity>,
) -> (Vec<AssetSourceRow>, SourceAdoptionReport) {
    let mut report = SourceAdoptionReport::default();
    // Serialized, not `serde_json::Value`: the parse validates, and a Value
    // tree costs ~20x its own text (measured on the sync). With one envelope
    // per photo, 290k photos stay at hundreds of megabytes, not tens of
    // gigabytes.
    let frames = super::develop_bridge::frames_by_image(&snapshot.images);
    let develop_by_image: HashMap<i64, String> = snapshot
        .develop_records
        .iter()
        .filter_map(|record| {
            let frame = frames.get(&record.image_id).copied().unwrap_or_default();
            super::develop_bridge::lrcat_develop(&record.settings_blob, frame)
                .ok()
                .map(|adjustments| {
                    (
                        record.image_id,
                        serde_json::json!({
                            "schema": "lightroom-adjustments-v1",
                            "adjustments": adjustments,
                        })
                        .to_string(),
                    )
                })
        })
        .collect();
    report.develop_parse_failures = snapshot.develop_records.len() - develop_by_image.len();

    let image_by_id: HashMap<i64, &redlnx_interop::lrcat::LrcatImageRecord> = snapshot
        .images
        .iter()
        .map(|image| (image.image_id, image))
        .collect();
    let mut used_variants: std::collections::HashSet<Uuid> = std::collections::HashSet::new();
    let mut rows = Vec::new();
    for image in &snapshot.images {
        let master = match image.master_image {
            Some(master_id) => match image_by_id.get(&master_id) {
                Some(master) => *master,
                None => {
                    report.unmatched_images += 1;
                    continue;
                }
            },
            None => image,
        };
        let identity = master
            .raw_path
            .as_deref()
            .and_then(|path| existing.get(&media_path_key(path)));
        let Some(identity) = identity else {
            report.unmatched_images += 1;
            continue;
        };
        let variant_id = match image.master_image {
            None => identity.master_variant_id,
            Some(_) => identity.virtual_variants.iter().find_map(|(label, id)| {
                (!used_variants.contains(id) && label == &image.copy_name).then_some(*id)
            }),
        };
        let Some(variant_id) = variant_id else {
            report.unmatched_images += 1;
            continue;
        };
        used_variants.insert(variant_id);
        if image.master_image.is_none() {
            report.linked_masters += 1;
        } else {
            report.linked_virtual_copies += 1;
        }
        rows.push(AssetSourceRow {
            external_image_id: image.image_id,
            external_global_id: image.external_id.clone(),
            asset_id: identity.asset_id,
            variant_id,
            observed_touch_seconds: image.touch_time_unix_seconds,
            observed_touch_count: image.touch_count,
            baseline_flags: flags::encode(
                image.rating,
                image.pick_status,
                image.color_label.as_deref(),
            ),
            baseline_metadata: serde_json::json!({
                "rating": image.rating.filter(|rating| *rating > 0),
                "pickStatus": image.pick_status.filter(|pick| *pick != 0),
                "label": image
                    .color_label
                    .as_deref()
                    .map(str::trim)
                    .filter(|label| !label.is_empty()),
            }),
            baseline_develop: develop_by_image.get(&image.image_id).cloned(),
        });
    }
    (rows, report)
}
