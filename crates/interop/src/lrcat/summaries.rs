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

//! Collection and folder summaries.
//!
//! Lists developed-collection names and builds collection / folder summary rows
//! (developed image counts, direct vs nested) via recursive CTEs over the
//! catalog's collection and folder trees.

use rusqlite::{params_from_iter, types::Value};
use std::path::Path;

use crate::lrcat::catalog::{
    detect_settings_source, has_table, open_catalog, quote_ident, table_columns,
};
use crate::lrcat::develop_records::collection_query_prefix;
use crate::lrcat::metadata_filter::metadata_filter_sql;
use crate::lrcat::types::{LrcatCollectionSummary, LrcatFolderSummary, LrcatMetadataFilter};

fn compose_folder_path(root_path: Option<&str>, folder_path: Option<&str>) -> Option<String> {
    let root = root_path?.trim();
    let folder = folder_path?.trim();
    if root.is_empty() || folder.is_empty() {
        return None;
    }

    let mut path = root.replace('\\', "/").trim_end_matches('/').to_string();
    let cleaned_folder = folder.replace('\\', "/");
    let cleaned_folder = cleaned_folder
        .trim()
        .trim_start_matches('/')
        .trim_end_matches('/');
    if !cleaned_folder.is_empty() {
        if !path.ends_with('/') {
            path.push('/');
        }
        path.push_str(cleaned_folder);
    }

    if path.is_empty() { None } else { Some(path) }
}

fn folder_summary_name(path: &str) -> String {
    path.trim_matches('/')
        .rsplit('/')
        .map(str::trim)
        .find(|part| !part.is_empty())
        .unwrap_or("Folder")
        .to_string()
}

pub fn list_collections(catalog_path: &Path) -> Result<Vec<String>, String> {
    let conn = open_catalog(catalog_path)?;

    if !has_table(&conn, "AgLibraryCollection")? || !has_table(&conn, "AgLibraryCollectionImage")? {
        return Ok(Vec::new());
    }

    let source = detect_settings_source(&conn)?;

    let sql = format!(
        "{collection_ctes}, \
         collection_tree(root, child) AS ( \
           SELECT id, id FROM collection_paths \
           UNION \
           SELECT collection_tree.root, c.id_local \
           FROM collection_tree \
           JOIN AgLibraryCollection c ON c.parent = collection_tree.child \
         ), \
         developed_images(image) AS ( \
           SELECT DISTINCT ds.{image_col} \
           FROM {table} ds \
           WHERE ds.{settings_col} IS NOT NULL \
             AND LENGTH(ds.{settings_col}) > 10 \
         ) \
         SELECT cp.path \
         FROM collection_paths cp \
         JOIN collection_tree ct ON ct.root = cp.id \
         JOIN AgLibraryCollectionImage ci ON ci.collection = ct.child \
         JOIN developed_images di ON di.image = ci.image \
         GROUP BY cp.id, cp.path \
         HAVING COUNT(DISTINCT di.image) > 0 \
         ORDER BY cp.path COLLATE NOCASE",
        collection_ctes = collection_query_prefix(false, 0),
        image_col = quote_ident(&source.image_column),
        settings_col = quote_ident(&source.settings_column),
        table = quote_ident(&source.table),
    );

    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| format!("Failed preparing collection query: {}", e))?;

    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|e| format!("Failed reading collection names: {}", e))?;

    let mut names: Vec<String> = Vec::new();
    for row in rows {
        let value = row.map_err(|e| format!("Failed decoding collection name: {}", e))?;
        if !value.trim().is_empty() {
            names.push(value);
        }
    }

    Ok(names)
}

pub fn list_collection_summaries(
    catalog_path: &Path,
    min_items: usize,
    max_summaries: usize,
) -> Result<Vec<LrcatCollectionSummary>, String> {
    list_collection_summaries_filtered(catalog_path, min_items, max_summaries, None)
}

