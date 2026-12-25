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

//! External-catalog provenance registry and its canonical on-disk carrier.
//!
//! PostgreSQL is only the hot index. One additive `.redlnxsource` manifest per
//! imported source lives beside the existing collection files and is enough to
//! rebuild source/asset/collection attribution after the index is dropped.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use chrono::{DateTime, Utc};
use sqlx::{PgConnection, PgPool, Postgres, QueryBuilder};
use uuid::Uuid;

use crate::error::{CatalogError, Result};
use crate::store::Store;

use super::map::{
    AssetSourceRow, CollectionMemberSourceRow, CollectionSourceRow, ExistingAssetIdentity,
    media_path_key,
};
use super::scope::LrcatImportScope;

pub const SOURCE_FILE_EXT: &str = "redlnxsource";
const SOURCE_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, sqlx::FromRow, serde::Serialize)]
pub struct CatalogSourceSummary {
    pub id: Uuid,
    pub kind: String,
    pub label: String,
    pub normalized_path: String,
    pub imported_ts: DateTime<Utc>,
    pub asset_count: i64,
    pub collection_count: i64,
    pub conflict_count: i64,
}

#[derive(Debug, Clone, Copy, Default, serde::Serialize)]
pub struct SourceReconcileReport {
    pub merged_assets: usize,
    pub conflicts: usize,
}

#[derive(Debug, Clone, Copy, Default, serde::Serialize)]
pub struct SourceRebuildReport {
    pub sources: usize,
    pub asset_links: usize,
    pub collection_links: usize,
    pub unmatched_assets: usize,
    pub unmatched_collections: usize,
    pub skipped_files: usize,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct SourceManifest {
    schema_version: u32,
    id: Uuid,
    kind: String,
    label: String,
    normalized_path: String,
    imported_ts: DateTime<Utc>,
    assets: Vec<SourceAssetRef>,
    collections: Vec<SourceCollectionRef>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct SourceAssetRef {
    external_image_id: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    external_global_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fingerprint: Option<String>,
    path_hint: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    variant_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    variant_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    observed_touch_seconds: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    observed_touch_count: Option<i64>,
    #[serde(
        default = "default_conflict_state",
        skip_serializing_if = "is_none_conflict"
    )]
    conflict_state: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct SourceCollectionRef {
    external_collection_id: i64,
    collection_id: Uuid,
}

#[derive(sqlx::FromRow)]
struct SourceAssetManifestRow {
    external_image_id: i64,
    external_global_id: Option<String>,
    content_fingerprint: Option<Vec<u8>>,
    path: String,
    kind: Option<String>,
    label: Option<String>,
    observed_touch_seconds: Option<i64>,
    observed_touch_count: Option<i64>,
    conflict_state: String,
}

fn is_none_conflict(value: &str) -> bool {
    value == "none"
}

fn default_conflict_state() -> String {
    "none".to_string()
}

pub(crate) fn normalize_source_path(path: &Path) -> Result<String> {
    let canonical = std::fs::canonicalize(path)?;
    #[cfg(windows)]
    let normalized = canonical
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .replace('/', "\\")
        .to_lowercase();
    #[cfg(not(windows))]
    let normalized = canonical.to_string_lossy().into_owned();
    Ok(normalized)
}

pub(crate) fn source_label(path: &Path) -> String {
    path.file_stem()
        .and_then(|value| value.to_str())
        .filter(|value| !value.trim().is_empty())
        .unwrap_or("Lightroom catalog")
        .to_string()
}

pub(crate) async fn find_source_by_path(
    pool: &PgPool,
    normalized_path: &str,
) -> Result<Option<Uuid>> {
    let row: Option<(Uuid,)> =
        sqlx::query_as("SELECT id FROM catalog_source WHERE normalized_path = $1")
            .bind(normalized_path)
            .fetch_optional(pool)
            .await?;
    Ok(row.map(|(id,)| id))
}

pub(crate) async fn insert_source(
    connection: &mut PgConnection,
    source_id: Uuid,
    normalized_path: &str,
    label: &str,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO catalog_source (id, kind, normalized_path, label) \
         VALUES ($1, 'lrcat', $2, $3)",
    )
    .bind(source_id)
    .bind(normalized_path)
    .bind(label)
    .execute(connection)
    .await?;
    Ok(())
}

