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

//! Collection-as-file: the canonical on-disk form of a collection; PG is a
//! rebuildable index. One JSON
//! file per collection, written atomically and durably through
//! `redlnx_common::canonical_io`; members are referenced by
//! `content_fingerprint` + path hint so they survive move/rename. Smart
//! collections carry a saved `query` IR in place of `members`.
//!
//! The on-disk schema is frozen: fields are only added, never renamed, so old
//! files keep loading.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::collection_tombstone::insert_tombstone;
use crate::error::{CatalogError, Result};
use crate::store::Store;

/// Extension of a single collection file (`<id>.redlnxcollection`). The file is
/// named by the stable collection id, never the (mutable) name: a rename
/// rewrites the same file instead of orphaning the old one.
pub const COLLECTION_FILE_EXT: &str = "redlnxcollection";

/// On-disk schema version. Bump only for a breaking layout change; new
/// optional fields need no bump (serde `default`). A file of a higher version
/// is neither read nor replaced by this build ([`refuse_newer`]).
pub const COLLECTION_SCHEMA_VERSION: u32 = 1;

/// Manual vs smart: a manual collection carries an explicit `members` list, a
/// smart one carries a saved `query` IR and resolves its members at read time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CollectionKind {
    Manual,
    Smart,
}

/// One membership row: fingerprint first (survives rename/move), path hint as
/// fallback. `fingerprint` is the tagged `file.content_fingerprint`
/// (`blake3:<hex64>`, so the algorithm can change); absent before the file is
/// fingerprinted, leaving `path_hint` as the only key. Bare lowercase hex is
/// accepted on read.
///
/// The two timestamps are the member's clock, so a deletion survives a merge:
/// `deleted_ts` marks a photo deleted from disk, `added_ts` dates the
/// membership so a later restore outranks it. Both absent = live (written
/// before the clock existed).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CollectionMember {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
    pub path_hint: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added_ts: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deleted_ts: Option<DateTime<Utc>>,
}

impl CollectionMember {
    /// Tombstoned when the delete mark is the member's latest word. A restore
    /// stamps `added_ts` past it and the member is live again.
    pub fn is_tombstoned(&self) -> bool {
        match (self.added_ts, self.deleted_ts) {
            (_, None) => false,
            (None, Some(_)) => true,
            (Some(added), Some(deleted)) => added <= deleted,
        }
    }

    /// The member's clock: the latest of the two stamps, `None` for a member
    /// written before the clock existed. `None` orders below every `Some`, so
    /// a timestamped side wins a merge against a legacy one.
    fn clock(&self) -> Option<DateTime<Utc>> {
        self.added_ts.max(self.deleted_ts)
    }

    /// Merge identity: fingerprint when there is one (survives rename/move),
    /// the path otherwise — the same precedence [`Store::resolve_member`] uses
    /// to resolve a member back to an asset.
    fn identity(&self) -> &str {
        self.fingerprint.as_deref().unwrap_or(&self.path_hint)
    }
}

/// Per-member last-write-wins between two copies of the same collection file
/// (PG is never a party). A tie goes to the tombstone, so a deleted photo is
/// never resurrected.
fn merge_members(
    local: &[CollectionMember],
    incoming: &[CollectionMember],
) -> Vec<CollectionMember> {
    let mut merged: Vec<CollectionMember> = local.to_vec();
    for candidate in incoming {
        match merged
            .iter_mut()
            .find(|member| member.identity() == candidate.identity())
        {
            Some(current) => {
                let takes_over = match candidate.clock().cmp(&current.clock()) {
                    std::cmp::Ordering::Greater => true,
                    std::cmp::Ordering::Less => false,
                    std::cmp::Ordering::Equal => candidate.is_tombstoned(),
                };
                if takes_over {
                    *current = candidate.clone();
                }
            }
            None => merged.push(candidate.clone()),
        }
    }
    merged.sort_by(|left, right| left.path_hint.cmp(&right.path_hint));
    merged
}

/// Reconcile two copies of one collection file (e.g. NAS and laptop). The
/// header follows the newer document, members merge one by one, and
/// `merge(a, b) == merge(b, a)`.
pub fn merge_collection_files(local: &CollectionFile, incoming: &CollectionFile) -> CollectionFile {
    let newer = if incoming.updated_ts > local.updated_ts {
        incoming
    } else {
        local
    };
    CollectionFile {
        members: merge_members(&local.members, &incoming.members),
        updated_ts: local.updated_ts.max(incoming.updated_ts),
        ..newer.clone()
    }
}

