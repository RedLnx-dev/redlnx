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

//! Pure mapping: lrcat reader output → row batches for the frozen schema.
//! No I/O here — lrcat i64 ids become uuid v7 through in-memory maps, virtual
//! copies attach to their master's asset, hierarchies are emitted parents-first
//! so FK checks pass within the ordered bulk inserts. The spine iterates the
//! full image index (developed or not); develop blobs join in where present.

use std::collections::{BTreeSet, HashMap, HashSet};

use chrono::{DateTime, Utc};
use rayon::prelude::*;
use redlnx_common::media::RENDERED_EXTENSIONS;
use redlnx_interop::lrcat::{
    LrcatCollectionTree, LrcatDevelopRecord, LrcatImageRecord, LrcatKeywordTree, LrcatStack,
    orientation_exif_from_lr_code,
};
use uuid::Uuid;

use crate::import::develop_bridge::{LrcatFrame, lrcat_develop};
use crate::import::flags;
use crate::import::reuse::{self, ExistingTrees};

pub(crate) struct AssetRow {
    pub id: Uuid,
    pub primary_file_id: Option<Uuid>,
    pub capture_ts: Option<DateTime<Utc>>,
}

pub(crate) struct ImportFileRow {
    pub id: Uuid,
    pub asset_id: Uuid,
    pub kind: &'static str,
    pub path: String,
    /// Read from the file after mapping (`import::stat_files`); none when its
    /// volume did not answer.
    pub bytes: Option<i64>,
    pub mtime: Option<DateTime<Utc>>,
}

pub(crate) struct VariantRow {
    pub id: Uuid,
    pub asset_id: Uuid,
    pub kind: &'static str,
    pub label: Option<String>,
}

#[derive(Clone)]
pub(crate) struct VariantCarrierRow {
    pub photo_path: String,
    pub variant_id: Uuid,
    pub kind: &'static str,
    pub label: Option<String>,
    pub sort_order: i32,
    pub external_image_id: i64,
    pub external_global_id: String,
    pub occurred_at: DateTime<Utc>,
    pub rating: Option<i32>,
    pub color_label: Option<String>,
    pub pick_status: Option<i32>,
    pub adjustments: redlnx_common::DevelopSettings,
}

pub(crate) struct DevelopRow {
    pub variant_id: Uuid,
    pub adjustments: serde_json::Value,
    /// Lightroom never developed the photo: its settings are not an edit.
    pub lr_untouched: bool,
}

pub(crate) struct MetadataRow {
    pub asset_id: Uuid,
    pub make: Option<String>,
    pub model: Option<String>,
    pub lens: Option<String>,
    pub focal_length: Option<f32>,
    pub iso: Option<i32>,
    pub aperture: Option<f32>,
    pub shutter_speed: Option<f32>,
    pub orientation: Option<i32>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub raw_format: Option<String>,
    pub flash: Option<bool>,
}

pub(crate) struct FlagsRow {
    pub asset_id: Uuid,
    pub flags: i32,
}

pub(crate) struct GpsRow {
    pub asset_id: Uuid,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub altitude_meters: Option<f64>,
}

pub(crate) struct NodeRow {
    pub id: Uuid,
    pub parent_id: Option<Uuid>,
    pub name: String,
}

pub(crate) struct ClosureRow {
    pub ancestor: Uuid,
    pub descendant: Uuid,
    pub depth: i32,
}

pub(crate) struct PairRow {
    pub first: Uuid,
    pub second: Uuid,
}

pub(crate) struct SmartCollectionRow {
    pub id: Uuid,
    pub parent_id: Option<Uuid>,
    pub name: String,
    pub ir: serde_json::Value,
}

pub(crate) struct StackRow {
    pub id: Uuid,
    pub pick_asset_id: Option<Uuid>,
}

pub(crate) struct AssetSourceRow {
    pub external_image_id: i64,
    pub external_global_id: String,
    pub asset_id: Uuid,
    pub variant_id: Uuid,
    pub observed_touch_seconds: Option<i64>,
    pub observed_touch_count: Option<i64>,
    pub baseline_flags: i32,
    pub baseline_metadata: serde_json::Value,
    /// The develop envelope as TEXT, cast to `jsonb` at the bind: it is carried
    /// once per photo of the catalog and never read on the way in.
    pub baseline_develop: Option<String>,
}

