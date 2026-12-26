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

use std::collections::{HashMap, HashSet};

use redlnx_xmp::IptcFields;
use serde_json::Value;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::backup::model::{CatalogBackupData, RestoreMode, TableCount, TableDump};
use crate::error::{CatalogError, Result};
use crate::iptc::{index_columns, sanitize_fields};
use crate::path_text::canonical_path_text;

struct DumpSpec {
    name: &'static str,
    source_table: &'static str,
    sql: &'static str,
}

/// Tables that can outgrow one jsonb value (256 MB): their `sql` returns one
/// jsonb row per table row, gathered here instead of by `jsonb_agg`.
const ROW_WISE: &[&str] = &[
    "catalog_asset_source",
    "catalog_collection_member_source",
    "iptc_catalog",
];

/// Rows per insert on restore, well under the jsonb limit of one parameter.
const RESTORE_CHUNK: usize = 20_000;

const DUMP_SPECS: &[DumpSpec] = &[
    DumpSpec {
        name: "native_develop",
        source_table: "develop",
        sql: "SELECT COALESCE(jsonb_agg(to_jsonb(x) ORDER BY x.variant_id), '[]'::jsonb) FROM (SELECT d.variant_id, d.adjustments, encode(f.content_fingerprint, 'hex') AS _asset_fingerprint, v.kind AS _variant_kind, v.label AS _variant_label FROM develop d JOIN variant v ON v.id = d.variant_id JOIN asset a ON a.id = v.asset_id LEFT JOIN file f ON f.id = COALESCE(a.primary_file_id, (SELECT id FROM file WHERE asset_id = a.id ORDER BY kind LIMIT 1)) WHERE d.adjustments->>'source' = 'native-redlnx') x",
    },
    DumpSpec {
        name: "collection_train_include",
        source_table: "collection",
        sql: "SELECT COALESCE(jsonb_agg(to_jsonb(x) ORDER BY x.id), '[]'::jsonb) FROM (SELECT id, train_include FROM collection WHERE train_include) x",
    },
    DumpSpec {
        name: "stack",
        source_table: "stack",
        sql: "SELECT COALESCE(jsonb_agg(to_jsonb(x) ORDER BY x.id), '[]'::jsonb) FROM (SELECT s.id, s.pick_asset_id, encode(f.content_fingerprint, 'hex') AS _pick_fingerprint FROM stack s LEFT JOIN asset a ON a.id = s.pick_asset_id LEFT JOIN file f ON f.id = COALESCE(a.primary_file_id, (SELECT id FROM file WHERE asset_id = a.id ORDER BY kind LIMIT 1))) x",
    },
    DumpSpec {
        name: "stack_member",
        source_table: "stack_member",
        sql: "SELECT COALESCE(jsonb_agg(to_jsonb(x) ORDER BY x.stack_id, x.asset_id), '[]'::jsonb) FROM (SELECT sm.stack_id, sm.asset_id, encode(f.content_fingerprint, 'hex') AS _asset_fingerprint FROM stack_member sm JOIN asset a ON a.id = sm.asset_id LEFT JOIN file f ON f.id = COALESCE(a.primary_file_id, (SELECT id FROM file WHERE asset_id = a.id ORDER BY kind LIMIT 1))) x",
    },
    DumpSpec {
        name: "asset_lineage",
        source_table: "asset_lineage",
        sql: "SELECT COALESCE(jsonb_agg(to_jsonb(x) ORDER BY x.derived_asset_id, x.ordinal), '[]'::jsonb) FROM (SELECT l.*, encode(df.content_fingerprint, 'hex') AS _derived_fingerprint, encode(sf.content_fingerprint, 'hex') AS _source_fingerprint FROM asset_lineage l JOIN asset d ON d.id = l.derived_asset_id LEFT JOIN file df ON df.id = d.primary_file_id LEFT JOIN asset s ON s.id = l.source_asset_id LEFT JOIN file sf ON sf.id = s.primary_file_id) x",
    },
    DumpSpec {
        name: "raw_pair_separated",
        source_table: "raw_pair_separated",
        sql: "SELECT COALESCE(jsonb_agg(to_jsonb(x) ORDER BY x.raw_asset_id, x.image_asset_id), '[]'::jsonb) FROM (SELECT p.raw_asset_id, p.image_asset_id, encode(rf.content_fingerprint, 'hex') AS _raw_fingerprint, encode(imf.content_fingerprint, 'hex') AS _image_fingerprint FROM raw_pair_separated p JOIN asset r ON r.id = p.raw_asset_id LEFT JOIN file rf ON rf.id = r.primary_file_id JOIN asset i ON i.id = p.image_asset_id LEFT JOIN file imf ON imf.id = i.primary_file_id) x",
    },
    DumpSpec {
        name: "variant_ratings_flags",
        source_table: "variant_ratings_flags",
        sql: "SELECT COALESCE(jsonb_agg(to_jsonb(x) ORDER BY x.variant_id), '[]'::jsonb) FROM (SELECT r.variant_id, r.flags, encode(f.content_fingerprint, 'hex') AS _asset_fingerprint, v.kind AS _variant_kind, v.label AS _variant_label FROM variant_ratings_flags r JOIN variant v ON v.id = r.variant_id JOIN asset a ON a.id = v.asset_id LEFT JOIN file f ON f.id = COALESCE(a.primary_file_id, (SELECT id FROM file WHERE asset_id = a.id ORDER BY kind LIMIT 1))) x",
    },
    // People before what names them: a restore inserts in this order.
    DumpSpec {
        name: "person",
        source_table: "person",
        sql: "SELECT COALESCE(jsonb_agg(to_jsonb(t) ORDER BY t.id), '[]'::jsonb) FROM person t",
    },
    DumpSpec {
        name: "person_constraint",
        source_table: "person_constraint",
        sql: "SELECT COALESCE(jsonb_agg(to_jsonb(x) ORDER BY x.id), '[]'::jsonb) FROM (SELECT c.*, encode(f.content_fingerprint, 'hex') AS _asset_fingerprint FROM person_constraint c LEFT JOIN asset a ON a.id = c.asset_id LEFT JOIN file f ON f.id = COALESCE(a.primary_file_id, (SELECT id FROM file WHERE asset_id = a.id ORDER BY kind LIMIT 1))) x",
    },
    DumpSpec {
        name: "merge_history",
        source_table: "merge_history",
        sql: "SELECT COALESCE(jsonb_agg(to_jsonb(t) ORDER BY t.id), '[]'::jsonb) FROM merge_history t",
    },
    DumpSpec {
        name: "job_policy",
        source_table: "job_policy",
        sql: "SELECT COALESCE(jsonb_agg(to_jsonb(t) ORDER BY to_jsonb(t)::text), '[]'::jsonb) FROM job_policy t",
    },
    DumpSpec {
        name: "batch_apply_journal",
        source_table: "batch_apply_journal",
        sql: "SELECT COALESCE(jsonb_agg(to_jsonb(x) ORDER BY x.batch_id, x.asset_id), '[]'::jsonb) FROM (SELECT j.*, encode(af.content_fingerprint, 'hex') AS _asset_fingerprint, encode(xf.content_fingerprint, 'hex') AS _xmp_fingerprint FROM batch_apply_journal j LEFT JOIN asset a ON a.id::text = j.asset_id LEFT JOIN file af ON af.id = COALESCE(a.primary_file_id, (SELECT id FROM file WHERE asset_id = a.id ORDER BY kind LIMIT 1)) LEFT JOIN file xf ON xf.path = j.xmp_path AND xf.kind = 'xmp') x",
    },
    DumpSpec {
        name: "train_folder",
        source_table: "train_folder",
        sql: "SELECT COALESCE(jsonb_agg(to_jsonb(x) ORDER BY x.dir), '[]'::jsonb) FROM (SELECT tf.*, COALESCE((SELECT jsonb_agg(DISTINCT encode(f.content_fingerprint, 'hex')) FROM file f WHERE f.content_fingerprint IS NOT NULL AND regexp_replace(f.path, '[/\\\\][^/\\\\]*$', '') = tf.dir), '[]'::jsonb) AS _asset_fingerprints FROM train_folder tf) x",
    },
    DumpSpec {
        name: "capture_time_correction",
        source_table: "capture_time_correction",
        sql: "SELECT COALESCE(jsonb_agg(to_jsonb(x) ORDER BY x.asset_id), '[]'::jsonb) FROM (SELECT c.*, encode(f.content_fingerprint, 'hex') AS _asset_fingerprint FROM capture_time_correction c JOIN asset a ON a.id = c.asset_id LEFT JOIN file f ON f.id = COALESCE(a.primary_file_id, (SELECT id FROM file WHERE asset_id = a.id ORDER BY kind LIMIT 1))) x",
    },
    DumpSpec {
        name: "capture_time_correction_history",
        source_table: "capture_time_correction_history",
        sql: "SELECT COALESCE(jsonb_agg(to_jsonb(x) ORDER BY x.id), '[]'::jsonb) FROM (SELECT h.*, encode(f.content_fingerprint, 'hex') AS _asset_fingerprint FROM capture_time_correction_history h JOIN asset a ON a.id = h.asset_id LEFT JOIN file f ON f.id = COALESCE(a.primary_file_id, (SELECT id FROM file WHERE asset_id = a.id ORDER BY kind LIMIT 1))) x",
    },
    // The lrcat links, registry first: a restore inserts in this order.
    DumpSpec {
        name: "catalog_source",
        source_table: "catalog_source",
        sql: "SELECT COALESCE(jsonb_agg(to_jsonb(t) ORDER BY t.id), '[]'::jsonb) FROM catalog_source t",
    },
    DumpSpec {
        name: "catalog_source_scope",
        source_table: "catalog_source_scope",
        sql: "SELECT COALESCE(jsonb_agg(to_jsonb(t) ORDER BY to_jsonb(t)::text), '[]'::jsonb) FROM catalog_source_scope t",
    },
    // Without the develop and EXIF baselines (what the lrcat catalog held at the last
    // sync, 1 GB on a 280k catalog): the next sync reads them again from the
    // .lrcat, and until then treats the develop baseline as unknown.
    DumpSpec {
        name: "catalog_asset_source",
        source_table: "catalog_asset_source",
        sql: "SELECT to_jsonb(x) FROM (SELECT s.source_id, s.external_image_id, s.asset_id, s.variant_id, s.observed_touch_seconds, s.conflict_state, s.external_global_id, s.observed_touch_count, s.baseline_flags, s.baseline_metadata, false AS baseline_develop_known, s.last_seen_ts, encode(f.content_fingerprint, 'hex') AS _asset_fingerprint FROM catalog_asset_source s JOIN asset a ON a.id = s.asset_id LEFT JOIN file f ON f.id = COALESCE(a.primary_file_id, (SELECT id FROM file WHERE asset_id = a.id ORDER BY kind LIMIT 1))) x ORDER BY x.source_id, x.external_image_id",
    },
    DumpSpec {
        name: "catalog_collection_source",
        source_table: "catalog_collection_source",
        sql: "SELECT COALESCE(jsonb_agg(to_jsonb(t) ORDER BY t.source_id, t.external_collection_id), '[]'::jsonb) FROM catalog_collection_source t",
    },
    DumpSpec {
        name: "catalog_collection_member_source",
        source_table: "catalog_collection_member_source",
        sql: "SELECT to_jsonb(x) FROM (SELECT m.*, encode(f.content_fingerprint, 'hex') AS _asset_fingerprint FROM catalog_collection_member_source m JOIN asset a ON a.id = m.asset_id LEFT JOIN file f ON f.id = COALESCE(a.primary_file_id, (SELECT id FROM file WHERE asset_id = a.id ORDER BY kind LIMIT 1))) x ORDER BY x.source_id, x.external_collection_id, x.external_image_global_id",
    },
    DumpSpec {
        name: "iptc_catalog",
        source_table: "iptc",
        sql: "SELECT to_jsonb(x) FROM (SELECT i.asset_id, i.fields, encode(f.content_fingerprint, 'hex') AS _asset_fingerprint, f.path AS _asset_path FROM iptc i JOIN asset a ON a.id = i.asset_id LEFT JOIN file f ON f.id = COALESCE(a.primary_file_id, (SELECT id FROM file WHERE asset_id = a.id ORDER BY kind LIMIT 1)) WHERE NOT i.in_xmp AND i.fields <> '{}'::jsonb) x ORDER BY x.asset_id",
    },
];