pub(crate) async fn insert_source_scope(
    connection: &mut PgConnection,
    source_id: Uuid,
    scope: &LrcatImportScope,
) -> Result<()> {
    for folder_id in &scope.folder_ids {
        sqlx::query(
            "INSERT INTO catalog_source_scope (source_id, scope_kind, external_id) \
             VALUES ($1, 'folder', $2) ON CONFLICT DO NOTHING",
        )
        .bind(source_id)
        .bind(folder_id)
        .execute(&mut *connection)
        .await?;
    }
    for collection_id in &scope.collection_ids {
        sqlx::query(
            "INSERT INTO catalog_source_scope (source_id, scope_kind, external_id) \
             VALUES ($1, 'collection', $2) ON CONFLICT DO NOTHING",
        )
        .bind(source_id)
        .bind(collection_id.to_string())
        .execute(&mut *connection)
        .await?;
    }
    Ok(())
}

/// Link rows and their variant provenance, in chunked statements rather than
/// two round-trips per photo (catalogs reach hundreds of thousands of photos).
pub(crate) async fn insert_asset_sources(
    connection: &mut PgConnection,
    source_id: Uuid,
    rows: &[AssetSourceRow],
) -> Result<()> {
    const CHUNK: usize = 2_000;
    for chunk in rows.chunks(CHUNK) {
        let mut builder: QueryBuilder<Postgres> = QueryBuilder::new(
            "INSERT INTO catalog_asset_source \
             (source_id, external_image_id, external_global_id, asset_id, variant_id, \
              observed_touch_seconds, observed_touch_count, baseline_flags, baseline_metadata, \
              baseline_develop, baseline_develop_known, last_seen_ts) ",
        );
        builder.push_values(chunk, |mut values, row| {
            values
                .push_bind(source_id)
                .push_bind(row.external_image_id)
                .push_bind(&row.external_global_id)
                .push_bind(row.asset_id)
                .push_bind(row.variant_id)
                .push_bind(row.observed_touch_seconds)
                .push_bind(row.observed_touch_count)
                .push_bind(row.baseline_flags)
                .push_bind(&row.baseline_metadata)
                // The envelope is bound as text and cast to the jsonb column.
                .push_bind(&row.baseline_develop)
                .push_unseparated("::jsonb")
                .push("true")
                .push("now()");
        });
        builder.push(
            " ON CONFLICT (source_id, external_image_id) DO UPDATE SET \
               external_global_id = EXCLUDED.external_global_id, \
               asset_id = EXCLUDED.asset_id, variant_id = EXCLUDED.variant_id, \
               observed_touch_seconds = EXCLUDED.observed_touch_seconds, \
               observed_touch_count = EXCLUDED.observed_touch_count, \
               baseline_flags = EXCLUDED.baseline_flags, \
               baseline_metadata = EXCLUDED.baseline_metadata, \
               baseline_develop = EXCLUDED.baseline_develop, \
               baseline_develop_known = true, last_seen_ts = now()",
        );
        builder.build().execute(&mut *connection).await?;

        let variant_ids: Vec<Uuid> = chunk.iter().map(|row| row.variant_id).collect();
        let external_ids: Vec<i64> = chunk.iter().map(|row| row.external_image_id).collect();
        let global_ids: Vec<String> = chunk
            .iter()
            .map(|row| row.external_global_id.clone())
            .collect();
        let baselines: Vec<serde_json::Value> = chunk
            .iter()
            .map(|row| row.baseline_metadata.clone())
            .collect();
        sqlx::query(
            "UPDATE variant AS v SET \
               origin = CASE \
                 WHEN v.origin_metadata = '[]'::jsonb THEN 'lrcat' \
                 WHEN v.origin = 'lrcat' THEN 'lrcat' ELSE 'mixed' END, \
               origin_metadata = v.origin_metadata || jsonb_build_array(jsonb_build_object( \
                 'source', 'lrcat', 'catalogSourceId', $1::text, \
                 'externalImageId', link.external_image_id, \
                 'externalGlobalId', link.external_global_id, \
                 'rating', link.baseline->'rating', \
                 'pickStatus', link.baseline->'pickStatus', \
                 'colorLabel', link.baseline->'label')) \
             FROM unnest($2::uuid[], $3::bigint[], $4::text[], $5::jsonb[]) \
                 AS link(variant_id, external_image_id, external_global_id, baseline) \
             WHERE v.id = link.variant_id",
        )
        .bind(source_id)
        .bind(&variant_ids)
        .bind(&external_ids)
        .bind(&global_ids)
        .bind(&baselines)
        .execute(&mut *connection)
        .await?;
    }
    Ok(())
}

const COLLECTION_SOURCE_CHUNK: usize = 1000;