pub(crate) struct CollectionSourceRow {
    pub external_collection_id: i64,
    pub collection_id: Uuid,
    pub baseline_name: String,
    pub baseline_parent_external_id: Option<i64>,
}

pub(crate) struct CollectionMemberSourceRow {
    pub external_collection_id: i64,
    pub external_image_global_id: String,
    pub asset_id: Uuid,
}

#[derive(Debug, Clone)]
pub(crate) struct ExistingAssetIdentity {
    pub asset_id: Uuid,
    pub file_id: Uuid,
    pub master_variant_id: Option<Uuid>,
    pub virtual_variants: Vec<(Option<String>, Uuid)>,
}

pub(crate) fn media_path_key(path: &str) -> String {
    let normalized = path
        .trim()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_string();
    #[cfg(windows)]
    {
        normalized.to_lowercase()
    }
    #[cfg(not(windows))]
    {
        normalized
    }
}

#[derive(Debug, Clone, Copy, Default, serde::Serialize)]
pub struct ImportCounters {
    pub orphan_vc: usize,
    pub undeveloped: usize,
    pub develop_parse_failures: usize,
    pub assets_without_file: usize,
    pub assets_without_capture_time: usize,
    pub unmatched_keyword_memberships: usize,
    pub unmatched_collection_memberships: usize,
    pub unmatched_stack_members: usize,
    pub skipped_empty_stacks: usize,
    /// lrcat smart collections whose rules have no exact RedLnx facet.
    pub untranslated_smart_collections: usize,
}

pub(crate) struct MappedImport {
    pub assets: Vec<AssetRow>,
    pub files: Vec<ImportFileRow>,
    pub variants: Vec<VariantRow>,
    pub variant_carriers: Vec<VariantCarrierRow>,
    pub develops: Vec<DevelopRow>,
    pub metadata: Vec<MetadataRow>,
    pub flags: Vec<FlagsRow>,
    pub gps: Vec<GpsRow>,
    pub keywords: Vec<NodeRow>,
    pub asset_keywords: Vec<PairRow>,
    pub collections: Vec<NodeRow>,
    pub collection_closure: Vec<ClosureRow>,
    pub collection_members: Vec<PairRow>,
    pub smart_collections: Vec<SmartCollectionRow>,
    pub stacks: Vec<StackRow>,
    pub stack_members: Vec<PairRow>,
    pub asset_sources: Vec<AssetSourceRow>,
    pub collection_sources: Vec<CollectionSourceRow>,
    pub collection_member_sources: Vec<CollectionMemberSourceRow>,
    pub counters: ImportCounters,
}

