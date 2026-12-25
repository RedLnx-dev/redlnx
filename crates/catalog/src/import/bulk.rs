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

//! Batched inserts: multi-row `INSERT ... VALUES` via `QueryBuilder`, chunked
//! to stay far below the 65535 bind-parameter limit. One statement per chunk
//! (each statement is atomic); no per-row round-trips.

use std::collections::HashMap;

use sqlx::{PgConnection, Postgres, QueryBuilder};
use uuid::Uuid;

use crate::error::Result;
use crate::import::iptc::IptcRow;
use crate::import::map::{
    AssetRow, ClosureRow, DevelopRow, FlagsRow, GpsRow, ImportFileRow, MetadataRow, NodeRow,
    PairRow, SmartCollectionRow, StackRow, VariantRow,
};
use crate::iptc::{index_columns, sanitize_fields};

const CHUNK: usize = 1000;

macro_rules! bulk_insert_fn {
    ($name:ident, $row:ty, $sql:expr, |$b:ident, $r:ident| $body:block) => {
        pub(crate) async fn $name(connection: &mut PgConnection, rows: &[$row]) -> Result<()> {
            for chunk in rows.chunks(CHUNK) {
                let mut builder: QueryBuilder<Postgres> = QueryBuilder::new($sql);
                builder.push_values(chunk, |mut $b, $r| $body);
                builder.push(" ON CONFLICT DO NOTHING");
                builder.build().execute(&mut *connection).await?;
            }
            Ok(())
        }
    };
}

bulk_insert_fn!(
    insert_assets,
    AssetRow,
    "INSERT INTO asset (id, primary_file_id, capture_ts) ",
    |b, r| {
        b.push_bind(r.id)
            .push_bind(r.primary_file_id)
            .push_bind(r.capture_ts);
    }
);

bulk_insert_fn!(
    insert_files,
    ImportFileRow,
    "INSERT INTO file (id, asset_id, kind, path, bytes, mtime) ",
    |b, r| {
        b.push_bind(r.id)
            .push_bind(r.asset_id)
            .push_bind(r.kind)
            .push_bind(&r.path)
            .push_bind(r.bytes)
            .push_bind(r.mtime);
    }
);

bulk_insert_fn!(
    insert_variants,
    VariantRow,
    "INSERT INTO variant (id, asset_id, kind, label) ",
    |b, r| {
        b.push_bind(r.id)
            .push_bind(r.asset_id)
            .push_bind(r.kind)
            .push_bind(&r.label);
    }
);

bulk_insert_fn!(
    insert_develops,
    DevelopRow,
    "INSERT INTO develop (variant_id, adjustments, lr_untouched) ",
    |b, r| {
        b.push_bind(r.variant_id)
            .push_bind(&r.adjustments)
            .push_bind(r.lr_untouched);
    }
);

bulk_insert_fn!(
    insert_metadata,
    MetadataRow,
    "INSERT INTO metadata (asset_id, make, model, lens, focal_length, iso, aperture, shutter_speed, orientation, width, height, raw_format, flash) ",
    |b, r| {
        b.push_bind(r.asset_id)
            .push_bind(&r.make)
            .push_bind(&r.model)
            .push_bind(&r.lens)
            .push_bind(r.focal_length)
            .push_bind(r.iso)
            .push_bind(r.aperture)
            .push_bind(r.shutter_speed)
            .push_bind(r.orientation)
            .push_bind(r.width)
            .push_bind(r.height)
            .push_bind(&r.raw_format)
            .push_bind(r.flash);
    }
);

bulk_insert_fn!(
    insert_ratings_flags,
    FlagsRow,
    "INSERT INTO ratings_flags (asset_id, flags) ",
    |b, r| {
        b.push_bind(r.asset_id).push_bind(r.flags);
    }
);

bulk_insert_fn!(
    insert_gps,
    GpsRow,
    "INSERT INTO gps (asset_id, lat, lon, altitude_meters) ",
    |b, r| {
        b.push_bind(r.asset_id)
            .push_bind(r.lat)
            .push_bind(r.lon)
            .push_bind(r.altitude_meters);
    }
);

