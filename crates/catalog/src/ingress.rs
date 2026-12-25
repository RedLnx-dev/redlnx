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

//! Import-in-place ingress: photo files are registered where they are, never
//! copied or moved. Idempotent by exact `file.path` dedup: re-running over the
//! same tree only skips.
//!
//! New assets need no `ingest_status` write: the embedding queue treats a
//! missing terminal row as pending (`next_embedding_batch`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use redlnx_common::media::{RAW_EXTENSIONS, RENDERED_EXTENSIONS};
use sqlx::PgPool;
use uuid::Uuid;

use crate::collateral_path::{in_beside_collateral, in_catalog_folder};
use crate::error::Result;
use crate::import::file_kind_from_path;
use crate::path_text::canonical_path_of;
use crate::store::MetadataInput;

/// Per-file probe output (EXIF extraction lives in `redlnx-core`; the caller
/// supplies it so this crate stays decoder-free). Unreadable EXIF is a
/// default probe: the file registers anyway, capture-less → unknown bucket.
///
/// `content_fingerprint` (BLAKE3-256): the scan does not compute it; the
/// production probe leaves it `None` and the row joins the resumable backfill
/// queue (`crate::fingerprint`). A caller that already has a digest may inject
/// it (stored verbatim).
#[derive(Debug, Default, Clone)]
pub struct PhotoMeta {
    pub capture_ts: Option<DateTime<Utc>>,
    pub metadata: Option<MetadataInput>,
    pub content_fingerprint: Option<Vec<u8>>,
    /// End signature (`file.ends_signature`), injected like the fingerprint by
    /// a caller that has read the file.
    pub ends_signature: Option<Vec<u8>>,
    /// `ratings_flags` bitfield read from the photo's XMP sidecar, when one is
    /// there (`import::flags` layout, the same one the lrcat import writes).
    ///
    /// Indexed here, not owned: the sidecar stays canonical for
    /// rating/pick/label. Only a
    /// brand-new asset takes it; [`register_paths`] never re-reads it for a
    /// known path.
    pub ratings_flags: Option<i32>,
    /// Decimal `[lat, lon]` read from the photo's EXIF, when the probe was
    /// allowed to look. Indexed like `ratings_flags` — the file stays canonical
    /// — and only for a brand-new asset.
    ///
    /// `None` also means GPS indexing is off; the two stay indistinguishable
    /// here so the privacy switch is decided only in the probe.
    pub gps: Option<[f64; 2]>,
    /// Metres above sea level, only ever set alongside `gps` (same privacy
    /// switch).
    pub gps_altitude_meters: Option<f64>,
    /// Keyword paths (root→leaf) from the photo's XMP sidecar, indexed on the
    /// same terms as `ratings_flags` above.
    pub keywords: Vec<Vec<String>>,
    /// The IPTC fields of the photo's XMP, indexed on the same terms.
    pub iptc: redlnx_xmp::IptcFields,
}

#[derive(Debug, Default, Clone, Copy, serde::Serialize)]
pub struct IngressReport {
    pub added: usize,
    pub skipped_existing: usize,
    pub skipped_kind: usize,
    pub failed: usize,
    /// New paths repointed onto a photo the catalog already held at a path
    /// that is gone, and that had no fingerprint to be folded back by the
    /// post-backfill `relink_sweep` ([`moved_without_fingerprint`]). A moved
    /// photo with a fingerprint still registers as new and is folded there.
    pub relinked: usize,
    /// Files at their registered path whose size/mtime drifted from the stored
    /// stat: their fingerprint was re-enqueued for the backfill (no content
    /// read, no new asset). Counted within `skipped_existing`.
    pub refreshed: usize,
    /// RAW + JPEG/HEIC pairs stacked by this scan, new or already registered.
    pub paired: usize,
}

const DEDUP_CHUNK: usize = 500;

