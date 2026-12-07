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

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use redlnx_common::DevelopSettings;
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

use crate::collateral_path::{CollateralPlacement, photo_folder, photo_sidecar_path};
use crate::error::{CatalogError, Result};
use crate::history_file::HistoryAssetRef;
use crate::photo_variant_file::{
    PhotoVariantChange, PhotoVariantEvent, PhotoVariantOrigin, PhotoVariantRecord,
    append_photo_variant_events, read_photo_variants,
};
use crate::store::Store;

const PHOTO_VARIANT_DEVELOP_SCHEMA: &str = "redlnx-photo-variant-v1";

#[derive(Debug, Clone, FromRow)]
struct PhotoIdentity {
    asset_id: Uuid,
    master_variant_id: Uuid,
    raw_path: String,
    content_fingerprint: Option<Vec<u8>>,
}

impl PhotoIdentity {
    fn asset_ref(&self) -> HistoryAssetRef {
        HistoryAssetRef {
            content_fingerprint: self
                .content_fingerprint
                .as_deref()
                .map(redlnx_common::fingerprint::tag_fingerprint),
            raw_path_hint: self.raw_path.clone(),
        }
    }
}

impl Store {
    pub async fn reemit_photo_variants_for_assets(
        &self,
        asset_ids: &[Uuid],
    ) -> Result<(usize, usize)> {
        if asset_ids.is_empty() {
            return Ok((0, 0));
        }
        let identities: Vec<PhotoIdentity> = sqlx::query_as(
            "SELECT a.id AS asset_id, master.id AS master_variant_id, raw.path AS raw_path, \
                    raw.content_fingerprint \
             FROM asset a \
             JOIN LATERAL (SELECT id FROM variant WHERE asset_id = a.id AND kind = 'master' \
                  ORDER BY id LIMIT 1) master ON true \
             JOIN LATERAL (SELECT path, content_fingerprint FROM file \
                  WHERE asset_id = a.id ORDER BY (id = a.primary_file_id) DESC, path LIMIT 1) \
                  raw ON true \
             WHERE a.id = ANY($1)",
        )
        .bind(asset_ids)
        .fetch_all(&self.pool)
        .await?;
        let placement = self.collateral.clone();
        let (mut written, mut deferred) = tokio::task::spawn_blocking(move || {
            reemit_variant_identity_events(identities, &placement)
        })
        .await
        .map_err(|error| {
            CatalogError::Invalid(format!("photo variant identity task failed: {error}"))
        })??;
        let source_ids: Vec<(Uuid,)> = sqlx::query_as(
            "SELECT DISTINCT source_id FROM catalog_asset_source WHERE asset_id = ANY($1)",
        )
        .bind(asset_ids)
        .fetch_all(&self.pool)
        .await?;
        for (source_id,) in source_ids {
            let report = crate::import::variants::emit_projected_photo_variants_for_assets(
                &self.pool,
                source_id,
                asset_ids,
                &self.collateral,
            )
            .await?;
            written += report.written;
            deferred += report.deferred;
        }
        Ok((written, deferred))
    }

    pub async fn photo_variants_for_path(
        &self,
        photo_path: &Path,
    ) -> Result<Vec<PhotoVariantRecord>> {
        let Some(identity) = find_photo_identity(&self.pool, photo_path).await? else {
            return Ok(Vec::new());
        };
        live_records_for_identity(photo_path, &identity, &self.collateral)
    }