pub(crate) async fn insert_iptc(connection: &mut PgConnection, rows: &[IptcRow]) -> Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    for chunk in rows.chunks(CHUNK) {
        let mut ids = Vec::with_capacity(chunk.len());
        let mut jsons = Vec::with_capacity(chunk.len());
        let mut search_texts = Vec::with_capacity(chunk.len());
        let mut creators = Vec::with_capacity(chunk.len());
        let mut cities = Vec::with_capacity(chunk.len());
        let mut captions = Vec::with_capacity(chunk.len());
        let mut copyrights = Vec::with_capacity(chunk.len());
        for row in chunk {
            let clean = sanitize_fields(&row.fields);
            if clean.is_empty() {
                continue;
            }
            let cols = index_columns(&clean);
            ids.push(row.asset_id);
            jsons.push(serde_json::to_value(&clean)?);
            search_texts.push(cols.search_text);
            creators.push(cols.creator);
            cities.push(cols.city);
            captions.push(cols.caption);
            copyrights.push(cols.copyright);
        }
        if ids.is_empty() {
            continue;
        }
        sqlx::query(
            "INSERT INTO iptc (asset_id, fields, search_text, creator, city, caption, copyright, in_xmp) \
             SELECT v.asset_id, v.fields, \
                    normalize(v.search_text, NFC), normalize(v.creator, NFC), \
                    normalize(v.city, NFC), normalize(v.caption, NFC), \
                    normalize(v.copyright, NFC), false \
             FROM unnest($1::uuid[], $2::jsonb[], $3::text[], $4::text[], $5::text[], $6::text[], $7::text[]) \
                  AS v(asset_id, fields, search_text, creator, city, caption, copyright) \
             ON CONFLICT DO NOTHING",
        )
        .bind(&ids)
        .bind(&jsons)
        .bind(&search_texts)
        .bind(&creators)
        .bind(&cities)
        .bind(&captions)
        .bind(&copyrights)
        .execute(&mut *connection)
        .await?;
    }
    Ok(())
}

/// Seed `catalog_asset_source.baseline_iptc` for all master images of an import
/// (using `{}` for images without structured IPTC) so subsequent syncs have a
/// three-way baseline from the start.
pub(crate) async fn seed_iptc_baselines(
    connection: &mut PgConnection,
    source_id: Uuid,
    master_image_ids: &[i64],
    iptc_rows: &[IptcRow],
) -> Result<()> {
    if master_image_ids.is_empty() {
        return Ok(());
    }
    let mut by_image: HashMap<i64, serde_json::Value> = HashMap::with_capacity(iptc_rows.len());
    for row in iptc_rows {
        let clean = sanitize_fields(&row.fields);
        if !clean.is_empty() {
            by_image.insert(row.external_image_id, serde_json::to_value(&clean)?);
        }
    }
    let empty = serde_json::json!({});
    for chunk in master_image_ids.chunks(CHUNK) {
        let baselines: Vec<serde_json::Value> = chunk
            .iter()
            .map(|id| by_image.get(id).cloned().unwrap_or_else(|| empty.clone()))
            .collect();
        sqlx::query(
            "UPDATE catalog_asset_source AS cas \
             SET baseline_iptc = fresh.baseline \
             FROM unnest($2::bigint[], $3::jsonb[]) AS fresh(external_image_id, baseline) \
             WHERE cas.source_id = $1 AND cas.external_image_id = fresh.external_image_id",
        )
        .bind(source_id)
        .bind(chunk)
        .bind(&baselines)
        .execute(&mut *connection)
        .await?;
    }
    Ok(())
}

bulk_insert_fn!(
    insert_keywords,
    NodeRow,
    "INSERT INTO keyword (id, parent_id, name) ",
    |b, r| {
        b.push_bind(r.id).push_bind(r.parent_id).push_bind(&r.name);
    }
);

bulk_insert_fn!(
    insert_asset_keywords,
    PairRow,
    "INSERT INTO asset_keyword (keyword_id, asset_id) ",
    |b, r| {
        b.push_bind(r.first).push_bind(r.second);
    }
);

bulk_insert_fn!(
    insert_collections,
    NodeRow,
    "INSERT INTO collection (id, parent_id, name, origin) ",
    |b, r| {
        b.push_bind(r.id)
            .push_bind(r.parent_id)
            .push_bind(&r.name)
            .push_bind("lrcat");
    }
);

bulk_insert_fn!(
    insert_smart_collections,
    SmartCollectionRow,
    "INSERT INTO collection (id, parent_id, name, origin, kind, query) ",
    |b, r| {
        b.push_bind(r.id)
            .push_bind(r.parent_id)
            .push_bind(&r.name)
            .push_bind("lrcat")
            .push_bind("smart")
            .push_bind(&r.ir);
    }
);

bulk_insert_fn!(
    insert_collection_closure,
    ClosureRow,
    "INSERT INTO collection_closure (ancestor, descendant, depth) ",
    |b, r| {
        b.push_bind(r.ancestor)
            .push_bind(r.descendant)
            .push_bind(r.depth);
    }
);

bulk_insert_fn!(
    insert_collection_members,
    PairRow,
    "INSERT INTO collection_member (collection_id, asset_id) ",
    |b, r| {
        b.push_bind(r.first).push_bind(r.second);
    }
);

bulk_insert_fn!(
    insert_stacks,
    StackRow,
    "INSERT INTO stack (id, pick_asset_id) ",
    |b, r| {
        b.push_bind(r.id).push_bind(r.pick_asset_id);
    }
);

bulk_insert_fn!(
    insert_stack_members,
    PairRow,
    "INSERT INTO stack_member (stack_id, asset_id) ",
    |b, r| {
        b.push_bind(r.first).push_bind(r.second);
    }
);