pub fn list_collection_summaries_filtered(
    catalog_path: &Path,
    min_items: usize,
    max_summaries: usize,
    metadata_filter: Option<&LrcatMetadataFilter>,
) -> Result<Vec<LrcatCollectionSummary>, String> {
    let conn = open_catalog(catalog_path)?;
    if !has_table(&conn, "AgLibraryCollection")? || !has_table(&conn, "AgLibraryCollectionImage")? {
        return Ok(Vec::new());
    }
    let has_image_table = has_table(&conn, "Adobe_images")?;
    if metadata_filter.is_some_and(LrcatMetadataFilter::has_filters) && !has_image_table {
        return Ok(Vec::new());
    }

    let source = detect_settings_source(&conn)?;
    let image_columns = if has_image_table {
        table_columns(&conn, "Adobe_images")?
    } else {
        Vec::new()
    };
    let (metadata_join, metadata_where, mut metadata_params) = metadata_filter_sql(
        metadata_filter,
        &image_columns,
        "img",
        &format!("ds.{}", quote_ident(&source.image_column)),
    );
    let min_items = min_items.max(1) as i64;
    let max_summaries = max_summaries.max(1) as i64;
    let sql = format!(
        "{collection_ctes}, \
         collection_tree(root, child) AS ( \
           SELECT id, id FROM collection_paths \
           UNION \
           SELECT collection_tree.root, c.id_local \
           FROM collection_tree \
           JOIN AgLibraryCollection c ON c.parent = collection_tree.child \
          ), \
          developed_images(image) AS ( \
            SELECT DISTINCT ds.{image_col} \
            FROM {table} ds \
            {metadata_join} \
            WHERE ds.{settings_col} IS NOT NULL \
              AND LENGTH(ds.{settings_col}) > 10 {metadata_where} \
          ) \
         SELECT cp.id, cp.name, cp.path, COUNT(DISTINCT di.image) AS developed_count, \
                COUNT(DISTINCT CASE WHEN ci.collection = cp.id THEN di.image END) AS direct_count \
         FROM collection_paths cp \
         JOIN collection_tree ct ON ct.root = cp.id \
         JOIN AgLibraryCollectionImage ci ON ci.collection = ct.child \
         JOIN developed_images di ON di.image = ci.image \
         GROUP BY cp.id, cp.name, cp.path \
          HAVING COUNT(DISTINCT di.image) >= ? \
          ORDER BY developed_count DESC, cp.path COLLATE NOCASE \
          LIMIT ?",
        collection_ctes = collection_query_prefix(false, 0),
        image_col = quote_ident(&source.image_column),
        settings_col = quote_ident(&source.settings_column),
        table = quote_ident(&source.table),
        metadata_join = metadata_join,
        metadata_where = metadata_where,
    );

    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| format!("Failed preparing collection summary query: {}", e))?;
    metadata_params.push(Value::Integer(min_items));
    metadata_params.push(Value::Integer(max_summaries));
    let rows = stmt
        .query_map(params_from_iter(metadata_params), |row| {
            let developed_count: i64 = row.get(3)?;
            let direct_developed_image_count: i64 = row.get(4)?;
            Ok(LrcatCollectionSummary {
                id: row.get(0)?,
                name: row.get(1)?,
                path: row.get(2)?,
                developed_image_count: developed_count.max(0) as usize,
                direct_developed_image_count: direct_developed_image_count.max(0) as usize,
            })
        })
        .map_err(|e| format!("Failed reading collection summaries: {}", e))?;

    let mut summaries = Vec::new();
    for row in rows {
        summaries.push(row.map_err(|e| format!("Failed decoding collection summary: {}", e))?);
    }

    Ok(summaries)
}

/// The catalog's root folders, as stored: `absolutePath`,
/// the prefix of every image path below it, with its trailing `/`.
pub fn list_root_folders(catalog_path: &Path) -> Result<Vec<String>, String> {
    let conn = open_catalog(catalog_path)?;
    if !has_table(&conn, "AgLibraryRootFolder")? {
        return Ok(Vec::new());
    }
    let mut stmt = conn
        .prepare(
            "SELECT absolutePath FROM AgLibraryRootFolder \
             WHERE absolutePath IS NOT NULL ORDER BY absolutePath",
        )
        .map_err(|e| format!("Failed preparing root folder query: {}", e))?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|e| format!("Failed reading root folders: {}", e))?;
    rows.collect::<Result<_, _>>()
        .map_err(|e| format!("Failed reading root folders: {}", e))
}

pub fn list_folder_summaries(
    catalog_path: &Path,
    min_items: usize,
    max_summaries: usize,
) -> Result<Vec<LrcatFolderSummary>, String> {
    list_folder_summaries_filtered(catalog_path, min_items, max_summaries, None)
}

