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

// SPDX-License-Identifier: AGPL-3.0-only
//! What the Mood reads and writes for a whole set at once: the photos' facts
//! (scene and content measures, computed once and kept in the frozen
//! `semantic.mood` column) and their develops, saved in one statement.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use redlnx_common::{DevelopSettings, MoodFacts};
use uuid::Uuid;

use crate::XmpStamp;
use crate::error::{CatalogError, Result};
use crate::path_text::canonical_path_text;
use crate::store::Store;
use crate::train_sources::NativeDevelopEnvelope;

/// A set photo's catalog identity, ISO and Mood facts.
#[derive(Debug, Clone, PartialEq)]
pub struct MoodPhoto {
    pub asset_id: Uuid,
    pub iso: Option<i32>,
    /// The photo has virtual copies: its develop lives in their records.
    pub has_copies: bool,
    /// `None` until the facts are measured.
    pub facts: Option<MoodFacts>,
}

/// One develop of a set write: the photo, its levers, and the XMP as the
/// develop was read from it (kept so the old sidecar does not read as a change
/// made elsewhere while the new one is still being written).
#[derive(Debug, Clone)]
pub struct MoodDevelop {
    pub path: String,
    pub adjustments: DevelopSettings,
    pub xmp: Option<XmpStamp>,
}

#[derive(sqlx::FromRow)]
struct MoodRow {
    path: String,
    asset_id: Uuid,
    iso: Option<i32>,
    has_copies: bool,
    mood: Option<serde_json::Value>,
}

impl Store {
    /// Identity, ISO and facts of each path the catalog holds, keyed by the
    /// caller's spelling; a path outside the catalog is absent.
    pub async fn mood_photos_by_paths(
        &self,
        paths: &[String],
    ) -> Result<HashMap<String, MoodPhoto>> {
        let canonical: Vec<String> = paths.iter().map(|path| canonical_path_text(path)).collect();
        let requested: HashMap<&str, &String> =
            canonical.iter().map(String::as_str).zip(paths).collect();
        let rows: Vec<MoodRow> = sqlx::query_as(
            "SELECT DISTINCT ON (f.path) f.path, a.id AS asset_id, md.iso, \
               EXISTS (SELECT 1 FROM variant c WHERE c.asset_id = a.id AND c.kind <> 'master') \
                 AS has_copies, \
               m.mood \
             FROM file f JOIN asset a ON a.id = f.asset_id \
             LEFT JOIN metadata md ON md.asset_id = a.id \
             LEFT JOIN semantic m ON m.asset_id = a.id \
             WHERE f.path = ANY($1) \
             ORDER BY f.path, (f.id = a.primary_file_id) DESC",
        )
        .bind(&canonical)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .filter_map(|row| {
                let path = (*requested.get(row.path.as_str())?).clone();
                let facts = row
                    .mood
                    .and_then(|value| serde_json::from_value(value).ok());
                Some((
                    path,
                    MoodPhoto {
                        asset_id: row.asset_id,
                        iso: row.iso,
                        has_copies: row.has_copies,
                        facts,
                    },
                ))
            })
            .collect())
    }

    /// Keep a photo's measured facts. The cull evidence written beside them
    /// in the same row leaves this column alone.
    pub async fn save_mood_facts(&self, asset_id: Uuid, facts: &MoodFacts) -> Result<()> {
        sqlx::query(
            "INSERT INTO semantic (asset_id, mood) VALUES ($1, $2) \
             ON CONFLICT (asset_id) DO UPDATE SET mood = EXCLUDED.mood",
        )
        .bind(asset_id)
        .bind(serde_json::to_value(facts)?)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Save the RedLnx develop of every photo of a set write, with the same
    /// newer-save-wins rule as [`Store::save_native_develop`]. The rows go in
    /// [`SAVE_STREAMS`] statements side by side: one statement holds a single
    /// server process on parsing every envelope. Returns the rows written.
    pub async fn save_native_develops(
        &self,
        develops: &[MoodDevelop],
        saved_at: DateTime<Utc>,
    ) -> Result<u64> {
        if develops.is_empty() {
            return Ok(0);
        }
        let mut statements = tokio::task::JoinSet::new();
        for part in develops.chunks(develops.len().div_ceil(SAVE_STREAMS)) {
            let mut paths = Vec::with_capacity(part.len());
            let mut envelopes = Vec::with_capacity(part.len());
            for develop in part {
                let mut envelope = serde_json::to_value(NativeDevelopEnvelope::new(
                    develop.adjustments.clone(),
                    saved_at,
                ))?;
                if let (Some(stamp), Some(object)) = (develop.xmp, envelope.as_object_mut()) {
                    object.insert("xmp".to_string(), serde_json::to_value(stamp)?);
                }
                paths.push(canonical_path_text(&develop.path));
                envelopes.push(envelope);
            }
            let pool = self.pool.clone();
            statements.spawn(async move {
                // Two files of one photo (a RAW and its JPEG) name one master:
                // a statement may touch each row once.
                sqlx::query(
                    "INSERT INTO develop (variant_id, adjustments) \
                     SELECT DISTINCT ON (v.id) v.id, w.envelope \
                     FROM unnest($1::text[], $2::jsonb[]) AS w(path, envelope) \
                     JOIN file f ON f.path = w.path \
                     JOIN LATERAL (SELECT id FROM variant \
                          WHERE asset_id = f.asset_id AND kind = 'master' ORDER BY id LIMIT 1) v ON true \
                     ORDER BY v.id \
                     ON CONFLICT (variant_id) DO UPDATE SET adjustments = EXCLUDED.adjustments \
                     WHERE (EXCLUDED.adjustments->>'saved_at')::timestamptz >= \
                           COALESCE((develop.adjustments->>'saved_at')::timestamptz, '-infinity'::timestamptz)",
                )
                .bind(&paths)
                .bind(&envelopes)
                .execute(&pool)
                .await
            });
        }
        let mut rows = 0;
        while let Some(done) = statements.join_next().await {
            let result = done.map_err(|error| CatalogError::Invalid(error.to_string()))??;
            rows += result.rows_affected();
        }
        Ok(rows)
    }
}

/// Statements a set write runs side by side.
const SAVE_STREAMS: usize = 4;
