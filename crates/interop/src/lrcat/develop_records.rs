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

//! Loading develop records from the catalog.
//!
//! The core `load_develop_records*` query: composes the settings/collection/
//! path/metadata SELECT, applies collection & folder scoping (SQL CTE filter or
//! in-Rust matchers), accumulates the latest settings per image, and enriches
//! each record with harvested camera metadata.

use rusqlite::{Connection, params_from_iter, types::Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::lrcat::camera_metadata::load_camera_metadata_map;
use crate::lrcat::catalog::{
    detect_settings_source, has_table, normalize_catalog_pick_status, normalize_catalog_rating,
    normalize_optional_text, open_catalog, path_select_exprs, path_tables_join, pick_column,
    quote_ident, table_columns, value_ref_to_f32, value_ref_to_string,
};
use crate::lrcat::metadata_filter::metadata_filter_sql;
use crate::lrcat::provenance_columns::{
    ProvenanceValues, provenance_select_exprs, read_provenance_values,
};
use crate::lrcat::types::{LrcatDevelopRecord, LrcatLoadResult, LrcatMetadataFilter};

pub fn load_develop_records(
    catalog_path: &Path,
    collection_filters: &[String],
) -> Result<LrcatLoadResult, String> {
    load_develop_records_filtered(catalog_path, collection_filters, &[])
}

pub fn load_develop_records_filtered(
    catalog_path: &Path,
    collection_filters: &[String],
    folder_filters: &[String],
) -> Result<LrcatLoadResult, String> {
    load_develop_records_filtered_with_metadata(
        catalog_path,
        collection_filters,
        folder_filters,
        None,
    )
}

pub fn load_develop_records_filtered_with_metadata(
    catalog_path: &Path,
    collection_filters: &[String],
    folder_filters: &[String],
    metadata_filter: Option<&LrcatMetadataFilter>,
) -> Result<LrcatLoadResult, String> {
    let conn = open_catalog(catalog_path)?;
    load_develop_records_from_connection(&conn, collection_filters, folder_filters, metadata_filter)
}

pub(crate) fn load_develop_records_from_connection(
    conn: &Connection,
    collection_filters: &[String],
    folder_filters: &[String],
    metadata_filter: Option<&LrcatMetadataFilter>,
) -> Result<LrcatLoadResult, String> {
    let source = detect_settings_source(conn)?;
    let normalized_filters: Vec<String> = collection_filters
        .iter()
        .map(|name| name.trim())
        .filter(|name| !name.is_empty())
        .map(|name| name.to_string())
        .collect();
    let normalized_folder_filters: Vec<String> = folder_filters
        .iter()
        .map(|folder| normalize_folder_filter(folder))
        .filter(|folder| !folder.is_empty())
        .collect();

    let has_collection_tables =
        has_table(conn, "AgLibraryCollection")? && has_table(conn, "AgLibraryCollectionImage")?;
    let has_image_table = has_table(conn, "Adobe_images")?;
    let has_path_tables = has_image_table
        && has_table(conn, "AgLibraryFile")?
        && has_table(conn, "AgLibraryFolder")?
        && has_table(conn, "AgLibraryRootFolder")?;
    let image_columns = if has_image_table {
        table_columns(conn, "Adobe_images")?
    } else {
        Vec::new()
    };
    let settings_columns = table_columns(conn, &source.table)?;

    let metadata_filter = metadata_filter.filter(|filter| filter.has_filters());
    if metadata_filter.is_some() && !has_image_table {
        return Ok(LrcatLoadResult {
            records: Vec::new(),
            source_table: source.table,
        });
    }

    if !normalized_filters.is_empty() && !has_collection_tables {
        return Err(
            "Collection filtering requested, but AgLibraryCollection/AgLibraryCollectionImage tables were not found"
                .to_string(),
        );
    }

    if !normalized_folder_filters.is_empty() && !has_path_tables {
        return Err(
            "Folder filtering requested, but Lightroom path tables were not found".to_string(),
        );
    }

    let use_collection_sql_filter =
        !normalized_filters.is_empty() && normalized_folder_filters.is_empty();

    let collection_cte_prefix = if has_collection_tables {
        collection_query_prefix(
            use_collection_sql_filter,
            if use_collection_sql_filter {
                normalized_filters.len()
            } else {
                0
            },
        )
    } else {
        String::new()
    };

    let collection_select = if has_collection_tables {
        "cp.path"
    } else {
        "NULL"
    };

    let [
        root_select,
        folder_select,
        base_name_select,
        extension_select,
    ] = path_select_exprs(has_path_tables);
    let rating_select = if has_path_tables {
        pick_column(&image_columns, &["rating"])
            .as_ref()
            .map(|column| format!("img.{}", quote_ident(column)))
            .unwrap_or_else(|| "NULL".to_string())
    } else {
        "NULL".to_string()
    };
    let color_label_select = if has_path_tables {
        pick_column(&image_columns, &["colorLabels", "colorLabel", "label"])
            .as_ref()
            .map(|column| format!("img.{}", quote_ident(column)))
            .unwrap_or_else(|| "NULL".to_string())
    } else {
        "NULL".to_string()
    };
    let pick_select = if has_path_tables {
        pick_column(&image_columns, &["pick", "pickStatus", "flag", "flagged"])
            .as_ref()
            .map(|column| format!("img.{}", quote_ident(column)))
            .unwrap_or_else(|| "NULL".to_string())
    } else {
        "NULL".to_string()
    };

    let [
        flag_select,
        touch_time_select,
        master_image_select,
        copy_name_select,
    ] = provenance_select_exprs(&settings_columns, &image_columns, has_path_tables);

    let mut query = format!(
        "{collection_cte_prefix}SELECT ds.{image_col}, ds.{settings_col}, {collection_select}, {root_select}, {folder_select}, {base_name_select}, {extension_select}, {rating_select}, {color_label_select}, {pick_select}, {flag_select}, {touch_time_select}, {master_image_select}, {copy_name_select} \
         FROM {table} ds",
        image_col = source.image_column,
        settings_col = source.settings_column,
        table = source.table,
        collection_cte_prefix = collection_cte_prefix,
        collection_select = collection_select,
        root_select = root_select,
        folder_select = folder_select,
        base_name_select = base_name_select,
        extension_select = extension_select,
        rating_select = rating_select,
        color_label_select = color_label_select,
        pick_select = pick_select,
    );

    let (metadata_join, metadata_where, metadata_params) = metadata_filter_sql(
        metadata_filter,
        &image_columns,
        "filter_img",
        &format!("ds.{}", quote_ident(&source.image_column)),
    );
    if !metadata_join.is_empty() {
        query.push(' ');
        query.push_str(&metadata_join);
    }

    let legacy_join_rewrite_enabled = false;
    if legacy_join_rewrite_enabled && has_path_tables {
        query = query.replacen(
            " WHERE",
            " LEFT JOIN Adobe_images img ON img.id_local = ds.image \\\n+         LEFT JOIN AgLibraryFile fi ON fi.id_local = img.rootFile \\\n+         LEFT JOIN AgLibraryFolder fo ON fo.id_local = fi.folder \\\n+         LEFT JOIN AgLibraryRootFolder rf ON rf.id_local = fo.rootFolder \\\n+         WHERE",
            1,
        );
    }

    if legacy_join_rewrite_enabled && has_collection_tables {
        query = query.replacen(
            " WHERE",
            " LEFT JOIN AgLibraryCollectionImage ci ON ci.image = ds.image \\\n+         LEFT JOIN AgLibraryCollection c ON c.id_local = ci.collection \\\n+         WHERE",
            1,
        );
    }

    if has_path_tables {
        query.push_str(&format!(
            " LEFT JOIN Adobe_images img ON img.id_local = ds.{image_col}",
            image_col = source.image_column,
        ));
        query.push_str(&path_tables_join("img"));
    }

    if has_collection_tables {
        query.push_str(&format!(
            " LEFT JOIN AgLibraryCollectionImage ci ON ci.image = ds.{image_col} \
             LEFT JOIN AgLibraryCollection c ON c.id_local = ci.collection",
            image_col = source.image_column,
        ));
        if !use_collection_sql_filter {
            query.push_str(" LEFT JOIN collection_paths cp ON cp.id = ci.collection");
        } else {
            query.push_str(
                " LEFT JOIN collection_ancestors ca ON ca.child = ci.collection \
                 LEFT JOIN collection_paths cp ON cp.id = ca.ancestor",
            );
        }
    }

    query.push_str(&format!(
        " WHERE ds.{settings_col} IS NOT NULL \
           AND LENGTH(ds.{settings_col}) > 10 {metadata_where}",
        settings_col = source.settings_column,
        metadata_where = metadata_where,
    ));

    if use_collection_sql_filter {
        query.push_str(&format!(
            " AND ds.{image_col} IN ( \
                SELECT ci.image \
                FROM AgLibraryCollectionImage ci \
                JOIN selected_collection_descendants scd ON scd.id = ci.collection \
              )",
            image_col = source.image_column,
        ));
    }

    if let Some(order_column) = &source.order_column {
        query.push_str(&format!(" ORDER BY ds.{order_column} ASC"));
    }

    let mut stmt = conn
        .prepare(&query)
        .map_err(|e| format!("Failed preparing Lightroom query: {}", e))?;

    #[derive(Default)]
    struct RowAccumulator {
        settings_blob: String,
        collections: HashSet<String>,
        raw_path: Option<String>,
        rating: Option<i8>,
        color_label: Option<String>,
        pick_status: Option<i8>,
        provenance: ProvenanceValues,
    }

    let mut latest_by_image: HashMap<i64, RowAccumulator> = HashMap::new();

    let mut absorb_row = |row: &rusqlite::Row<'_>| -> Result<(), String> {
        let image_id: i64 = row
            .get(0)
            .map_err(|e| format!("Failed reading image id from catalog row: {}", e))?;
        let settings_blob: String = row
            .get(1)
            .map_err(|e| format!("Failed reading develop settings from catalog row: {}", e))?;
        let collection_name: Option<String> = row
            .get(2)
            .map_err(|e| format!("Failed reading collection name from catalog row: {}", e))?;
        let root_path: Option<String> = row
            .get(3)
            .map_err(|e| format!("Failed reading root path from catalog row: {}", e))?;
        let folder_path: Option<String> = row
            .get(4)
            .map_err(|e| format!("Failed reading folder path from catalog row: {}", e))?;
        let base_name: Option<String> = row
            .get(5)
            .map_err(|e| format!("Failed reading base name from catalog row: {}", e))?;
        let extension: Option<String> = row
            .get(6)
            .map_err(|e| format!("Failed reading extension from catalog row: {}", e))?;
        let rating = row
            .get_ref(7)
            .ok()
            .and_then(value_ref_to_f32)
            .map(normalize_catalog_rating);
        let color_label = row
            .get_ref(8)
            .ok()
            .and_then(value_ref_to_string)
            .and_then(normalize_optional_text);
        let pick_status = row
            .get_ref(9)
            .ok()
            .and_then(value_ref_to_f32)
            .map(normalize_catalog_pick_status);
        let provenance = read_provenance_values(row, 10);

        let trimmed = settings_blob.trim();
        if trimmed.is_empty() {
            return Ok(());
        }

        let raw_path = compose_raw_path(
            root_path.as_deref(),
            folder_path.as_deref(),
            base_name.as_deref(),
            extension.as_deref(),
        );

        if !use_collection_sql_filter
            && (!normalized_filters.is_empty() || !normalized_folder_filters.is_empty())
            && !row_matches_develop_scope(
                collection_name.as_deref(),
                raw_path.as_deref(),
                &normalized_filters,
                &normalized_folder_filters,
            )
        {
            return Ok(());
        }

        let entry = latest_by_image.entry(image_id).or_default();
        entry.settings_blob = trimmed.to_string();

        if let Some(name) = collection_name {
            let normalized = name.trim();
            if !normalized.is_empty() {
                entry.collections.insert(normalized.to_string());
            }
        }

        if entry.raw_path.is_none() {
            entry.raw_path = raw_path;
        }
        if entry.rating.is_none() {
            entry.rating = rating;
        }
        if entry.color_label.is_none() {
            entry.color_label = color_label;
        }
        if entry.pick_status.is_none() {
            entry.pick_status = pick_status;
        }
        if entry.provenance.has_develop_adjustments.is_none() {
            entry.provenance.has_develop_adjustments = provenance.has_develop_adjustments;
        }
        if entry.provenance.touch_time_unix_seconds.is_none() {
            entry.provenance.touch_time_unix_seconds = provenance.touch_time_unix_seconds;
        }
        if entry.provenance.master_image.is_none() {
            entry.provenance.master_image = provenance.master_image;
        }
        if entry.provenance.copy_name.is_none() {
            entry.provenance.copy_name = provenance.copy_name;
        }

        Ok(())
    };

    let mut query_params: Vec<Value> = Vec::new();
    if use_collection_sql_filter {
        query_params.extend(normalized_filters.iter().cloned().map(Value::Text));
    }
    query_params.extend(metadata_params);

    let mut rows = stmt
        .query(params_from_iter(query_params))
        .map_err(|e| format!("Failed reading Lightroom catalog rows: {}", e))?;
    while let Some(row) = rows
        .next()
        .map_err(|e| format!("Failed reading Lightroom row: {}", e))?
    {
        absorb_row(row)?;
    }

    let camera_metadata_by_image = load_camera_metadata_map(conn).unwrap_or_default();

    let mut records: Vec<LrcatDevelopRecord> = latest_by_image
        .into_iter()
        .map(|(image_id, entry)| {
            let metadata = camera_metadata_by_image.get(&image_id);
            LrcatDevelopRecord {
                image_id,
                settings_blob: entry.settings_blob,
                collection_names: {
                    let mut names: Vec<String> = entry.collections.into_iter().collect();
                    names.sort_by_key(|a| a.to_lowercase());
                    names
                },
                raw_path: entry.raw_path,
                rating: entry.rating,
                color_label: entry.color_label,
                pick_status: entry.pick_status,
                camera_make: metadata.and_then(|m| m.make.clone()),
                camera_model: metadata.and_then(|m| m.model.clone()),
                iso: metadata.and_then(|m| m.iso),
                focal_length: metadata.and_then(|m| m.focal_length),
                aperture: metadata.and_then(|m| m.aperture),
                exposure_time: metadata.and_then(|m| m.exposure_time),
                capture_date: metadata.and_then(|m| m.capture_date.clone()),
                has_develop_adjustments: entry.provenance.has_develop_adjustments,
                touch_time_unix_seconds: entry.provenance.touch_time_unix_seconds,
                master_image: entry.provenance.master_image,
                copy_name: entry.provenance.copy_name,
                gps_latitude: metadata.and_then(|m| m.gps_latitude),
                gps_longitude: metadata.and_then(|m| m.gps_longitude),
            }
        })
        .collect();
    records.sort_by_key(|record| record.image_id);

    Ok(LrcatLoadResult {
        records,
        source_table: source.table,
    })
}

