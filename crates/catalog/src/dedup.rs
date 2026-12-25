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

//! Exact-duplicate groups: live copies with the same `file.content_fingerprint`
//! (`core::content_identity`) across different assets. `relink` merges one live
//! path plus dead ones (a moved file); this module handles two or more live
//! copies, which the sweep leaves alone.
//!
//! Owns the query and the PG-side membership merge only. The sidecar union runs
//! first (`redlnx-engine::dedup_merge`); trashing the duplicate files is the
//! caller's last step, strictly after both merges.

use std::collections::BTreeMap;
use std::path::Path;

use chrono::{DateTime, Utc};
use sqlx::FromRow;
use uuid::Uuid;

use crate::error::{CatalogError, Result};
use crate::store::{PHOTO_KINDS_SQL, Store};

/// One live copy inside a duplicate group.
#[derive(Debug, Clone, FromRow, serde::Serialize)]
pub struct DuplicateCopy {
    pub asset_id: Uuid,
    pub file_id: Uuid,
    pub path: String,
    pub bytes: Option<i64>,
    pub capture_ts: Option<DateTime<Utc>>,
    /// Work done on this copy, for the review to propose keeping where it
    /// was done: a rating, pick or label; an edit (a develop history step —
    /// the `develop` row holds full settings even for an untouched photo);
    /// a collection.
    #[sqlx(default)]
    pub rated: bool,
    #[sqlx(default)]
    pub developed: bool,
    #[sqlx(default)]
    pub collected: bool,
}

/// [`DuplicateCopy`]'s work columns over `file f`.
pub(crate) const WORK_SIGNALS_SQL: &str = "\
    EXISTS (SELECT 1 FROM ratings_flags r WHERE r.asset_id = f.asset_id AND r.flags <> 0) AS rated, \
    EXISTS (SELECT 1 FROM develop_history_step d WHERE d.asset_id = f.asset_id) AS developed, \
    EXISTS (SELECT 1 FROM collection_member c WHERE c.asset_id = f.asset_id) AS collected";

/// One group of exact duplicates (same fingerprint, all paths live).
#[derive(Debug, Clone, serde::Serialize)]
pub struct DuplicateGroup {
    /// Hex of the BLAKE3 content fingerprint (group identity on the wire).
    pub fingerprint: String,
    /// Copies ordered oldest asset first (uuid v7 is time-ordered).
    pub copies: Vec<DuplicateCopy>,
    /// Default keeper: the oldest asset; the user can override it.
    pub default_keeper_asset_id: Uuid,
    /// Bytes freed by keeping one copy and trashing the rest.
    pub reclaimable_bytes: i64,
    /// Copies live on more than one volume, presumed a backup: the automatic
    /// batch skips it; it merges only with explicit per-group confirmation.
    pub cross_volume: bool,
}

/// The dedup view payload: groups + the headline numbers.
#[derive(Debug, Clone, serde::Serialize)]
pub struct DuplicateReport {
    pub groups: Vec<DuplicateGroup>,
    pub total_reclaimable_bytes: i64,
    /// Files that would be trashed with default keepers (copies minus one
    /// per group).
    pub total_duplicate_files: i64,
    /// Same-fingerprint groups skipped because a copy is on a volume that is
    /// unplugged or silent: nothing can be decided about them now.
    pub skipped_offline_groups: i64,
    /// Groups with a copy gone from a volume that is there: a missing photo
    /// with a live twin, which the missing-photos review resolves.
    pub missing_copy_groups: i64,
    /// Groups whose copies span volumes — visible, but excluded from the
    /// automatic batch (explicit per-group consent only).
    pub cross_volume_groups: i64,
    /// What the automatic batch would free (same-volume groups, default
    /// keepers); the confirm dialog shows it.
    pub batch_reclaimable_bytes: i64,
    pub batch_duplicate_files: i64,
}

/// PG-side outcome of absorbing a group's duplicates into the keeper.
#[derive(Debug, Clone, serde::Serialize)]
pub struct AbsorbReport {
    pub absorbed_assets: usize,
    /// Files that belonged to the absorbed assets (path + bytes), collected
    /// BEFORE their rows were deleted — the caller's trash list.
    pub removed_files: Vec<RemovedFile>,
    /// Real bytes of the removed files (the recap's "space freed").
    pub reclaimed_bytes: i64,
}

#[derive(Debug, Clone, FromRow, serde::Serialize)]
pub struct RemovedFile {
    pub path: String,
    pub bytes: Option<i64>,
}