pub(crate) async fn insert_collection_sources(
    connection: &mut PgConnection,
    source_id: Uuid,
    rows: &[CollectionSourceRow],
) -> Result<()> {
    // One statement may not upsert a key twice; a repeated key carries the
    // same values, so the first stands for all.
    let mut seen = HashSet::new();
    let rows: Vec<&CollectionSourceRow> = rows
        .iter()
        .filter(|row| seen.insert(row.external_collection_id))
        .collect();
    for chunk in rows.chunks(COLLECTION_SOURCE_CHUNK) {
        let mut builder: QueryBuilder<Postgres> = QueryBuilder::new(
            "INSERT INTO catalog_collection_source \
             (source_id, external_collection_id, collection_id, baseline_name, \
              baseline_parent_external_id, last_seen_ts) ",
        );
        builder.push_values(chunk, |mut values, row| {
            values
                .push_bind(source_id)
                .push_bind(row.external_collection_id)
                .push_bind(row.collection_id)
                .push_bind(&row.baseline_name)
                .push_bind(row.baseline_parent_external_id)
                .push("now()");
        });
        builder.push(
            " ON CONFLICT (source_id, external_collection_id) DO UPDATE SET \
               collection_id = EXCLUDED.collection_id, baseline_name = EXCLUDED.baseline_name, \
               baseline_parent_external_id = EXCLUDED.baseline_parent_external_id, \
               last_seen_ts = now()",
        );
        builder.build().execute(&mut *connection).await?;
    }
    Ok(())
}

pub(crate) async fn insert_collection_member_sources(
    connection: &mut PgConnection,
    source_id: Uuid,
    rows: &[CollectionMemberSourceRow],
) -> Result<()> {
    // Virtual copies of one master in one collection map to the same key,
    // with the same asset: the first stands for all (one statement may not
    // upsert a key twice).
    let mut seen = HashSet::new();
    let rows: Vec<&CollectionMemberSourceRow> = rows
        .iter()
        .filter(|row| seen.insert((row.external_collection_id, &row.external_image_global_id)))
        .collect();
    for chunk in rows.chunks(COLLECTION_SOURCE_CHUNK) {
        let mut builder: QueryBuilder<Postgres> = QueryBuilder::new(
            "INSERT INTO catalog_collection_member_source \
             (source_id, external_collection_id, external_image_global_id, asset_id, last_seen_ts) ",
        );
        builder.push_values(chunk, |mut values, row| {
            values
                .push_bind(source_id)
                .push_bind(row.external_collection_id)
                .push_bind(&row.external_image_global_id)
                .push_bind(row.asset_id)
                .push("now()");
        });
        builder.push(
            " ON CONFLICT (source_id, external_collection_id, external_image_global_id) \
             DO UPDATE SET asset_id = EXCLUDED.asset_id, last_seen_ts = now()",
        );
        builder.build().execute(&mut *connection).await?;
    }
    Ok(())
}

/// Exact-path adoption map used by the pre-release clean projection rebuild.
/// Ambiguous normalized paths are deliberately excluded: attaching expensive
/// derived rows to the wrong photo is worse than importing one reviewable row.
pub(crate) async fn load_existing_asset_identities(
    pool: &PgPool,
) -> Result<std::collections::HashMap<String, ExistingAssetIdentity>> {
    #[derive(sqlx::FromRow)]
    struct IdentityRow {
        path: String,
        file_id: Uuid,
        asset_id: Uuid,
        variant_id: Option<Uuid>,
        variant_kind: Option<String>,
        variant_label: Option<String>,
    }

    let rows = sqlx::query_as::<_, IdentityRow>(
        "SELECT f.path, f.id AS file_id, a.id AS asset_id, v.id AS variant_id, \
                v.kind AS variant_kind, v.label AS variant_label \
         FROM asset a \
         JOIN file f ON f.id = COALESCE(a.primary_file_id, \
             (SELECT id FROM file WHERE asset_id = a.id ORDER BY kind, id LIMIT 1)) \
         LEFT JOIN variant v ON v.asset_id = a.id \
         ORDER BY a.id, v.kind, v.id",
    )
    .fetch_all(pool)
    .await?;

    let mut grouped: std::collections::HashMap<String, Vec<IdentityRow>> =
        std::collections::HashMap::new();
    for row in rows {
        grouped
            .entry(media_path_key(&row.path))
            .or_default()
            .push(row);
    }

    let mut identities = std::collections::HashMap::new();
    for (path, rows) in grouped {
        let Some(first) = rows.first() else {
            continue;
        };
        if rows.iter().any(|row| row.asset_id != first.asset_id) {
            continue;
        }
        let master_variant_id = rows
            .iter()
            .find(|row| row.variant_kind.as_deref() == Some("master"))
            .and_then(|row| row.variant_id);
        let virtual_variants = rows
            .iter()
            .filter(|row| row.variant_kind.as_deref() == Some("virtual_copy"))
            .filter_map(|row| row.variant_id.map(|id| (row.variant_label.clone(), id)))
            .collect();
        identities.insert(
            path,
            ExistingAssetIdentity {
                asset_id: first.asset_id,
                file_id: first.file_id,
                master_variant_id,
                virtual_variants,
            },
        );
    }
    Ok(identities)
}