pub(crate) fn compose_raw_path(
    root_path: Option<&str>,
    folder_path: Option<&str>,
    base_name: Option<&str>,
    extension: Option<&str>,
) -> Option<String> {
    let root = root_path?.trim();
    let base = base_name?.trim();
    let ext = extension?.trim();
    if root.is_empty() || base.is_empty() || ext.is_empty() {
        return None;
    }

    let mut path = root.to_string();
    if let Some(folder) = folder_path {
        let cleaned = folder.trim();
        if !cleaned.is_empty() {
            if !path.ends_with('/') && !path.ends_with('\\') {
                path.push('/');
            }
            path.push_str(cleaned.trim_start_matches('/').trim_start_matches('\\'));
        }
    }

    if !path.ends_with('/') && !path.ends_with('\\') {
        path.push('/');
    }

    path.push_str(base);
    path.push('.');
    path.push_str(ext);

    Some(path)
}

fn row_matches_develop_scope(
    collection_name: Option<&str>,
    raw_path: Option<&str>,
    collection_filters: &[String],
    folder_filters: &[String],
) -> bool {
    if !collection_filters.is_empty()
        && let Some(collection) = collection_name
            .map(str::trim)
            .filter(|value| !value.is_empty())
    {
        let collection_key = collection.to_lowercase();
        if collection_filters
            .iter()
            .any(|filter| collection_filter_matches(filter, &collection_key))
        {
            return true;
        }
    }

    if !folder_filters.is_empty()
        && let Some(folder) = raw_path.and_then(catalog_folder_filter)
    {
        return folder_filters
            .iter()
            .any(|filter| folder_filter_matches(filter, &folder));
    }

    false
}