pub(crate) fn map_import(
    images: &[LrcatImageRecord],
    develop_records: &[LrcatDevelopRecord],
    keyword_tree: &LrcatKeywordTree,
    lr_stacks: &[LrcatStack],
    collection_tree: &LrcatCollectionTree,
    existing_assets: &HashMap<String, ExistingAssetIdentity>,
    existing_trees: &ExistingTrees,
) -> MappedImport {
    let mut counters = ImportCounters::default();
    let mut assets = Vec::new();
    let mut files = Vec::new();
    let mut variants = Vec::new();
    let mut develop_inputs: Vec<(Uuid, &str, LrcatFrame)> = Vec::new();
    let mut metadata = Vec::new();
    let mut flags_rows = Vec::new();
    let mut gps = Vec::new();

    let blob_of_image: HashMap<i64, &str> = develop_records
        .iter()
        .map(|record| (record.image_id, record.settings_blob.as_str()))
        .collect();
    let touch_of_image: HashMap<i64, Option<i64>> = develop_records
        .iter()
        .map(|record| (record.image_id, record.touch_time_unix_seconds))
        .collect();
    let mut asset_of_image: HashMap<i64, Uuid> = HashMap::new();
    let mut variant_of_image: HashMap<i64, Uuid> = HashMap::new();
    let mut existing_of_master: HashMap<i64, ExistingAssetIdentity> = HashMap::new();
    let mut used_existing_variants = HashSet::new();

    for record in images.iter().filter(|r| r.master_image.is_none()) {
        let existing = record
            .raw_path
            .as_deref()
            .and_then(|path| existing_assets.get(&media_path_key(path)))
            .cloned();
        let asset_id = existing
            .as_ref()
            .map(|identity| identity.asset_id)
            .unwrap_or_else(Uuid::now_v7);
        asset_of_image.insert(record.image_id, asset_id);
        if let Some(identity) = existing.clone() {
            existing_of_master.insert(record.image_id, identity);
        }

        let file_id = record.raw_path.as_deref().map(|path| {
            let id = existing
                .as_ref()
                .map(|identity| identity.file_id)
                .unwrap_or_else(Uuid::now_v7);
            files.push(ImportFileRow {
                id,
                asset_id,
                kind: file_kind_from_path(path),
                path: path.to_string(),
                bytes: None,
                mtime: None,
            });
            id
        });
        if file_id.is_none() {
            counters.assets_without_file += 1;
        }
        let capture_ts = record
            .capture_date
            .as_deref()
            .and_then(redlnx_interop::lrcat::parse_capture_time);
        if capture_ts.is_none() {
            counters.assets_without_capture_time += 1;
        }
        assets.push(AssetRow {
            id: asset_id,
            primary_file_id: file_id,
            capture_ts,
        });

        let variant_id = existing
            .as_ref()
            .and_then(|identity| identity.master_variant_id)
            .unwrap_or_else(Uuid::now_v7);
        used_existing_variants.insert(variant_id);
        variants.push(VariantRow {
            id: variant_id,
            asset_id,
            kind: "master",
            label: None,
        });
        variant_of_image.insert(record.image_id, variant_id);
        queue_develop_input(
            blob_of_image.get(&record.image_id).copied(),
            variant_id,
            LrcatFrame::of(record),
            &mut develop_inputs,
            &mut counters,
        );

        if let Some(row) = metadata_row(record, asset_id) {
            metadata.push(row);
        }
        let encoded = flags::encode(
            record.rating,
            record.pick_status,
            record.color_label.as_deref(),
        );
        if encoded != 0 {
            flags_rows.push(FlagsRow {
                asset_id,
                flags: encoded,
            });
        }
        if record.gps_latitude.is_some() || record.gps_longitude.is_some() {
            gps.push(GpsRow {
                asset_id,
                lat: record.gps_latitude,
                lon: record.gps_longitude,
                altitude_meters: record.gps_altitude_meters,
            });
        }
    }

    for record in images.iter() {
        let Some(master_image) = record.master_image else {
            continue;
        };
        let Some(&asset_id) = asset_of_image.get(&master_image) else {
            counters.orphan_vc += 1;
            continue;
        };
        asset_of_image.insert(record.image_id, asset_id);

        let variant_id = existing_of_master
            .get(&master_image)
            .and_then(|identity| {
                identity.virtual_variants.iter().find_map(|(label, id)| {
                    (!used_existing_variants.contains(id) && label == &record.copy_name)
                        .then_some(*id)
                })
            })
            .unwrap_or_else(Uuid::now_v7);
        used_existing_variants.insert(variant_id);
        variants.push(VariantRow {
            id: variant_id,
            asset_id,
            kind: "virtual_copy",
            label: record.copy_name.clone(),
        });
        variant_of_image.insert(record.image_id, variant_id);
        queue_develop_input(
            blob_of_image.get(&record.image_id).copied(),
            variant_id,
            LrcatFrame::of(record),
            &mut develop_inputs,
            &mut counters,
        );
    }

    let untouched_variants: HashSet<Uuid> = develop_records
        .iter()
        .filter(|record| record.has_develop_adjustments == Some(false))
        .filter_map(|record| variant_of_image.get(&record.image_id).copied())
        .collect();
    // parse_adjustments dominates the import wall-clock (measured: ~68% in
    // release at 100k) and is pure — parallelize it, keeping variant order.
    let parsed: Vec<Option<DevelopRow>> = develop_inputs
        .par_iter()
        .map(|&(variant_id, blob, frame)| {
            lrcat_develop(blob, frame)
                .ok()
                .map(|adjustments| DevelopRow {
                    variant_id,
                    adjustments: serde_json::json!({
                        "schema": "lightroom-adjustments-v1",
                        "adjustments": adjustments,
                    }),
                    lr_untouched: untouched_variants.contains(&variant_id),
                })
        })
        .collect();
    counters.develop_parse_failures = parsed.iter().filter(|row| row.is_none()).count();
    let develops: Vec<DevelopRow> = parsed.into_iter().flatten().collect();
    let adjustments_by_variant: HashMap<Uuid, redlnx_common::DevelopSettings> = develops
        .iter()
        .filter_map(|row| {
            serde_json::from_value(
                row.adjustments
                    .get("adjustments")
                    .cloned()
                    .unwrap_or(serde_json::Value::Null),
            )
            .ok()
            .map(|adjustments| (row.variant_id, adjustments))
        })
        .collect();
    let master_ids_with_copies: HashSet<i64> = images
        .iter()
        .filter_map(|record| record.master_image)
        .collect();
    let master_path: HashMap<i64, &str> = images
        .iter()
        .filter(|record| record.master_image.is_none())
        .filter_map(|record| Some((record.image_id, record.raw_path.as_deref()?)))
        .collect();
    let master_adjustments: HashMap<i64, redlnx_common::DevelopSettings> = images
        .iter()
        .filter(|record| record.master_image.is_none())
        .filter_map(|record| {
            let variant_id = variant_of_image.get(&record.image_id)?;
            Some((
                record.image_id,
                adjustments_by_variant
                    .get(variant_id)
                    .cloned()
                    .unwrap_or_default(),
            ))
        })
        .collect();
    let mut next_order: HashMap<i64, i32> = HashMap::new();
    let variant_carriers = images
        .iter()
        .filter_map(|record| {
            let master_id = record.master_image.unwrap_or(record.image_id);
            if !master_ids_with_copies.contains(&master_id) {
                return None;
            }
            let variant_id = *variant_of_image.get(&record.image_id)?;
            let order = if record.master_image.is_none() {
                0
            } else {
                let order = next_order.entry(master_id).or_insert(0);
                *order = order.saturating_add(1);
                *order
            };
            let occurred_at = record
                .touch_time_unix_seconds
                .or_else(|| touch_of_image.get(&record.image_id).copied().flatten())
                .and_then(|seconds| DateTime::from_timestamp(seconds, 0))
                .unwrap_or_else(|| DateTime::from_timestamp(0, 0).expect("unix epoch"));
            Some(VariantCarrierRow {
                photo_path: master_path.get(&master_id)?.to_string(),
                variant_id,
                kind: if record.master_image.is_some() {
                    "virtual_copy"
                } else {
                    "master"
                },
                label: record.copy_name.clone(),
                sort_order: order,
                external_image_id: record.image_id,
                external_global_id: record.external_id.clone(),
                occurred_at,
                rating: record.rating.map(i32::from),
                color_label: record.color_label.clone(),
                pick_status: record.pick_status.map(i32::from),
                adjustments: adjustments_by_variant
                    .get(&variant_id)
                    .cloned()
                    .unwrap_or_else(|| {
                        master_adjustments
                            .get(&master_id)
                            .cloned()
                            .unwrap_or_default()
                    }),
            })
        })
        .collect();

    let (keywords, keyword_uuid_of) =
        map_hierarchy(&keyword_tree.keywords, &existing_trees.keywords);
    let asset_keywords = map_memberships(
        keyword_tree
            .memberships
            .iter()
            .map(|&(image, tag)| (tag, image)),
        &keyword_uuid_of,
        &asset_of_image,
        &mut counters.unmatched_keyword_memberships,
    );

    let (collections, collection_uuid_of) =
        map_hierarchy(&collection_tree.collections, &existing_trees.collections);
    let mut collection_closure = closure_rows(&collection_tree.collections, &collection_uuid_of);
    let collection_members = map_memberships(
        collection_tree.memberships.iter().copied(),
        &collection_uuid_of,
        &asset_of_image,
        &mut counters.unmatched_collection_memberships,
    );

    let smart_collections: Vec<SmartCollectionRow> = collection_tree
        .smart_collections
        .iter()
        .filter_map(|smart| {
            let ir = crate::import::smart_rules::smart_collection_ir(smart);
            if ir.is_none() {
                counters.untranslated_smart_collections += 1;
            }
            Some(SmartCollectionRow {
                id: Uuid::now_v7(),
                parent_id: smart
                    .parent
                    .and_then(|parent| collection_uuid_of.get(&parent).copied()),
                name: smart.name.clone(),
                ir: ir?,
            })
        })
        .collect();
    // A smart collection sits in its lrcat collection set: its closure is itself
    // plus every ancestor of that set.
    for smart in &smart_collections {
        collection_closure.push(ClosureRow {
            ancestor: smart.id,
            descendant: smart.id,
            depth: 0,
        });
        if let Some(parent_id) = smart.parent_id {
            let above: Vec<ClosureRow> = collection_closure
                .iter()
                .filter(|row| row.descendant == parent_id)
                .map(|row| ClosureRow {
                    ancestor: row.ancestor,
                    descendant: smart.id,
                    depth: row.depth + 1,
                })
                .collect();
            collection_closure.extend(above);
        }
    }

    let mut stacks = Vec::new();
    let mut stack_members = Vec::new();
    let mut used_existing_stacks = HashSet::new();
    for lr_stack in lr_stacks {
        let mut member_assets = Vec::new();
        let mut seen = HashSet::new();
        for &(image_id, _position) in &lr_stack.members {
            match asset_of_image.get(&image_id) {
                Some(&asset_id) => {
                    if seen.insert(asset_id) {
                        member_assets.push(asset_id);
                    }
                }
                None => counters.unmatched_stack_members += 1,
            }
        }
        if member_assets.is_empty() {
            counters.skipped_empty_stacks += 1;
            continue;
        }
        let stack_id = existing_trees
            .stacks
            .get(&member_assets.iter().copied().collect::<BTreeSet<_>>())
            .copied()
            .filter(|candidate| !used_existing_stacks.contains(candidate))
            .unwrap_or_else(Uuid::now_v7);
        used_existing_stacks.insert(stack_id);
        stacks.push(StackRow {
            id: stack_id,
            pick_asset_id: member_assets.first().copied(),
        });
        stack_members.extend(member_assets.into_iter().map(|asset_id| PairRow {
            first: stack_id,
            second: asset_id,
        }));
    }

    let develop_by_variant: HashMap<Uuid, String> = develops
        .iter()
        .map(|row| (row.variant_id, row.adjustments.to_string()))
        .collect();
    let asset_sources = images
        .iter()
        .filter_map(|record| {
            let variant_id = *variant_of_image.get(&record.image_id)?;
            Some(AssetSourceRow {
                external_image_id: record.image_id,
                external_global_id: record.external_id.clone(),
                asset_id: *asset_of_image.get(&record.image_id)?,
                variant_id,
                observed_touch_seconds: record
                    .touch_time_unix_seconds
                    .or_else(|| touch_of_image.get(&record.image_id).copied().flatten()),
                observed_touch_count: record.touch_count,
                baseline_flags: flags::encode(
                    record.rating,
                    record.pick_status,
                    record.color_label.as_deref(),
                ),
                baseline_metadata: serde_json::json!({
                    "rating": record.rating.filter(|rating| *rating > 0),
                    "pickStatus": record.pick_status.filter(|pick| *pick != 0),
                    "label": record.color_label.as_deref().map(str::trim)
                        .filter(|label| !label.is_empty()),
                }),
                baseline_develop: develop_by_variant.get(&variant_id).cloned(),
            })
        })
        .collect();
    let collection_sources = collection_tree
        .collections
        .iter()
        .map(|(external_collection_id, _, _)| CollectionSourceRow {
            external_collection_id: *external_collection_id,
            collection_id: collection_uuid_of[external_collection_id],
            baseline_name: collection_tree
                .collections
                .iter()
                .find(|(id, _, _)| id == external_collection_id)
                .map(|(_, _, name)| name.clone())
                .unwrap_or_default(),
            baseline_parent_external_id: collection_tree
                .collections
                .iter()
                .find(|(id, _, _)| id == external_collection_id)
                .and_then(|(_, parent, _)| *parent),
        })
        .collect();
    let global_of_image: HashMap<i64, String> = images
        .iter()
        .map(|record| (record.image_id, record.external_id.clone()))
        .collect();
    let master_of_image: HashMap<i64, i64> = images
        .iter()
        .map(|record| {
            (
                record.image_id,
                record.master_image.unwrap_or(record.image_id),
            )
        })
        .collect();
    let collection_member_sources = collection_tree
        .memberships
        .iter()
        .filter_map(|(external_collection_id, image_id)| {
            let master_id = master_of_image.get(image_id).copied().unwrap_or(*image_id);
            Some(CollectionMemberSourceRow {
                external_collection_id: *external_collection_id,
                external_image_global_id: global_of_image.get(&master_id)?.clone(),
                asset_id: *asset_of_image.get(&master_id)?,
            })
        })
        .collect();

    MappedImport {
        assets,
        files,
        variants,
        variant_carriers,
        develops,
        metadata,
        flags: flags_rows,
        gps,
        keywords,
        asset_keywords,
        collections,
        collection_closure,
        collection_members,
        smart_collections,
        stacks,
        stack_members,
        asset_sources,
        collection_sources,
        collection_member_sources,
        counters,
    }
}