pub async fn estimate_tables(pool: &PgPool) -> Result<Vec<TableCount>> {
    let mut counts = Vec::with_capacity(DUMP_SPECS.len());
    for spec in DUMP_SPECS {
        let sql = if spec.name == "native_develop" {
            "SELECT COUNT(*)::bigint, COALESCE(SUM(pg_column_size(t)), 0)::bigint \
             FROM develop t WHERE adjustments->>'source' = 'native-redlnx'"
                .to_string()
        } else if spec.name == "iptc_catalog" {
            "SELECT COUNT(*)::bigint, COALESCE(SUM(pg_column_size(t)), 0)::bigint \
             FROM iptc t WHERE NOT t.in_xmp AND t.fields <> '{}'::jsonb"
                .to_string()
        } else {
            format!(
                "SELECT COUNT(*)::bigint, COALESCE(SUM(pg_column_size(t)), 0)::bigint FROM {} t",
                spec.source_table
            )
        };
        let (rows, bytes): (i64, i64) = sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .fetch_one(pool)
            .await?;
        counts.push(TableCount {
            table: spec.name.to_string(),
            rows: rows.max(0) as u64,
            bytes: bytes.max(0) as u64,
        });
    }
    Ok(counts)
}

pub async fn export_data(pool: &PgPool) -> Result<CatalogBackupData> {
    let mut tables = Vec::with_capacity(DUMP_SPECS.len());
    for spec in DUMP_SPECS {
        let rows = if ROW_WISE.contains(&spec.name) {
            let rows: Vec<(Value,)> = sqlx::query_as(spec.sql).fetch_all(pool).await?;
            Value::Array(rows.into_iter().map(|(row,)| row).collect())
        } else {
            let (rows,): (Value,) = sqlx::query_as(spec.sql).fetch_one(pool).await?;
            rows
        };
        tables.push(TableDump {
            table: spec.name.to_string(),
            rows,
        });
    }
    Ok(CatalogBackupData {
        schema_version: crate::backup::BUNDLE_SCHEMA_VERSION,
        tables,
    })
}