    /// Writes the catalog-imported copies the sidecar lacks (their folder was
    /// offline at import, so the write was deferred): Develop and paste read
    /// variants from the sidecar only. The master starts from
    /// `master_adjustments`, the develop the photo shows without variants,
    /// saved under `master_render_version`, so the imported settings never
    /// replace a later edit. A photo opened outside the catalog has no
    /// imported copies to adopt.
    pub async fn adopt_catalog_photo_variants(
        &self,
        photo_path: &Path,
        master_adjustments: DevelopSettings,
        master_render_version: Option<u32>,
        occurred_at: DateTime<Utc>,
    ) -> Result<()> {
        let Some(identity) = find_photo_identity(&self.pool, photo_path).await? else {
            return Ok(());
        };
        let written = records_for_identity(photo_path, &identity, &self.collateral)?;
        let written_ids: Vec<Uuid> = written.iter().map(|record| record.variant_id).collect();
        let sources: Vec<(Uuid,)> = sqlx::query_as(
            "SELECT DISTINCT cas.source_id FROM variant v \
             JOIN catalog_asset_source cas ON cas.variant_id = v.id \
             WHERE v.asset_id = $1 AND v.kind <> 'master' AND v.deleted_ts IS NULL \
               AND v.id <> ALL($2)",
        )
        .bind(identity.asset_id)
        .bind(&written_ids)
        .fetch_all(&self.pool)
        .await?;
        let mut emitted = 0;
        for (source_id,) in sources {
            emitted += crate::import::variants::emit_projected_photo_variants_for_assets(
                &self.pool,
                source_id,
                &[identity.asset_id],
                &self.collateral,
            )
            .await?
            .written;
        }
        if emitted == 0 {
            return Ok(());
        }
        let master = master_snapshot_events(
            &identity,
            &written,
            master_adjustments,
            master_render_version,
            occurred_at,
        );
        if !master.is_empty() {
            append_events(photo_path, master, &self.collateral).await?;
        }
        self.project_photo_variants(photo_path, &identity).await
    }

    pub async fn create_photo_variant(
        &self,
        photo_path: &Path,
        label: &str,
        adjustments: DevelopSettings,
        master_adjustments: DevelopSettings,
        master_render_version: Option<u32>,
        occurred_at: DateTime<Utc>,
    ) -> Result<PhotoVariantRecord> {
        self.create_photo_variant_with_id(
            photo_path,
            Uuid::now_v7(),
            label,
            adjustments,
            master_adjustments,
            master_render_version,
            occurred_at,
        )
        .await
    }

    /// A new copy of `adjustments`, saved now under this render version. The
    /// first copy also records the master as it stands: `master_adjustments`,
    /// saved under `master_render_version`.
    #[allow(clippy::too_many_arguments)]
    pub async fn create_photo_variant_with_id(
        &self,
        photo_path: &Path,
        variant_id: Uuid,
        label: &str,
        adjustments: DevelopSettings,
        master_adjustments: DevelopSettings,
        master_render_version: Option<u32>,
        occurred_at: DateTime<Utc>,
    ) -> Result<PhotoVariantRecord> {
        let label = checked_label(label)?;
        let identity = load_photo_identity(&self.pool, photo_path).await?;
        let existing = live_records_for_identity(photo_path, &identity, &self.collateral)?;
        let mut events = master_snapshot_events(
            &identity,
            &existing,
            master_adjustments,
            master_render_version,
            occurred_at,
        );
        if existing
            .iter()
            .any(|record| record.variant_id == variant_id)
        {
            return Err(CatalogError::Invalid(
                "photo variant id already exists".to_string(),
            ));
        }
        let sort_order = existing
            .iter()
            .map(|record| record.sort_order)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        events.push(PhotoVariantEvent::new(
            identity.asset_ref(),
            variant_id,
            occurred_at,
            PhotoVariantChange::Create {
                kind: "edit".to_string(),
                label: Some(label),
                sort_order,
                adjustments,
                origin: native_origin(),
                render_version: Some(redlnx_common::RENDER_VERSION),
            },
        ));
        append_events(photo_path, events, &self.collateral).await?;
        self.project_photo_variants(photo_path, &identity).await?;
        find_live_record(photo_path, &identity, variant_id, &self.collateral)
    }

    pub async fn duplicate_photo_variant(
        &self,
        photo_path: &Path,
        source_variant_id: Uuid,
        label: &str,
        occurred_at: DateTime<Utc>,
    ) -> Result<PhotoVariantRecord> {
        self.duplicate_photo_variant_with_id(
            photo_path,
            source_variant_id,
            Uuid::now_v7(),
            label,
            occurred_at,
        )
        .await
    }