pub fn fingerprint_hex(digest: &[u8]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Volume identity of a LIVE path. Windows: the path prefix (drive letter or
/// UNC `\\server\share`). Unix: the real filesystem id (`st_dev`) — mount
/// points have no path signature there.
pub fn volume_key(path: &Path) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let Ok(meta) = std::fs::metadata(path) {
            return format!("dev:{}", meta.dev());
        }
    }
    match path.components().next() {
        Some(std::path::Component::Prefix(prefix)) => {
            prefix.as_os_str().to_string_lossy().to_ascii_uppercase()
        }
        _ => "/".to_string(),
    }
}

/// Where a group's copies stand, asked of the disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GroupLiveness {
    Live,
    /// A copy sits on a volume that is unplugged or does not answer.
    Unavailable,
    /// A copy is gone from a volume that is there.
    MissingCopy,
}

/// Liveness of each group, in order, on a blocking thread with one volume
/// probe for the pass: a silent network volume costs one timeout, not a hang.
pub(crate) async fn groups_liveness(groups: Vec<Vec<String>>) -> Result<Vec<GroupLiveness>> {
    tokio::task::spawn_blocking(move || {
        let mut volumes = crate::availability::VolumeProbe::default();
        groups
            .iter()
            .map(|paths| {
                let paths: Vec<&Path> = paths.iter().map(Path::new).collect();
                if paths
                    .iter()
                    .any(|path| volumes.state_of(path) != crate::availability::VolumeState::Online)
                {
                    GroupLiveness::Unavailable
                } else if paths.iter().any(|path| !path.try_exists().unwrap_or(false)) {
                    GroupLiveness::MissingCopy
                } else {
                    GroupLiveness::Live
                }
            })
            .collect()
    })
    .await
    .map_err(|error| CatalogError::Invalid(format!("liveness task failed: {error}")))
}

/// Whether a group's copies span more than one volume (shared with the
/// layer-2 near-dup review, which inherits the same boundary rule).
pub(crate) fn spans_volumes(copies: &[DuplicateCopy]) -> bool {
    let mut keys = copies.iter().map(|copy| volume_key(Path::new(&copy.path)));
    let Some(first) = keys.next() else {
        return false;
    };
    keys.any(|key| key != first)
}

#[derive(FromRow)]
struct GroupRow {
    fingerprint: Vec<u8>,
    #[sqlx(flatten)]
    copy: DuplicateCopy,
}

impl Store {
    /// All exact-duplicate groups over the photo library, oldest asset first
    /// inside each group. Only ALL-LIVE groups are returned; the others are
    /// counted by why they are not ([`GroupLiveness`]).
    pub async fn duplicate_groups(&self) -> Result<DuplicateReport> {
        self.duplicate_groups_of(None).await
    }