pub async fn restore_data(
    pool: &PgPool,
    data: &CatalogBackupData,
    mode: RestoreMode,
) -> Result<(u64, u64, u64)> {
    if data.schema_version > crate::backup::BUNDLE_SCHEMA_VERSION {
        return Err(CatalogError::Invalid(format!(
            "backup schema {} is newer than supported schema {}",
            data.schema_version,
            crate::backup::BUNDLE_SCHEMA_VERSION
        )));
    }
    let mut tables = data.tables.clone();
    migrate_data(&mut tables, data.schema_version)?;
    let sources = adopt_sources(pool, &mut tables).await?;
    let mut unmatched = 0u64;
    for dump in &mut tables {
        unmatched += remap_portable_rows(pool, dump, &sources).await?;
    }

    let mut tx = pool.begin().await?;
    if mode == RestoreMode::Replace {
        sqlx::query("DELETE FROM develop WHERE adjustments->>'source' = 'native-redlnx'")
            .execute(&mut *tx)
            .await?;
        // A backup from before the table says nothing of it.
        if tables.iter().any(|dump| dump.table == "iptc_catalog") {
            sqlx::query("DELETE FROM iptc WHERE NOT in_xmp")
                .execute(&mut *tx)
                .await?;
        }
        // The lrcat source registry stays: a source already here keeps its id
        // (`adopt_sources`); only its links are replaced.
        for table in [
            "catalog_collection_member_source",
            "catalog_collection_source",
            "catalog_asset_source",
            "catalog_source_scope",
            "merge_history",
            "person_constraint",
            "person",
            "variant_ratings_flags",
            "raw_pair_separated",
            "asset_lineage",
            "stack_member",
            "stack",
            "capture_time_correction_history",
            "capture_time_correction",
            "batch_apply_journal",
            "train_folder",
            "job_policy",
        ] {
            sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {table}")))
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query("UPDATE collection SET train_include = false")
            .execute(&mut *tx)
            .await?;
    }

    let mut restored = 0u64;
    let mut conflicts = 0u64;
    for dump in &tables {
        if dump.table == "collection_train_include" {
            let (affected, skipped) = restore_collection_flags(&mut tx, &dump.rows).await?;
            restored += affected;
            conflicts += skipped;
            continue;
        }
        if dump.table == "iptc_catalog" {
            let before = row_count(&dump.rows);
            let affected = restore_catalog_iptc(&mut tx, &dump.rows).await?;
            restored += affected;
            conflicts += before.saturating_sub(affected);
            continue;
        }
        let before = row_count(&dump.rows);
        let affected = restore_table(&mut tx, dump).await?;
        restored += affected;
        conflicts += before.saturating_sub(affected);
    }
    tx.commit().await?;
    Ok((restored, conflicts, unmatched))
}

fn migrate_data(tables: &mut [TableDump], schema_version: u32) -> Result<()> {
    match schema_version {
        1..=8 => Ok(()),
        0 => {
            for table in tables {
                if !table.rows.is_array() {
                    table.rows = Value::Array(Vec::new());
                }
            }
            Ok(())
        }
        other => Err(CatalogError::Invalid(format!(
            "unsupported backup schema {other}"
        ))),
    }
}

/// The backup's lrcat catalogs by id, as this catalog will know them: one
/// already imported here (same path) keeps its own id and the backup's row is
/// dropped; the others come in with theirs.
async fn adopt_sources(pool: &PgPool, tables: &mut [TableDump]) -> Result<HashMap<String, String>> {
    let mut ids = HashMap::new();
    let Some(rows) = tables
        .iter_mut()
        .find(|dump| dump.table == "catalog_source")
        .and_then(|dump| dump.rows.as_array_mut())
    else {
        return Ok(ids);
    };
    let mut keep = Vec::with_capacity(rows.len());
    for row in rows.drain(..) {
        let (Some(id), Some(path)) = (
            row.get("id").and_then(Value::as_str),
            row.get("normalized_path").and_then(Value::as_str),
        ) else {
            continue;
        };
        let here: Option<(Uuid,)> =
            sqlx::query_as("SELECT id FROM catalog_source WHERE normalized_path = $1")
                .bind(path)
                .fetch_optional(pool)
                .await?;
        match here {
            Some((here,)) => {
                ids.insert(id.to_string(), here.to_string());
            }
            None => {
                ids.insert(id.to_string(), id.to_string());
                keep.push(row);
            }
        }
    }
    *rows = keep;
    Ok(ids)
}

async fn remap_portable_rows(
    pool: &PgPool,
    dump: &mut TableDump,
    sources: &HashMap<String, String>,
) -> Result<u64> {
    let Some(rows) = dump.rows.as_array_mut() else {
        return Err(CatalogError::Invalid(format!(
            "backup table {} is not an array",
            dump.table
        )));
    };
    if dump.table == "iptc_catalog" {
        return remap_iptc_catalog_rows(pool, rows).await;
    }
    let links = dump.table.starts_with("catalog_") && dump.table != "catalog_source";
    let mut unmatched = 0u64;
    let mut keep = Vec::with_capacity(rows.len());
    for mut row in rows.drain(..) {
        if links {
            let Some(source) = row
                .get("source_id")
                .and_then(Value::as_str)
                .and_then(|id| sources.get(id))
            else {
                unmatched += 1;
                continue;
            };
            row["source_id"] = Value::String(source.clone());
        }
        if dump.table == "catalog_collection_source"
            && let Some(id) = row
                .get("collection_id")
                .and_then(Value::as_str)
                .and_then(|id| Uuid::parse_str(id).ok())
        {
            let here: Option<(Uuid,)> = sqlx::query_as("SELECT id FROM collection WHERE id = $1")
                .bind(id)
                .fetch_optional(pool)
                .await?;
            if here.is_none() {
                row["collection_id"] = Value::Null;
            }
        }
        if matches!(
            dump.table.as_str(),
            "native_develop" | "variant_ratings_flags"
        ) {
            let Some(fingerprint) = row.get("_asset_fingerprint").and_then(Value::as_str) else {
                unmatched += 1;
                continue;
            };
            let Some(asset_id) = asset_for_fingerprint(pool, fingerprint).await? else {
                unmatched += 1;
                continue;
            };
            let kind = row
                .get("_variant_kind")
                .and_then(Value::as_str)
                .unwrap_or("master");
            let label = row.get("_variant_label").and_then(Value::as_str);
            let Some(variant_id) = variant_for_asset(pool, asset_id, kind, label).await? else {
                unmatched += 1;
                continue;
            };
            row["variant_id"] = Value::String(variant_id.to_string());
            keep.push(row);
            continue;
        }
        if dump.table == "train_folder" {
            let fingerprints = row
                .get("_asset_fingerprints")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let mut destination = None;
            for fingerprint in fingerprints.iter().filter_map(Value::as_str) {
                if let Some(path) = file_path_for_fingerprint(pool, fingerprint, "raw")
                    .await?
                    .or(file_path_for_fingerprint(pool, fingerprint, "dng").await?)
                    .or(file_path_for_fingerprint(pool, fingerprint, "jpeg").await?)
                    && let Some(parent) = std::path::Path::new(&path).parent()
                {
                    destination = Some(parent.to_string_lossy().to_string());
                    break;
                }
            }
            if let Some(destination) = destination {
                row["dir"] = Value::String(destination);
            } else if !row
                .get("dir")
                .and_then(Value::as_str)
                .is_some_and(|path| std::path::Path::new(path).exists())
            {
                unmatched += 1;
                continue;
            }
        }
        if dump.table == "raw_pair_separated" {
            let mut found = true;
            for (field, fingerprint_key) in [
                ("raw_asset_id", "_raw_fingerprint"),
                ("image_asset_id", "_image_fingerprint"),
            ] {
                let id = match row.get(fingerprint_key).and_then(Value::as_str) {
                    Some(fingerprint) => asset_for_fingerprint(pool, fingerprint).await?,
                    None => None,
                };
                match id {
                    Some(id) => row[field] = Value::String(id.to_string()),
                    None => found = false,
                }
            }
            if found {
                keep.push(row);
            } else {
                unmatched += 1;
            }
            continue;
        }
        if dump.table == "asset_lineage" {
            let mut derived_found = false;
            for (field, fingerprint_key) in [
                ("derived_asset_id", "_derived_fingerprint"),
                ("source_asset_id", "_source_fingerprint"),
            ] {
                let id = if let Some(fingerprint) = row.get(fingerprint_key).and_then(Value::as_str)
                {
                    asset_for_fingerprint(pool, fingerprint).await?
                } else if let Some(id) = row
                    .get(field)
                    .and_then(Value::as_str)
                    .and_then(|s| Uuid::parse_str(s).ok())
                {
                    sqlx::query_scalar("SELECT id FROM asset WHERE id = $1")
                        .bind(id)
                        .fetch_optional(pool)
                        .await?
                } else {
                    None
                };
                if field == "derived_asset_id" {
                    derived_found = id.is_some();
                }
                row[field] = id
                    .map(|id| Value::String(id.to_string()))
                    .unwrap_or(Value::Null);
            }
            if !derived_found {
                unmatched += 1;
                continue;
            }
        }
        let fingerprint = row
            .get("_asset_fingerprint")
            .or_else(|| row.get("_pick_fingerprint"))
            .and_then(Value::as_str)
            .map(str::to_string);
        if let Some(fingerprint) = fingerprint {
            match asset_for_fingerprint(pool, &fingerprint).await? {
                Some(asset_id) => {
                    if dump.table == "stack" {
                        row["pick_asset_id"] = Value::String(asset_id.to_string());
                    } else {
                        row["asset_id"] = Value::String(asset_id.to_string());
                    }
                }
                None if requires_asset(&dump.table) => {
                    unmatched += 1;
                    continue;
                }
                None => {
                    if row.get("asset_id").is_some() {
                        row["asset_id"] = Value::Null;
                    }
                    if row.get("pick_asset_id").is_some() {
                        row["pick_asset_id"] = Value::Null;
                    }
                    unmatched += 1;
                }
            }
        }
        if dump.table == "catalog_asset_source" {
            let master = match row
                .get("asset_id")
                .and_then(Value::as_str)
                .and_then(|id| Uuid::parse_str(id).ok())
            {
                Some(asset_id) => variant_for_asset(pool, asset_id, "master", None).await?,
                None => None,
            };
            row["variant_id"] = master
                .map(|id| Value::String(id.to_string()))
                .unwrap_or(Value::Null);
        }
        if dump.table == "batch_apply_journal"
            && let Some(fingerprint) = row.get("_xmp_fingerprint").and_then(Value::as_str)
        {
            if let Some(path) = file_path_for_fingerprint(pool, fingerprint, "xmp").await? {
                row["xmp_path"] = Value::String(path);
            } else if !row
                .get("xmp_path")
                .and_then(Value::as_str)
                .is_some_and(|path| std::path::Path::new(path).exists())
            {
                unmatched += 1;
                continue;
            }
        }
        keep.push(row);
    }
    *rows = keep;
    Ok(unmatched)
}

fn requires_asset(table: &str) -> bool {
    matches!(
        table,
        "stack_member"
            | "capture_time_correction"
            | "capture_time_correction_history"
            | "catalog_asset_source"
            | "catalog_collection_member_source"
            | "person_constraint"
    )
}

async fn asset_for_fingerprint(pool: &PgPool, fingerprint: &str) -> Result<Option<Uuid>> {
    let hex = fingerprint.strip_prefix("blake3:").unwrap_or(fingerprint);
    let row: Option<(Uuid,)> = sqlx::query_as(
        "SELECT asset_id FROM file WHERE encode(content_fingerprint, 'hex') = $1 ORDER BY kind LIMIT 1",
    )
    .bind(hex)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(id,)| id))
}

