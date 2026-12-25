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

//! PostgreSQL projection and native-save bridge for canonical history files.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use redlnx_common::{AutoStamp, DevelopSettings};
use sqlx::{FromRow, PgConnection, PgPool, Postgres, QueryBuilder};
use uuid::Uuid;

use crate::collateral_path::photo_sidecar_path;
use crate::error::{CatalogError, Result};
use crate::history_file::{
    HistoryAssetRef, HistorySource, HistoryStep, HistoryStepInput, HistoryVariantRef,
    append_history_steps, label_history_step, latest_history_step, read_history_file,
};
use crate::store::Store;

const PROJECTION_CHUNK: usize = 250;

#[derive(Debug, Clone)]
pub struct NativeHistoryAppend {
    /// The develop the photo opened on, written before `step` when the history
    /// had none.
    pub opening: Option<HistoryStep>,
    pub step: HistoryStep,
    pub carrier_path: PathBuf,
    pub asset_id: Option<Uuid>,
    pub variant_id: Option<Uuid>,
}

#[derive(Debug, Clone, Copy, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryProjectionReport {
    pub files: usize,
    pub steps: usize,
}

#[derive(Debug, Clone)]
pub(crate) struct HistoryTarget {
    pub asset_id: Uuid,
    pub variant_id: Uuid,
    pub asset: HistoryAssetRef,
    pub variant: HistoryVariantRef,
}

#[derive(FromRow)]
struct IdentityRow {
    asset_id: Uuid,
    variant_id: Uuid,
    raw_path: String,
    content_fingerprint: Option<Vec<u8>>,
    variant_kind: String,
    variant_label: Option<String>,
    source_id: Option<Uuid>,
    external_image_id: Option<i64>,
    external_global_id: Option<String>,
}

struct ProjectionRow<'a> {
    asset_id: Uuid,
    variant_id: Uuid,
    step: &'a HistoryStep,
}

impl Store {
    pub async fn append_user_history(
        &self,
        photo_path: &Path,
        adjustments: DevelopSettings,
        saved_at: DateTime<Utc>,
    ) -> Result<NativeHistoryAppend> {
        self.append_user_history_citing(photo_path, adjustments, saved_at, Vec::new(), None)
            .await
    }

    /// A user save whose step cites the mask raster assets bound for it.
    /// `opened` is the develop the photo opened on: a history that has no step
    /// starts on it, so the first save is listed as a change like the others.
    pub async fn append_user_history_citing(
        &self,
        photo_path: &Path,
        adjustments: DevelopSettings,
        saved_at: DateTime<Utc>,
        mask_assets: Vec<String>,
        opened: Option<DevelopSettings>,
    ) -> Result<NativeHistoryAppend> {
        self.append_history(
            photo_path,
            adjustments,
            saved_at,
            HistorySource::User,
            mask_assets,
            None,
            opened,
        )
        .await
    }

    /// [`Store::append_user_history_citing`] for a develop the carrier may
    /// already end on (files written again from the catalog after a failed
    /// save): `None`, and no step, when the photo's latest step holds it.
    pub async fn append_user_history_if_new(
        &self,
        photo_path: &Path,
        adjustments: DevelopSettings,
        saved_at: DateTime<Utc>,
        mask_assets: Vec<String>,
    ) -> Result<Option<NativeHistoryAppend>> {
        let latest = self.latest_native_step(photo_path).await?;
        if latest.is_some_and(|step| step.adjustments == adjustments) {
            return Ok(None);
        }
        self.append_user_history_citing(photo_path, adjustments, saved_at, mask_assets, None)
            .await
            .map(Some)
    }

    /// The latest step of the photo's own develop, read from its carrier.
    async fn latest_native_step(&self, photo_path: &Path) -> Result<Option<HistoryStep>> {
        let path_text = crate::path_text::canonical_path_of(photo_path);
        let identity = load_native_identity(&self.pool, &path_text).await?;
        let (_, input) = history_input(
            identity.as_ref(),
            path_text,
            DevelopSettings::default(),
            Utc::now(),
            HistorySource::User,
        );
        let carrier = photo_sidecar_path(photo_path, &self.collateral)?;
        tokio::task::spawn_blocking(move || latest_history_step(&carrier, &input.variant.key))
            .await
            .map_err(|error| CatalogError::Invalid(format!("history read task failed: {error}")))?
    }

