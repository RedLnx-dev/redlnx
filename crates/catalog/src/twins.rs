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

//! The same photo held twice by the catalog: once at a path that is gone, once
//! at a live path. A folder renamed outside the app and registered again, or a
//! copy deleted while its original stays catalogued.
//!
//! The missing-photos review shows them and the merge folds them
//! ([`crate::dedup`]); nothing here decides or touches a file. Candidates come
//! from SQL only — liveness is the caller's, on a thread that may block, behind
//! a volume probe ([`crate::availability::VolumeProbe`]).

use std::collections::HashMap;
use std::path::Path;

use chrono::{DateTime, Utc};
use sqlx::FromRow;
use uuid::Uuid;

use crate::availability::{VolumeProbe, same_capture, same_file_name};
use crate::error::Result;
use crate::store::Store;

/// One possible live twin of a missing photo, before liveness is checked.
#[derive(Debug, Clone, FromRow)]
pub struct TwinCandidate {
    pub asset_id: Uuid,
    pub path: String,
    pub bytes: Option<i64>,
    pub capture_ts: Option<DateTime<Utc>>,
    pub twin_asset_id: Uuid,
    pub twin_path: String,
    pub twin_bytes: Option<i64>,
    pub twin_capture_ts: Option<DateTime<Utc>>,
    /// Same content fingerprint: proof, nothing else to weigh.
    pub by_fingerprint: bool,
}

/// What the missing photo holds that its twin does not: what a merge would
/// carry over, and what removing it would lose.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, FromRow, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Carries {
    pub rating: bool,
    pub collections: bool,
    pub keywords: bool,
    pub develop: bool,
    #[sqlx(rename = "lightroom")]
    #[serde(rename = "lightroom")]
    pub lrcat: bool,
    /// Virtual copies or a corrected capture time: never merged
    /// automatically, the photographer resolves them by hand.
    pub manual: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Twin {
    pub asset_id: Uuid,
    pub twin_asset_id: Uuid,
    pub twin_path: String,
    pub carries: Carries,
}

#[derive(FromRow)]
struct CarriesRow {
    asset_id: Uuid,
    #[sqlx(flatten)]
    carries: Carries,
}

impl Store {
    /// Live-twin candidates for `asset_ids`: same fingerprint, or same file
    /// name and capture instant on another photo. `tolerant` also weighs a
    /// whole time-zone shift between the two instants (the lrcat zoned time
    /// against a file's wall clock); it walks a day of the capture index per
    /// photo, so it belongs to an explicit search, not to opening a list.
    pub async fn twin_candidates(
        &self,
        asset_ids: &[Uuid],
        tolerant: bool,
    ) -> Result<Vec<TwinCandidate>> {
        let window = if tolerant { "14 hours" } else { "0 hours" };
        let rows = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "WITH m AS ( \
               SELECT a.id, f.path, f.bytes, f.content_fingerprint AS fp, \
                      lower(substring(f.path from '[^/]+$')) AS name, \
                      COALESCE(c.original_capture_ts, a.capture_ts) AS capture_ts \
               FROM asset a JOIN file f ON f.id = a.primary_file_id \
               LEFT JOIN capture_time_correction c ON c.asset_id = a.id \
               WHERE a.id = ANY($1)) \
             SELECT m.id AS asset_id, m.path, m.bytes, m.capture_ts, \
                    oa.id AS twin_asset_id, o.path AS twin_path, o.bytes AS twin_bytes, \
                    COALESCE(oc.original_capture_ts, oa.capture_ts) AS twin_capture_ts, \
                    (m.fp IS NOT NULL AND o.content_fingerprint = m.fp) AS by_fingerprint \
             FROM m \
             JOIN file o ON o.content_fingerprint = m.fp \
             JOIN asset oa ON oa.primary_file_id = o.id AND oa.id <> m.id \
             LEFT JOIN capture_time_correction oc ON oc.asset_id = oa.id \
             WHERE m.fp IS NOT NULL \
             UNION ALL \
             SELECT m.id, m.path, m.bytes, m.capture_ts, \
                    oa.id, o.path, o.bytes, COALESCE(oc.original_capture_ts, oa.capture_ts), \
                    false \
             FROM m \
             JOIN asset oa ON oa.id <> m.id \
                  AND oa.capture_ts BETWEEN m.capture_ts - interval '{window}' \
                                        AND m.capture_ts + interval '{window}' \
             JOIN file o ON o.id = oa.primary_file_id \
                  AND lower(substring(o.path from '[^/]+$')) = m.name \
             LEFT JOIN capture_time_correction oc ON oc.asset_id = oa.id \
             WHERE m.capture_ts IS NOT NULL",
        )))
        .bind(asset_ids)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    /// The rating/pick/label index of each asset that has one.
    pub async fn ratings_flags_of(&self, asset_ids: &[Uuid]) -> Result<HashMap<Uuid, i32>> {
        let rows: Vec<(Uuid, i32)> =
            sqlx::query_as("SELECT asset_id, flags FROM ratings_flags WHERE asset_id = ANY($1)")
                .bind(asset_ids)
                .fetch_all(&self.pool)
                .await?;
        Ok(rows.into_iter().collect())
    }

    /// What each missing photo holds that its twin lacks.
    pub async fn twin_carries(&self, pairs: &[(Uuid, Uuid)]) -> Result<HashMap<Uuid, Carries>> {
        let (missing, twins): (Vec<Uuid>, Vec<Uuid>) = pairs.iter().copied().unzip();
        let rows: Vec<CarriesRow> = sqlx::query_as(
            "SELECT p.asset_id, \
               (EXISTS (SELECT 1 FROM ratings_flags r WHERE r.asset_id = p.asset_id AND r.flags <> 0) \
                AND NOT EXISTS (SELECT 1 FROM ratings_flags r WHERE r.asset_id = p.twin_id AND r.flags <> 0)) AS rating, \
               EXISTS (SELECT 1 FROM collection_member c WHERE c.asset_id = p.asset_id \
                       AND NOT EXISTS (SELECT 1 FROM collection_member t \
                                       WHERE t.asset_id = p.twin_id AND t.collection_id = c.collection_id)) AS collections, \
               EXISTS (SELECT 1 FROM asset_keyword k WHERE k.asset_id = p.asset_id \
                       AND NOT EXISTS (SELECT 1 FROM asset_keyword t \
                                       WHERE t.asset_id = p.twin_id AND t.keyword_id = k.keyword_id)) AS keywords, \
               (EXISTS (SELECT 1 FROM develop_history_step d WHERE d.asset_id = p.asset_id) \
                AND NOT EXISTS (SELECT 1 FROM develop_history_step d WHERE d.asset_id = p.twin_id)) AS develop, \
               (EXISTS (SELECT 1 FROM catalog_asset_source s WHERE s.asset_id = p.asset_id) \
                AND NOT EXISTS (SELECT 1 FROM catalog_asset_source s WHERE s.asset_id = p.twin_id)) AS lightroom, \
               (EXISTS (SELECT 1 FROM variant v WHERE v.asset_id = p.asset_id AND v.kind <> 'master') \
                OR EXISTS (SELECT 1 FROM capture_time_correction c WHERE c.asset_id = p.asset_id)) AS manual \
             FROM unnest($1::uuid[], $2::uuid[]) AS p(asset_id, twin_id)",
        )
        .bind(&missing)
        .bind(&twins)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|row| (row.asset_id, row.carries))
            .collect())
    }
}