/// Additive attribution of one collection to an external catalog. The
/// external id is scoped by `source_id`; old collection files deserialize with
/// an empty list.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CollectionSourceRef {
    pub source_id: Uuid,
    pub external_id: i64,
}

/// How one collection presents itself in the sidebar. Flattened into the
/// document's top level; a file carrying none of the keys loads as `Default`.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CollectionStyle {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    /// Slug of the fixed UI palette, never a CSS colour value; an unknown slug
    /// means "no colour".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Slug of the shipped icon set. The artwork behind a slug is replaceable;
    /// the slug is the stable identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

/// The collection-file document.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CollectionFile {
    pub schema_version: u32,
    pub id: Uuid,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<Uuid>,
    /// `native` | `lrcat` — provenance (matches the PG `collection.origin`).
    pub origin: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_refs: Vec<CollectionSourceRef>,
    pub kind: CollectionKind,
    /// Last write-through time. Not mirrored to PG (no column); the header of
    /// the newer copy wins a merge.
    pub updated_ts: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<CollectionMember>,
    /// Saved query IR for `kind = smart`; `None` otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<serde_json::Value>,
    /// User-chosen cover, fingerprint first like `members`;
    /// `None` = automatic cover (newest photo of the subtree).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<CollectionMember>,
    /// Manual position among siblings; ties fall back to the
    /// name order, so 0 everywhere means "ordered by name".
    #[serde(default)]
    pub sort_index: i32,
    #[serde(flatten)]
    pub style: CollectionStyle,
}

/// Outcome of a directory → PG rebuild.
#[derive(Debug, Default, Clone, Copy, serde::Serialize)]
pub struct RebuildReport {
    pub collections: usize,
    pub smart_collections: usize,
    pub members: usize,
    pub unmatched_members: usize,
    /// Members ingested as tombstones — deleted from disk, kept on record.
    pub tombstoned_members: usize,
    pub skipped_files: usize,
    /// PG rows (manual + smart) with no canonical file, removed by the
    /// rebuild. Deletes remove the file first, so an orphan row is an
    /// unfinished delete.
    pub pruned_collections: usize,
    /// Workspaces rebuilt from their files in the same directory.
    pub workspaces: usize,
}

/// Every index column of one collection row that the canonical file mirrors,
/// read in one query so a write-through never mixes stale presentation in.
#[derive(sqlx::FromRow)]
struct CollectionHeader {
    parent_id: Option<Uuid>,
    name: String,
    origin: String,
    cover_asset_id: Option<Uuid>,
    sort_index: i32,
    pinned: bool,
    color: Option<String>,
    icon: Option<String>,
    kind: String,
    query: Option<serde_json::Value>,
}

pub(crate) fn collection_path(dir: &Path, id: Uuid) -> PathBuf {
    dir.join(format!("{id}.{COLLECTION_FILE_EXT}"))
}

/// Atomically and durably persist one collection file (tmp + fsync + rename +
/// dir sync).
pub fn write_collection_file(dir: &Path, file: &CollectionFile) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let path = collection_path(dir, file.id);
    keep_newer(&path, COLLECTION_SCHEMA_VERSION)?;
    let json = serde_json::to_string_pretty(file)?;
    redlnx_common::canonical_io::atomic_write_canonical(&path, json.as_bytes())?;
    Ok(())
}

/// A document a newer RedLnx wrote is refused: read here it would lose the
/// fields this build does not know at its next write.
pub(crate) fn refuse_newer(path: &Path, schema_version: u32, known: u32) -> Result<()> {
    if schema_version > known {
        return Err(CatalogError::Invalid(format!(
            "{} was written by a newer RedLnx (format {schema_version}; this version reads up to {known})",
            path.display()
        )));
    }
    Ok(())
}

/// Before `path` is replaced: a document a newer RedLnx wrote stays as it is
/// ([`refuse_newer`]). One that does not parse is replaced, as it always was.
pub(crate) fn keep_newer(path: &Path, known: u32) -> Result<()> {
    #[derive(serde::Deserialize)]
    struct Versioned {
        schema_version: u32,
    }
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    match serde_json::from_slice::<Versioned>(&bytes) {
        Ok(versioned) => refuse_newer(path, versioned.schema_version, known),
        Err(_) => Ok(()),
    }
}