    /// Names `adjustments` a version of the photo: the name goes on the latest
    /// step when that one holds them and is free, else on a step of their own.
    /// A step with a name is another version, and one a catalog brought is
    /// written again by its next import.
    pub async fn name_history_version(
        &self,
        photo_path: &Path,
        adjustments: DevelopSettings,
        name: String,
        saved_at: DateTime<Utc>,
        mask_assets: Vec<String>,
    ) -> Result<()> {
        let latest = self
            .latest_native_step(photo_path)
            .await?
            .filter(|step| step.label.is_none() && step.origin_source_id.is_none())
            .filter(|step| step.adjustments == adjustments);
        let step_id = match latest {
            Some(step) => step.step_id,
            None => {
                let append = self
                    .append_user_history_citing(
                        photo_path,
                        adjustments,
                        saved_at,
                        mask_assets,
                        None,
                    )
                    .await?;
                self.project_native_history(&append).await?;
                append.step.step_id
            }
        };
        self.label_history_step(photo_path, &step_id, Some(name))
            .await
    }

    /// Sets the name of one step, or takes it off, in the carrier and then in
    /// its projection.
    pub async fn label_history_step(
        &self,
        photo_path: &Path,
        step_id: &str,
        label: Option<String>,
    ) -> Result<()> {
        let carrier = photo_sidecar_path(photo_path, &self.collateral)?;
        let id = step_id.to_string();
        let step = tokio::task::spawn_blocking(move || label_history_step(&carrier, &id, label))
            .await
            .map_err(|error| {
                CatalogError::Invalid(format!("history write task failed: {error}"))
            })??;
        sqlx::query("UPDATE develop_history_step SET label = $2, step = $3 WHERE step_id = $1")
            .bind(&step.step_id)
            .bind(&step.label)
            .bind(serde_json::to_value(&step)?)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// An XMP changed elsewhere after a RedLnx save, as one step of the
    /// photo's history at the time of the change, projected at once.
    pub async fn append_external_history(
        &self,
        photo_path: &Path,
        adjustments: DevelopSettings,
        changed_at: DateTime<Utc>,
    ) -> Result<()> {
        let append = self
            .append_history(
                photo_path,
                adjustments,
                changed_at,
                HistorySource::External,
                Vec::new(),
                None,
                None,
            )
            .await?;
        self.project_native_history(&append).await?;
        Ok(())
    }

    /// The Develop's Auto as it was put on the photo: the develop it left,
    /// with its stamp, projected at once. The save that follows is a step of
    /// its own, so the two compare lever by lever.
    pub async fn append_auto_history(
        &self,
        photo_path: &Path,
        adjustments: DevelopSettings,
        applied_at: DateTime<Utc>,
        stamp: AutoStamp,
        mask_assets: Vec<String>,
    ) -> Result<()> {
        let append = self
            .append_history(
                photo_path,
                adjustments,
                applied_at,
                HistorySource::Auto,
                mask_assets,
                Some(stamp),
                None,
            )
            .await?;
        self.project_native_history(&append).await?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn append_history(
        &self,
        photo_path: &Path,
        adjustments: DevelopSettings,
        saved_at: DateTime<Utc>,
        source: HistorySource,
        mask_assets: Vec<String>,
        auto: Option<AutoStamp>,
        opened: Option<DevelopSettings>,
    ) -> Result<NativeHistoryAppend> {
        // Canonical for both uses below: it is the key the identity lookup
        // matches on, and the hint written into the carrier when there is no
        // identity yet.
        let path_text = crate::path_text::canonical_path_of(photo_path);
        let identity = load_native_identity(&self.pool, &path_text).await?;
        let (ids, input) =
            history_input(identity.as_ref(), path_text, adjustments, saved_at, source);
        let carrier_path = photo_sidecar_path(photo_path, &self.collateral)?;
        let carrier = carrier_path.clone();
        let (opening, step) = tokio::task::spawn_blocking(move || {
            append_carrier_step(&carrier, input, mask_assets, auto, opened)
        })
        .await
        .map_err(|error| CatalogError::Invalid(format!("history write task failed: {error}")))??;
        Ok(NativeHistoryAppend {
            opening,
            step,
            carrier_path,
            asset_id: ids.map(|(asset_id, _)| asset_id),
            variant_id: ids.map(|(_, variant_id)| variant_id),
        })
    }

    /// [`Store::append_user_history`] for the photos of one set write, each
    /// projected: one identity query, the carriers appended in one blocking
    /// pass, the steps projected in one transaction. A failing carrier stops
    /// the pass; the steps appended before it are still projected.
    pub async fn append_user_histories(
        &self,
        develops: Vec<(PathBuf, DevelopSettings)>,
        saved_at: DateTime<Utc>,
    ) -> Result<()> {
        if develops.is_empty() {
            return Ok(());
        }
        let texts: Vec<String> = develops
            .iter()
            .map(|(photo, _)| crate::path_text::canonical_path_of(photo))
            .collect();
        let identities = load_native_identities(&self.pool, &texts).await?;
        let mut work = Vec::with_capacity(develops.len());
        for ((photo, adjustments), path_text) in develops.into_iter().zip(texts) {
            let identity = identities.get(&path_text);
            let (ids, input) = history_input(
                identity,
                path_text,
                adjustments,
                saved_at,
                HistorySource::User,
            );
            work.push((photo_sidecar_path(&photo, &self.collateral)?, ids, input));
        }
        let (appended, failure) = tokio::task::spawn_blocking(move || {
            let mut appended = Vec::with_capacity(work.len());
            for (carrier, ids, input) in work {
                match append_carrier_step(&carrier, input, Vec::new(), None, None) {
                    Ok((_, step)) => appended.push((ids, step)),
                    Err(error) => return (appended, Some(error)),
                }
            }
            (appended, None)
        })
        .await
        .map_err(|error| CatalogError::Invalid(format!("history write task failed: {error}")))?;
        let rows: Vec<ProjectionRow<'_>> = appended
            .iter()
            .filter_map(|(ids, step)| {
                let (asset_id, variant_id) = (*ids)?;
                Some(ProjectionRow {
                    asset_id,
                    variant_id,
                    step,
                })
            })
            .collect();
        if !rows.is_empty() {
            let mut tx = self.pool.begin().await?;
            insert_projection_rows(&mut tx, &rows).await?;
            tx.commit().await?;
        }
        failure.map_or(Ok(()), Err)
    }

    pub async fn project_native_history(&self, append: &NativeHistoryAppend) -> Result<bool> {
        let (Some(asset_id), Some(variant_id)) = (append.asset_id, append.variant_id) else {
            return Ok(false);
        };
        let rows: Vec<ProjectionRow<'_>> = append
            .opening
            .iter()
            .chain([&append.step])
            .map(|step| ProjectionRow {
                asset_id,
                variant_id,
                step,
            })
            .collect();
        let mut tx = self.pool.begin().await?;
        insert_projection_rows(&mut tx, &rows).await?;
        tx.commit().await?;
        Ok(true)
    }

    /// Appends canonical history before atomically projecting the current develop and history.
    /// The carrier remains ahead if the PostgreSQL transaction fails.
    pub async fn persist_native_develop(
        &self,
        photo_path: &Path,
        adjustments: DevelopSettings,
        saved_at: DateTime<Utc>,
    ) -> Result<bool> {
        let append = self
            .append_user_history(photo_path, adjustments.clone(), saved_at)
            .await?;
        let mut tx = self.pool.begin().await?;
        let develop_projected = Store::save_native_develop_projection(
            &mut tx,
            &photo_path.to_string_lossy(),
            adjustments,
            saved_at,
        )
        .await?;
        if let (Some(asset_id), Some(variant_id)) = (append.asset_id, append.variant_id) {
            insert_projection_rows(
                &mut tx,
                &[ProjectionRow {
                    asset_id,
                    variant_id,
                    step: &append.step,
                }],
            )
            .await?;
        }
        tx.commit().await?;
        Ok(develop_projected)
    }
}

pub(crate) async fn load_source_history_targets(
    pool: &PgPool,
    source_id: Uuid,
) -> Result<HashMap<i64, HistoryTarget>> {
    let rows: Vec<IdentityRow> = sqlx::query_as(
        "SELECT cas.asset_id, cas.variant_id, raw.path AS raw_path, \
                raw.content_fingerprint, v.kind AS variant_kind, v.label AS variant_label, \
                cas.source_id, cas.external_image_id, cas.external_global_id \
         FROM catalog_asset_source cas \
         JOIN variant v ON v.id = cas.variant_id \
         JOIN asset a ON a.id = cas.asset_id \
         JOIN LATERAL (SELECT f.path, f.content_fingerprint FROM file f \
              WHERE f.asset_id = a.id AND f.kind IN ('raw', 'dng', 'jpeg', 'other') \
              ORDER BY (f.id = a.primary_file_id) DESC, f.path LIMIT 1) raw ON true \
         WHERE cas.source_id = $1 AND cas.variant_id IS NOT NULL",
    )
    .bind(source_id)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let image_id = row.external_image_id?;
            Some((
                image_id,
                HistoryTarget {
                    asset_id: row.asset_id,
                    variant_id: row.variant_id,
                    asset: asset_ref(&row),
                    variant: variant_ref(&row),
                },
            ))
        })
        .collect())
}