/// The single definition of "a photo this app imports": the rendered formats
/// the develop chain decodes and the RAW extension table, outside the folders
/// RedLnx writes beside the photos. Every surface that counts or previews
/// candidates uses it, so a browser count and the following scan agree.
pub fn is_ingress_photo(path: &Path) -> bool {
    let Some(extension) = path.extension().and_then(|ext| ext.to_str()) else {
        return false;
    };
    let extension = extension.to_ascii_lowercase();
    (RENDERED_EXTENSIONS.contains(&extension.as_str())
        || RAW_EXTENSIONS.contains(&extension.as_str()))
        && !in_beside_collateral(path)
        && !in_catalog_folder(path)
}

/// Walk `inputs` (files and/or directories), filter to photo kinds, dedup
/// against the store by exact path, register the rest in-place. `on_progress`
/// fires per registered/skipped candidate with `(done, total)`.
///
/// The scan never reads file contents. A new path is a new asset (a moved
/// file reads as new until the fingerprint backfill and `relink_sweep` fold it
/// back), except for [`moved_without_fingerprint`]. An existing path gets a
/// stat check only: size/mtime drift clears the stored digest, re-enqueuing
/// the row for the backfill; a live path never mints a new asset.
pub async fn register_paths(
    pool: &PgPool,
    inputs: &[PathBuf],
    probe: impl Fn(&Path) -> PhotoMeta,
    mut on_progress: impl FnMut(usize, usize),
) -> Result<IngressReport> {
    let (candidates, mut report) = discover_photo_paths(inputs);

    let existing = existing_rows(pool, &candidates).await?;
    let mut volumes = crate::availability::VolumeProbe::default();
    // Keyword leaves resolved by this batch's committed photos.
    let mut keyword_ids = HashMap::new();
    let total = candidates.len();
    for (done, path) in candidates.iter().enumerate() {
        // Canonical before the dedup probe and the insert, so both Windows
        // spellings of one path map to one row.
        let path_str = canonical_path_of(path);
        if let Some(row) = existing.get(&path_str) {
            // A live registered path is never probed or read: one stat
            // decides whether the stored digest still holds.
            match refresh_stat_or_requeue(pool, path, row).await {
                Ok(true) => report.refreshed += 1,
                Ok(false) => {}
                Err(_) => report.failed += 1,
            }
            report.skipped_existing += 1;
        } else {
            // New path = new asset: the probe extracts EXIF only; identity is
            // the backfill's job, except for [`moved_without_fingerprint`].
            let meta = probe(path);
            let stat = file_stat(path);
            let moved = moved_without_fingerprint(pool, path, &meta, stat.0, &mut volumes)
                .await
                .unwrap_or_else(|error| {
                    tracing::warn!("ingress: moved-photo lookup failed for {path:?}: {error}");
                    None
                });
            let relinked = moved.is_some();
            let outcome = match moved {
                Some(file_id) => relink_one(pool, file_id, &path_str, stat).await,
                None => {
                    let kind = file_kind_from_path(&path_str);
                    register_one(pool, &path_str, kind, meta, stat, &mut keyword_ids).await
                }
            };
            match outcome {
                Ok(()) if relinked => report.relinked += 1,
                Ok(()) => report.added += 1,
                Err(_) => report.failed += 1,
            }
        }
        on_progress(done + 1, total);
    }
    // After every candidate is registered, so a pair split across two scans or
    // two import batches is found from whichever file arrives second.
    report.paired = crate::raw_pairs::stack_raw_pairs(pool, &candidates)
        .await
        .unwrap_or_else(|error| {
            tracing::warn!("ingress: RAW + JPEG pairing failed: {error}");
            0
        });
    Ok(report)
}

pub fn discover_photo_paths(inputs: &[PathBuf]) -> (Vec<PathBuf>, IngressReport) {
    let walk = crate::ingress_walk::walk_all(inputs);
    (walk.candidates, walk.report)
}