fn queue_develop_input<'blob>(
    settings_blob: Option<&'blob str>,
    variant_id: Uuid,
    frame: LrcatFrame,
    develop_inputs: &mut Vec<(Uuid, &'blob str, LrcatFrame)>,
    counters: &mut ImportCounters,
) {
    match settings_blob {
        Some(blob) => develop_inputs.push((variant_id, blob, frame)),
        None => counters.undeveloped += 1,
    }
}

/// Degenerate catalogs without an image table yield an empty image index; the
/// develop records still identify their images, so the import synthesizes the
/// index from them instead of silently importing nothing.
pub(crate) fn fallback_index_from_develop_records(
    develop_records: &[LrcatDevelopRecord],
) -> Vec<LrcatImageRecord> {
    develop_records
        .iter()
        .map(|record| LrcatImageRecord {
            external_id: format!("local:{}", record.image_id),
            image_id: record.image_id,
            master_image: record.master_image,
            copy_name: record.copy_name.clone(),
            raw_path: record.raw_path.clone(),
            folder_external_id: None,
            rating: record.rating,
            color_label: record.color_label.clone(),
            pick_status: record.pick_status,
            file_format: None,
            orientation: None,
            file_width: None,
            file_height: None,
            camera_make: record.camera_make.clone(),
            camera_model: record.camera_model.clone(),
            // The develop-record fallback harvests no lens: it exists for a
            // catalog whose image table is unreadable, and reads only what that
            // query already carries.
            lens: None,
            iso: record.iso,
            focal_length: record.focal_length,
            aperture: record.aperture,
            exposure_time: record.exposure_time,
            capture_date: record.capture_date.clone(),
            gps_latitude: record.gps_latitude,
            gps_longitude: record.gps_longitude,
            // Same reason as `lens`: this fallback reads only what the
            // develop-record query already carries.
            gps_altitude_meters: None,
            flash: None,
            touch_time_unix_seconds: record.touch_time_unix_seconds,
            touch_count: None,
        })
        .collect()
}