    pub async fn duplicate_photo_variant_with_id(
        &self,
        photo_path: &Path,
        source_variant_id: Uuid,
        variant_id: Uuid,
        label: &str,
        occurred_at: DateTime<Utc>,
    ) -> Result<PhotoVariantRecord> {
        let label = checked_label(label)?;
        let identity = load_photo_identity(&self.pool, photo_path).await?;
        let existing = live_records_for_identity(photo_path, &identity, &self.collateral)?;
        let source = existing
            .iter()
            .find(|record| record.variant_id == source_variant_id)
            .ok_or_else(|| CatalogError::Invalid("source photo variant is not live".to_string()))?;
        if existing
            .iter()
            .any(|record| record.variant_id == variant_id)
        {
            return Err(CatalogError::Invalid(
                "photo variant id already exists".to_string(),
            ));
        }
        let sort_order = existing
            .iter()
            .map(|record| record.sort_order)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let event = PhotoVariantEvent::new(
            identity.asset_ref(),
            variant_id,
            occurred_at,
            PhotoVariantChange::Create {
                kind: "edit".to_string(),
                label: Some(label),
                sort_order,
                adjustments: source.adjustments.clone(),
                origin: native_origin(),
                render_version: source.render_version,
            },
        );
        append_events(photo_path, vec![event], &self.collateral).await?;
        self.project_photo_variants(photo_path, &identity).await?;
        find_live_record(photo_path, &identity, variant_id, &self.collateral)
    }

    pub async fn rename_photo_variant(
        &self,
        photo_path: &Path,
        variant_id: Uuid,
        label: &str,
        occurred_at: DateTime<Utc>,
    ) -> Result<PhotoVariantRecord> {
        let label = checked_label(label)?;
        let identity = load_photo_identity(&self.pool, photo_path).await?;
        find_live_record(photo_path, &identity, variant_id, &self.collateral)?;
        let event = PhotoVariantEvent::new(
            identity.asset_ref(),
            variant_id,
            occurred_at,
            PhotoVariantChange::Rename { label: Some(label) },
        );
        append_events(photo_path, vec![event], &self.collateral).await?;
        self.project_photo_variants(photo_path, &identity).await?;
        find_live_record(photo_path, &identity, variant_id, &self.collateral)
    }

    pub async fn save_photo_variant(
        &self,
        photo_path: &Path,
        variant_id: Uuid,
        adjustments: DevelopSettings,
        occurred_at: DateTime<Utc>,
    ) -> Result<PhotoVariantRecord> {
        let identity = load_photo_identity(&self.pool, photo_path).await?;
        find_live_record(photo_path, &identity, variant_id, &self.collateral)?;
        let event = PhotoVariantEvent::new(
            identity.asset_ref(),
            variant_id,
            occurred_at,
            PhotoVariantChange::Develop {
                adjustments,
                render_version: Some(redlnx_common::RENDER_VERSION),
            },
        );
        append_events(photo_path, vec![event], &self.collateral).await?;
        self.project_photo_variants(photo_path, &identity).await?;
        find_live_record(photo_path, &identity, variant_id, &self.collateral)
    }

    pub async fn delete_photo_variant(
        &self,
        photo_path: &Path,
        variant_id: Uuid,
        occurred_at: DateTime<Utc>,
    ) -> Result<()> {
        let identity = load_photo_identity(&self.pool, photo_path).await?;
        let record = find_live_record(photo_path, &identity, variant_id, &self.collateral)?;
        if record.kind == "master" {
            return Err(CatalogError::Invalid(
                "the master snapshot cannot be deleted".to_string(),
            ));
        }
        let event = PhotoVariantEvent::new(
            identity.asset_ref(),
            variant_id,
            occurred_at,
            PhotoVariantChange::Delete,
        );
        append_events(photo_path, vec![event], &self.collateral).await?;
        self.project_photo_variants(photo_path, &identity).await
    }