async fn variant_for_asset(
    pool: &PgPool,
    asset_id: Uuid,
    kind: &str,
    label: Option<&str>,
) -> Result<Option<Uuid>> {
    let row: Option<(Uuid,)> = sqlx::query_as(
        "SELECT id FROM variant WHERE asset_id = $1 AND kind = $2 \
         AND ($2 = 'master' OR label IS NOT DISTINCT FROM $3) ORDER BY id LIMIT 1",
    )
    .bind(asset_id)
    .bind(kind)
    .bind(label)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(id,)| id))
}

async fn file_path_for_fingerprint(
    pool: &PgPool,
    fingerprint: &str,
    kind: &str,
) -> Result<Option<String>> {
    let hex = fingerprint.strip_prefix("blake3:").unwrap_or(fingerprint);
    let row: Option<(String,)> = sqlx::query_as(
        "SELECT path FROM file WHERE encode(content_fingerprint, 'hex') = $1 AND kind = $2 ORDER BY path LIMIT 1",
    )
    .bind(hex)
    .bind(kind)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(path,)| path))
}

/// A photo of the catalog a backup is restored into.
#[derive(Default)]
struct RestoredPhoto {
    /// Empty while its content has not been read.
    fingerprints: HashSet<String>,
    paths: HashSet<String>,
}