pub(crate) async fn project_source_history(
    pool: &PgPool,
    source_id: Uuid,
    carrier_paths: &[PathBuf],
    targets: &HashMap<i64, HistoryTarget>,
) -> Result<HistoryProjectionReport> {
    let by_key: HashMap<&str, &HistoryTarget> = targets
        .values()
        .map(|target| (target.variant.key.as_str(), target))
        .collect();
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM develop_history_step WHERE origin_source_id = $1")
        .bind(source_id)
        .execute(&mut *tx)
        .await?;
    let mut report = HistoryProjectionReport::default();
    for path in carrier_paths {
        let path = path.clone();
        let steps = tokio::task::spawn_blocking(move || read_history_file(&path))
            .await
            .map_err(|error| {
                CatalogError::Invalid(format!("history read task failed: {error}"))
            })??;
        let mut rows = Vec::new();
        for step in steps
            .iter()
            .filter(|step| step.origin_source_id == Some(source_id))
        {
            let target = by_key.get(step.variant.key.as_str()).ok_or_else(|| {
                CatalogError::Invalid(format!(
                    "history step {} cannot resolve variant {}",
                    step.step_id, step.variant.key
                ))
            })?;
            rows.push(ProjectionRow {
                asset_id: target.asset_id,
                variant_id: target.variant_id,
                step,
            });
        }
        insert_projection_rows(&mut tx, &rows).await?;
        report.files += 1;
        report.steps += rows.len();
    }
    tx.commit().await?;
    Ok(report)
}

