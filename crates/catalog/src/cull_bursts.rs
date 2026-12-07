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

//! Read-only catalog projection for building true culling bursts.
//!
//! This module stops at the storage boundary: it selects primary photo files,
//! capture times, packed rating/pick flags and an optional CLIP embedding. Version
//! collapse and temporal grouping remain engine policy.

use chrono::{DateTime, Utc};
use sqlx::{FromRow, Postgres, QueryBuilder};
use uuid::Uuid;

use crate::error::{CatalogError, Result};
use crate::store::{PHOTO_KINDS_SQL, Store};

/// Catalog subset on which the burst builder operates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CullScope {
    /// Assets whose primary file is directly inside this folder.
    Folder(String),
    /// An already-resolved event or other explicit asset selection.
    AssetIds(Vec<Uuid>),
}

/// One primary photo projected from the catalog for the engine burst builder.
#[derive(Debug, Clone, PartialEq)]
pub struct CullCandidate {
    pub asset_id: Uuid,
    pub capture_ts: Option<DateTime<Utc>>,
    pub path: String,
    pub kind: String,
    pub picked: bool,
    pub rejected: bool,
    pub embedding: Option<Vec<f32>>,
}

#[derive(Debug, FromRow)]
struct CandidateRow {
    asset_id: Uuid,
    capture_ts: Option<DateTime<Utc>>,
    path: String,
    kind: String,
    flags: i32,
    embedding: Option<String>,
}

impl Store {
    /// Load deterministic burst candidates for a folder or explicit event.
    ///
    /// `embedding_model` is optional. When supplied, an available vector is
    /// returned so the engine can reject a stem match whose cosine is not
    /// near-identical; missing embeddings never exclude an asset.
    pub async fn cull_candidates(
        &self,
        scope: &CullScope,
        embedding_model: Option<&str>,
    ) -> Result<Vec<CullCandidate>> {
        if matches!(scope, CullScope::AssetIds(ids) if ids.is_empty()) {
            return Ok(Vec::new());
        }

        let mut query: QueryBuilder<Postgres> = QueryBuilder::new(
            "SELECT a.id AS asset_id, a.capture_ts, f.path, f.kind, \
             COALESCE(rf.flags, 0) AS flags, ",
        );
        if embedding_model.is_some() {
            query.push("e.embedding::text AS embedding ");
        } else {
            query.push("NULL::text AS embedding ");
        }
        query.push(
            "FROM asset a \
             JOIN file f ON f.id = a.primary_file_id \
             LEFT JOIN ratings_flags rf ON rf.asset_id = a.id ",
        );
        if let Some(model) = embedding_model {
            query
                .push("LEFT JOIN embedding e ON e.asset_id = a.id AND e.model_id = ")
                .push_bind(model.to_string())
                .push(" ");
        }
        query.push("WHERE f.kind IN ").push(PHOTO_KINDS_SQL);

        match scope {
            CullScope::Folder(folder) => {
                let folder = normalize_windows_folder(folder);
                query
                    .push(
                        " AND lower(rtrim(regexp_replace(replace(f.path, E'\\\\', '/'), \
                         '/[^/]*$', ''), '/')) = ",
                    )
                    .push_bind(folder);
            }
            CullScope::AssetIds(ids) => {
                query.push(" AND a.id = ANY(").push_bind(ids).push(")");
            }
        }
        query.push(" ORDER BY a.capture_ts ASC NULLS LAST, f.path, a.id");

        query
            .build_query_as::<CandidateRow>()
            .fetch_all(&self.pool)
            .await?
            .into_iter()
            .map(candidate_from_row)
            .collect()
    }
}

fn normalize_windows_folder(folder: &str) -> String {
    folder
        .trim()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_lowercase()
}

fn candidate_from_row(row: CandidateRow) -> Result<CullCandidate> {
    use crate::import::flags::{PICK_BIT, REJECT_BIT};

    let embedding = row
        .embedding
        .as_deref()
        .map(crate::store::parse_vector)
        .transpose()
        .map_err(|error| CatalogError::CullData {
            asset_id: row.asset_id,
            reason: error.to_string(),
        })?;
    Ok(CullCandidate {
        asset_id: row.asset_id,
        capture_ts: row.capture_ts,
        path: row.path,
        kind: row.kind,
        picked: row.flags & PICK_BIT != 0,
        rejected: row.flags & REJECT_BIT != 0,
        embedding,
    })
}