/// Points each row at the photo it was saved from, the surest signs first: the
/// asset itself, the same content at the same path, the same content, and last
/// the path of a photo whose content is not known. A photo known to hold other
/// content is never a match. A sign several rows or several photos answer to
/// says nothing, and what a surer one has settled is no longer in play: the row
/// left without a photo counts as unmatched.
async fn remap_iptc_catalog_rows(pool: &PgPool, rows: &mut Vec<Value>) -> Result<u64> {
    if rows.is_empty() {
        return Ok(0);
    }
    let mut photos: HashMap<Uuid, RestoredPhoto> =
        sqlx::query_scalar::<_, Uuid>("SELECT id FROM asset")
            .fetch_all(pool)
            .await?
            .into_iter()
            .map(|id| (id, RestoredPhoto::default()))
            .collect();
    let files: Vec<(Uuid, Option<String>, String)> = sqlx::query_as(
        "SELECT asset_id, encode(content_fingerprint, 'hex'), path \
         FROM file WHERE kind <> 'xmp'",
    )
    .fetch_all(pool)
    .await?;
    let mut by_fingerprint: HashMap<String, HashSet<Uuid>> = HashMap::new();
    let mut by_path: HashMap<String, HashSet<Uuid>> = HashMap::new();
    for (asset, fingerprint, path) in files {
        let path = canonical_path_text(&path);
        by_path.entry(path.clone()).or_default().insert(asset);
        let photo = photos.entry(asset).or_default();
        photo.paths.insert(path);
        if let Some(fingerprint) = fingerprint {
            by_fingerprint
                .entry(fingerprint.clone())
                .or_default()
                .insert(asset);
            photo.fingerprints.insert(fingerprint);
        }
    }

    struct Saved {
        asset: Option<Uuid>,
        fingerprint: Option<String>,
        path: Option<String>,
    }
    let saved: Vec<Saved> = rows
        .iter()
        .map(|row| {
            let text = |key: &str| row.get(key).and_then(Value::as_str);
            Saved {
                asset: text("asset_id").and_then(|id| Uuid::parse_str(id).ok()),
                fingerprint: text("_asset_fingerprint")
                    .map(|fp| fp.strip_prefix("blake3:").unwrap_or(fp).to_string()),
                path: text("_asset_path").map(canonical_path_text),
            }
        })
        .collect();
    let same_content = |row: &Saved, asset: &Uuid| {
        row.fingerprint
            .as_ref()
            .is_some_and(|fingerprint| photos[asset].fingerprints.contains(fingerprint))
    };
    let content_unknown = |row: &Saved, asset: &Uuid| {
        row.fingerprint.is_none() || photos[asset].fingerprints.is_empty()
    };
    let at = |index: &HashMap<String, HashSet<Uuid>>, key: Option<&String>| -> Vec<Uuid> {
        key.and_then(|key| index.get(key))
            .into_iter()
            .flatten()
            .copied()
            .collect()
    };
    type Sign<'a> = &'a dyn Fn(&Saved) -> Vec<Uuid>;
    let signs: [Sign; 4] = [
        &|row| {
            row.asset
                .filter(|asset| {
                    photos.contains_key(asset)
                        && (same_content(row, asset) || content_unknown(row, asset))
                })
                .into_iter()
                .collect()
        },
        &|row| {
            let mut found = at(&by_fingerprint, row.fingerprint.as_ref());
            found.retain(|asset| {
                row.path
                    .as_ref()
                    .is_some_and(|path| photos[asset].paths.contains(path))
            });
            found
        },
        &|row| at(&by_fingerprint, row.fingerprint.as_ref()),
        &|row| {
            let mut found = at(&by_path, row.path.as_ref());
            found.retain(|asset| content_unknown(row, asset));
            found
        },
    ];

    let mut settled: Vec<Option<Uuid>> = vec![None; saved.len()];
    let mut taken: HashSet<Uuid> = HashSet::new();
    for sign in signs {
        let mut claims: HashMap<Uuid, Vec<usize>> = HashMap::new();
        for (index, row) in saved.iter().enumerate() {
            if settled[index].is_some() {
                continue;
            }
            let mut found = sign(row);
            found.retain(|asset| !taken.contains(asset));
            if let [asset] = found[..] {
                claims.entry(asset).or_default().push(index);
            }
        }
        for (asset, claimants) in claims {
            // Copies saved with the same fields are one answer.
            let fields = |index: &usize| rows[*index].get("fields");
            if claimants
                .iter()
                .all(|index| fields(index) == fields(&claimants[0]))
            {
                settled[claimants[0]] = Some(asset);
                taken.insert(asset);
            }
        }
    }

    let mut unmatched = 0u64;
    let mut keep = Vec::with_capacity(rows.len());
    for (mut row, asset) in rows.drain(..).zip(settled) {
        match asset {
            Some(asset) => {
                row["asset_id"] = Value::String(asset.to_string());
                keep.push(row);
            }
            None => unmatched += 1,
        }
    }
    *rows = keep;
    Ok(unmatched)
}

