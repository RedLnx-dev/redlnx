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
//! Cull choice log: per saved burst photo, the engine's proposal beside what
//! the photographer kept (migration 0032). Data only — nothing trains on it
//! here; within-burst preference pairs are derived from these rows. Each row
//! is also kept in the photo's `.redlnx`, so the choice travels with the
//! folder.

use std::path::Path;

use chrono::{DateTime, Utc};
use sqlx::{Postgres, QueryBuilder};
use uuid::Uuid;

use crate::collateral_path::photo_sidecar_path;
use crate::error::{CatalogError, Result};
use crate::sidecar_file::{read_sidecar, write_sidecar};
use crate::store::Store;

/// Rows per INSERT, far below Postgres' bind-parameter ceiling.
const INSERT_CHUNK: usize = 1000;

/// One burst photo as saved from the Cull page.
#[derive(Debug, Clone, PartialEq)]
pub struct CullChoice {
    pub burst: String,
    pub path: String,
    pub suggested_rating: i16,
    pub final_rating: i16,
    /// XMP pick flag the photographer set (1 pick, -1 reject); `None` = untouched.
    pub final_pick: Option<i16>,
    pub engine_pick: bool,
    pub quality_score: f32,
    pub evidence_schema: i32,
}

/// One Cull save of a photo, as its `.redlnx` keeps it: the row without the
/// path, which is the sidecar's own photo.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CullRecord {
    pub session_id: Uuid,
    pub recorded_at: DateTime<Utc>,
    pub burst: String,
    pub suggested_rating: i16,
    pub final_rating: i16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_pick: Option<i16>,
    pub engine_pick: bool,
    pub quality_score: f32,
    pub evidence_schema: i32,
}

impl CullRecord {
    fn of(choice: &CullChoice, session_id: Uuid, recorded_at: DateTime<Utc>) -> Self {
        Self {
            session_id,
            recorded_at,
            burst: choice.burst.clone(),
            suggested_rating: choice.suggested_rating,
            final_rating: choice.final_rating,
            final_pick: choice.final_pick,
            engine_pick: choice.engine_pick,
            quality_score: choice.quality_score,
            evidence_schema: choice.evidence_schema,
        }
    }
}

impl Store {
    /// Record one save of the Cull page under a fresh session id; the asset
    /// is resolved from the path when the catalog knows the file. Then each
    /// photo's sidecar gains the record; a sidecar that cannot be written
    /// leaves the logged rows standing.
    pub async fn record_cull_choices(&self, choices: &[CullChoice]) -> Result<Uuid> {
        let session = Uuid::now_v7();
        let recorded_at = Utc::now();
        let mut transaction = self.pool.begin().await?;
        for chunk in choices.chunks(INSERT_CHUNK) {
            let mut query: QueryBuilder<Postgres> = QueryBuilder::new(
                "INSERT INTO cull_choice (session_id, recorded_at, burst, path, asset_id, \
                 suggested_rating, final_rating, final_pick, engine_pick, quality_score, \
                 evidence_schema) \
                 SELECT v.session_id, v.recorded_at, v.burst, v.path, \
                        (SELECT f.asset_id FROM file f WHERE f.path = v.path LIMIT 1), \
                        v.suggested_rating, v.final_rating, v.final_pick, v.engine_pick, \
                        v.quality_score, v.evidence_schema FROM (",
            );
            query.push_values(chunk, |mut row, choice| {
                row.push_bind(session)
                    .push_bind(recorded_at)
                    .push_bind(&choice.burst)
                    .push_bind(&choice.path)
                    .push_bind(choice.suggested_rating)
                    .push_bind(choice.final_rating)
                    .push_bind(choice.final_pick)
                    .push_bind(choice.engine_pick)
                    .push_bind(choice.quality_score)
                    .push_bind(choice.evidence_schema);
            });
            query.push(
                ") AS v(session_id, recorded_at, burst, path, suggested_rating, final_rating, \
                 final_pick, engine_pick, quality_score, evidence_schema)",
            );
            query.build().execute(&mut *transaction).await?;
        }
        transaction.commit().await?;
        let placement = self.collateral.clone();
        let records: Vec<(String, CullRecord)> = choices
            .iter()
            .map(|choice| {
                (
                    choice.path.clone(),
                    CullRecord::of(choice, session, recorded_at),
                )
            })
            .collect();
        tokio::task::spawn_blocking(move || {
            for (path, record) in records {
                let written = photo_sidecar_path(Path::new(&path), &placement)
                    .and_then(|sidecar| append_cull_records(&sidecar, &[record]));
                if let Err(error) = written {
                    tracing::warn!(%path, %error, "cull choice not kept in the sidecar");
                }
            }
        })
        .await
        .map_err(|error| CatalogError::Invalid(format!("cull sidecar task failed: {error}")))?;
        Ok(session)
    }

    /// Log the Cull saves another catalog made of the photo at `path`, as its
    /// sidecar brought them; a session already logged for the path is not
    /// logged twice. Returns how many rows were new.
    pub async fn adopt_cull_records(&self, path: &str, records: &[CullRecord]) -> Result<u64> {
        let mut adopted = 0;
        for record in records {
            adopted += sqlx::query(
                "INSERT INTO cull_choice (session_id, recorded_at, burst, path, asset_id, \
                 suggested_rating, final_rating, final_pick, engine_pick, quality_score, \
                 evidence_schema) \
                 SELECT $1, $2, $3, $4, (SELECT f.asset_id FROM file f WHERE f.path = $4 LIMIT 1), \
                        $5, $6, $7, $8, $9, $10 \
                 WHERE NOT EXISTS \
                   (SELECT 1 FROM cull_choice WHERE session_id = $1 AND path = $4)",
            )
            .bind(record.session_id)
            .bind(record.recorded_at)
            .bind(&record.burst)
            .bind(path)
            .bind(record.suggested_rating)
            .bind(record.final_rating)
            .bind(record.final_pick)
            .bind(record.engine_pick)
            .bind(record.quality_score)
            .bind(record.evidence_schema)
            .execute(&self.pool)
            .await?
            .rows_affected();
        }
        Ok(adopted)
    }
}

/// The Cull saves a photo's sidecar holds.
pub fn read_cull_records(sidecar: &Path) -> Result<Vec<CullRecord>> {
    Ok(read_sidecar(sidecar)?.cull)
}

/// Add Cull saves to a sidecar, each session once.
pub fn append_cull_records(sidecar: &Path, records: &[CullRecord]) -> Result<usize> {
    let mut document = read_sidecar(sidecar)?;
    let before = document.cull.len();
    for record in records {
        if !document
            .cull
            .iter()
            .any(|kept| kept.session_id == record.session_id)
        {
            document.cull.push(record.clone());
        }
    }
    let added = document.cull.len() - before;
    if added > 0 {
        write_sidecar(sidecar, &document)?;
    }
    Ok(added)
}
