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

//! Realign every develop of an lrcat source to what its `.lrcat` says today.
//!
//! After a parser change every photo differs from its baseline, which as a sync
//! would be planned photo by photo. This writes the develop and the sync
//! baselines in bulk instead, so the next sync sees only real lrcat
//! changes. It rewrites only sidecars that RedLnx wrote and the develop view
//! would read instead of the store: a RedLnx sidecar froze an older parse, a
//! sidecar written by another editor is reparsed on open. Assets, files, EXIF, keywords, ratings,
//! collections and embeddings are not touched.
//!
//! Everything replaced is first written to a backup directory, which
//! [`Store::restore_lrcat_develop_reset`] puts back.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

use rayon::prelude::*;
use redlnx_common::types::DevelopSettings;
use redlnx_interop::lrcat::{LrcatImageRecord, LrcatSnapshot};
use redlnx_xmp::XmpLoadState;
use uuid::Uuid;

use super::develop_bridge;
use super::develop_fallback::ImportedDevelop;
use super::scope::apply_scope;
use super::sync::{LrcatMetadataState, load_scope};
use crate::error::{CatalogError, Result};
use crate::store::Store;

const CHUNK: usize = 5_000;
const MANIFEST_FILE: &str = "manifest.json";
const DEVELOP_FILE: &str = "develop.jsonl";
const LINK_FILE: &str = "asset_source.jsonl";
const SIDECAR_FILE: &str = "sidecars.jsonl";
const SIDECAR_DIR: &str = "sidecars";