async fn restore_catalog_iptc(tx: &mut Transaction<'_, Postgres>, rows: &Value) -> Result<u64> {
    let Some(rows) = rows.as_array() else {
        return Err(CatalogError::Invalid(
            "iptc_catalog is not an array".to_string(),
        ));
    };
    if rows.is_empty() {
        return Ok(0);
    }
    let mut parsed: Vec<(Uuid, IptcFields)> = Vec::with_capacity(rows.len());
    let mut seen = HashSet::with_capacity(rows.len());
    for row in rows {
        let Some(asset_id) = row
            .get("asset_id")
            .and_then(Value::as_str)
            .and_then(|id| Uuid::parse_str(id).ok())
        else {
            continue;
        };
        if !seen.insert(asset_id) {
            continue;
        }
        let Some(fields_value) = row.get("fields") else {
            continue;
        };
        let Ok(fields) = serde_json::from_value::<IptcFields>(fields_value.clone()) else {
            continue;
        };
        let clean = sanitize_fields(&fields);
        if !clean.is_empty() {
            parsed.push((asset_id, clean));
        }
    }
    let mut affected = 0u64;
    for chunk in parsed.chunks(RESTORE_CHUNK) {
        let mut ids = Vec::with_capacity(chunk.len());
        let mut jsons = Vec::with_capacity(chunk.len());
        let mut search_texts = Vec::with_capacity(chunk.len());
        let mut creators = Vec::with_capacity(chunk.len());
        let mut cities = Vec::with_capacity(chunk.len());
        let mut captions = Vec::with_capacity(chunk.len());
        let mut copyrights = Vec::with_capacity(chunk.len());
        for (asset_id, fields) in chunk {
            let cols = index_columns(fields);
            ids.push(*asset_id);
            jsons.push(serde_json::to_value(fields)?);
            search_texts.push(cols.search_text);
            creators.push(cols.creator);
            cities.push(cols.city);
            captions.push(cols.caption);
            copyrights.push(cols.copyright);
        }
        affected += sqlx::query(
            "INSERT INTO iptc (asset_id, fields, search_text, creator, city, caption, copyright, in_xmp) \
             SELECT v.asset_id, v.fields, \
                    normalize(v.search_text, NFC), normalize(v.creator, NFC), \
                    normalize(v.city, NFC), normalize(v.caption, NFC), \
                    normalize(v.copyright, NFC), false \
             FROM unnest($1::uuid[], $2::jsonb[], $3::text[], $4::text[], $5::text[], $6::text[], $7::text[]) \
                  AS v(asset_id, fields, search_text, creator, city, caption, copyright) \
             ON CONFLICT (asset_id) DO NOTHING",
        )
        .bind(&ids)
        .bind(&jsons)
        .bind(&search_texts)
        .bind(&creators)
        .bind(&cities)
        .bind(&captions)
        .bind(&copyrights)
        .execute(&mut **tx)
        .await?
        .rows_affected();
    }
    Ok(affected)
}