/// The one live twin of each missing photo among `candidates`, or none.
///
/// Blocking: every path goes through `volumes`, so a photo on an unplugged or
/// silent volume is never stat'ed. A missing photo whose own path answers is
/// not missing any more; a twin must be live. Without a shared fingerprint
/// the two must agree on name, capture instant and, when both are known, size.
/// Two live twins are two copies — the duplicates review's case, not this one:
/// the photo is left out rather than guessed.
pub fn resolve_twins(
    candidates: Vec<TwinCandidate>,
    volumes: &mut VolumeProbe,
) -> Vec<(Uuid, Uuid, String)> {
    let mut by_missing: HashMap<Uuid, Vec<TwinCandidate>> = HashMap::new();
    for candidate in candidates {
        by_missing
            .entry(candidate.asset_id)
            .or_default()
            .push(candidate);
    }
    let mut twins = Vec::new();
    for (asset_id, candidates) in by_missing {
        if !volumes.is_missing(Path::new(&candidates[0].path)) {
            continue;
        }
        let mut live: HashMap<Uuid, &TwinCandidate> = HashMap::new();
        for candidate in &candidates {
            if agrees(candidate) && volumes.is_live(Path::new(&candidate.twin_path)) {
                live.entry(candidate.twin_asset_id).or_insert(candidate);
            }
        }
        if live.len() == 1
            && let Some(twin) = live.into_values().next()
        {
            twins.push((asset_id, twin.twin_asset_id, twin.twin_path.clone()));
        }
    }
    twins
}

fn agrees(candidate: &TwinCandidate) -> bool {
    if candidate.by_fingerprint {
        return true;
    }
    let (Some(name), Some(twin_name)) = (
        Path::new(&candidate.path).file_name(),
        Path::new(&candidate.twin_path).file_name(),
    ) else {
        return false;
    };
    same_file_name(&name.to_string_lossy(), &twin_name.to_string_lossy())
        && candidate
            .capture_ts
            .zip(candidate.twin_capture_ts)
            .is_some_and(|(left, right)| same_capture(left, right))
        && candidate
            .bytes
            .zip(candidate.twin_bytes)
            .is_none_or(|(left, right)| left == right)
}