impl Store {
    pub async fn catalog_sources(&self) -> Result<Vec<CatalogSourceSummary>> {
        // Aggregate assets and collections per source independently; joining
        // both tables directly on `source_id` multiplies their cardinalities.
        Ok(sqlx::query_as::<_, CatalogSourceSummary>(
            "WITH asset_counts AS ( \
                 SELECT source_id, \
                        count(DISTINCT asset_id) AS asset_count, \
                        count(DISTINCT asset_id) \
                            FILTER (WHERE conflict_state = 'conflict') AS conflict_count \
                 FROM catalog_asset_source \
                 GROUP BY source_id \
             ), \
             collection_counts AS ( \
                 SELECT source_id, \
                        count(DISTINCT external_collection_id) \
                            FILTER (WHERE collection_id IS NOT NULL) AS collection_count \
                 FROM catalog_collection_source \
                 GROUP BY source_id \
             ) \
             SELECT cs.id, cs.kind, cs.label, cs.normalized_path, cs.imported_ts, \
                    COALESCE(ac.asset_count, 0::bigint) AS asset_count, \
                    COALESCE(cc.collection_count, 0::bigint) AS collection_count, \
                    COALESCE(ac.conflict_count, 0::bigint) AS conflict_count \
             FROM catalog_source cs \
             LEFT JOIN asset_counts ac ON ac.source_id = cs.id \
             LEFT JOIN collection_counts cc ON cc.source_id = cs.id \
             ORDER BY cs.label, cs.id",
        )
        .fetch_all(&self.pool)
        .await?)
    }

    /// Converge fingerprint-equal imported assets onto the oldest incumbent.
    /// Physical file rows, variants and organizational membership are retained;
    /// incumbent scalar/develop state is never overwritten.
    pub async fn reconcile_catalog_source_assets(&self) -> Result<SourceReconcileReport> {
        let fingerprints: Vec<(Vec<u8>,)> = sqlx::query_as(
            "SELECT f.content_fingerprint \
             FROM file f \
             WHERE f.content_fingerprint IS NOT NULL \
             GROUP BY f.content_fingerprint \
             HAVING count(DISTINCT f.asset_id) > 1 \
                AND EXISTS (SELECT 1 FROM file sourced \
                            JOIN catalog_asset_source cas ON cas.asset_id = sourced.asset_id \
                            WHERE sourced.content_fingerprint = f.content_fingerprint)",
        )
        .fetch_all(&self.pool)
        .await?;

        let mut report = SourceReconcileReport::default();
        for (fingerprint,) in fingerprints {
            let assets: Vec<(Uuid,)> = sqlx::query_as(
                "SELECT a.id FROM asset a \
                 JOIN file f ON f.asset_id = a.id \
                 WHERE f.content_fingerprint = $1 \
                 GROUP BY a.id, a.created_ts \
                 ORDER BY EXISTS (SELECT 1 FROM catalog_asset_source cas \
                                  WHERE cas.asset_id = a.id), \
                          a.created_ts, a.id",
            )
            .bind(fingerprint.as_slice())
            .fetch_all(&self.pool)
            .await?;
            let Some((survivor, rest)) = assets.split_first() else {
                continue;
            };
            for (donor,) in rest {
                report.conflicts += self.merge_source_asset(survivor.0, *donor).await?;
                report.merged_assets += 1;
            }
        }
        Ok(report)
    }