async fn restore_collection_flags(
    tx: &mut Transaction<'_, Postgres>,
    rows: &Value,
) -> Result<(u64, u64)> {
    let Some(rows) = rows.as_array() else {
        return Err(CatalogError::Invalid(
            "collection_train_include is not an array".to_string(),
        ));
    };
    let mut affected = 0u64;
    for row in rows {
        let Some(id) = row.get("id").and_then(Value::as_str) else {
            continue;
        };
        let id = id
            .parse::<Uuid>()
            .map_err(|error| CatalogError::Invalid(format!("bad collection id: {error}")))?;
        affected += sqlx::query("UPDATE collection SET train_include = true WHERE id = $1")
            .bind(id)
            .execute(&mut **tx)
            .await?
            .rows_affected();
    }
    Ok((affected, rows.len() as u64 - affected))
}

async fn restore_table(tx: &mut Transaction<'_, Postgres>, dump: &TableDump) -> Result<u64> {
    if row_count(&dump.rows) == 0 {
        return Ok(0);
    }
    let spec = DUMP_SPECS
        .iter()
        .find(|spec| spec.name == dump.table)
        .ok_or_else(|| CatalogError::Invalid(format!("unknown backup table {}", dump.table)))?;
    if spec.name == "collection_train_include" {
        return Ok(0);
    }
    let keys = dump
        .rows
        .as_array()
        .and_then(|rows| rows.first())
        .and_then(Value::as_object)
        .ok_or_else(|| CatalogError::Invalid(format!("invalid rows for {}", dump.table)))?;
    let available: Vec<(String,)> = sqlx::query_as(
        "SELECT column_name FROM information_schema.columns WHERE table_schema = 'public' AND table_name = $1 ORDER BY ordinal_position",
    )
    .bind(spec.source_table)
    .fetch_all(&mut **tx)
    .await?;
    let columns: Vec<String> = available
        .into_iter()
        .map(|(column,)| column)
        .filter(|column| keys.contains_key(column))
        .collect();
    if columns.is_empty() {
        return Ok(0);
    }
    let quoted = columns
        .iter()
        .map(|column| format!("\"{column}\""))
        .collect::<Vec<_>>();
    let selected = quoted
        .iter()
        .map(|column| format!("restored.{column}"))
        .collect::<Vec<_>>();
    let sql = format!(
        "INSERT INTO {} ({}) SELECT {} FROM jsonb_populate_recordset(NULL::{}, $1) AS restored {}",
        spec.source_table,
        quoted.join(", "),
        selected.join(", "),
        spec.source_table,
        conflict_clause(spec.source_table, &columns)
    );
    let rows = dump.rows.as_array().map(Vec::as_slice).unwrap_or_default();
    let mut affected = 0;
    for chunk in rows.chunks(RESTORE_CHUNK) {
        affected += sqlx::query(sqlx::AssertSqlSafe(sql.clone()))
            .bind(Value::Array(chunk.to_vec()))
            .execute(&mut **tx)
            .await?
            .rows_affected();
    }
    Ok(affected)
}