/// The `metadata` row an lrcat image maps to, or `None` when it carries
/// nothing. Shared with the resync planner so the lrcat → column conversions
/// (ISO clamp, orientation code, dimension narrowing) live in one place.
pub(super) fn metadata_row(record: &LrcatImageRecord, asset_id: Uuid) -> Option<MetadataRow> {
    let row = MetadataRow {
        asset_id,
        make: record.camera_make.clone(),
        model: record.camera_model.clone(),
        lens: record.lens.clone(),
        focal_length: record.focal_length,
        iso: record.iso.map(|iso| iso.min(i32::MAX as u32) as i32),
        aperture: record.aperture,
        shutter_speed: record.exposure_time,
        orientation: record
            .orientation
            .as_deref()
            .and_then(orientation_exif_from_lr_code),
        width: record
            .file_width
            .map(|value| value.min(i32::MAX as i64) as i32),
        height: record
            .file_height
            .map(|value| value.min(i32::MAX as i64) as i32),
        raw_format: record.file_format.clone(),
        flash: record.flash,
    };
    let has_any = row.make.is_some()
        || row.model.is_some()
        || row.lens.is_some()
        || row.focal_length.is_some()
        || row.iso.is_some()
        || row.aperture.is_some()
        || row.shutter_speed.is_some()
        || row.orientation.is_some()
        || row.width.is_some()
        || row.height.is_some()
        || row.raw_format.is_some()
        || row.flash.is_some();
    has_any.then_some(row)
}

