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

//! GPS authoring: the catalog projection, and the sidecar work it leaves.
//!
//! A geotag lands in the catalog first, in one transaction with its undo rows
//! (`batch_apply_journal`, pack `gpx-geotag`); the XMP sidecars follow. Each
//! row of the catalog-first seam is the state of one photo's sidecar:
//!
//! - `pending`, not rolled back: GPS still to write into the XMP. Its
//!   `applied_state.revision` stays null until the prior sidecar bytes are
//!   journaled, then holds the hash of the bytes being published.
//! - `committed`: the XMP carries it.
//! - `pending`, rolled back: undone in the catalog, the XMP still to revert.
//! - `aborted`, rolled back: undone before its XMP was ever written.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use redlnx_common::geolocation::GpsLocation;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::path_text::canonical_path_text;
use crate::{CatalogError, Result, Store};

pub const GEOTAG_PACK_ID: &str = "gpx-geotag";
/// Rows of the earlier seam (`gps-v1`) were journaled with their sidecar
/// already written; only their undo goes through the sidecar queue.
const SEAM: &str = "gps-v2";

#[derive(Debug, Clone, sqlx::FromRow, serde::Serialize)]
pub struct GeotagTarget {
    pub asset_id: Uuid,
    pub path: String,
    pub capture_ts: Option<DateTime<Utc>>,
    pub gps_exists: bool,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub altitude_meters: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, sqlx::FromRow, serde::Serialize, serde::Deserialize)]
pub struct GpsProjection {
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub altitude_meters: Option<f64>,
}

impl From<GpsLocation> for GpsProjection {
    fn from(location: GpsLocation) -> Self {
        Self {
            lat: Some(location.latitude),
            lon: Some(location.longitude),
            altitude_meters: location.altitude_meters,
        }
    }
}

impl GpsProjection {
    pub fn location(&self) -> Option<GpsLocation> {
        Some(GpsLocation {
            latitude: self.lat?,
            longitude: self.lon?,
            altitude_meters: self.altitude_meters,
        })
    }

    fn in_range(&self) -> bool {
        self.lat
            .is_none_or(|value| value.is_finite() && (-90.0..=90.0).contains(&value))
            && self
                .lon
                .is_none_or(|value| value.is_finite() && (-180.0..=180.0).contains(&value))
            && self.altitude_meters.is_none_or(f64::is_finite)
    }
}

impl GeotagTarget {
    pub fn location(&self) -> Option<GpsLocation> {
        Some(GpsLocation {
            latitude: self.lat?,
            longitude: self.lon?,
            altitude_meters: self.altitude_meters,
        })
    }

    /// The GPS the catalog holds for the photo.
    pub fn projection(&self) -> Option<GpsProjection> {
        self.gps_exists.then_some(GpsProjection {
            lat: self.lat,
            lon: self.lon,
            altitude_meters: self.altitude_meters,
        })
    }
}

/// One photo of a geotag: its point, and the GPS the catalog held before.
#[derive(Debug, Clone)]
pub struct GeotagWrite {
    pub asset_id: Uuid,
    /// The sidecar as planned; the writer journals the one it publishes.
    pub xmp_path: String,
    pub prior: Option<GpsProjection>,
    pub applied: GpsProjection,
}

/// A sidecar the catalog is ahead of.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct GeotagSidecar {
    pub batch_id: String,
    pub asset_id: String,
    /// The photo's file now; `None` once it left the catalog.
    pub photo_path: Option<String>,
    pub xmp_path: String,
    pub prior_xmp: Option<Vec<u8>>,
    pub prior_state: Option<serde_json::Value>,
    pub applied_state: serde_json::Value,
    /// Undone: the XMP goes back to the prior GPS.
    pub undo: bool,
}

/// A sidecar about to be published, journaled first so its undo survives.
pub struct GeotagPrior {
    pub batch_id: String,
    pub asset_id: String,
    pub xmp_path: String,
    pub prior_xmp: Option<Vec<u8>>,
    pub revision: String,
}

/// What an undo did in the catalog.
#[derive(Debug, Default)]
pub struct GeotagUndo {
    pub restored: usize,
    pub skipped: usize,
    /// Photos whose GPS changed after the geotag: left as they are.
    pub refused: Vec<String>,
}

#[derive(sqlx::FromRow)]
struct GpsRow {
    asset_id: Uuid,
    #[sqlx(flatten)]
    gps: GpsProjection,
}