/// Size + mtime of a file, the cheap identity-freshness signal recorded at
/// register/hash time and compared at re-scan. Mtime is truncated to
/// microseconds so a value round-tripped through `timestamptz` (µs
/// precision) compares equal to a fresh stat of an unchanged file.
/// Public: the app-side fingerprint pass records the same stat.
pub fn file_stat(path: &Path) -> (Option<i64>, Option<DateTime<Utc>>) {
    let Ok(meta) = std::fs::metadata(path) else {
        return (None, None);
    };
    let bytes = i64::try_from(meta.len()).ok();
    let mtime = meta
        .modified()
        .ok()
        .map(DateTime::<Utc>::from)
        .map(truncate_to_micros);
    (bytes, mtime)
}

fn truncate_to_micros(ts: DateTime<Utc>) -> DateTime<Utc> {
    DateTime::<Utc>::from_timestamp_micros(ts.timestamp_micros()).unwrap_or(ts)
}

/// Whether a file moved away from the stat its row recorded: a size or an
/// mtime the row holds that the file no longer shows. A row that recorded no
/// stat has nothing to drift from.
pub fn stat_drifted(
    recorded: (Option<i64>, Option<DateTime<Utc>>),
    now: (Option<i64>, Option<DateTime<Utc>>),
) -> bool {
    (recorded.0.is_some() && recorded.0 != now.0) || (recorded.1.is_some() && recorded.1 != now.1)
}

/// Stat drift check for one existing row. Returns `Ok(true)` when drift was
/// detected and the row re-enqueued (digest cleared, stat refreshed).
///
/// Drift = the row has a digest, a stored stat, and the current stat differs
/// in size or mtime. Rows without a digest are already queued; rows with a
/// digest but no stored stat (older rows) get their stat recorded so the next
/// scan can judge, trusting the digest meanwhile.
async fn refresh_stat_or_requeue(pool: &PgPool, path: &Path, row: &ExistingRow) -> Result<bool> {
    if row.fingerprint.is_none() {
        return Ok(false);
    }
    let (bytes, mtime) = file_stat(path);
    if bytes.is_none() && mtime.is_none() {
        return Ok(false);
    }
    let known = row.bytes.is_some() || row.mtime.is_some();
    if stat_drifted((row.bytes, row.mtime), (bytes, mtime)) {
        crate::store::Store::new(pool.clone())
            .requeue_drifted_file(row.file_id, (bytes, mtime))
            .await?;
        tracing::info!(
            "ingress: stat drift at live path {:?} — fingerprint re-enqueued for the backfill (RT-1)",
            path
        );
        return Ok(true);
    }
    if !known {
        sqlx::query("UPDATE file SET bytes = $2, mtime = $3 WHERE id = $1")
            .bind(row.file_id)
            .bind(bytes)
            .bind(mtime)
            .execute(pool)
            .await?;
    }
    Ok(false)
}

/// A photo the catalog already holds whose registered path is gone.
#[derive(sqlx::FromRow)]
struct MovedCandidate {
    file_id: Uuid,
    path: String,
    bytes: Option<i64>,
    capture_ts: DateTime<Utc>,
}

/// The registered photo this new path is, when the backfill can never say so.
///
/// A photo registered while its file was already gone (an lrcat pointing at a
/// folder renamed elsewhere) never gets a fingerprint, so `relink_sweep`
/// cannot fold the renamed copy back and registering it would fork the photo.
/// The match uses same file name, same capture instant
/// ([`crate::availability::same_capture`]), same size when known, and the
/// registered path missing from a mounted volume (an unplugged disk is not a
/// move). Exactly one such photo, or none.
async fn moved_without_fingerprint(
    pool: &PgPool,
    path: &Path,
    meta: &PhotoMeta,
    bytes: Option<i64>,
    volumes: &mut crate::availability::VolumeProbe,
) -> Result<Option<Uuid>> {
    let (Some(capture), Some(name)) = (
        meta.capture_ts,
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned()),
    ) else {
        return Ok(None);
    };
    let pattern = format!(
        "%/{}",
        name.to_lowercase()
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    );
    // The capture index narrows to one day; the name filter to a handful.
    let rows: Vec<MovedCandidate> = sqlx::query_as(
        "SELECT f.id AS file_id, f.path, f.bytes, \
                COALESCE(c.original_capture_ts, a.capture_ts) AS capture_ts \
         FROM asset a JOIN file f ON f.id = a.primary_file_id \
         LEFT JOIN capture_time_correction c ON c.asset_id = a.id \
         WHERE f.content_fingerprint IS NULL \
           AND a.capture_ts BETWEEN $1 - interval '14 hours' AND $1 + interval '14 hours' \
           AND lower(f.path) LIKE $2",
    )
    .bind(capture)
    .bind(&pattern)
    .fetch_all(pool)
    .await?;
    let mut matches = rows.into_iter().filter(|row| {
        let old = Path::new(&row.path);
        old.file_name().is_some_and(|old_name| {
            crate::availability::same_file_name(&old_name.to_string_lossy(), &name)
        }) && crate::availability::same_capture(row.capture_ts, capture)
            && row.bytes.is_none_or(|known| bytes == Some(known))
            && volumes.is_missing(old)
    });
    let found = matches.next();
    Ok(found
        .filter(|_| matches.next().is_none())
        .map(|row| row.file_id))
}