async fn load_native_identity(pool: &PgPool, photo_path: &str) -> Result<Option<IdentityRow>> {
    Ok(load_native_identities(pool, &[photo_path.to_string()])
        .await?
        .into_values()
        .next())
}

/// The identity of each photo path the catalog holds, keyed by that path.
async fn load_native_identities(
    pool: &PgPool,
    photo_paths: &[String],
) -> Result<HashMap<String, IdentityRow>> {
    let rows: Vec<IdentityRow> = sqlx::query_as(
        "SELECT DISTINCT ON (f.path) a.id AS asset_id, v.id AS variant_id, f.path AS raw_path, \
                f.content_fingerprint, v.kind AS variant_kind, v.label AS variant_label, \
                source.source_id, source.external_image_id, source.external_global_id \
         FROM file f \
         JOIN asset a ON a.id = f.asset_id \
         JOIN LATERAL (SELECT id, kind, label FROM variant \
              WHERE asset_id = a.id AND kind = 'master' ORDER BY id LIMIT 1) v ON true \
         LEFT JOIN LATERAL (SELECT cas.source_id, cas.external_image_id, cas.external_global_id \
              FROM catalog_asset_source cas WHERE cas.variant_id = v.id \
              ORDER BY cas.source_id LIMIT 1) source ON true \
         WHERE f.path = ANY($1) ORDER BY f.path",
    )
    .bind(photo_paths)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| (row.raw_path.clone(), row))
        .collect())
}