    /// [`Self::duplicate_groups`], or only the group of one fingerprint.
    async fn duplicate_groups_of(&self, digest: Option<&[u8]>) -> Result<DuplicateReport> {
        let rows: Vec<GroupRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT f.content_fingerprint AS fingerprint, f.asset_id, f.id AS file_id, \
                    f.path, f.bytes, a.capture_ts, {WORK_SIGNALS_SQL} \
             FROM file f JOIN asset a ON a.id = f.asset_id \
             WHERE f.kind IN {PHOTO_KINDS_SQL} AND f.content_fingerprint IN (\
                 SELECT content_fingerprint FROM file \
                 WHERE content_fingerprint IS NOT NULL AND kind IN {PHOTO_KINDS_SQL} \
                   AND ($1::bytea IS NULL OR content_fingerprint = $1) \
                 GROUP BY content_fingerprint \
                 HAVING count(DISTINCT asset_id) > 1) \
             ORDER BY f.content_fingerprint, f.asset_id",
        )))
        .bind(digest)
        .fetch_all(&self.pool)
        .await?;

        let mut by_digest: BTreeMap<Vec<u8>, Vec<DuplicateCopy>> = BTreeMap::new();
        for row in rows {
            by_digest.entry(row.fingerprint).or_default().push(row.copy);
        }

        let mut report = DuplicateReport {
            groups: Vec::new(),
            total_reclaimable_bytes: 0,
            total_duplicate_files: 0,
            skipped_offline_groups: 0,
            missing_copy_groups: 0,
            cross_volume_groups: 0,
            batch_reclaimable_bytes: 0,
            batch_duplicate_files: 0,
        };
        let liveness = groups_liveness(
            by_digest
                .values()
                .map(|copies| copies.iter().map(|copy| copy.path.clone()).collect())
                .collect(),
        )
        .await?;
        for ((digest, copies), liveness) in by_digest.into_iter().zip(liveness) {
            match liveness {
                GroupLiveness::Live => {}
                GroupLiveness::Unavailable => {
                    report.skipped_offline_groups += 1;
                    continue;
                }
                GroupLiveness::MissingCopy => {
                    report.missing_copy_groups += 1;
                    continue;
                }
            }
            let assets: std::collections::BTreeSet<Uuid> =
                copies.iter().map(|copy| copy.asset_id).collect();
            if assets.len() < 2 {
                continue;
            }
            let default_keeper = *assets.first().expect("non-empty group");
            let cross_volume = spans_volumes(&copies);
            let reclaimable: i64 = copies
                .iter()
                .filter(|copy| copy.asset_id != default_keeper)
                .map(|copy| copy.bytes.unwrap_or(0))
                .sum();
            let duplicate_files = copies
                .iter()
                .filter(|c| c.asset_id != default_keeper)
                .count() as i64;
            report.total_reclaimable_bytes += reclaimable;
            report.total_duplicate_files += duplicate_files;
            if cross_volume {
                report.cross_volume_groups += 1;
            } else {
                report.batch_reclaimable_bytes += reclaimable;
                report.batch_duplicate_files += duplicate_files;
            }
            report.groups.push(DuplicateGroup {
                fingerprint: fingerprint_hex(&digest),
                copies,
                default_keeper_asset_id: default_keeper,
                reclaimable_bytes: reclaimable,
                cross_volume,
            });
        }
        Ok(report)
    }

    /// The CURRENT duplicate group containing `asset_id` (all-live, ≥2
    /// assets), or `None`. Commands re-derive the group server-side from the
    /// keeper instead of trusting a possibly stale UI payload.
    pub async fn duplicate_group_for_asset(
        &self,
        asset_id: Uuid,
    ) -> Result<Option<DuplicateGroup>> {
        let digest: Option<(Vec<u8>,)> = sqlx::query_as(
            "SELECT content_fingerprint FROM file \
             WHERE asset_id = $1 AND content_fingerprint IS NOT NULL LIMIT 1",
        )
        .bind(asset_id)
        .fetch_optional(&self.pool)
        .await?;
        let Some((digest,)) = digest else {
            return Ok(None);
        };
        Ok(self
            .duplicate_groups_of(Some(&digest))
            .await?
            .groups
            .into_iter()
            .next())
    }

    /// PG side of the keeper merge, in one transaction. Collection/keyword/stack
    /// memberships union onto the keeper; ratings/gps/IPTC/develop and develop
    /// history fill only where the keeper has none, from the oldest donor; the
    /// lrcat link moves when the keeper has none; then the absorbed assets are
    /// deleted (file/variant/status rows cascade). Their files, collected before
    /// the delete, are returned as the caller's trash list; no filesystem access.
    pub async fn absorb_duplicate_assets(
        &self,
        keeper: Uuid,
        absorbed: &[Uuid],
    ) -> Result<AbsorbReport> {
        let mut absorbed: Vec<Uuid> = absorbed
            .iter()
            .copied()
            .filter(|id| *id != keeper)
            .collect();
        absorbed.sort();
        absorbed.dedup();
        if absorbed.is_empty() {
            return Ok(AbsorbReport {
                absorbed_assets: 0,
                removed_files: Vec::new(),
                reclaimed_bytes: 0,
            });
        }

        let mut tx = self.pool.begin().await?;
        let removed_files: Vec<RemovedFile> =
            sqlx::query_as("SELECT path, bytes FROM file WHERE asset_id = ANY($1) ORDER BY path")
                .bind(&absorbed)
                .fetch_all(&mut *tx)
                .await?;

        sqlx::query(
            "INSERT INTO collection_member (collection_id, asset_id) \
             SELECT DISTINCT collection_id, $1 FROM collection_member WHERE asset_id = ANY($2) \
             ON CONFLICT DO NOTHING",
        )
        .bind(keeper)
        .bind(&absorbed)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO asset_keyword (asset_id, keyword_id) \
             SELECT DISTINCT $1, keyword_id FROM asset_keyword WHERE asset_id = ANY($2) \
             ON CONFLICT DO NOTHING",
        )
        .bind(keeper)
        .bind(&absorbed)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO stack_member (stack_id, asset_id) \
             SELECT DISTINCT stack_id, $1 FROM stack_member WHERE asset_id = ANY($2) \
             ON CONFLICT DO NOTHING",
        )
        .bind(keeper)
        .bind(&absorbed)
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE stack SET pick_asset_id = $1 WHERE pick_asset_id = ANY($2)")
            .bind(keeper)
            .bind(&absorbed)
            .execute(&mut *tx)
            .await?;

        // Keeper-first fills: flags/gps/develop land only where the keeper
        // has nothing; the donor is the oldest absorbed asset that has a
        // value (uuid v7 order = registration age).
        sqlx::query(
            "INSERT INTO ratings_flags (asset_id, flags) \
             SELECT $1, flags FROM ratings_flags \
             WHERE asset_id = ANY($2) AND flags <> 0 ORDER BY asset_id LIMIT 1 \
             ON CONFLICT (asset_id) DO UPDATE SET flags = EXCLUDED.flags \
             WHERE ratings_flags.flags = 0",
        )
        .bind(keeper)
        .bind(&absorbed)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO gps (asset_id, lat, lon) \
             SELECT $1, lat, lon FROM gps \
             WHERE asset_id = ANY($2) AND lat IS NOT NULL ORDER BY asset_id LIMIT 1 \
             ON CONFLICT DO NOTHING",
        )
        .bind(keeper)
        .bind(&absorbed)
        .execute(&mut *tx)
        .await?;
        // The keeper's XMP does not hold them: its first edit writes them.
        sqlx::query(
            "INSERT INTO iptc (asset_id, fields, search_text, creator, city, caption, copyright, in_xmp) \
             SELECT $1, fields, search_text, creator, city, caption, copyright, false FROM iptc \
             WHERE asset_id = ANY($2) AND fields <> '{}' ORDER BY asset_id LIMIT 1 \
             ON CONFLICT DO NOTHING",
        )
        .bind(keeper)
        .bind(&absorbed)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO develop (variant_id, adjustments) \
             SELECT kv.id, donor.adjustments \
             FROM (SELECT id FROM variant WHERE asset_id = $1 AND kind = 'master' \
                   ORDER BY id LIMIT 1) kv, \
                  (SELECT d.adjustments FROM develop d \
                   JOIN variant v ON v.id = d.variant_id \
                   WHERE v.asset_id = ANY($2) AND v.kind = 'master' \
                     AND d.adjustments IS NOT NULL \
                   ORDER BY EXISTS (SELECT 1 FROM develop_history_step h \
                                    WHERE h.asset_id = v.asset_id) DESC, \
                            v.asset_id \
                   LIMIT 1) donor \
             ON CONFLICT (variant_id) DO UPDATE SET adjustments = EXCLUDED.adjustments \
             WHERE develop.adjustments IS NULL \
                OR (NOT EXISTS (SELECT 1 FROM develop_history_step WHERE asset_id = $1) \
                    AND EXISTS (SELECT 1 FROM develop_history_step \
                                WHERE asset_id = ANY($2)))",
        )
        .bind(keeper)
        .bind(&absorbed)
        .execute(&mut *tx)
        .await?;

        // The develop history follows the develop it explains: only when the
        // keeper has none, from the oldest donor that has one.
        sqlx::query(
            "UPDATE develop_history_step SET asset_id = $1, \
                    variant_id = (SELECT id FROM variant WHERE asset_id = $1 AND kind = 'master' \
                                  ORDER BY id LIMIT 1) \
             WHERE asset_id = (SELECT asset_id FROM develop_history_step \
                               WHERE asset_id = ANY($2) ORDER BY asset_id LIMIT 1) \
               AND variant_id IN (SELECT id FROM variant WHERE asset_id = ANY($2) AND kind = 'master') \
               AND NOT EXISTS (SELECT 1 FROM develop_history_step WHERE asset_id = $1)",
        )
        .bind(keeper)
        .bind(&absorbed)
        .execute(&mut *tx)
        .await?;
        // An lrcat link moves when the keeper has none from that catalog, so
        // a later sync still finds the photo; its collection memberships
        // always follow.
        sqlx::query(
            "UPDATE catalog_asset_source s SET asset_id = $1, \
                    variant_id = (SELECT id FROM variant WHERE asset_id = $1 AND kind = 'master' \
                                  ORDER BY id LIMIT 1) \
             WHERE s.asset_id = ANY($2) \
               AND s.asset_id = (SELECT d.asset_id FROM catalog_asset_source d \
                                 WHERE d.asset_id = ANY($2) AND d.source_id = s.source_id \
                                 ORDER BY d.asset_id LIMIT 1) \
               AND NOT EXISTS (SELECT 1 FROM catalog_asset_source k \
                               WHERE k.asset_id = $1 AND k.source_id = s.source_id)",
        )
        .bind(keeper)
        .bind(&absorbed)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE catalog_collection_member_source SET asset_id = $1 WHERE asset_id = ANY($2)",
        )
        .bind(keeper)
        .bind(&absorbed)
        .execute(&mut *tx)
        .await?;

        sqlx::query("DELETE FROM asset WHERE id = ANY($1)")
            .bind(&absorbed)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;

        let reclaimed_bytes = removed_files
            .iter()
            .map(|file| file.bytes.unwrap_or(0))
            .sum();
        tracing::info!(
            keeper = %keeper,
            absorbed = absorbed.len(),
            reclaimed_bytes,
            "dedup: absorbed duplicate assets into keeper"
        );
        Ok(AbsorbReport {
            absorbed_assets: absorbed.len(),
            removed_files,
            reclaimed_bytes,
        })
    }
}