fn collection_filter_matches(selected: &str, current_lowercase: &str) -> bool {
    let selected = selected.trim().to_lowercase();
    if selected.is_empty() {
        return false;
    }

    current_lowercase == selected
        || current_lowercase
            .strip_prefix(&format!("{selected} / "))
            .is_some()
        || current_lowercase
            .rsplit(" / ")
            .next()
            .is_some_and(|leaf| leaf == selected)
        || current_lowercase.contains(&format!(" / {selected} /"))
}

fn catalog_folder_filter(raw_path: &str) -> Option<String> {
    let normalized = raw_path.trim().replace('\\', "/");
    let (parent, _) = normalized.rsplit_once('/')?;
    let folder = parent.trim().trim_end_matches('/');
    if folder.is_empty() {
        None
    } else {
        Some(folder.to_string())
    }
}

fn folder_filter_matches(selected: &str, current: &str) -> bool {
    let selected = normalize_folder_filter(selected);
    let current = normalize_folder_filter(current);
    !selected.is_empty()
        && !current.is_empty()
        && (current == selected
            || current
                .strip_prefix(&selected)
                .is_some_and(|rest| rest.starts_with('/')))
}

fn normalize_folder_filter(value: &str) -> String {
    value
        .trim()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_lowercase()
}

pub(crate) fn collection_query_prefix(include_ancestors: bool, filter_count: usize) -> String {
    let mut ctes = vec![collection_paths_cte().to_string()];
    if include_ancestors {
        ctes.push(collection_ancestors_cte().to_string());
    }
    if filter_count > 0 {
        let values = vec!["(LOWER(TRIM(?)))"; filter_count].join(", ");
        ctes.push(format!("selected_filters(value) AS (VALUES {values})"));
        ctes.push(
            "selected_collections(id) AS ( \
               SELECT cp.id \
               FROM collection_paths cp \
               WHERE EXISTS ( \
                 SELECT 1 FROM selected_filters sf \
                 WHERE sf.value = LOWER(cp.name) OR sf.value = LOWER(cp.path) \
               ) \
             )"
            .to_string(),
        );
        ctes.push(
            "selected_collection_descendants(id) AS ( \
               SELECT id FROM selected_collections \
               UNION \
               SELECT c.id_local \
               FROM AgLibraryCollection c \
               JOIN selected_collection_descendants scd ON c.parent = scd.id \
             )"
            .to_string(),
        );
    }

    format!("WITH RECURSIVE {} ", ctes.join(", "))
}