/// A step's input for the photo, with its catalog `(asset, variant)` ids when
/// the catalog holds it, the path hint as its identity otherwise. Parent and
/// sequence are set by [`append_carrier_step`].
fn history_input(
    identity: Option<&IdentityRow>,
    path_text: String,
    adjustments: DevelopSettings,
    occurred_at: DateTime<Utc>,
    source: HistorySource,
) -> (Option<(Uuid, Uuid)>, HistoryStepInput) {
    let (ids, asset, variant) = match identity {
        Some(identity) => (
            Some((identity.asset_id, identity.variant_id)),
            asset_ref(identity),
            variant_ref(identity),
        ),
        None => {
            let asset = HistoryAssetRef {
                content_fingerprint: None,
                raw_path_hint: path_text,
            };
            let variant = HistoryVariantRef::new("master", None, None, None, None, &asset);
            (None, asset, variant)
        }
    };
    let input = HistoryStepInput {
        external_step_id: None,
        parent_step_id: None,
        origin_source_id: None,
        asset,
        variant,
        occurred_at,
        sequence: 0,
        source,
        label: None,
        source_digest: None,
        source_has_big_data: false,
        adjustments,
    };
    (ids, input)
}

/// Appends the step after the carrier's latest step of its variant, and before
/// it the `opened` develop, when it is another one and the variant has no step
/// yet: that one is returned first. Blocking.
fn append_carrier_step(
    carrier: &Path,
    mut input: HistoryStepInput,
    mask_assets: Vec<String>,
    auto: Option<AutoStamp>,
    opened: Option<DevelopSettings>,
) -> Result<(Option<HistoryStep>, HistoryStep)> {
    let latest = latest_history_step(carrier, &input.variant.key)?;
    let opening = opened
        .filter(|opened| latest.is_none() && *opened != input.adjustments)
        .map(|adjustments| {
            HistoryStep::from_input(HistoryStepInput {
                adjustments,
                ..input.clone()
            })
        })
        .transpose()?;
    let previous = opening.as_ref().or(latest.as_ref());
    input.parent_step_id = previous.map(|step| step.step_id.clone());
    input.sequence = previous.map_or(0, |step| step.sequence.saturating_add(1));
    let mut step = HistoryStep::from_input(input)?;
    step.mask_assets = mask_assets;
    step.auto = auto;
    let steps: Vec<HistoryStep> = opening.iter().chain([&step]).cloned().collect();
    append_history_steps(carrier, &steps)?;
    Ok((opening, step))
}

fn asset_ref(row: &IdentityRow) -> HistoryAssetRef {
    HistoryAssetRef {
        content_fingerprint: row
            .content_fingerprint
            .as_deref()
            .map(redlnx_common::fingerprint::tag_fingerprint),
        raw_path_hint: row.raw_path.clone(),
    }
}

fn variant_ref(row: &IdentityRow) -> HistoryVariantRef {
    let asset = asset_ref(row);
    HistoryVariantRef::new(
        row.variant_kind.clone(),
        row.variant_label.clone(),
        row.source_id,
        row.external_image_id,
        row.external_global_id.clone(),
        &asset,
    )
}

async fn insert_projection_rows(
    connection: &mut PgConnection,
    rows: &[ProjectionRow<'_>],
) -> Result<()> {
    for chunk in rows.chunks(PROJECTION_CHUNK) {
        let mut builder: QueryBuilder<Postgres> = QueryBuilder::new(
            "INSERT INTO develop_history_step \
             (step_id, asset_id, variant_id, origin_source_id, parent_step_id, sequence, \
              occurred_ts, source, label, external_step_id, adjustment_hash, adjustments, step) ",
        );
        builder.push_values(chunk, |mut bind, row| {
            bind.push_bind(&row.step.step_id)
                .push_bind(row.asset_id)
                .push_bind(row.variant_id)
                .push_bind(row.step.origin_source_id)
                .push_bind(&row.step.parent_step_id)
                .push_bind(row.step.sequence)
                .push_bind(row.step.occurred_at)
                .push_bind(row.step.source.as_str())
                .push_bind(&row.step.label)
                .push_bind(&row.step.external_step_id)
                .push_bind(&row.step.adjustment_hash)
                .push_bind(
                    serde_json::to_value(&row.step.adjustments).expect("serializable adjustments"),
                )
                .push_bind(serde_json::to_value(row.step).expect("serializable history step"));
        });
        builder.push(" ON CONFLICT (step_id) DO NOTHING");
        builder.build().execute(&mut *connection).await?;
    }
    Ok(())
}