/// Remove one collection file; a missing file is not an error (idempotent).
pub fn delete_collection_file(dir: &Path, id: Uuid) -> Result<()> {
    match std::fs::remove_file(collection_path(dir, id)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

/// Read one collection file.
pub fn read_collection_file(path: &Path) -> Result<CollectionFile> {
    let text = std::fs::read_to_string(path)?;
    let file: CollectionFile = serde_json::from_str(&text)?;
    refuse_newer(path, file.schema_version, COLLECTION_SCHEMA_VERSION)?;
    Ok(file)
}

/// Scan `dir` for `*.redlnxcollection` files, parsing each fail-soft. Returns
/// `(parsed, skipped)`; a malformed file is logged and counted, never fatal.
pub fn scan_collection_dir(dir: &Path) -> (Vec<CollectionFile>, usize) {
    let mut out = Vec::new();
    let mut skipped = 0usize;
    let read = match std::fs::read_dir(dir) {
        Ok(read) => read,
        Err(error) => {
            tracing::debug!("collections: skip dir {} ({error})", dir.display());
            return (out, skipped);
        }
    };
    for entry in read.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some(COLLECTION_FILE_EXT) {
            continue;
        }
        match read_collection_file(&path) {
            Ok(file) => out.push(file),
            Err(error) => {
                skipped += 1;
                tracing::warn!("collections: skip malformed {} ({error})", path.display());
            }
        }
    }
    (out, skipped)
}

/// The asset's representative file: the primary when set, the lowest-kind one
/// otherwise. Every query that writes a member row uses it, or a member keyed
/// off another file would not match its own tombstone.
pub(crate) const PRIMARY_FILE_JOIN: &str = "JOIN file f ON f.id = COALESCE( \
     a.primary_file_id, \
     (SELECT id FROM file WHERE asset_id = a.id ORDER BY kind LIMIT 1))";

/// Map one `(content_fingerprint, path)` row to the on-file member form:
/// tagged fingerprint value (`blake3:<hex>`) + path hint.
pub(crate) fn member_from_row(
    (fingerprint, path_hint): (Option<Vec<u8>>, String),
) -> CollectionMember {
    CollectionMember {
        fingerprint: fingerprint
            .as_deref()
            .map(redlnx_common::fingerprint::tag_fingerprint),
        path_hint,
        added_ts: None,
        deleted_ts: None,
    }
}

impl Store {
    /// On-file member rows for an explicit asset list; file-first mutations
    /// compute the post-mutation state from this before PG changes.
    /// Same primary-file resolution and path ordering as
    /// [`Store::build_collection_file`].
    pub(crate) async fn members_for_assets(
        &self,
        asset_ids: &[Uuid],
    ) -> Result<Vec<CollectionMember>> {
        Ok(self
            .identified_members_for_assets(asset_ids)
            .await?
            .into_iter()
            .map(|(_, member)| member)
            .collect())
    }

    /// The same rows, each still paired with its asset id — what a caller
    /// needs to stamp a member with the clock of its membership row.
    pub(crate) async fn identified_members_for_assets(
        &self,
        asset_ids: &[Uuid],
    ) -> Result<Vec<(Uuid, CollectionMember)>> {
        if asset_ids.is_empty() {
            return Ok(Vec::new());
        }
        let rows: Vec<(Uuid, Option<Vec<u8>>, String)> =
            sqlx::query_as(sqlx::AssertSqlSafe(format!(
                "SELECT a.id, f.content_fingerprint, f.path \
             FROM asset a {PRIMARY_FILE_JOIN} \
             WHERE a.id = ANY($1) \
             ORDER BY f.path"
            )))
            .bind(asset_ids)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows
            .into_iter()
            .map(|(asset_id, fingerprint, path)| (asset_id, member_from_row((fingerprint, path))))
            .collect())
    }

    /// On-file cover reference for a PG `cover_asset_id` (same member form as
    /// the membership rows; `None` when unset or the asset has no file).
    pub(crate) async fn cover_member_for(
        &self,
        cover_asset_id: Option<Uuid>,
    ) -> Result<Option<CollectionMember>> {
        match cover_asset_id {
            Some(asset_id) => Ok(self
                .members_for_assets(&[asset_id])
                .await?
                .into_iter()
                .next()),
            None => Ok(None),
        }
    }

    /// Assemble the canonical file for one collection id, manual or smart.
    /// `None` when no collection has that id.
    pub(crate) async fn build_collection_file(&self, id: Uuid) -> Result<Option<CollectionFile>> {
        let header: Option<CollectionHeader> = sqlx::query_as(
            "SELECT parent_id, name, origin, cover_asset_id, sort_index, pinned, color, icon, \
                    kind, query \
             FROM collection WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        if let Some(header) = header {
            let CollectionHeader {
                parent_id,
                name,
                origin,
                cover_asset_id,
                sort_index,
                pinned,
                color,
                icon,
                kind,
                query,
            } = header;
            let kind = if kind == "smart" {
                CollectionKind::Smart
            } else {
                CollectionKind::Manual
            };
            let source_refs = sqlx::query_as::<_, (Uuid, i64)>(
                "SELECT source_id, external_collection_id \
                 FROM catalog_collection_source WHERE collection_id = $1 \
                 ORDER BY source_id, external_collection_id",
            )
            .bind(id)
            .fetch_all(&self.pool)
            .await?
            .into_iter()
            .map(|(source_id, external_id)| CollectionSourceRef {
                source_id,
                external_id,
            })
            .collect();
            let rows: Vec<(Option<Vec<u8>>, String, DateTime<Utc>)> =
                sqlx::query_as(sqlx::AssertSqlSafe(format!(
                    "SELECT f.content_fingerprint, f.path, cm.added_ts \
                 FROM collection_member cm \
                 JOIN asset a ON a.id = cm.asset_id {PRIMARY_FILE_JOIN} \
                 WHERE cm.collection_id = $1 \
                 ORDER BY f.path"
                )))
                .bind(id)
                .fetch_all(&self.pool)
                .await?;
            let live = rows.into_iter().map(|(fingerprint, path, added_ts)| {
                let mut member = member_from_row((fingerprint, path));
                member.added_ts = Some(added_ts);
                member
            });
            let members = self.with_tombstoned_members(id, live.collect()).await?;
            let cover = self.cover_member_for(cover_asset_id).await?;
            return Ok(Some(CollectionFile {
                schema_version: COLLECTION_SCHEMA_VERSION,
                id,
                name,
                parent_id,
                origin,
                source_refs,
                kind,
                updated_ts: Utc::now(),
                members,
                query,
                cover,
                sort_index,
                style: CollectionStyle {
                    pinned,
                    color,
                    icon,
                },
            }));
        }
        Ok(None)
    }

    /// Write-through one collection's file into `dir` (no-op if the id owns no
    /// collection, e.g. it was already deleted).
    pub(crate) async fn emit_collection_file(&self, dir: &Path, id: Uuid) -> Result<()> {
        let _write = crate::collections::collection_write(id).lock().await;
        if let Some(file) = self.build_collection_file(id).await? {
            self.write_collection(dir, &file).await?;
        }
        Ok(())
    }

    /// The manual collections holding any of `asset_ids`: the only files a
    /// removal, deletion or restore of those assets changes. Read it before a
    /// delete cascades the memberships away.
    pub async fn collections_holding(&self, asset_ids: &[Uuid]) -> Result<Vec<Uuid>> {
        let rows: Vec<(Uuid,)> = sqlx::query_as(
            "SELECT DISTINCT collection_id FROM collection_member WHERE asset_id = ANY($1)",
        )
        .bind(asset_ids)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(|(id,)| id).collect())
    }

    /// Re-emit just these collections, instead of every collection in PG.
    pub async fn emit_collection_files(&self, dir: &Path, ids: &[Uuid]) -> Result<()> {
        for id in ids {
            self.emit_collection_file(dir, *id).await?;
        }
        Ok(())
    }

    /// Emit every collection currently in PG (manual + smart) as files. Used by
    /// the lrcat import so imported-then-edited collections stay rebuildable.
    pub async fn emit_all_collection_files(&self, dir: &Path) -> Result<usize> {
        let ids: Vec<(Uuid,)> = sqlx::query_as("SELECT id FROM collection")
            .fetch_all(&self.pool)
            .await?;
        let mut written = 0usize;
        for (id,) in ids {
            self.emit_collection_file(dir, id).await?;
            written += 1;
        }
        Ok(written)
    }

    /// Resolve a file member back to an asset id: fingerprint first, path-hint
    /// otherwise. `None` when neither matches a registered file.
    async fn resolve_member(&self, member: &CollectionMember) -> Result<Option<Uuid>> {
        if let Some(bytes) = member
            .fingerprint
            .as_deref()
            .and_then(redlnx_common::fingerprint::parse_fingerprint)
        {
            // Twins share a fingerprint: the one at the member's path is the
            // photo the file meant, so two twins in one collection stay two.
            let hit: Option<(Uuid,)> = sqlx::query_as(
                "SELECT asset_id FROM file WHERE content_fingerprint = $1 \
                 ORDER BY (path = $2) DESC LIMIT 1",
            )
            .bind(bytes)
            .bind(&member.path_hint)
            .fetch_optional(&self.pool)
            .await?;
            if let Some((asset_id,)) = hit {
                return Ok(Some(asset_id));
            }
        }
        let hit: Option<(Uuid,)> =
            sqlx::query_as("SELECT asset_id FROM file WHERE path = $1 LIMIT 1")
                .bind(&member.path_hint)
                .fetch_optional(&self.pool)
                .await?;
        Ok(hit.map(|(asset_id,)| asset_id))
    }

    /// Scan `dir` and ingest-merge every collection file into PG in one
    /// transaction: a kill mid-rebuild leaves the previous index intact, and
    /// the rebuild is idempotent. The file is canonical: rows are upserted by
    /// id, memberships reconciled to the file's list, the closure regenerated
    /// from `parent_id`, and PG rows with no file pruned (deletes remove the
    /// file first, so such a row is an unfinished delete).
    pub async fn rebuild_collections_from_dir(&self, dir: &Path) -> Result<RebuildReport> {
        let (files, skipped) = scan_collection_dir(dir);
        // Rebuild registry + asset attribution first. Imported collection rows
        // are restored below, then their per-file source refs complete the
        // collection attribution inside the same collection transaction.
        self.rebuild_catalog_sources_from_dir(dir).await?;
        let mut report = self.ingest_collection_files(&files, true).await?;
        report.skipped_files += skipped;
        // Workspaces name collections: they follow, once every row exists.
        report.workspaces = self.rebuild_workspaces_from_dir(dir).await?.workspaces;
        Ok(report)
    }

    /// Ingest-merge collection files into PG, in one transaction. With
    /// `prune` the files are the whole truth (rebuild); without it they join
    /// the rows already there (a workspace import), and a parent may be an
    /// existing manual collection.
    pub(crate) async fn ingest_collection_files(
        &self,
        files: &[CollectionFile],
        prune: bool,
    ) -> Result<RebuildReport> {
        let mut report = RebuildReport::default();
        // A smart file without its query has nothing to stand for.
        let collections: Vec<&CollectionFile> = files
            .iter()
            .filter(|file| {
                let usable = file.kind == CollectionKind::Manual || file.query.is_some();
                if !usable {
                    report.skipped_files += 1;
                }
                usable
            })
            .collect();
        // Only a manual collection can be a parent.
        let mut parent_ids: std::collections::HashSet<Uuid> = collections
            .iter()
            .filter(|file| file.kind == CollectionKind::Manual)
            .map(|file| file.id)
            .collect();
        if !prune {
            let existing: Vec<(Uuid,)> =
                sqlx::query_as("SELECT id FROM collection WHERE kind = 'manual'")
                    .fetch_all(&self.pool)
                    .await?;
            parent_ids.extend(existing.into_iter().map(|(id,)| id));
        }

        let mut tx = self.pool.begin().await?;

        // Prune first: whatever has no file on disk does not exist (cascades
        // clean closure + memberships of the pruned rows).
        if prune {
            let known_ids: Vec<Uuid> = collections.iter().map(|file| file.id).collect();
            report.pruned_collections = sqlx::query("DELETE FROM collection WHERE id != ALL($1)")
                .bind(&known_ids)
                .execute(&mut *tx)
                .await?
                .rows_affected() as usize;
        }

        // Pass 1: upsert every collection row parent-less, so a later parent
        // link never hits a not-yet-inserted FK target.
        for file in &collections {
            let smart = file.kind == CollectionKind::Smart;
            sqlx::query(
                "INSERT INTO collection \
                     (id, name, origin, sort_index, pinned, color, icon, kind, query) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
                 ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name, origin = EXCLUDED.origin, \
                     sort_index = EXCLUDED.sort_index, pinned = EXCLUDED.pinned, \
                     color = EXCLUDED.color, icon = EXCLUDED.icon, \
                     kind = EXCLUDED.kind, query = EXCLUDED.query",
            )
            .bind(file.id)
            .bind(&file.name)
            .bind(&file.origin)
            .bind(file.sort_index)
            .bind(file.style.pinned)
            .bind(file.style.color.as_deref())
            .bind(file.style.icon.as_deref())
            .bind(if smart { "smart" } else { "manual" })
            .bind(if smart { file.query.as_ref() } else { None })
            .execute(&mut *tx)
            .await?;
            if smart {
                report.smart_collections += 1;
            } else {
                report.collections += 1;
            }
        }
        for file in &collections {
            for source_ref in &file.source_refs {
                sqlx::query(
                    "INSERT INTO catalog_collection_source \
                     (source_id, external_collection_id, collection_id) \
                     SELECT $1, $2, $3 WHERE EXISTS \
                       (SELECT 1 FROM catalog_source WHERE id = $1) \
                     ON CONFLICT (source_id, external_collection_id) DO UPDATE \
                       SET collection_id = EXCLUDED.collection_id",
                )
                .bind(source_ref.source_id)
                .bind(source_ref.external_id)
                .bind(file.id)
                .execute(&mut *tx)
                .await?;
            }
        }
        // Pass 2: link parents (dangling parents are dropped to NULL, not fatal).
        for file in &collections {
            let parent = file.parent_id.filter(|id| parent_ids.contains(id));
            sqlx::query("UPDATE collection SET parent_id = $2 WHERE id = $1")
                .bind(file.id)
                .bind(parent)
                .execute(&mut *tx)
                .await?;
            if file.parent_id.is_some() && parent.is_none() {
                tracing::warn!(
                    "collections: rebuild dropped dangling parent of {}",
                    file.id
                );
            }
        }
        // Regenerate the whole closure from the parent adjacency (derived data).
        sqlx::query("DELETE FROM collection_closure")
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "INSERT INTO collection_closure (ancestor, descendant, depth) \
             WITH RECURSIVE up AS ( \
                 SELECT id AS descendant, id AS ancestor, 0 AS depth FROM collection \
                 UNION ALL \
                 SELECT up.descendant, c.parent_id, up.depth + 1 \
                 FROM up JOIN collection c ON c.id = up.ancestor \
                 WHERE c.parent_id IS NOT NULL) \
             SELECT ancestor, descendant, depth FROM up",
        )
        .execute(&mut *tx)
        .await?;

        // Reconcile members: the file's list wins. Member resolution reads
        // only the `file` table (untouched by this transaction), so it can
        // run on the pool while the tx is open. A smart file lists no
        // members, so the same pass leaves its row without any.
        for file in &collections {
            sqlx::query("DELETE FROM collection_member WHERE collection_id = $1")
                .bind(file.id)
                .execute(&mut *tx)
                .await?;
            sqlx::query("DELETE FROM collection_member_tombstone WHERE collection_id = $1")
                .bind(file.id)
                .execute(&mut *tx)
                .await?;
            for member in &file.members {
                // Ingested AS a tombstone, never resolved: a folder imported
                // elsewhere must not resurrect what was deleted.
                if member.is_tombstoned() {
                    insert_tombstone(&mut tx, file.id, member).await?;
                    report.tombstoned_members += 1;
                    continue;
                }
                match self.resolve_member(member).await? {
                    Some(asset_id) => {
                        sqlx::query(
                            "INSERT INTO collection_member (collection_id, asset_id, added_ts) \
                             VALUES ($1, $2, COALESCE($3, now())) ON CONFLICT DO NOTHING",
                        )
                        .bind(file.id)
                        .bind(asset_id)
                        .bind(member.added_ts)
                        .execute(&mut *tx)
                        .await?;
                        report.members += 1;
                    }
                    None => report.unmatched_members += 1,
                }
            }
            let cover_asset = match &file.cover {
                Some(member) => self.resolve_member(member).await?,
                None => None,
            };
            sqlx::query("UPDATE collection SET cover_asset_id = $2 WHERE id = $1")
                .bind(file.id)
                .bind(cover_asset)
                .execute(&mut *tx)
                .await?;
        }

        // Single commit: a kill anywhere above leaves the previous index intact.
        tx.commit().await?;
        Ok(report)
    }
}