    async fn project_photo_variants(
        &self,
        photo_path: &Path,
        identity: &PhotoIdentity,
    ) -> Result<()> {
        let records = records_for_identity(photo_path, identity, &self.collateral)?;
        let mut tx = self.pool.begin().await?;
        // A sidecar written in another catalog names that catalog's master;
        // the master here is this asset's own variant.
        for record in records.iter().filter(|record| {
            record.kind != "master" || record.variant_id == identity.master_variant_id
        }) {
            project_record(&mut tx, identity.asset_id, record).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Index the copies a sidecar brought from another catalog (an imported
    /// folder): the photo shows them in the library as it would there.
    /// Returns how many copies the sidecar holds.
    pub async fn project_sidecar_variants(&self, photo_path: &Path) -> Result<usize> {
        let identity = load_photo_identity(&self.pool, photo_path).await?;
        let copies = records_for_identity(photo_path, &identity, &self.collateral)?
            .iter()
            .filter(|record| record.kind != "master")
            .count();
        if copies > 0 {
            self.project_photo_variants(photo_path, &identity).await?;
        }
        Ok(copies)
    }
}

fn reemit_variant_identity_events(
    identities: Vec<PhotoIdentity>,
    placement: &CollateralPlacement,
) -> Result<(usize, usize)> {
    let mut written = 0;
    let mut deferred = 0;
    for identity in identities {
        let photo_path = PathBuf::from(&identity.raw_path);
        if !photo_folder(&photo_path)?.is_dir() {
            deferred += 1;
            continue;
        }
        let carrier = photo_sidecar_path(&photo_path, placement)?;
        let asset = identity.asset_ref();
        if asset.content_fingerprint.is_none() {
            continue;
        }
        let occurred_at = Utc::now();
        let events: Vec<_> = read_photo_variants(&carrier)?
            .into_iter()
            .filter(|record| same_asset(&record.asset, &asset) && record.asset != asset)
            .map(|record| {
                PhotoVariantEvent::new(
                    asset.clone(),
                    record.variant_id,
                    occurred_at,
                    PhotoVariantChange::Identify,
                )
            })
            .collect();
        written += append_photo_variant_events(&carrier, &events)?.events_written;
    }
    Ok((written, deferred))
}

async fn find_photo_identity(
    pool: &sqlx::PgPool,
    photo_path: &Path,
) -> Result<Option<PhotoIdentity>> {
    let path = crate::path_text::canonical_path_of(photo_path);
    Ok(sqlx::query_as(
        "SELECT a.id AS asset_id, master.id AS master_variant_id, f.path AS raw_path, \
                f.content_fingerprint \
         FROM file f JOIN asset a ON a.id = f.asset_id \
         JOIN LATERAL (SELECT id FROM variant WHERE asset_id = a.id AND kind = 'master' \
              ORDER BY id LIMIT 1) master ON true \
         WHERE f.path = $1 LIMIT 1",
    )
    .bind(&path)
    .fetch_optional(pool)
    .await?)
}

async fn load_photo_identity(pool: &sqlx::PgPool, photo_path: &Path) -> Result<PhotoIdentity> {
    find_photo_identity(pool, photo_path).await?.ok_or_else(|| {
        CatalogError::Invalid(format!(
            "photo is not registered in the catalog: {}",
            photo_path.display()
        ))
    })
}

fn records_for_identity(
    photo_path: &Path,
    identity: &PhotoIdentity,
    placement: &CollateralPlacement,
) -> Result<Vec<PhotoVariantRecord>> {
    let carrier = photo_sidecar_path(photo_path, placement)?;
    let asset = identity.asset_ref();
    Ok(read_photo_variants(&carrier)?
        .into_iter()
        .filter(|record| same_asset(&record.asset, &asset))
        .collect())
}

fn live_records_for_identity(
    photo_path: &Path,
    identity: &PhotoIdentity,
    placement: &CollateralPlacement,
) -> Result<Vec<PhotoVariantRecord>> {
    Ok(records_for_identity(photo_path, identity, placement)?
        .into_iter()
        .filter(|record| record.deleted_at.is_none())
        .collect())
}

fn find_live_record(
    photo_path: &Path,
    identity: &PhotoIdentity,
    variant_id: Uuid,
    placement: &CollateralPlacement,
) -> Result<PhotoVariantRecord> {
    let records = live_records_for_identity(photo_path, identity, placement)?;
    require_variant(&records, variant_id).cloned()
}

fn require_variant(
    records: &[PhotoVariantRecord],
    variant_id: Uuid,
) -> Result<&PhotoVariantRecord> {
    records
        .iter()
        .find(|record| record.variant_id == variant_id)
        .ok_or_else(|| CatalogError::Invalid("photo variant is not live".to_string()))
}

fn master_snapshot_events(
    identity: &PhotoIdentity,
    records: &[PhotoVariantRecord],
    adjustments: DevelopSettings,
    render_version: Option<u32>,
    occurred_at: DateTime<Utc>,
) -> Vec<PhotoVariantEvent> {
    if records.iter().any(|record| record.kind == "master") {
        return Vec::new();
    }
    vec![PhotoVariantEvent::new(
        identity.asset_ref(),
        identity.master_variant_id,
        occurred_at,
        PhotoVariantChange::Create {
            kind: "master".to_string(),
            label: None,
            sort_order: 0,
            adjustments,
            origin: native_origin(),
            render_version,
        },
    )]
}

fn native_origin() -> PhotoVariantOrigin {
    PhotoVariantOrigin {
        source: "redlnx".to_string(),
        catalog_source_id: None,
        external_image_id: None,
        external_global_id: None,
        rating: None,
        color_label: None,
        pick_status: None,
    }
}

fn checked_label(label: &str) -> Result<String> {
    let label = label.trim();
    if label.is_empty() {
        return Err(CatalogError::Invalid(
            "photo variant name cannot be empty".to_string(),
        ));
    }
    if label.chars().count() > 120 {
        return Err(CatalogError::Invalid(
            "photo variant name exceeds 120 characters".to_string(),
        ));
    }
    Ok(label.to_string())
}

fn same_asset(left: &HistoryAssetRef, right: &HistoryAssetRef) -> bool {
    match (&left.content_fingerprint, &right.content_fingerprint) {
        (Some(left), Some(right)) => left == right,
        _ => path_key(&left.raw_path_hint) == path_key(&right.raw_path_hint),
    }
}

fn path_key(path: &str) -> String {
    let normalized = path.trim().replace('\\', "/");
    #[cfg(windows)]
    return normalized.to_lowercase();
    #[cfg(not(windows))]
    normalized
}

async fn append_events(
    photo_path: &Path,
    events: Vec<PhotoVariantEvent>,
    placement: &CollateralPlacement,
) -> Result<()> {
    let carrier = photo_sidecar_path(photo_path, placement)?;
    tokio::task::spawn_blocking(move || append_photo_variant_events(&carrier, &events))
        .await
        .map_err(|error| {
            CatalogError::Invalid(format!("photo variant write task failed: {error}"))
        })??;
    Ok(())
}

async fn project_record(
    connection: &mut PgConnection,
    asset_id: Uuid,
    record: &PhotoVariantRecord,
) -> Result<()> {
    let origin = projection_origin(&record.origins);
    let origin_metadata = serde_json::to_value(&record.origins)?;
    sqlx::query(
        "INSERT INTO variant \
         (id, asset_id, kind, label, sort_order, origin, origin_metadata, updated_ts, \
          deleted_ts) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
         ON CONFLICT (id) DO UPDATE SET label = EXCLUDED.label, \
           sort_order = EXCLUDED.sort_order, origin = EXCLUDED.origin, \
           origin_metadata = EXCLUDED.origin_metadata, updated_ts = EXCLUDED.updated_ts, \
           deleted_ts = EXCLUDED.deleted_ts",
    )
    .bind(record.variant_id)
    .bind(asset_id)
    .bind(&record.kind)
    .bind(&record.label)
    .bind(record.sort_order)
    .bind(origin)
    .bind(origin_metadata)
    .bind(record.updated_at)
    .bind(record.deleted_at)
    .execute(&mut *connection)
    .await?;
    if record.deleted_at.is_none() {
        let envelope = serde_json::json!({
            "schema": PHOTO_VARIANT_DEVELOP_SCHEMA,
            "source": "native-redlnx",
            "role": "photo-variant",
            "savedAt": record.updated_at,
            "render_version": record.render_version,
            "adjustments": record.adjustments,
        });
        sqlx::query(
            "INSERT INTO develop (variant_id, adjustments) VALUES ($1, $2) \
             ON CONFLICT (variant_id) DO UPDATE SET adjustments = EXCLUDED.adjustments",
        )
        .bind(record.variant_id)
        .bind(envelope)
        .execute(&mut *connection)
        .await?;
    }
    Ok(())
}

fn projection_origin(origins: &[PhotoVariantOrigin]) -> &'static str {
    let has_native = origins.iter().any(|origin| origin.source == "redlnx");
    let has_lrcat = origins.iter().any(|origin| origin.source == "lrcat");
    match (has_native, has_lrcat) {
        (true, true) => "mixed",
        (false, true) => "lrcat",
        _ => "native",
    }
}