/// Counts of a reset; a dry run reports what the reset would do.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct DevelopResetReport {
    pub backup_dir: Option<String>,
    pub linked_photos: usize,
    pub develops_written: usize,
    pub develops_removed: usize,
    pub metadata_baselines_filled: usize,
    /// lrcat develops the parser rejects: those photos are left as they are.
    pub parse_failures: usize,
    pub sidecars_rewritten: usize,
    /// The sidecars rewritten, or a dry run would rewrite.
    #[serde(skip)]
    pub sidecar_paths: Vec<String>,
    /// Sidecars the develop view reads for a photo the lrcat catalog never developed.
    /// No develop to write into them, so they are left as they are.
    #[serde(rename = "sidecars_without_lightroom_develop")]
    pub sidecars_without_imported_develop: usize,
    /// Sidecars the develop view reads that another editor wrote: left as they are.
    #[serde(rename = "sidecars_kept_from_lightroom")]
    pub sidecars_kept_foreign: usize,
    pub sidecars_invalid: usize,
    pub sidecar_errors: Vec<String>,
    pub sync_runs_retired: usize,
}

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct DevelopResetRestoreReport {
    pub develops_restored: usize,
    pub links_restored: usize,
    pub sidecars_restored: usize,
    pub sync_runs_restored: usize,
    pub sidecar_errors: Vec<String>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Manifest {
    source_id: Uuid,
    created_at: chrono::DateTime<chrono::Utc>,
    /// Applied syncs retired so "Undo last sync" cannot roll a reset photo back
    /// to a develop from before it.
    retired_applied_runs: Vec<Uuid>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct DevelopBackup {
    variant_id: Uuid,
    adjustments: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize, sqlx::FromRow)]
struct LinkBackup {
    external_image_id: i64,
    external_global_id: Option<String>,
    baseline_flags: Option<i32>,
    baseline_metadata: Option<String>,
    baseline_develop: Option<String>,
    baseline_develop_known: bool,
    observed_touch_seconds: Option<i64>,
    observed_touch_count: Option<i64>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SidecarBackup {
    path: String,
    backup: String,
}

#[derive(sqlx::FromRow)]
struct ResetLink {
    external_image_id: i64,
    external_global_id: Option<String>,
    variant_id: Option<Uuid>,
    variant_kind: Option<String>,
    path: String,
    metadata_baseline_missing: bool,
}

struct LinkReset {
    external_image_id: i64,
    external_global_id: String,
    variant_id: Uuid,
    image_id: i64,
    has_develop: bool,
    touch_seconds: Option<i64>,
    touch_count: Option<i64>,
    metadata: Option<LrcatMetadataState>,
    fills_metadata: bool,
}

struct SidecarRewrite {
    photo: PathBuf,
    path: PathBuf,
    image_id: i64,
    orientation: Option<u16>,
}

enum SidecarCheck {
    Keep,
    Rewrite(SidecarRewrite),
    WithoutImportedDevelop,
    Foreign,
    Invalid,
}

enum ImageReset {
    Unlinked,
    ParseFailed,
    Reset(Box<LinkReset>, SidecarCheck),
}

type Develops = HashMap<i64, std::result::Result<DevelopSettings, String>>;

impl Store {
    /// Resets every develop of `source_id` to the `.lrcat`, backing up into a
    /// new directory under `backup_root`. `None` is a dry run: it reads the
    /// catalog and the sidecars and writes nothing. A sidecar is RedLnx's when
    /// it carries the RedLnx namespace or was written at or after
    /// `redlnx_since` (unix seconds): the day RedLnx began writing sidecars.
    pub async fn reset_lrcat_develop(
        &self,
        source_id: Uuid,
        redlnx_since: i64,
        backup_root: Option<&Path>,
    ) -> Result<DevelopResetReport> {
        let (path,): (String,) =
            sqlx::query_as("SELECT normalized_path FROM catalog_source WHERE id = $1")
                .bind(source_id)
                .fetch_optional(&self.pool)
                .await?
                .ok_or_else(|| CatalogError::Invalid("Lightroom source not found".to_string()))?;
        let scope = load_scope(&self.pool, source_id).await?;
        let read = tokio::task::spawn_blocking(move || {
            let snapshot = redlnx_interop::lrcat::load_catalog_snapshot(Path::new(&path))
                .map_err(CatalogError::LrcatRead)?;
            let snapshot = apply_scope(snapshot, &scope)?;
            let frames = develop_bridge::frames_by_image(&snapshot.images);
            let develops: Develops = snapshot
                .develop_records
                .par_iter()
                .map(|record| {
                    let frame = frames.get(&record.image_id).copied().unwrap_or_default();
                    (
                        record.image_id,
                        develop_bridge::lrcat_develop(&record.settings_blob, frame),
                    )
                })
                .collect();
            Ok::<_, CatalogError>((snapshot, develops))
        });
        let ((snapshot, develops), links) = tokio::try_join!(
            async {
                read.await
                    .map_err(|error| CatalogError::LrcatRead(error.to_string()))
                    .and_then(|read| read)
            },
            load_reset_links(&self.pool, source_id),
        )?;
        let (resets, sidecars, parse_failures, develops) = tokio::task::spawn_blocking(move || {
            let (resets, sidecars, parse_failures) =
                plan_reset(&snapshot, &links, &develops, redlnx_since);
            (resets, sidecars, parse_failures, develops)
        })
        .await
        .map_err(|error| CatalogError::LrcatRead(error.to_string()))?;

        let mut report = DevelopResetReport {
            linked_photos: resets.len(),
            develops_written: resets.iter().filter(|reset| reset.has_develop).count(),
            develops_removed: resets.iter().filter(|reset| !reset.has_develop).count(),
            metadata_baselines_filled: resets.iter().filter(|reset| reset.fills_metadata).count(),
            parse_failures,
            ..Default::default()
        };
        let mut rewrites = Vec::new();
        for check in sidecars {
            match check {
                SidecarCheck::Keep => {}
                SidecarCheck::Rewrite(rewrite) => rewrites.push(rewrite),
                SidecarCheck::WithoutImportedDevelop => {
                    report.sidecars_without_imported_develop += 1
                }
                SidecarCheck::Invalid => report.sidecars_invalid += 1,
                SidecarCheck::Foreign => report.sidecars_kept_foreign += 1,
            }
        }
        report.sidecars_rewritten = rewrites.len();
        report.sidecar_paths = rewrites
            .iter()
            .map(|rewrite| rewrite.path.to_string_lossy().into_owned())
            .collect();
        let Some(backup_root) = backup_root else {
            return Ok(report);
        };

        let backup_dir = backup_root.join(format!(
            "lrcat-develop-reset-{}",
            chrono::Utc::now().format("%Y%m%d-%H%M%S")
        ));
        std::fs::create_dir_all(backup_dir.join(SIDECAR_DIR))?;
        report.backup_dir = Some(backup_dir.to_string_lossy().into_owned());
        let mut develop_backup =
            BufWriter::new(std::fs::File::create(backup_dir.join(DEVELOP_FILE))?);
        let mut link_backup = BufWriter::new(std::fs::File::create(backup_dir.join(LINK_FILE))?);

        let mut tx = self.pool.begin().await?;
        let retired: Vec<(Uuid, String)> = sqlx::query_as(
            "WITH retired AS ( \
                 SELECT id, status FROM lrcat_sync_run \
                 WHERE source_id = $1 AND status IN ('draft', 'applied') FOR UPDATE) \
             UPDATE lrcat_sync_run run SET status = 'stale' FROM retired \
             WHERE run.id = retired.id RETURNING run.id, retired.status",
        )
        .bind(source_id)
        .fetch_all(&mut *tx)
        .await?;
        report.sync_runs_retired = retired.len();
        let manifest = Manifest {
            source_id,
            created_at: chrono::Utc::now(),
            retired_applied_runs: retired
                .into_iter()
                .filter(|(_, status)| status == "applied")
                .map(|(id, _)| id)
                .collect(),
        };

        // One variant, one backup line: a variant met again in a later chunk
        // would back up the value this reset just wrote.
        let mut seen_variants = HashSet::new();
        for chunk in resets.chunks(CHUNK) {
            let variants: Vec<&LinkReset> = chunk
                .iter()
                .filter(|reset| seen_variants.insert(reset.variant_id))
                .collect();
            let variant_ids: Vec<Uuid> = variants.iter().map(|reset| reset.variant_id).collect();
            let prior: HashMap<Uuid, String> = sqlx::query_as(
                "SELECT variant_id, adjustments::text FROM develop WHERE variant_id = ANY($1)",
            )
            .bind(&variant_ids)
            .fetch_all(&mut *tx)
            .await?
            .into_iter()
            .collect();
            for variant_id in &variant_ids {
                write_line(
                    &mut develop_backup,
                    &DevelopBackup {
                        variant_id: *variant_id,
                        adjustments: prior.get(variant_id).cloned(),
                    },
                )?;
            }
            let image_ids: Vec<i64> = chunk.iter().map(|reset| reset.external_image_id).collect();
            let prior_links: Vec<LinkBackup> = sqlx::query_as(
                "SELECT external_image_id, external_global_id, baseline_flags, \
                        baseline_metadata::text, baseline_develop::text, baseline_develop_known, \
                        observed_touch_seconds, observed_touch_count \
                 FROM catalog_asset_source WHERE source_id = $1 AND external_image_id = ANY($2)",
            )
            .bind(source_id)
            .bind(&image_ids)
            .fetch_all(&mut *tx)
            .await?;
            for link in &prior_links {
                write_line(&mut link_backup, link)?;
            }

            let envelope_of = |reset: &LinkReset| match develops.get(&reset.image_id) {
                Some(Ok(adjustments)) => Some(envelope(adjustments)),
                _ => None,
            };
            let (written, removed): (Vec<&LinkReset>, Vec<&LinkReset>) =
                variants.into_iter().partition(|reset| reset.has_develop);
            sqlx::query(
                "INSERT INTO develop (variant_id, adjustments) \
                 SELECT variant_id, adjustments::jsonb \
                 FROM UNNEST($1::uuid[], $2::text[]) AS u(variant_id, adjustments) \
                 ON CONFLICT (variant_id) DO UPDATE SET adjustments = EXCLUDED.adjustments",
            )
            .bind(
                written
                    .iter()
                    .map(|reset| reset.variant_id)
                    .collect::<Vec<_>>(),
            )
            .bind(
                written
                    .iter()
                    .map(|reset| envelope_of(reset))
                    .collect::<Vec<_>>(),
            )
            .execute(&mut *tx)
            .await?;
            sqlx::query("DELETE FROM develop WHERE variant_id = ANY($1)")
                .bind(
                    removed
                        .iter()
                        .map(|reset| reset.variant_id)
                        .collect::<Vec<_>>(),
                )
                .execute(&mut *tx)
                .await?;
            // Only a missing metadata baseline is filled, with the lrcat value:
            // what the sync adopts for a photo it has no baseline for.
            sqlx::query(
                "UPDATE catalog_asset_source cas SET \
                     external_global_id = u.global_id, \
                     baseline_develop = u.develop::jsonb, \
                     baseline_develop_known = true, \
                     observed_touch_seconds = u.touch_seconds, \
                     observed_touch_count = u.touch_count, \
                     baseline_flags = CASE WHEN cas.baseline_metadata IS NULL \
                         THEN COALESCE(u.flags, cas.baseline_flags) ELSE cas.baseline_flags END, \
                     baseline_metadata = COALESCE(cas.baseline_metadata, u.metadata::jsonb), \
                     last_seen_ts = now() \
                 FROM UNNEST($2::bigint[], $3::text[], $4::text[], $5::bigint[], $6::bigint[], \
                             $7::text[], $8::int[]) \
                     AS u(external_image_id, global_id, develop, touch_seconds, touch_count, \
                          metadata, flags) \
                 WHERE cas.source_id = $1 AND cas.external_image_id = u.external_image_id",
            )
            .bind(source_id)
            .bind(&image_ids)
            .bind(
                chunk
                    .iter()
                    .map(|reset| reset.external_global_id.clone())
                    .collect::<Vec<_>>(),
            )
            .bind(chunk.iter().map(envelope_of).collect::<Vec<_>>())
            .bind(
                chunk
                    .iter()
                    .map(|reset| reset.touch_seconds)
                    .collect::<Vec<_>>(),
            )
            .bind(
                chunk
                    .iter()
                    .map(|reset| reset.touch_count)
                    .collect::<Vec<_>>(),
            )
            .bind(
                chunk
                    .iter()
                    .map(|reset| {
                        reset
                            .metadata
                            .as_ref()
                            .and_then(|metadata| serde_json::to_string(metadata).ok())
                    })
                    .collect::<Vec<_>>(),
            )
            .bind(
                chunk
                    .iter()
                    .map(|reset| reset.metadata.as_ref().map(LrcatMetadataState::encoded))
                    .collect::<Vec<_>>(),
            )
            .execute(&mut *tx)
            .await?;
        }
        develop_backup.flush()?;
        link_backup.flush()?;
        std::fs::write(
            backup_dir.join(MANIFEST_FILE),
            serde_json::to_vec_pretty(&manifest)?,
        )?;
        tx.commit().await?;

        // Sidecars go after the commit: a failed transaction leaves every file
        // untouched, and a failed file leaves a reset that a second run finishes.
        let entries: Vec<SidecarBackup> = rewrites
            .iter()
            .enumerate()
            .map(|(index, rewrite)| SidecarBackup {
                path: rewrite.path.to_string_lossy().into_owned(),
                backup: format!("{SIDECAR_DIR}/{index}.xmp"),
            })
            .collect();
        let mut sidecar_index =
            BufWriter::new(std::fs::File::create(backup_dir.join(SIDECAR_FILE))?);
        for entry in &entries {
            write_line(&mut sidecar_index, entry)?;
        }
        sidecar_index.flush()?;
        report.sidecar_errors = tokio::task::spawn_blocking(move || {
            rewrites
                .par_iter()
                .zip(&entries)
                .filter_map(|(rewrite, entry)| {
                    rewrite_sidecar(&backup_dir, rewrite, entry, &develops)
                        .err()
                        .map(|error| format!("{}: {error}", rewrite.path.display()))
                })
                .collect()
        })
        .await
        .map_err(|error| CatalogError::Invalid(error.to_string()))?;
        report.sidecars_rewritten -= report.sidecar_errors.len();
        Ok(report)
    }

    /// Puts back what [`Store::reset_lrcat_develop`] replaced, from its backup
    /// directory.
    pub async fn restore_lrcat_develop_reset(
        &self,
        backup_dir: &Path,
    ) -> Result<DevelopResetRestoreReport> {
        let manifest: Manifest =
            serde_json::from_slice(&std::fs::read(backup_dir.join(MANIFEST_FILE))?)?;
        let mut report = DevelopResetRestoreReport::default();
        let mut tx = self.pool.begin().await?;

        let develops: Vec<DevelopBackup> = read_lines(&backup_dir.join(DEVELOP_FILE))?;
        for chunk in develops.chunks(CHUNK) {
            let (present, absent): (Vec<&DevelopBackup>, Vec<&DevelopBackup>) = chunk
                .iter()
                .partition(|backup| backup.adjustments.is_some());
            sqlx::query(
                "INSERT INTO develop (variant_id, adjustments) \
                 SELECT variant_id, adjustments::jsonb \
                 FROM UNNEST($1::uuid[], $2::text[]) AS u(variant_id, adjustments) \
                 ON CONFLICT (variant_id) DO UPDATE SET adjustments = EXCLUDED.adjustments",
            )
            .bind(
                present
                    .iter()
                    .map(|backup| backup.variant_id)
                    .collect::<Vec<_>>(),
            )
            .bind(
                present
                    .iter()
                    .map(|backup| backup.adjustments.clone())
                    .collect::<Vec<_>>(),
            )
            .execute(&mut *tx)
            .await?;
            sqlx::query("DELETE FROM develop WHERE variant_id = ANY($1)")
                .bind(
                    absent
                        .iter()
                        .map(|backup| backup.variant_id)
                        .collect::<Vec<_>>(),
                )
                .execute(&mut *tx)
                .await?;
        }
        report.develops_restored = develops.len();
        drop(develops);

        let links: Vec<LinkBackup> = read_lines(&backup_dir.join(LINK_FILE))?;
        for chunk in links.chunks(CHUNK) {
            sqlx::query(
                "UPDATE catalog_asset_source cas SET \
                     external_global_id = u.global_id, baseline_flags = u.flags, \
                     baseline_metadata = u.metadata::jsonb, baseline_develop = u.develop::jsonb, \
                     baseline_develop_known = u.known, observed_touch_seconds = u.touch_seconds, \
                     observed_touch_count = u.touch_count \
                 FROM UNNEST($2::bigint[], $3::text[], $4::int[], $5::text[], $6::text[], \
                             $7::bool[], $8::bigint[], $9::bigint[]) \
                     AS u(external_image_id, global_id, flags, metadata, develop, known, \
                          touch_seconds, touch_count) \
                 WHERE cas.source_id = $1 AND cas.external_image_id = u.external_image_id",
            )
            .bind(manifest.source_id)
            .bind(
                chunk
                    .iter()
                    .map(|link| link.external_image_id)
                    .collect::<Vec<_>>(),
            )
            .bind(
                chunk
                    .iter()
                    .map(|link| link.external_global_id.clone())
                    .collect::<Vec<_>>(),
            )
            .bind(
                chunk
                    .iter()
                    .map(|link| link.baseline_flags)
                    .collect::<Vec<_>>(),
            )
            .bind(
                chunk
                    .iter()
                    .map(|link| link.baseline_metadata.clone())
                    .collect::<Vec<_>>(),
            )
            .bind(
                chunk
                    .iter()
                    .map(|link| link.baseline_develop.clone())
                    .collect::<Vec<_>>(),
            )
            .bind(
                chunk
                    .iter()
                    .map(|link| link.baseline_develop_known)
                    .collect::<Vec<_>>(),
            )
            .bind(
                chunk
                    .iter()
                    .map(|link| link.observed_touch_seconds)
                    .collect::<Vec<_>>(),
            )
            .bind(
                chunk
                    .iter()
                    .map(|link| link.observed_touch_count)
                    .collect::<Vec<_>>(),
            )
            .execute(&mut *tx)
            .await?;
        }
        report.links_restored = links.len();

        report.sync_runs_restored = sqlx::query(
            "UPDATE lrcat_sync_run SET status = 'applied' WHERE id = ANY($1) AND status = 'stale'",
        )
        .bind(&manifest.retired_applied_runs)
        .execute(&mut *tx)
        .await?
        .rows_affected() as usize;
        tx.commit().await?;

        let sidecars: Vec<SidecarBackup> = read_lines(&backup_dir.join(SIDECAR_FILE))?;
        let total = sidecars.len();
        let backup_dir = backup_dir.to_path_buf();
        let errors: Vec<String> = tokio::task::spawn_blocking(move || {
            sidecars
                .par_iter()
                .filter_map(|entry| {
                    std::fs::read(backup_dir.join(&entry.backup))
                        .and_then(|bytes| {
                            redlnx_common::canonical_io::atomic_write_canonical(
                                Path::new(&entry.path),
                                &bytes,
                            )
                        })
                        .err()
                        .map(|error| format!("{}: {error}", entry.path))
                })
                .collect::<Vec<_>>()
        })
        .await
        .map_err(|error| CatalogError::Invalid(error.to_string()))?;
        report.sidecars_restored = total - errors.len();
        report.sidecar_errors = errors;
        Ok(report)
    }
}

async fn load_reset_links(pool: &sqlx::PgPool, source_id: Uuid) -> Result<Vec<ResetLink>> {
    Ok(sqlx::query_as(
        "SELECT cas.external_image_id, cas.external_global_id, cas.variant_id, \
                v.kind AS variant_kind, f.path, \
                cas.baseline_metadata IS NULL AS metadata_baseline_missing \
         FROM catalog_asset_source cas \
         JOIN asset a ON a.id = cas.asset_id \
         JOIN file f ON f.id = COALESCE(a.primary_file_id, \
             (SELECT id FROM file WHERE asset_id = a.id ORDER BY kind, id LIMIT 1)) \
         LEFT JOIN variant v ON v.id = cas.variant_id \
         WHERE cas.source_id = $1",
    )
    .bind(source_id)
    .fetch_all(pool)
    .await?)
}

/// Pairs every lrcat photo with its link as the sync does, and decides on
/// every core what its sidecar needs.
fn plan_reset(
    snapshot: &LrcatSnapshot,
    links: &[ResetLink],
    develops: &Develops,
    redlnx_since: i64,
) -> (Vec<LinkReset>, Vec<SidecarCheck>, usize) {
    let mut by_global = HashMap::new();
    let mut by_local = HashMap::new();
    for (index, link) in links.iter().enumerate() {
        if let Some(global) = &link.external_global_id {
            by_global.insert(global.as_str(), index);
        }
        by_local.insert(link.external_image_id, index);
    }
    let planned: Vec<ImageReset> = snapshot
        .images
        .par_iter()
        .map(|image| {
            let Some(link) = by_global
                .get(image.external_id.as_str())
                .or_else(|| by_local.get(&image.image_id))
                .map(|&index| &links[index])
            else {
                return ImageReset::Unlinked;
            };
            let Some(variant_id) = link.variant_id else {
                return ImageReset::Unlinked;
            };
            let develop = match develops.get(&image.image_id) {
                Some(Ok(adjustments)) => Some(adjustments),
                Some(Err(_)) => return ImageReset::ParseFailed,
                None => None,
            };
            let master = image.master_image.is_none();
            let sidecar = if link.variant_kind.as_deref() == Some("master") {
                check_sidecar(Path::new(&link.path), develop, image, redlnx_since)
            } else {
                SidecarCheck::Keep
            };
            ImageReset::Reset(
                Box::new(LinkReset {
                    external_image_id: link.external_image_id,
                    external_global_id: image.external_id.clone(),
                    variant_id,
                    image_id: image.image_id,
                    has_develop: develop.is_some(),
                    touch_seconds: image.touch_time_unix_seconds,
                    touch_count: image.touch_count,
                    metadata: master.then(|| LrcatMetadataState::from_image(image)),
                    fills_metadata: master && link.metadata_baseline_missing,
                }),
                sidecar,
            )
        })
        .collect();

    let mut resets = Vec::new();
    let mut sidecars = Vec::new();
    let mut parse_failures = 0;
    for planned in planned {
        match planned {
            ImageReset::Unlinked => {}
            ImageReset::ParseFailed => parse_failures += 1,
            ImageReset::Reset(reset, sidecar) => {
                resets.push(*reset);
                sidecars.push(sidecar);
            }
        }
    }
    (resets, sidecars, parse_failures)
}

/// What the develop view will read for this photo once the store holds
/// `develop`: the rule is [`ImportedDevelop::load_sidecar`]'s, so a sidecar
/// is rewritten only where it would be shown, says something else and is
/// RedLnx's.
fn check_sidecar(
    photo: &Path,
    develop: Option<&DevelopSettings>,
    image: &LrcatImageRecord,
    redlnx_since: i64,
) -> SidecarCheck {
    let Some(path) = redlnx_xmp::existing_sidecar_path(photo) else {
        return SidecarCheck::Keep;
    };
    let imported = develop.map(|adjustments| ImportedDevelop {
        adjustments: adjustments.clone(),
        lrcat_touched_unix: image.touch_time_unix_seconds,
        redlnx_saved: false,
        xmp_stamp: None,
        render_version: None,
    });
    match ImportedDevelop::load_sidecar(imported.as_ref(), &path) {
        XmpLoadState::Absent => SidecarCheck::Keep,
        XmpLoadState::Invalid(_) => SidecarCheck::Invalid,
        XmpLoadState::Parsed(shown) => match develop {
            None => SidecarCheck::WithoutImportedDevelop,
            Some(develop) if *shown == *develop => SidecarCheck::Keep,
            Some(_) if !written_by_redlnx(&path, redlnx_since) => SidecarCheck::Foreign,
            Some(_) => SidecarCheck::Rewrite(SidecarRewrite {
                photo: photo.to_path_buf(),
                path: redlnx_xmp::writable_sidecar_path(photo),
                image_id: image.image_id,
                orientation: image
                    .orientation
                    .as_deref()
                    .and_then(redlnx_interop::lrcat::orientation_exif_from_lr_code)
                    .map(|orientation| orientation as u16),
            }),
        },
    }
}

fn written_by_redlnx(path: &Path, redlnx_since: i64) -> bool {
    std::fs::read_to_string(path).is_ok_and(|content| {
        content.contains("xmlns:redlnx")
            || redlnx_xmp::metadata_date_unix(&content)
                .is_some_and(|written| written >= redlnx_since)
    })
}

fn rewrite_sidecar(
    backup_dir: &Path,
    rewrite: &SidecarRewrite,
    entry: &SidecarBackup,
    develops: &Develops,
) -> std::result::Result<(), String> {
    let Some(Ok(adjustments)) = develops.get(&rewrite.image_id) else {
        return Err("no Lightroom develop".to_string());
    };
    redlnx_xmp::claim_sidecar(&rewrite.photo).map_err(|error| error.to_string())?;
    std::fs::copy(&rewrite.path, backup_dir.join(&entry.backup))
        .map_err(|error| format!("backup failed, sidecar left as it was: {error}"))?;
    redlnx_xmp::XmpWriter::new()
        .with_render_version(None)
        .with_orientation(rewrite.orientation)
        .write(&rewrite.path, adjustments)
        .map_err(|error| error.to_string())
}

/// The envelope the import stores for an lrcat develop.
fn envelope(adjustments: &DevelopSettings) -> String {
    serde_json::json!({
        "schema": "lightroom-adjustments-v1",
        "adjustments": adjustments,
    })
    .to_string()
}

fn write_line(writer: &mut impl Write, value: &impl serde::Serialize) -> Result<()> {
    serde_json::to_writer(&mut *writer, value)?;
    writer.write_all(b"\n")?;
    Ok(())
}

fn read_lines<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Vec<T>> {
    BufReader::new(std::fs::File::open(path)?)
        .lines()
        .map(|line| Ok(serde_json::from_str(&line?)?))
        .collect()
}