/// Repoint a registered photo onto the new path, as the import's re-link does:
/// the asset, and everything hanging off it, stays.
async fn relink_one(
    pool: &PgPool,
    file_id: Uuid,
    path: &str,
    stat: (Option<i64>, Option<DateTime<Utc>>),
) -> Result<()> {
    let mut tx = pool.begin().await?;
    crate::availability::relocate_files(
        &mut tx,
        &[crate::availability::CatalogRelocation {
            file_id,
            path: path.to_string(),
            bytes: stat.0,
            mtime: stat.1,
        }],
    )
    .await?;
    tx.commit().await?;
    tracing::info!("ingress: re-linked a moved photo without fingerprint onto {path}");
    Ok(())
}

/// One registered row matched by exact path: the stat-drift inputs.
#[derive(sqlx::FromRow)]
struct ExistingRow {
    file_id: Uuid,
    fingerprint: Option<Vec<u8>>,
    bytes: Option<i64>,
    mtime: Option<DateTime<Utc>>,
}

/// [`ExistingRow`] plus its lookup key (the exact path).
#[derive(sqlx::FromRow)]
struct ExistingRowWithPath {
    path: String,
    #[sqlx(flatten)]
    row: ExistingRow,
}

/// Registered rows among `candidates`, keyed by exact path. Fingerprint and
/// stored stat feed the drift check; the file id is its update target.
async fn existing_rows(
    pool: &PgPool,
    candidates: &[PathBuf],
) -> Result<HashMap<String, ExistingRow>> {
    let mut existing = HashMap::new();
    for chunk in candidates.chunks(DEDUP_CHUNK) {
        let paths: Vec<String> = chunk.iter().map(|path| canonical_path_of(path)).collect();
        let rows: Vec<ExistingRowWithPath> = sqlx::query_as(
            "SELECT path, id AS file_id, content_fingerprint AS fingerprint, bytes, mtime \
             FROM file WHERE path = ANY($1)",
        )
        .bind(&paths)
        .fetch_all(pool)
        .await?;
        existing.extend(rows.into_iter().map(|row| (row.path, row.row)));
    }
    Ok(existing)
}

/// One photo = one transaction (asset + file + master variant + metadata):
/// a crash mid-file leaves nothing half-registered, so the path dedup stays a
/// valid idempotence key. Mirrors the lrcat import rows (`import/map.rs`).
/// `stat` (size + mtime from `file_stat`) is recorded so the next re-scan can
/// judge drift without reading contents.
async fn register_one(
    pool: &PgPool,
    path: &str,
    kind: &str,
    meta: PhotoMeta,
    stat: (Option<i64>, Option<DateTime<Utc>>),
    keyword_ids: &mut HashMap<Vec<String>, Uuid>,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    let (_, resolved) = insert_photo(&mut tx, path, kind, meta, stat, keyword_ids).await?;
    tx.commit().await?;
    keyword_ids.extend(resolved);
    Ok(())
}