/// Lock the photos' asset rows (no GPS row can appear under them) and their
/// GPS rows; return the assets that exist and the GPS each holds.
async fn lock_gps(
    tx: &mut Transaction<'_, Postgres>,
    ids: &[Uuid],
) -> Result<(HashSet<Uuid>, HashMap<Uuid, GpsProjection>)> {
    let assets: Vec<(Uuid,)> =
        sqlx::query_as("SELECT id FROM asset WHERE id = ANY($1) ORDER BY id FOR UPDATE")
            .bind(ids)
            .fetch_all(&mut **tx)
            .await?;
    let gps: Vec<GpsRow> = sqlx::query_as(
        "SELECT asset_id, lat, lon, altitude_meters FROM gps \
         WHERE asset_id = ANY($1) ORDER BY asset_id FOR UPDATE",
    )
    .bind(ids)
    .fetch_all(&mut **tx)
    .await?;
    Ok((
        assets.into_iter().map(|(id,)| id).collect(),
        gps.into_iter().map(|row| (row.asset_id, row.gps)).collect(),
    ))
}

/// Set each photo's GPS, or clear it for `None`.
async fn project(
    tx: &mut Transaction<'_, Postgres>,
    rows: &[(Uuid, Option<GpsProjection>)],
) -> Result<()> {
    let clear: Vec<Uuid> = rows
        .iter()
        .filter(|(_, gps)| gps.is_none())
        .map(|(id, _)| *id)
        .collect();
    if !clear.is_empty() {
        sqlx::query("DELETE FROM gps WHERE asset_id = ANY($1)")
            .bind(&clear)
            .execute(&mut **tx)
            .await?;
    }
    let set: Vec<(Uuid, &GpsProjection)> = rows
        .iter()
        .filter_map(|(id, gps)| gps.as_ref().map(|gps| (*id, gps)))
        .collect();
    if !set.is_empty() {
        sqlx::query(
            "INSERT INTO gps (asset_id, lat, lon, altitude_meters) \
             SELECT * FROM unnest($1::uuid[], $2::float8[], $3::float8[], $4::float8[]) \
             ON CONFLICT (asset_id) DO UPDATE SET lat = EXCLUDED.lat, lon = EXCLUDED.lon, \
                 altitude_meters = EXCLUDED.altitude_meters",
        )
        .bind(set.iter().map(|(id, _)| *id).collect::<Vec<_>>())
        .bind(set.iter().map(|(_, gps)| gps.lat).collect::<Vec<_>>())
        .bind(set.iter().map(|(_, gps)| gps.lon).collect::<Vec<_>>())
        .bind(
            set.iter()
                .map(|(_, gps)| gps.altitude_meters)
                .collect::<Vec<_>>(),
        )
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

fn split_keys(keys: &[(String, String)]) -> (Vec<&str>, Vec<&str>) {
    keys.iter()
        .map(|(batch, asset)| (batch.as_str(), asset.as_str()))
        .unzip()
}

impl Store {
    pub async fn geotag_targets(&self, ids: &[Uuid]) -> Result<Vec<GeotagTarget>> {
        Ok(sqlx::query_as("SELECT a.id AS asset_id, f.path, a.capture_ts, g.asset_id IS NOT NULL AS gps_exists, g.lat, g.lon, g.altitude_meters FROM asset a JOIN file f ON f.id = a.primary_file_id LEFT JOIN gps g ON g.asset_id = a.id WHERE a.id = ANY($1)")
            .bind(ids).fetch_all(&self.pool).await?)
    }

    /// Project a geotag into the catalog with its undo rows, in one
    /// transaction. A photo whose GPS is no longer the one planned (or that
    /// left the catalog) is refused and returned; the others are written.
    pub async fn geotag_commit(
        &self,
        batch_id: &str,
        pack_hash: &str,
        ts: &str,
        writes: &[GeotagWrite],
    ) -> Result<Vec<Uuid>> {
        if writes.iter().any(|write| !write.applied.in_range()) {
            return Err(CatalogError::Invalid("GPS coordinates out of range".into()));
        }
        let mut tx = self.pool.begin().await?;
        // The sidecars are written from these rows afterwards: they must be
        // durable before anything reads them back.
        sqlx::query("SET LOCAL synchronous_commit = on")
            .execute(&mut *tx)
            .await?;
        let ids: Vec<Uuid> = writes.iter().map(|write| write.asset_id).collect();
        let (assets, current) = lock_gps(&mut tx, &ids).await?;
        let (kept, refused): (Vec<&GeotagWrite>, Vec<&GeotagWrite>) =
            writes.iter().partition(|write| {
                assets.contains(&write.asset_id)
                    && current.get(&write.asset_id) == write.prior.as_ref()
            });
        if !kept.is_empty() {
            sqlx::query(
                "INSERT INTO batch_apply_journal (batch_id, asset_id, xmp_path, prior_state, \
                     applied_state, pack_id, pack_hash, model_id, seam_version, confidence, ts, status) \
                 SELECT $1, w.asset_id, w.xmp_path, w.prior_state, w.applied_state, $6, $7, '', $8, 1, $9, \
                     'pending' \
                 FROM unnest($2::text[], $3::text[], $4::jsonb[], $5::jsonb[]) \
                     AS w(asset_id, xmp_path, prior_state, applied_state)",
            )
            .bind(batch_id)
            .bind(
                kept.iter()
                    .map(|write| write.asset_id.to_string())
                    .collect::<Vec<_>>(),
            )
            .bind(
                kept.iter()
                    .map(|write| canonical_path_text(&write.xmp_path))
                    .collect::<Vec<_>>(),
            )
            .bind(
                kept.iter()
                    .map(|write| serde_json::to_value(&write.prior))
                    .collect::<std::result::Result<Vec<_>, _>>()?,
            )
            .bind(
                kept.iter()
                    .map(|write| serde_json::json!({ "gps": write.applied, "revision": null }))
                    .collect::<Vec<_>>(),
            )
            .bind(GEOTAG_PACK_ID)
            .bind(pack_hash)
            .bind(SEAM)
            .bind(ts)
            .execute(&mut *tx)
            .await?;
            let projected: Vec<(Uuid, Option<GpsProjection>)> = kept
                .iter()
                .map(|write| (write.asset_id, Some(write.applied.clone())))
                .collect();
            project(&mut tx, &projected).await?;
        }
        tx.commit().await?;
        Ok(refused.into_iter().map(|write| write.asset_id).collect())
    }

    /// The sidecars the catalog is ahead of: in path order across photos, so
    /// a spinning disk walks its folders, and oldest change first within one.
    pub async fn geotag_sidecar_queue(&self) -> Result<Vec<(String, String)>> {
        Ok(sqlx::query_as(
            "WITH j AS MATERIALIZED ( \
                 SELECT batch_id, asset_id, ts FROM batch_apply_journal \
                 WHERE pack_id = $1 AND status = 'pending' \
                     AND (seam_version = $2 OR rolled_back_at IS NOT NULL)) \
             SELECT j.batch_id, j.asset_id FROM j \
             LEFT JOIN asset a ON a.id = j.asset_id::uuid \
             LEFT JOIN file f ON f.id = a.primary_file_id \
             ORDER BY f.path, j.ts, j.batch_id",
        )
        .bind(GEOTAG_PACK_ID)
        .bind(SEAM)
        .fetch_all(&self.pool)
        .await?)
    }

    /// The queued sidecars named by `keys`, in that order; one no longer
    /// pending is left out.
    pub async fn geotag_sidecars(&self, keys: &[(String, String)]) -> Result<Vec<GeotagSidecar>> {
        let (batches, assets) = split_keys(keys);
        Ok(sqlx::query_as(
            "WITH j AS MATERIALIZED ( \
                 SELECT j.*, k.ord FROM unnest($1::text[], $2::text[]) WITH ORDINALITY \
                     AS k(batch_id, asset_id, ord) \
                 JOIN batch_apply_journal j ON j.batch_id = k.batch_id AND j.asset_id = k.asset_id \
                 WHERE j.pack_id = $3 AND j.status = 'pending') \
             SELECT j.batch_id, j.asset_id, f.path AS photo_path, j.xmp_path, j.prior_xmp, \
                 j.prior_state, j.applied_state, j.rolled_back_at IS NOT NULL AS undo \
             FROM j LEFT JOIN asset a ON a.id = j.asset_id::uuid \
             LEFT JOIN file f ON f.id = a.primary_file_id \
             ORDER BY j.ord",
        )
        .bind(&batches)
        .bind(&assets)
        .bind(GEOTAG_PACK_ID)
        .fetch_all(&self.pool)
        .await?)
    }

    /// Journal the bytes each sidecar holds before its GPS write, durably and
    /// in one transaction. Returns the rows still to write: an undo that
    /// landed meanwhile takes its row out.
    pub async fn geotag_record_priors(
        &self,
        priors: &[GeotagPrior],
    ) -> Result<HashSet<(String, String)>> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET LOCAL synchronous_commit = on")
            .execute(&mut *tx)
            .await?;
        let rows: Vec<(String, String)> = sqlx::query_as(
            "UPDATE batch_apply_journal j SET xmp_path = r.xmp_path, prior_xmp = r.prior_xmp, \
                 applied_state = jsonb_set(j.applied_state, '{revision}', to_jsonb(r.revision)) \
             FROM unnest($1::text[], $2::text[], $3::text[], $4::bytea[], $5::text[]) \
                 AS r(batch_id, asset_id, xmp_path, prior_xmp, revision) \
             WHERE j.batch_id = r.batch_id AND j.asset_id = r.asset_id \
                 AND j.status = 'pending' AND j.rolled_back_at IS NULL \
             RETURNING j.batch_id, j.asset_id",
        )
        .bind(
            priors
                .iter()
                .map(|row| row.batch_id.as_str())
                .collect::<Vec<_>>(),
        )
        .bind(
            priors
                .iter()
                .map(|row| row.asset_id.as_str())
                .collect::<Vec<_>>(),
        )
        .bind(
            priors
                .iter()
                .map(|row| canonical_path_text(&row.xmp_path))
                .collect::<Vec<_>>(),
        )
        .bind(
            priors
                .iter()
                .map(|row| row.prior_xmp.clone())
                .collect::<Vec<_>>(),
        )
        .bind(
            priors
                .iter()
                .map(|row| row.revision.as_str())
                .collect::<Vec<_>>(),
        )
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(rows.into_iter().collect())
    }

    /// The sidecars now carry what their rows say: a write or a revert.
    pub async fn geotag_mark_published(&self, keys: &[(String, String)]) -> Result<()> {
        let (batches, assets) = split_keys(keys);
        sqlx::query(
            "UPDATE batch_apply_journal j SET status = 'committed' \
             FROM unnest($1::text[], $2::text[]) AS k(batch_id, asset_id) \
             WHERE j.batch_id = k.batch_id AND j.asset_id = k.asset_id AND j.status = 'pending'",
        )
        .bind(&batches)
        .bind(&assets)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Undo a geotag in the catalog, in one transaction: every photo still
    /// holding its point gets its prior GPS back. A row whose sidecar was
    /// written queues its revert; one never written is aborted.
    pub async fn geotag_undo(&self, batch_id: &str) -> Result<GeotagUndo> {
        #[derive(sqlx::FromRow)]
        struct Row {
            asset_id: String,
            prior_state: Option<serde_json::Value>,
            applied_state: serde_json::Value,
            status: String,
            rolled_back: bool,
        }
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET LOCAL synchronous_commit = on")
            .execute(&mut *tx)
            .await?;
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT asset_id, prior_state, applied_state, status, \
                 rolled_back_at IS NOT NULL AS rolled_back \
             FROM batch_apply_journal WHERE batch_id = $1 AND pack_id = $2 \
             ORDER BY asset_id FOR UPDATE",
        )
        .bind(batch_id)
        .bind(GEOTAG_PACK_ID)
        .fetch_all(&mut *tx)
        .await?;
        if rows.is_empty() {
            return Err(CatalogError::Invalid("not a GPX geotag operation".into()));
        }
        let mut undo = GeotagUndo::default();
        let mut live = Vec::new();
        for row in rows {
            if row.rolled_back || row.status == "aborted" {
                undo.skipped += 1;
            } else if let Ok(id) = row.asset_id.parse::<Uuid>() {
                live.push((id, row));
            } else {
                undo.refused.push(row.asset_id);
            }
        }
        let ids: Vec<Uuid> = live.iter().map(|(id, _)| *id).collect();
        let (_, current) = lock_gps(&mut tx, &ids).await?;
        let (mut restore, mut revert, mut abort) = (Vec::new(), Vec::new(), Vec::new());
        for (id, row) in live {
            let prior: Option<GpsProjection> =
                serde_json::from_value(row.prior_state.unwrap_or_default())?;
            let applied: Option<GpsProjection> = row
                .applied_state
                .get("gps")
                .cloned()
                .map(serde_json::from_value)
                .transpose()?;
            let now = current.get(&id);
            if applied.is_some() && now == applied.as_ref() {
                restore.push((id, prior));
            } else if !(row.status == "pending" && now == prior.as_ref()) {
                // Moved again since; an interrupted earlier write that never
                // reached the catalog has nothing to restore there.
                undo.refused.push(row.asset_id);
                continue;
            }
            let written = row.status == "committed"
                || row
                    .applied_state
                    .get("revision")
                    .is_some_and(|revision| !revision.is_null());
            if written {
                revert.push(row.asset_id);
            } else {
                abort.push(row.asset_id);
            }
        }
        project(&mut tx, &restore).await?;
        let now = Utc::now().to_rfc3339();
        for (status, assets) in [("pending", &revert), ("aborted", &abort)] {
            if assets.is_empty() {
                continue;
            }
            sqlx::query(
                "UPDATE batch_apply_journal SET status = $3, rolled_back_at = $4 \
                 WHERE batch_id = $1 AND asset_id = ANY($2)",
            )
            .bind(batch_id)
            .bind(assets)
            .bind(status)
            .bind(&now)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        undo.restored = revert.len() + abort.len();
        Ok(undo)
    }
}