/// Map an lrcat `(id, parent, name)` hierarchy to uuid rows, parents emitted
/// before children (FK-safe for ordered inserts). A node the store already holds
/// at the same root→leaf path keeps that uuid (`reuse`); a cycle would starve
/// the sweep, so leftovers are emitted as roots rather than dropped.
fn map_hierarchy(
    nodes: &[(i64, Option<i64>, String)],
    existing: &HashMap<Vec<String>, Uuid>,
) -> (Vec<NodeRow>, HashMap<i64, Uuid>) {
    let paths = reuse::paths_by_node(nodes);
    let mut taken: HashSet<Uuid> = HashSet::new();
    let mut uuid_of: HashMap<i64, Uuid> = HashMap::with_capacity(nodes.len());
    for &(id, _, _) in nodes {
        let node_id = paths
            .get(&id)
            .and_then(|path| existing.get(path).copied())
            .filter(|candidate| !taken.contains(candidate))
            .unwrap_or_else(Uuid::now_v7);
        taken.insert(node_id);
        uuid_of.insert(id, node_id);
    }

    let mut rows = Vec::with_capacity(nodes.len());
    let mut emitted: HashSet<i64> = HashSet::new();
    let mut pending: Vec<&(i64, Option<i64>, String)> = nodes.iter().collect();
    while !pending.is_empty() {
        let before = pending.len();
        pending.retain(|&&(id, parent, ref name)| {
            let ready = parent.is_none_or(|p| emitted.contains(&p));
            if ready {
                rows.push(NodeRow {
                    id: uuid_of[&id],
                    parent_id: parent.map(|p| uuid_of[&p]),
                    name: name.clone(),
                });
                emitted.insert(id);
            }
            !ready
        });
        if pending.len() == before {
            for &(id, _, ref name) in pending.drain(..) {
                rows.push(NodeRow {
                    id: uuid_of[&id],
                    parent_id: None,
                    name: name.clone(),
                });
            }
        }
    }

    (rows, uuid_of)
}