pub(crate) async fn register_photo(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    path: &str,
    kind: &str,
    meta: PhotoMeta,
    stat: (Option<i64>, Option<DateTime<Utc>>),
) -> Result<Uuid> {
    let (asset_id, _) = insert_photo(tx, path, kind, meta, stat, &HashMap::new()).await?;
    Ok(asset_id)
}

/// The photo's rows in one statement (the foreign keys are checked at its
/// end), then its keywords and its IPTC fields, if it has any; returns the
/// keyword paths resolved on the way.
async fn insert_photo(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    path: &str,
    kind: &str,
    meta: PhotoMeta,
    stat: (Option<i64>, Option<DateTime<Utc>>),
    keyword_ids: &HashMap<Vec<String>, Uuid>,
) -> Result<(Uuid, Vec<(Vec<String>, Uuid)>)> {
    let asset_id = Uuid::now_v7();
    let file_id = Uuid::now_v7();
    let variant_id = Uuid::now_v7();
    let no_metadata = MetadataInput::default();
    let metadata = meta.metadata.as_ref().unwrap_or(&no_metadata);
    let [lat, lon] = meta
        .gps
        .map_or([None, None], |[lat, lon]| [Some(lat), Some(lon)]);
    sqlx::query(
        "WITH a AS (INSERT INTO asset (id, primary_file_id, capture_ts) VALUES ($1, $2, $3)), \
         f AS (INSERT INTO file (id, asset_id, kind, path, content_fingerprint, bytes, mtime, \
                                 ends_signature) \
               VALUES ($2, $1, $4, $5, $6, $7, $8, $31)), \
         v AS (INSERT INTO variant (id, asset_id, kind) VALUES ($9, $1, 'master')), \
         m AS (INSERT INTO metadata \
               (asset_id, make, model, focal_length, iso, aperture, shutter_speed, lens, width, \
                height, orientation, exposure_compensation, flash, metering_mode, white_balance, \
                software, raw_format) \
               SELECT $1, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21, $22, $23, \
                      $24, $25 WHERE $26), \
         r AS (INSERT INTO ratings_flags (asset_id, flags) SELECT $1, $27 WHERE $27 IS NOT NULL) \
         INSERT INTO gps (asset_id, lat, lon, altitude_meters) \
         SELECT $1, $28, $29, $30 WHERE $28 IS NOT NULL",
    )
    .bind(asset_id)
    .bind(file_id)
    .bind(meta.capture_ts)
    .bind(kind)
    .bind(path)
    .bind(meta.content_fingerprint.as_deref())
    .bind(stat.0)
    .bind(stat.1)
    .bind(variant_id)
    .bind(metadata.make.as_deref())
    .bind(metadata.model.as_deref())
    .bind(metadata.focal_length)
    .bind(metadata.iso)
    .bind(metadata.aperture)
    .bind(metadata.shutter_speed)
    .bind(metadata.lens.as_deref())
    .bind(metadata.width)
    .bind(metadata.height)
    .bind(metadata.orientation)
    .bind(metadata.exposure_compensation)
    .bind(metadata.flash)
    .bind(metadata.metering_mode.as_deref())
    .bind(metadata.white_balance.as_deref())
    .bind(metadata.software.as_deref())
    .bind(metadata.raw_format.as_deref())
    .bind(meta.metadata.is_some())
    .bind(meta.ratings_flags.filter(|flags| *flags != 0))
    .bind(lat)
    .bind(lon)
    .bind(meta.gps_altitude_meters)
    .bind(meta.ends_signature.as_deref())
    .execute(&mut **tx)
    .await?;
    let resolved = if meta.keywords.is_empty() {
        Vec::new()
    } else {
        crate::keywords::tag_asset_with_paths(tx, asset_id, &meta.keywords, keyword_ids).await?
    };
    if !meta.iptc.is_empty() {
        crate::iptc::index(tx, asset_id, &meta.iptc).await?;
    }
    Ok((asset_id, resolved))
}