fn conflict_clause(table: &str, columns: &[String]) -> String {
    let key = match table {
        "develop" => "variant_id",
        "stack" => "id",
        "stack_member" => "stack_id, asset_id",
        "asset_lineage" => "derived_asset_id, ordinal",
        "job_policy" => "stage",
        "batch_apply_journal" => "batch_id, asset_id",
        "train_folder" => "dir",
        "capture_time_correction" => "asset_id",
        "capture_time_correction_history" => "id",
        _ => return "ON CONFLICT DO NOTHING".to_string(),
    };
    if !matches!(
        table,
        "develop" | "batch_apply_journal" | "capture_time_correction"
    ) {
        return format!("ON CONFLICT ({key}) DO NOTHING");
    }
    let key_columns: Vec<&str> = key.split(", ").collect();
    let updates = columns
        .iter()
        .filter(|column| !key_columns.contains(&column.as_str()))
        .map(|column| format!("\"{column}\" = EXCLUDED.\"{column}\""))
        .collect::<Vec<_>>();
    if updates.is_empty() {
        return format!("ON CONFLICT ({key}) DO NOTHING");
    }
    let predicate = match table {
        "develop" => {
            " WHERE EXCLUDED.adjustments->>'source' = 'native-redlnx' AND (EXCLUDED.adjustments->>'saved_at')::timestamptz >= COALESCE((develop.adjustments->>'saved_at')::timestamptz, '-infinity'::timestamptz)"
        }
        "batch_apply_journal" => " WHERE EXCLUDED.ts >= batch_apply_journal.ts",
        "capture_time_correction" => {
            " WHERE EXCLUDED.updated_ts >= capture_time_correction.updated_ts"
        }
        _ => "",
    };
    format!(
        "ON CONFLICT ({key}) DO UPDATE SET {}{predicate}",
        updates.join(", ")
    )
}

fn row_count(rows: &Value) -> u64 {
    rows.as_array().map_or(0, |rows| rows.len() as u64)
}
