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

mod files;
mod model;
mod store;

use std::path::{Path, PathBuf};

use chrono::Utc;
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::{CatalogError, Result};
use crate::store::Store;

pub use model::{
    BACKUP_EXT, BUNDLE_SCHEMA_VERSION, BackupCarrier, BackupEstimate, BackupManifest, BackupReport,
    RestoreMode, RestoreReport, TABLE_INVENTORY, TableCount, TableInventory,
};

use model::{
    COLLECTIONS_DIR, CatalogBackupData, DATA_FILE, MANIFEST_FILE, NAME_BEFORE_SCHEMA_5,
    STYLE_LIBRARY_FILE, STYLES_DIR,
};

#[derive(Debug, Clone)]
pub struct BackupSources {
    pub collections_dir: PathBuf,
    pub style_library_path: PathBuf,
    pub styles_dir: PathBuf,
    /// Names a new bundle: `<catalog_name>-<date>.redlnxbackup`.
    pub catalog_name: String,
}

impl BackupSources {
    pub fn new(collections_dir: PathBuf, style_library_path: PathBuf) -> Self {
        let styles_dir = style_library_path
            .parent()
            .map(|parent| parent.join(STYLES_DIR))
            .unwrap_or_else(|| PathBuf::from(STYLES_DIR));
        Self {
            collections_dir,
            style_library_path,
            styles_dir,
            catalog_name: "RedLnx".to_string(),
        }
    }

    pub fn named(mut self, catalog_name: impl Into<String>) -> Self {
        self.catalog_name = catalog_name.into();
        self
    }
}

pub async fn estimate_backup(
    pool: &PgPool,
    selected_destination: &Path,
    sources: &BackupSources,
) -> Result<BackupEstimate> {
    let table_counts = store::estimate_tables(pool).await?;
    let (collection_files, collection_bytes) = files::directory_metrics(&sources.collections_dir);
    let (_, style_bytes) = files::directory_metrics(&sources.styles_dir);
    let style_library_bytes = sources
        .style_library_path
        .metadata()
        .map_or(0, |metadata| metadata.len());
    let table_bytes = table_counts.iter().map(|entry| entry.bytes).sum::<u64>();
    Ok(BackupEstimate {
        destination: files::resolved_bundle_path(selected_destination, &sources.catalog_name)
            .to_string_lossy()
            .to_string(),
        estimated_bytes: table_bytes
            .saturating_add(collection_bytes)
            .saturating_add(style_bytes)
            .saturating_add(style_library_bytes),
        table_counts,
        collection_files,
        includes_style_library: sources.style_library_path.is_file(),
        includes_style_files: sources.styles_dir.is_dir(),
        inventory: TABLE_INVENTORY,
    })
}