pub fn list_folder_summaries_filtered(
    catalog_path: &Path,
    min_items: usize,
    max_summaries: usize,
    metadata_filter: Option<&LrcatMetadataFilter>,
) -> Result<Vec<LrcatFolderSummary>, String> {
    let conn = open_catalog(catalog_path)?;
    let has_path_tables = has_table(&conn, "Adobe_images")?
        && has_table(&conn, "AgLibraryFile")?
        && has_table(&conn, "AgLibraryFolder")?
        && has_table(&conn, "AgLibraryRootFolder")?;
    if !has_path_tables {
        return Ok(Vec::new());
    }

    let source = detect_settings_source(&conn)?;
    let image_columns = table_columns(&conn, "Adobe_images")?;
    let (metadata_join, metadata_where, mut metadata_params) = metadata_filter_sql(
        metadata_filter,
        &image_columns,
        "meta_img",
        &format!("ds.{}", quote_ident(&source.image_column)),
    );
    let min_items = min_items.max(1) as i64;
    let max_summaries = max_summaries.max(1) as i64;
    let sql = format!(
        "WITH RECURSIVE \
         folder_paths(id, root_path, folder_path, parent) AS ( \
           SELECT fo.id_local, rf.absolutePath, fo.pathFromRoot, fo.parentId \
           FROM AgLibraryFolder fo \
           JOIN AgLibraryRootFolder rf ON rf.id_local = fo.rootFolder \
           WHERE fo.pathFromRoot IS NOT NULL \
             AND LENGTH(TRIM(fo.pathFromRoot)) > 0 \
         ), \
         folder_tree(root, child) AS ( \
           SELECT id, id FROM folder_paths \
           UNION \
           SELECT folder_tree.root, fo.id_local \
           FROM folder_tree \
           JOIN AgLibraryFolder fo ON fo.parentId = folder_tree.child \
         ), \
          developed_images(image) AS ( \
            SELECT DISTINCT ds.{image_col} \
            FROM {table} ds \
            {metadata_join} \
            WHERE ds.{settings_col} IS NOT NULL \
              AND LENGTH(ds.{settings_col}) > 10 {metadata_where} \
          ) \
         SELECT fp.id, fp.root_path, fp.folder_path, COUNT(DISTINCT di.image) AS developed_count, \
                COUNT(DISTINCT CASE WHEN fi.folder = fp.id THEN di.image END) AS direct_count \
         FROM folder_paths fp \
         JOIN folder_tree ft ON ft.root = fp.id \
         JOIN AgLibraryFile fi ON fi.folder = ft.child \
         JOIN Adobe_images img ON img.rootFile = fi.id_local \
         JOIN developed_images di ON di.image = img.id_local \
         GROUP BY fp.id, fp.root_path, fp.folder_path \
          HAVING COUNT(DISTINCT di.image) >= ? \
          ORDER BY developed_count DESC, fp.folder_path COLLATE NOCASE \
          LIMIT ?",
        image_col = quote_ident(&source.image_column),
        settings_col = quote_ident(&source.settings_column),
        table = quote_ident(&source.table),
        metadata_join = metadata_join,
        metadata_where = metadata_where,
    );

    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| format!("Failed preparing folder summary query: {}", e))?;
    metadata_params.push(Value::Integer(min_items));
    metadata_params.push(Value::Integer(max_summaries));
    let rows = stmt
        .query_map(params_from_iter(metadata_params), |row| {
            let id: i64 = row.get(0)?;
            let root_path: Option<String> = row.get(1)?;
            let folder_path: Option<String> = row.get(2)?;
            let developed_count: i64 = row.get(3)?;
            let direct_developed_image_count: i64 = row.get(4)?;
            Ok((
                id,
                root_path,
                folder_path,
                developed_count,
                direct_developed_image_count,
            ))
        })
        .map_err(|e| format!("Failed reading folder summaries: {}", e))?;

    let mut summaries = Vec::new();
    for row in rows {
        let (id, root_path, folder_path, developed_count, direct_developed_image_count) =
            row.map_err(|e| format!("Failed decoding folder summary: {}", e))?;
        if let Some(path) = compose_folder_path(root_path.as_deref(), folder_path.as_deref()) {
            summaries.push(LrcatFolderSummary {
                id,
                name: folder_summary_name(&path),
                path,
                developed_image_count: developed_count.max(0) as usize,
                direct_developed_image_count: direct_developed_image_count.max(0) as usize,
            });
        }
    }

    Ok(summaries)
}