    async fn merge_source_asset(&self, survivor: Uuid, donor: Uuid) -> Result<usize> {
        let (
            capture_conflict,
            metadata_conflict,
            flags_conflict,
            gps_conflict,
            develop_conflict,
            stack_conflict,
        ): (bool, bool, bool, bool, bool, bool) = sqlx::query_as(
            "SELECT \
               (s.capture_ts IS NOT NULL AND d.capture_ts IS NOT NULL \
                  AND s.capture_ts IS DISTINCT FROM d.capture_ts), \
               (sm.asset_id IS NOT NULL AND dm.asset_id IS NOT NULL \
                  AND to_jsonb(sm) - 'asset_id' IS DISTINCT FROM to_jsonb(dm) - 'asset_id'), \
               (sr.asset_id IS NOT NULL AND dr.asset_id IS NOT NULL \
                  AND sr.flags IS DISTINCT FROM dr.flags), \
               (sg.asset_id IS NOT NULL AND dg.asset_id IS NOT NULL \
                  AND to_jsonb(sg) - 'asset_id' IS DISTINCT FROM to_jsonb(dg) - 'asset_id'), \
               (sd.adjustments IS NOT NULL AND dd.adjustments IS NOT NULL \
                  AND sd.adjustments IS DISTINCT FROM dd.adjustments), \
               (EXISTS (SELECT 1 FROM stack_member WHERE asset_id = s.id) \
                  AND EXISTS (SELECT 1 FROM stack_member WHERE asset_id = d.id)) \
             FROM asset s JOIN asset d ON d.id = $2 \
             LEFT JOIN metadata sm ON sm.asset_id = s.id \
             LEFT JOIN metadata dm ON dm.asset_id = d.id \
             LEFT JOIN ratings_flags sr ON sr.asset_id = s.id \
             LEFT JOIN ratings_flags dr ON dr.asset_id = d.id \
             LEFT JOIN gps sg ON sg.asset_id = s.id \
             LEFT JOIN gps dg ON dg.asset_id = d.id \
             LEFT JOIN variant sv ON sv.asset_id = s.id AND sv.kind = 'master' \
             LEFT JOIN develop sd ON sd.variant_id = sv.id \
             LEFT JOIN variant dv ON dv.asset_id = d.id AND dv.kind = 'master' \
             LEFT JOIN develop dd ON dd.variant_id = dv.id \
             WHERE s.id = $1",
        )
        .bind(survivor)
        .bind(donor)
        .fetch_one(&self.pool)
        .await?;
        let conflicts = [
            capture_conflict,
            metadata_conflict,
            flags_conflict,
            gps_conflict,
            develop_conflict,
            stack_conflict,
        ]
        .into_iter()
        .filter(|value| *value)
        .count();

        let mut tx = self.pool.begin().await?;
        if conflicts > 0 {
            sqlx::query(
                "UPDATE catalog_asset_source SET conflict_state = 'conflict' \
                 WHERE asset_id = $1",
            )
            .bind(donor)
            .execute(&mut *tx)
            .await?;
        }

        sqlx::query(
            "UPDATE asset s SET primary_file_id = d.primary_file_id \
             FROM asset d WHERE s.id = $1 AND d.id = $2 \
               AND s.primary_file_id IS NULL",
        )
        .bind(survivor)
        .bind(donor)
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE file SET asset_id = $1 WHERE asset_id = $2")
            .bind(survivor)
            .bind(donor)
            .execute(&mut *tx)
            .await?;

        for table in ["metadata", "ratings_flags", "gps"] {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "UPDATE {table} SET asset_id = $1 WHERE asset_id = $2 \
                 AND NOT EXISTS (SELECT 1 FROM {table} WHERE asset_id = $1)"
            )))
            .bind(survivor)
            .bind(donor)
            .execute(&mut *tx)
            .await?;
        }
        // The survivor's XMP does not hold them: its first edit writes them.
        sqlx::query(
            "UPDATE iptc SET asset_id = $1, in_xmp = false WHERE asset_id = $2 \
             AND NOT EXISTS (SELECT 1 FROM iptc WHERE asset_id = $1)",
        )
        .bind(survivor)
        .bind(donor)
        .execute(&mut *tx)
        .await?;

        let survivor_has_master: (bool,) = sqlx::query_as(
            "SELECT EXISTS (SELECT 1 FROM variant WHERE asset_id = $1 AND kind = 'master')",
        )
        .bind(survivor)
        .fetch_one(&mut *tx)
        .await?;
        if survivor_has_master.0 {
            sqlx::query(
                "UPDATE variant SET kind = 'edit', \
                 label = COALESCE(label, 'Imported Lightroom master') \
                 WHERE asset_id = $1 AND kind = 'master'",
            )
            .bind(donor)
            .execute(&mut *tx)
            .await?;
        }
        sqlx::query("UPDATE variant SET asset_id = $1 WHERE asset_id = $2")
            .bind(survivor)
            .bind(donor)
            .execute(&mut *tx)
            .await?;

        sqlx::query(
            "INSERT INTO asset_keyword (asset_id, keyword_id) \
             SELECT $1, keyword_id FROM asset_keyword WHERE asset_id = $2 \
             ON CONFLICT DO NOTHING",
        )
        .bind(survivor)
        .bind(donor)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO collection_member (collection_id, asset_id) \
             SELECT collection_id, $1 FROM collection_member WHERE asset_id = $2 \
             ON CONFLICT DO NOTHING",
        )
        .bind(survivor)
        .bind(donor)
        .execute(&mut *tx)
        .await?;
        if !stack_conflict {
            sqlx::query(
                "INSERT INTO stack_member (stack_id, asset_id) \
                 SELECT stack_id, $1 FROM stack_member WHERE asset_id = $2 \
                 ON CONFLICT DO NOTHING",
            )
            .bind(survivor)
            .bind(donor)
            .execute(&mut *tx)
            .await?;
            sqlx::query("UPDATE stack SET pick_asset_id = $1 WHERE pick_asset_id = $2")
                .bind(survivor)
                .bind(donor)
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query("UPDATE collection SET cover_asset_id = $1 WHERE cover_asset_id = $2")
            .bind(survivor)
            .bind(donor)
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE catalog_asset_source SET asset_id = $1 WHERE asset_id = $2")
            .bind(survivor)
            .bind(donor)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM asset WHERE id = $1")
            .bind(donor)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "DELETE FROM stack s WHERE NOT EXISTS \
             (SELECT 1 FROM stack_member sm WHERE sm.stack_id = s.id)",
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(conflicts)
    }

    /// Restore the links between an imported lrcat source and the collections
    /// it created, when none is left (a rebuild with no source refs to restore
    /// from). Each lrcat collection matches the single unlinked collection of
    /// lrcat origin with the same name chain from the top; an ambiguous or
    /// renamed chain stays unlinked. Collection files and source manifests are
    /// rewritten so a later rebuild keeps the links. Returns the collections
    /// linked; a source that still has links is left alone.
    pub async fn relink_lost_source_collections(&self, source_id: Uuid) -> Result<Vec<Uuid>> {
        let (linked, path): (bool, String) = sqlx::query_as(
            "SELECT EXISTS (SELECT 1 FROM catalog_collection_source \
                            WHERE source_id = cs.id AND collection_id IS NOT NULL), \
                    cs.normalized_path \
             FROM catalog_source cs WHERE cs.id = $1",
        )
        .bind(source_id)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| CatalogError::Invalid(format!("no catalog source {source_id}")))?;
        if linked || !Path::new(&path).is_file() {
            return Ok(Vec::new());
        }
        let tree = tokio::task::spawn_blocking(move || {
            redlnx_interop::lrcat::load_collection_tree(Path::new(&path))
        })
        .await
        .map_err(|error| CatalogError::Invalid(error.to_string()))?
        .map_err(CatalogError::LrcatRead)?;
        let lrcat_nodes: HashMap<i64, (Option<i64>, String)> = tree
            .collections
            .into_iter()
            .map(|(id, parent, name)| (id, (parent, name)))
            .chain(
                tree.smart_collections
                    .into_iter()
                    .map(|smart| (smart.id, (smart.parent, smart.name))),
            )
            .collect();
        let rows: Vec<(Uuid, Option<Uuid>, String, bool)> = sqlx::query_as(
            "SELECT c.id, c.parent_id, c.name, \
                    c.origin = 'lrcat' AND NOT EXISTS (SELECT 1 FROM catalog_collection_source ccs \
                                                       WHERE ccs.collection_id = c.id) \
             FROM collection c",
        )
        .fetch_all(&self.pool)
        .await?;
        let catalog: HashMap<Uuid, (Option<Uuid>, String)> = rows
            .iter()
            .map(|(id, parent, name, _)| (*id, (*parent, name.clone())))
            .collect();

        let mut lrcat_by_chain: HashMap<Vec<String>, Vec<i64>> = HashMap::new();
        for id in lrcat_nodes.keys() {
            if let Some(chain) = name_chain(&lrcat_nodes, *id) {
                lrcat_by_chain.entry(chain).or_default().push(*id);
            }
        }
        let mut catalog_by_chain: HashMap<Vec<String>, Vec<Uuid>> = HashMap::new();
        for (id, _, _, free) in &rows {
            if *free && let Some(chain) = name_chain(&catalog, *id) {
                catalog_by_chain.entry(chain).or_default().push(*id);
            }
        }

        let mut links = Vec::new();
        for (chain, external) in &lrcat_by_chain {
            if let ([external_id], Some([collection_id])) = (
                external.as_slice(),
                catalog_by_chain.get(chain).map(Vec::as_slice),
            ) {
                let (parent, name) = &lrcat_nodes[external_id];
                links.push((*external_id, *collection_id, name.clone(), *parent));
            }
        }
        if links.is_empty() {
            return Ok(Vec::new());
        }
        let mut tx = self.pool.begin().await?;
        for (external_id, collection_id, name, parent) in &links {
            sqlx::query(
                "INSERT INTO catalog_collection_source \
                 (source_id, external_collection_id, collection_id, baseline_name, \
                  baseline_parent_external_id, last_seen_ts) \
                 VALUES ($1, $2, $3, $4, $5, now()) \
                 ON CONFLICT (source_id, external_collection_id) DO UPDATE SET \
                   collection_id = EXCLUDED.collection_id, \
                   baseline_name = COALESCE(catalog_collection_source.baseline_name, \
                                            EXCLUDED.baseline_name), \
                   baseline_parent_external_id = \
                     COALESCE(catalog_collection_source.baseline_parent_external_id, \
                              EXCLUDED.baseline_parent_external_id), \
                   last_seen_ts = now() \
                 WHERE catalog_collection_source.collection_id IS NULL",
            )
            .bind(source_id)
            .bind(external_id)
            .bind(collection_id)
            .bind(name)
            .bind(parent)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        let ids: Vec<Uuid> = links.iter().map(|(_, id, _, _)| *id).collect();
        if let Some(dir) = &self.collections_dir {
            self.emit_collection_files(dir, &ids).await?;
            self.emit_all_catalog_source_files(dir).await?;
        }
        tracing::info!(
            "catalog source {source_id}: relinked {} collections",
            ids.len()
        );
        Ok(ids)
    }

    /// Persist all source attribution through the shared canonical writer.
    pub async fn emit_all_catalog_source_files(&self, dir: &Path) -> Result<usize> {
        std::fs::create_dir_all(dir)?;
        let sources: Vec<(Uuid, String, String, String, DateTime<Utc>)> = sqlx::query_as(
            "SELECT id, kind, label, normalized_path, imported_ts \
             FROM catalog_source ORDER BY id",
        )
        .fetch_all(&self.pool)
        .await?;
        for (id, kind, label, normalized_path, imported_ts) in &sources {
            let rows: Vec<SourceAssetManifestRow> = sqlx::query_as(
                "SELECT cas.external_image_id, cas.external_global_id, \
                        f.content_fingerprint, f.path, v.kind, v.label, \
                        cas.observed_touch_seconds, cas.observed_touch_count, \
                        cas.conflict_state \
                 FROM catalog_asset_source cas \
                 JOIN asset a ON a.id = cas.asset_id \
                 JOIN file f ON f.id = COALESCE(a.primary_file_id, \
                    (SELECT id FROM file WHERE asset_id = a.id ORDER BY kind, id LIMIT 1)) \
                 LEFT JOIN variant v ON v.id = cas.variant_id \
                 WHERE cas.source_id = $1 ORDER BY cas.external_image_id",
            )
            .bind(id)
            .fetch_all(&self.pool)
            .await?;
            let assets = rows
                .into_iter()
                .map(|row| SourceAssetRef {
                    external_image_id: row.external_image_id,
                    external_global_id: row.external_global_id,
                    fingerprint: row
                        .content_fingerprint
                        .as_deref()
                        .map(redlnx_common::fingerprint::tag_fingerprint),
                    path_hint: row.path,
                    variant_kind: row.kind,
                    variant_label: row.label,
                    observed_touch_seconds: row.observed_touch_seconds,
                    observed_touch_count: row.observed_touch_count,
                    conflict_state: row.conflict_state,
                })
                .collect();
            let collections = sqlx::query_as::<_, (i64, Uuid)>(
                "SELECT external_collection_id, collection_id \
                 FROM catalog_collection_source WHERE source_id = $1 \
                   AND collection_id IS NOT NULL \
                 ORDER BY external_collection_id",
            )
            .bind(id)
            .fetch_all(&self.pool)
            .await?
            .into_iter()
            .map(
                |(external_collection_id, collection_id)| SourceCollectionRef {
                    external_collection_id,
                    collection_id,
                },
            )
            .collect();
            let manifest = SourceManifest {
                schema_version: SOURCE_SCHEMA_VERSION,
                id: *id,
                kind: kind.clone(),
                label: label.clone(),
                normalized_path: normalized_path.clone(),
                imported_ts: *imported_ts,
                assets,
                collections,
            };
            let bytes = serde_json::to_vec_pretty(&manifest)?;
            redlnx_common::canonical_io::atomic_write_canonical(
                &dir.join(format!("{id}.{SOURCE_FILE_EXT}")),
                &bytes,
            )?;
        }
        Ok(sources.len())
    }

    /// Restore source attribution from canonical manifests. If an older
    /// collection directory has no manifests, leave the current registry alone
    /// for backward compatibility.
    pub async fn rebuild_catalog_sources_from_dir(
        &self,
        dir: &Path,
    ) -> Result<SourceRebuildReport> {
        let (manifests, skipped_files) = scan_source_dir(dir);
        let mut report = SourceRebuildReport {
            skipped_files,
            ..Default::default()
        };
        if manifests.is_empty() {
            return Ok(report);
        }

        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM catalog_source")
            .execute(&mut *tx)
            .await?;
        for manifest in manifests {
            sqlx::query(
                "INSERT INTO catalog_source \
                 (id, kind, normalized_path, label, imported_ts, updated_ts) \
                 VALUES ($1, $2, $3, $4, $5, now())",
            )
            .bind(manifest.id)
            .bind(&manifest.kind)
            .bind(&manifest.normalized_path)
            .bind(&manifest.label)
            .bind(manifest.imported_ts)
            .execute(&mut *tx)
            .await?;
            report.sources += 1;

            for asset_ref in manifest.assets {
                let asset_id = resolve_asset(&mut tx, &asset_ref).await?;
                let Some(asset_id) = asset_id else {
                    report.unmatched_assets += 1;
                    continue;
                };
                let variant_id = resolve_variant(&mut tx, asset_id, &asset_ref).await?;
                sqlx::query(
                    "INSERT INTO catalog_asset_source \
                     (source_id, external_image_id, external_global_id, asset_id, variant_id, \
                      observed_touch_seconds, observed_touch_count, conflict_state, last_seen_ts) \
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, now())",
                )
                .bind(manifest.id)
                .bind(asset_ref.external_image_id)
                .bind(&asset_ref.external_global_id)
                .bind(asset_id)
                .bind(variant_id)
                .bind(asset_ref.observed_touch_seconds)
                .bind(asset_ref.observed_touch_count)
                .bind(asset_ref.conflict_state)
                .execute(&mut *tx)
                .await?;
                report.asset_links += 1;
            }
            for collection_ref in manifest.collections {
                let exists: (bool,) =
                    sqlx::query_as("SELECT EXISTS (SELECT 1 FROM collection WHERE id = $1)")
                        .bind(collection_ref.collection_id)
                        .fetch_one(&mut *tx)
                        .await?;
                if !exists.0 {
                    report.unmatched_collections += 1;
                    continue;
                }
                sqlx::query(
                    "INSERT INTO catalog_collection_source \
                     (source_id, external_collection_id, collection_id) \
                     VALUES ($1, $2, $3)",
                )
                .bind(manifest.id)
                .bind(collection_ref.external_collection_id)
                .bind(collection_ref.collection_id)
                .execute(&mut *tx)
                .await?;
                report.collection_links += 1;
            }
        }
        tx.commit().await?;
        Ok(report)
    }
}