pub async fn create_backup(
    pool: &PgPool,
    selected_destination: &Path,
    sources: &BackupSources,
) -> Result<BackupReport> {
    let estimate = estimate_backup(pool, selected_destination, sources).await?;
    let target = PathBuf::from(&estimate.destination);
    let parent = target.parent().ok_or_else(|| {
        CatalogError::Invalid(format!(
            "backup destination has no parent: {}",
            target.display()
        ))
    })?;
    std::fs::create_dir_all(parent)?;
    let staging = parent.join(format!(".{BACKUP_EXT}.tmp-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&staging)?;

    let result = create_staged_backup(pool, &staging, sources, estimate).await;
    let report = match result {
        Ok(report) => report,
        Err(error) => {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(error);
        }
    };
    replace_bundle(&staging, &target)?;
    Ok(BackupReport {
        bundle_path: target.to_string_lossy().to_string(),
        manifest: report,
    })
}

async fn create_staged_backup(
    pool: &PgPool,
    staging: &Path,
    sources: &BackupSources,
    estimate: BackupEstimate,
) -> Result<BackupManifest> {
    let data = store::export_data(pool).await?;
    write_json(&staging.join(DATA_FILE), &data)?;
    files::copy_directory(&sources.collections_dir, &staging.join(COLLECTIONS_DIR))?;
    if sources.style_library_path.is_file() {
        std::fs::copy(
            &sources.style_library_path,
            staging.join(STYLE_LIBRARY_FILE),
        )?;
    }
    files::copy_directory(&sources.styles_dir, &staging.join(STYLES_DIR))?;
    let manifest = BackupManifest {
        format: BACKUP_EXT.to_string(),
        schema_version: BUNDLE_SCHEMA_VERSION,
        catalog_migration_version: catalog_migration_version(),
        created_at: Utc::now(),
        estimated_bytes: estimate.estimated_bytes,
        table_counts: estimate.table_counts,
        collection_files: estimate.collection_files,
        includes_style_library: estimate.includes_style_library,
        includes_style_files: estimate.includes_style_files,
    };
    write_json(&staging.join(MANIFEST_FILE), &manifest)?;
    Ok(manifest)
}

/// The last catalog migration the binary embeds: the schema a new bundle is
/// written from.
fn catalog_migration_version() -> u32 {
    crate::lifecycle::MIGRATOR
        .iter()
        .map(|migration| migration.version)
        .max()
        .and_then(|version| u32::try_from(version).ok())
        .unwrap_or_default()
}

pub fn inspect_backup(selected: &Path) -> Result<BackupManifest> {
    let manifest = read_backup_manifest(selected)?;
    let _: CatalogBackupData = read_json(&located_bundle(selected).join(DATA_FILE))?;
    Ok(manifest)
}

/// An older bundle is a hidden folder a file dialog does not show, so the user
/// chooses the folder holding it.
fn located_bundle(selected: &Path) -> PathBuf {
    let older = selected.join(NAME_BEFORE_SCHEMA_5);
    if older.is_dir() {
        older
    } else {
        selected.to_path_buf()
    }
}

/// A bundle's manifest alone, without parsing its data: what tells when it
/// was made.
pub fn read_backup_manifest(selected: &Path) -> Result<BackupManifest> {
    let manifest: BackupManifest = read_json(&located_bundle(selected).join(MANIFEST_FILE))?;
    validate_manifest(&manifest)?;
    Ok(manifest)
}

pub async fn restore_backup(
    pool: &PgPool,
    selected: &Path,
    destinations: &BackupSources,
    mode: RestoreMode,
) -> Result<RestoreReport> {
    let bundle = located_bundle(selected);
    let manifest: BackupManifest = read_json(&bundle.join(MANIFEST_FILE))?;
    validate_manifest(&manifest)?;
    let data: CatalogBackupData = read_json(&bundle.join(DATA_FILE))?;

    let (collection_files, mut conflicts) =
        files::restore_collections(&bundle, &destinations.collections_dir, mode)?;
    let rebuild = Store::new(pool.clone())
        .with_collections_dir(Some(destinations.collections_dir.clone()))
        .rebuild_collections_from_dir(&destinations.collections_dir)
        .await?;
    let (restored_rows, row_conflicts, unmatched_assets) =
        store::restore_data(pool, &data, mode).await?;
    conflicts += row_conflicts;
    let restored_style_files = files::restore_style_files(&bundle, &destinations.styles_dir, mode)?;
    let restored_style_library = files::restore_style_library(
        &bundle.join(STYLE_LIBRARY_FILE),
        &destinations.style_library_path,
        mode,
    )?;

    Ok(RestoreReport {
        restored_rows,
        restored_collection_files: collection_files,
        restored_style_files: restored_style_files + restored_style_library,
        conflicts,
        unmatched_assets,
        collection_members: rebuild.members,
        unmatched_collection_members: rebuild.unmatched_members,
    })
}

fn validate_manifest(manifest: &BackupManifest) -> Result<()> {
    if manifest.format != BACKUP_EXT && manifest.format != NAME_BEFORE_SCHEMA_5 {
        return Err(CatalogError::Invalid(format!(
            "not a RedLnx catalog backup: {}",
            manifest.format
        )));
    }
    if manifest.schema_version > BUNDLE_SCHEMA_VERSION {
        return Err(CatalogError::Invalid(format!(
            "backup schema {} is newer than supported schema {}",
            manifest.schema_version, BUNDLE_SCHEMA_VERSION
        )));
    }
    Ok(())
}

fn replace_bundle(staging: &Path, target: &Path) -> Result<()> {
    replace_bundle_with(staging, target, |from, to| std::fs::rename(from, to))
}

fn replace_bundle_with(
    staging: &Path,
    target: &Path,
    mut rename: impl FnMut(&Path, &Path) -> std::io::Result<()>,
) -> Result<()> {
    if !target.exists() {
        rename(staging, target)?;
        return Ok(());
    }
    let previous = target.with_file_name(format!(".{BACKUP_EXT}.previous-{}", Uuid::now_v7()));
    rename(target, &previous)?;
    if let Err(replace_error) = rename(staging, target) {
        if let Err(rollback_error) = rename(&previous, target) {
            return Err(CatalogError::Invalid(format!(
                "activate staged backup {} at {} failed: {replace_error}; rollback failed: {rollback_error}; recover the previous valid bundle from {}",
                staging.display(),
                target.display(),
                previous.display()
            )));
        }
        return Err(replace_error.into());
    }
    std::fs::remove_dir_all(previous)?;
    Ok(())
}

fn write_json<T: serde::Serialize>(path: &Path, value: &T) -> Result<()> {
    Ok(redlnx_common::canonical_io::atomic_write_json(path, value)?)
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    Ok(serde_json::from_slice(&std::fs::read(path)?)?)
}