fn collection_paths_cte() -> &'static str {
    "collection_paths(id, name, path, parent) AS ( \
       SELECT c.id_local, TRIM(c.name), TRIM(c.name), c.parent \
       FROM AgLibraryCollection c \
       WHERE c.name IS NOT NULL \
         AND LENGTH(TRIM(c.name)) > 0 \
         AND (c.parent IS NULL OR NOT EXISTS ( \
           SELECT 1 FROM AgLibraryCollection p WHERE p.id_local = c.parent \
         )) \
       UNION \
       SELECT c.id_local, TRIM(c.name), collection_paths.path || ' / ' || TRIM(c.name), c.parent \
       FROM AgLibraryCollection c \
       JOIN collection_paths ON c.parent = collection_paths.id \
       WHERE c.name IS NOT NULL \
         AND LENGTH(TRIM(c.name)) > 0 \
         AND c.id_local != collection_paths.id \
     )"
}

fn collection_ancestors_cte() -> &'static str {
    "collection_ancestors(child, ancestor) AS ( \
       SELECT id, id FROM collection_paths \
       UNION \
       SELECT ca.child, c.parent \
       FROM collection_ancestors ca \
       JOIN AgLibraryCollection c ON c.id_local = ca.ancestor \
       WHERE c.parent IS NOT NULL \
     )"
}