fn closure_rows(
    nodes: &[(i64, Option<i64>, String)],
    uuid_of: &HashMap<i64, Uuid>,
) -> Vec<ClosureRow> {
    let parent_of: HashMap<i64, Option<i64>> =
        nodes.iter().map(|&(id, parent, _)| (id, parent)).collect();

    let mut rows = Vec::new();
    for &(id, _, _) in nodes {
        let descendant = uuid_of[&id];
        let mut current = id;
        let mut depth = 0;
        let mut visited = HashSet::new();
        loop {
            rows.push(ClosureRow {
                ancestor: uuid_of[&current],
                descendant,
                depth,
            });
            visited.insert(current);
            match parent_of.get(&current).copied().flatten() {
                Some(parent) if !visited.contains(&parent) => {
                    current = parent;
                    depth += 1;
                }
                _ => break,
            }
        }
    }
    rows
}

fn map_memberships(
    pairs: impl Iterator<Item = (i64, i64)>,
    node_uuid_of: &HashMap<i64, Uuid>,
    asset_of_image: &HashMap<i64, Uuid>,
    unmatched: &mut usize,
) -> Vec<PairRow> {
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    for (node_id, image_id) in pairs {
        match (node_uuid_of.get(&node_id), asset_of_image.get(&image_id)) {
            (Some(&node), Some(&asset)) => {
                if seen.insert((node, asset)) {
                    rows.push(PairRow {
                        first: node,
                        second: asset,
                    });
                }
            }
            _ => *unmatched += 1,
        }
    }
    rows
}

pub(crate) fn file_kind_from_path(path: &str) -> &'static str {
    let extension = path
        .rsplit(['/', '\\'])
        .next()
        .and_then(|name| name.rsplit_once('.'))
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "dng" => "dng",
        // A rendered photo is display-referred like a JPEG; a RAW it is not.
        rendered if RENDERED_EXTENSIONS.contains(&rendered) => "jpeg",
        "mp4" | "mov" | "avi" | "m4v" | "mts" | "m2t" | "m2ts" | "mpg" | "mpeg" | "3gp"
        | "3gpp" | "wmv" | "mkv" => "video",
        "psd" | "psb" => "other",
        _ => "raw",
    }
}

#[cfg(test)]
#[path = "map_tests.rs"]
mod tests;
