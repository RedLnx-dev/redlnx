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

//! Smart collections: `collection` rows of `kind = 'smart'` whose members are
//! a saved query IR (migration 0040), so rename, nesting, cover, presentation
//! and delete are the collection ones. Their photos are never stored: a facet
//! scoped to a smart id resolves to the saved query (`resolve_smart_scope`),
//! and its count and cover come from the relational part of that query.

use std::collections::HashSet;

use chrono::{DateTime, Utc};
use sqlx::FromRow;
use uuid::Uuid;

use crate::collection_file::{
    COLLECTION_SCHEMA_VERSION, CollectionFile, CollectionKind, CollectionStyle,
    write_collection_file,
};
use crate::error::{CatalogError, Result};
use crate::query::{QueryIr, SortDir, SortKey, SortSpec};
use crate::store::Store;

/// A saved query IR; `ir` stays raw jsonb here — the typed decode lives in
/// `query::QueryIr` so rows with future additive fields keep loading.
#[derive(Debug, Clone, FromRow, serde::Serialize)]
pub struct SmartCollection {
    pub id: Uuid,
    pub name: String,
    pub ir: serde_json::Value,
}

/// What the tree and the cards show for one smart collection: its photos are
/// the newest results of the relational part of the saved query.
#[derive(Debug, Default)]
pub(crate) struct SmartSummary {
    pub count: i64,
    pub preview_asset_ids: Vec<Uuid>,
    pub preview_paths: Vec<String>,
    pub latest_capture_ts: Option<DateTime<Utc>>,
    /// Set when the saved query does not decode: the row is shown with the
    /// error instead of being dropped.
    pub query_error: Option<String>,
}

const SMART_PREVIEW_COUNT: i64 = 4;

fn unreadable(id: Uuid, error: serde_json::Error) -> CatalogError {
    CatalogError::Invalid(format!("smart collection {id}: unreadable query: {error}"))
}

