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

//! Re-link after backfill: a moved or renamed file is the same asset, never a
//! duplicate; the content fingerprint is the identity.
//!
//! The scan does not hash: a new path always registers as a new asset. The
//! fingerprint backfill fills its digest, then [`Store::relink_sweep`] folds
//! each moved-file duplicate (one live path + dead paths sharing a fingerprint
//! across assets) back onto the oldest asset. A moved folder looks new until
//! the sweep runs.
//!
//! For a live path the scan's stat check (`ingress::refresh_stat_or_requeue`)
//! re-enqueues the row in the fingerprint queue on size/mtime drift: the digest
//! is updated, never a new asset created.
//!
//! `path` is index data: collection files key members by fingerprint
//! (`collection_file::Store::resolve_member`), and variants, edits, memberships
//! and embeddings hang off `asset_id`, so they survive a merge.

use std::path::Path;

use uuid::Uuid;

use crate::error::Result;

/// One `file` row considered by the sweep.
#[derive(Debug, Clone, sqlx::FromRow)]
struct Candidate {
    id: Uuid,
    asset_id: Uuid,
    path: String,
}

/// End-of-sweep accounting for the on-demand post-backfill merge.
#[derive(Debug, Clone, Copy, Default, serde::Serialize)]
pub struct RelinkSweepReport {
    /// Duplicate assets absorbed into an older surviving asset.
    pub merged: usize,
    /// Fingerprints shared by more than one asset that were inspected.
    pub inspected: usize,
}

impl crate::store::Store {
    /// On-demand sweep, after the backfill: a moved file registered as a fresh
    /// asset shows up as one live path and one or more dead paths sharing a
    /// fingerprint across different assets. Keep the oldest asset, repoint the
    /// live file onto it, migrate memberships, drop the younger assets. Logs
    /// every merge.
    ///
    /// Fires only when exactly one file of the fingerprint is live. Two live
    /// files are genuine copies, left to `crate::dedup`.
    pub async fn relink_sweep(&self) -> Result<RelinkSweepReport> {
        let mut report = RelinkSweepReport::default();
        // Fingerprints shared by more than one asset are the only merge
        // candidates; a lone asset per fingerprint is already canonical.
        let dup_fps: Vec<(Vec<u8>,)> = sqlx::query_as(
            "SELECT f.content_fingerprint FROM file f \
             WHERE f.content_fingerprint IS NOT NULL \
             GROUP BY f.content_fingerprint \
             HAVING count(DISTINCT f.asset_id) > 1 \
                AND NOT EXISTS (SELECT 1 FROM file sourced \
                    JOIN catalog_asset_source cas ON cas.asset_id = sourced.asset_id \
                    WHERE sourced.content_fingerprint = f.content_fingerprint)",
        )
        .fetch_all(&self.pool)
        .await?;

        for (digest,) in dup_fps {
            report.inspected += 1;
            let rows: Vec<Candidate> = sqlx::query_as(
                "SELECT id, asset_id, path FROM file WHERE content_fingerprint = $1",
            )
            .bind(&digest)
            .fetch_all(&self.pool)
            .await?;
            let (live, dead): (Vec<Candidate>, Vec<Candidate>) = rows
                .into_iter()
                .partition(|row| Path::new(&row.path).exists());
            // Narrow precondition: exactly one live, at least one dead, and the
            // dead ones belong to a different asset than the live one.
            if live.len() != 1 || dead.is_empty() {
                continue;
            }
            let live = live.into_iter().next().expect("one live");
            // Every asset touching this fingerprint (live + all dead paths).
            let mut involved: Vec<Uuid> = dead
                .iter()
                .map(|row| row.asset_id)
                .chain([live.asset_id])
                .collect();
            involved.sort();
            involved.dedup();
            if involved.len() < 2 {
                continue;
            }
            report.merged += self.merge_group(&digest, &live, &involved).await?;
        }
        Ok(report)
    }

    /// Fold every duplicate asset of one fingerprint into the oldest (uuid v7:
    /// smaller = older), in one transaction. The live file repoints first, so the
    /// cascade cannot take it; then memberships migrate, absorbed assets are
    /// deleted, and stale dead rows on the survivor are pruned. Returns the
    /// number of assets absorbed. `involved` is the sorted, deduped asset set.
    async fn merge_group(
        &self,
        digest: &[u8],
        live: &Candidate,
        involved: &[Uuid],
    ) -> Result<usize> {
        let survivor = *involved.first().expect("non-empty group");

        let mut tx = self.pool.begin().await?;
        // Repoint the live file onto the survivor FIRST, so it is never lost to
        // the cascade even when the survivor is itself an absorbed (dead) asset.
        sqlx::query("UPDATE file SET asset_id = $1 WHERE id = $2")
            .bind(survivor)
            .bind(live.id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE asset SET primary_file_id = $1 WHERE id = $2")
            .bind(live.id)
            .bind(survivor)
            .execute(&mut *tx)
            .await?;
        for absorbed_id in involved.iter().filter(|id| **id != survivor) {
            sqlx::query(
                "INSERT INTO collection_member (collection_id, asset_id) \
                 SELECT collection_id, $1 FROM collection_member WHERE asset_id = $2 \
                 ON CONFLICT DO NOTHING",
            )
            .bind(survivor)
            .bind(absorbed_id)
            .execute(&mut *tx)
            .await?;
            // Preserve catalog-only (and live-file XMP) IPTC rows when the
            // surviving asset has none before the cascade removes the donor.
            sqlx::query(
                "INSERT INTO iptc (asset_id, fields, search_text, creator, city, caption, copyright, in_xmp) \
                 SELECT $1, fields, search_text, creator, city, caption, copyright, \
                        ($2 = $3 AND in_xmp) \
                 FROM iptc \
                 WHERE asset_id = $2 AND fields <> '{}'::jsonb \
                 ON CONFLICT (asset_id) DO NOTHING",
            )
            .bind(survivor)
            .bind(absorbed_id)
            .bind(live.asset_id)
            .execute(&mut *tx)
            .await?;
            sqlx::query("DELETE FROM asset WHERE id = $1")
                .bind(absorbed_id)
                .execute(&mut *tx)
                .await?;
        }
        // Prune a stale dead-path row of this fingerprint still hanging off the
        // survivor (present when the survivor was itself an absorbed asset).
        sqlx::query(
            "DELETE FROM file WHERE content_fingerprint = $1 AND asset_id = $2 AND id <> $3",
        )
        .bind(digest)
        .bind(survivor)
        .bind(live.id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        let absorbed = involved.len() - 1;
        tracing::info!(
            "relink sweep: merged {absorbed} duplicate asset(s) into {survivor} (live file {})",
            live.path
        );
        Ok(absorbed)
    }
}