/// The names from the top down to `id`; `None` on a broken or cyclic chain.
fn name_chain<K: Copy + Eq + std::hash::Hash>(
    nodes: &HashMap<K, (Option<K>, String)>,
    id: K,
) -> Option<Vec<String>> {
    let mut chain = Vec::new();
    let mut seen = HashSet::new();
    let mut current = Some(id);
    while let Some(key) = current {
        if !seen.insert(key) {
            return None;
        }
        let (parent, name) = nodes.get(&key)?;
        chain.push(name.clone());
        current = *parent;
    }
    chain.reverse();
    Some(chain)
}

fn scan_source_dir(dir: &Path) -> (Vec<SourceManifest>, usize) {
    let mut manifests = Vec::new();
    let mut skipped = 0;
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (manifests, skipped);
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|value| value.to_str()) != Some(SOURCE_FILE_EXT) {
            continue;
        }
        match std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<SourceManifest>(&text).ok())
        {
            Some(manifest) if manifest.schema_version == SOURCE_SCHEMA_VERSION => {
                manifests.push(manifest);
            }
            _ => {
                skipped += 1;
                tracing::warn!("sources: skip malformed {}", path.display());
            }
        }
    }
    (manifests, skipped)
}

async fn resolve_asset(
    connection: &mut PgConnection,
    asset_ref: &SourceAssetRef,
) -> Result<Option<Uuid>> {
    if let Some(fingerprint) = asset_ref
        .fingerprint
        .as_deref()
        .and_then(redlnx_common::fingerprint::parse_fingerprint)
    {
        let row: Option<(Uuid,)> = sqlx::query_as(
            "SELECT asset_id FROM file WHERE content_fingerprint = $1 ORDER BY id LIMIT 1",
        )
        .bind(fingerprint)
        .fetch_optional(&mut *connection)
        .await?;
        if let Some((asset_id,)) = row {
            return Ok(Some(asset_id));
        }
    }
    let row: Option<(Uuid,)> =
        sqlx::query_as("SELECT asset_id FROM file WHERE path = $1 ORDER BY id LIMIT 1")
            .bind(&asset_ref.path_hint)
            .fetch_optional(connection)
            .await?;
    Ok(row.map(|(asset_id,)| asset_id))
}

async fn resolve_variant(
    connection: &mut PgConnection,
    asset_id: Uuid,
    asset_ref: &SourceAssetRef,
) -> Result<Option<Uuid>> {
    let Some(kind) = &asset_ref.variant_kind else {
        return Ok(None);
    };
    let row: Option<(Uuid,)> = sqlx::query_as(
        "SELECT id FROM variant WHERE asset_id = $1 AND kind = $2 \
         AND label IS NOT DISTINCT FROM $3 ORDER BY id LIMIT 1",
    )
    .bind(asset_id)
    .bind(kind)
    .bind(&asset_ref.variant_label)
    .fetch_optional(connection)
    .await?;
    Ok(row.map(|(id,)| id))
}