impl Store {
    pub async fn save_smart_collection(&self, name: &str, ir: &serde_json::Value) -> Result<Uuid> {
        let id = Uuid::now_v7();
        // Canonical first: the saved-query file precedes the index row.
        if let Some(dir) = self.collections_dir.clone() {
            let file = CollectionFile {
                schema_version: COLLECTION_SCHEMA_VERSION,
                id,
                name: name.to_string(),
                parent_id: None,
                origin: "native".to_string(),
                source_refs: Vec::new(),
                kind: CollectionKind::Smart,
                updated_ts: Utc::now(),
                members: Vec::new(),
                query: Some(ir.clone()),
                cover: None,
                sort_index: 0,
                style: CollectionStyle::default(),
            };
            write_collection_file(&dir, &file)?;
        }
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "INSERT INTO collection (id, name, origin, kind, query) \
             VALUES ($1, $2, 'native', 'smart', $3)",
        )
        .bind(id)
        .bind(name)
        .bind(ir)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO collection_closure (ancestor, descendant, depth) VALUES ($1, $1, 0)",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(id)
    }

    /// Replace the saved query of a smart collection, canonical first.
    pub async fn update_smart_collection_query(
        &self,
        id: Uuid,
        ir: &serde_json::Value,
    ) -> Result<()> {
        if self.get_smart_collection(id).await?.is_none() {
            return Err(CatalogError::Invalid(format!(
                "{id} is not a smart collection"
            )));
        }
        if let Some(dir) = self.collections_dir.clone()
            && let Some(mut file) = self.build_collection_file(id).await?
        {
            file.query = Some(ir.clone());
            write_collection_file(&dir, &file)?;
        }
        sqlx::query("UPDATE collection SET query = $2 WHERE id = $1 AND kind = 'smart'")
            .bind(id)
            .bind(ir)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn get_smart_collection(&self, id: Uuid) -> Result<Option<SmartCollection>> {
        let row = sqlx::query_as::<_, SmartCollection>(
            "SELECT id, name, query AS ir FROM collection WHERE id = $1 AND kind = 'smart'",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row)
    }

    /// A manual collection is the only kind that holds members or children.
    pub(crate) async fn ensure_manual_collection(&self, id: Uuid) -> Result<()> {
        if self.get_smart_collection(id).await?.is_some() {
            return Err(CatalogError::Invalid(
                "a smart collection holds no photos or collections of its own".to_string(),
            ));
        }
        Ok(())
    }

    /// The query a scope to a smart collection stands for: a `collection_id`
    /// or `collection_exact` naming a smart row is replaced by its saved
    /// query, the caller's other facets overlaid and the two residual texts
    /// joined. A scope to a manual collection is returned unchanged, so every
    /// executor accepts a smart id wherever it accepts a collection id. A
    /// saved query scoping to a smart collection already expanded resolves
    /// to nothing: the smart row has no members. A `workspace_id` facet is
    /// resolved last, into the folders and collections the workspace names,
    /// and a maker, camera or lens into its stored spellings. The words of the
    /// text are looked up in the IPTC index.
    pub async fn resolve_smart_scope(&self, ir: &QueryIr) -> Result<QueryIr> {
        let mut resolved = self.resolve_relational_scope(ir).await?;
        resolved.facets.iptc_matches = self
            .iptc_matches_in_scope(&resolved.facets, &resolved.residual_text)
            .await?;
        Ok(resolved)
    }

    /// [`Store::resolve_smart_scope`] for a count or a cover, which leaves the
    /// residual text out.
    async fn resolve_relational_scope(&self, ir: &QueryIr) -> Result<QueryIr> {
        let mut resolved = self.expand_smart_scope(ir).await?;
        self.resolve_workspace_scope(&mut resolved).await?;
        self.resolve_camera_spellings(&mut resolved.facets).await?;
        resolved.facets.filename_iptc = resolved.name_word.clone();
        Ok(resolved)
    }

    pub(crate) async fn expand_smart_scope(&self, ir: &QueryIr) -> Result<QueryIr> {
        let mut resolved = ir.clone();
        let mut expanded = HashSet::new();
        loop {
            let mut saved = None;
            for id in [
                resolved.facets.collection_exact,
                resolved.facets.collection_id,
            ]
            .into_iter()
            .flatten()
            {
                if !expanded.contains(&id)
                    && let Some(row) = self.get_smart_collection(id).await?
                {
                    saved = Some(row);
                    break;
                }
            }
            let Some(row) = saved else {
                resolved.facets.filename_iptc = resolved.name_word.clone();
                return Ok(resolved);
            };
            expanded.insert(row.id);
            let query: QueryIr =
                serde_json::from_value(row.ir).map_err(|error| unreadable(row.id, error))?;
            let mut caller = resolved.facets.clone();
            caller.collection_id = None;
            caller.collection_exact = None;
            let residual_text = [query.residual_text.trim(), resolved.residual_text.trim()]
                .into_iter()
                .filter(|text| !text.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            let caller_set_filename = caller.filename.is_some();
            let name_word = if caller_set_filename {
                resolved.name_word.clone()
            } else {
                resolved.name_word.clone().or(query.name_word)
            };
            let mut next = QueryIr {
                facets: query.facets,
                residual_text,
                keyword_boost: resolved.keyword_boost.clone().or(query.keyword_boost),
                ..resolved
            };
            next.merge_explicit(&caller);
            next.name_word = name_word;
            resolved = next;
        }
    }

    /// A smart collection's saved query, resolved, or why it cannot be read.
    async fn smart_query(&self, id: Uuid) -> Result<std::result::Result<QueryIr, String>> {
        let scope = QueryIr {
            facets: crate::store::FacetFilter {
                collection_exact: Some(id),
                ..Default::default()
            },
            ..Default::default()
        };
        match self.resolve_relational_scope(&scope).await {
            Ok(resolved) => Ok(Ok(resolved)),
            Err(CatalogError::Invalid(message)) => Ok(Err(message)),
            Err(error) => Err(error),
        }
    }

    /// The count alone, for the collection tree: no preview photos to sort.
    pub(crate) async fn smart_count(&self, id: Uuid) -> Result<(i64, Option<String>)> {
        Ok(match self.smart_query(id).await? {
            Ok(resolved) => (self.relational_count(&resolved.facets).await?, None),
            Err(message) => (0, Some(message)),
        })
    }

    /// Count and newest photos of a smart collection's saved query.
    pub(crate) async fn smart_summary(&self, id: Uuid) -> Result<SmartSummary> {
        let resolved = match self.smart_query(id).await? {
            Ok(resolved) => resolved,
            Err(message) => {
                return Ok(SmartSummary {
                    query_error: Some(message),
                    ..Default::default()
                });
            }
        };
        let newest = SortSpec {
            key: SortKey::Date,
            dir: SortDir::Desc,
            seed: 0,
        };
        let ids = self
            .relational_query_page(&resolved.facets, SMART_PREVIEW_COUNT, 0, Some(&newest))
            .await?;
        let rows: Vec<(Uuid, String, Option<DateTime<Utc>>)> = sqlx::query_as(
            "SELECT a.id, f.path, a.capture_ts FROM asset a \
             JOIN file f ON f.id = a.primary_file_id WHERE a.id = ANY($1)",
        )
        .bind(&ids)
        .fetch_all(&self.pool)
        .await?;
        let mut summary = SmartSummary {
            count: self.relational_count(&resolved.facets).await?,
            ..Default::default()
        };
        for id in &ids {
            if let Some((asset_id, path, capture_ts)) = rows.iter().find(|row| row.0 == *id) {
                summary.preview_asset_ids.push(*asset_id);
                summary.preview_paths.push(path.clone());
                summary.latest_capture_ts = summary.latest_capture_ts.max(*capture_ts);
            }
        }
        Ok(summary)
    }
}
