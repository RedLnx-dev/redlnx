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

//! Workspaces: a lens over the catalog (decision
//! `library-workspaces-and-collections.md`). A workspace names folders and
//! collection subtrees and carries its own defaults; a photo belongs to it by
//! derivation, never by a per-photo row, so one photo sits in several
//! workspaces. The canonical form is one `<id>.redlnxworkspace` file in the
//! collections directory, written with the collection files' discipline; PG is
//! the rebuildable index (migration 0041).
//!
//! The on-disk schema is frozen: fields are only added, never renamed.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::collection_file::{
    COLLECTION_FILE_EXT, CollectionFile, CollectionStyle, RebuildReport, collection_path,
    keep_newer, merge_collection_files, read_collection_file, refuse_newer, write_collection_file,
};
use crate::error::{CatalogError, Result};
use crate::path_text::canonical_path_text;
use crate::query::QueryIr;
use crate::store::{FacetFilter, Store};

/// Extension of a single workspace file (`<id>.redlnxworkspace`), named by the
/// stable id so a rename rewrites the same file.
pub const WORKSPACE_FILE_EXT: &str = "redlnxworkspace";

/// On-disk schema version; new optional fields do not bump it. A file of a
/// higher version is neither read nor replaced by this build.
pub const WORKSPACE_SCHEMA_VERSION: u32 = 1;

/// Every workspace edit reads the file, changes it and writes it whole, so
/// two at once would lose one (and an edit racing a delete would bring the
/// file back): they run one at a time.
static WORKSPACE_EDIT: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The defaults a workspace carries in place of the global ones. Each id may
/// resolve to nothing on another machine or after a delete: the caller then
/// falls back to the global default.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WorkspaceSettings {
    /// Slug of a `PhotoGenre`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub genre: Option<String>,
    /// Style applied at import.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub import_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub import_collection_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub favourites_collection_id: Option<Uuid>,
    /// Target collection of the B key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_collection_id: Option<Uuid>,
    /// The imported lrcat (`catalog_source`) it was made from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<Uuid>,
}

/// One workspace: the file document and the API shape are the same fields.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Workspace {
    pub id: Uuid,
    pub name: String,
    #[serde(flatten)]
    pub settings: WorkspaceSettings,
    /// Directories in their canonical spelling; a folder missing on this
    /// machine stays named, never dropped.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<String>,
    /// Collection roots; each brings its subtree.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub collections: Vec<Uuid>,
    /// The folders among `folders` watched for new photos, which enter the
    /// catalog in place and the workspace's import collection.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub auto_import: Vec<String>,
    #[serde(default)]
    pub sort_index: i32,
    #[serde(flatten)]
    pub style: CollectionStyle,
}

/// The workspace-file document.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WorkspaceFile {
    pub schema_version: u32,
    pub updated_ts: DateTime<Utc>,
    #[serde(flatten)]
    pub workspace: Workspace,
}

/// Outcome of a directory → PG workspace rebuild.
#[derive(Debug, Default, Clone, Copy, serde::Serialize)]
pub struct WorkspaceRebuildReport {
    pub workspaces: usize,
    pub folders: usize,
    pub collections: usize,
    /// Named collections with no row: dropped from the index, kept in the file.
    pub missing_collections: usize,
    pub skipped_files: usize,
    pub pruned_workspaces: usize,
}

/// A watched folder (`workspace_folder.auto_import`).
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct AutoImportFolder {
    pub workspace_id: Uuid,
    pub dir: String,
    pub import_collection_id: Option<Uuid>,
}

/// What an export wrote.
#[derive(Debug, Clone, serde::Serialize)]
pub struct WorkspaceExport {
    pub dir: String,
    pub collections: usize,
}

/// What an import brought in.
#[derive(Debug, Clone, serde::Serialize)]
pub struct WorkspaceImport {
    pub workspace_id: Uuid,
    pub name: String,
    pub collections: usize,
    pub members: usize,
    pub unmatched_members: usize,
}

#[derive(sqlx::FromRow)]
struct WorkspaceRow {
    id: Uuid,
    name: String,
    genre: Option<String>,
    style_id: Option<String>,
    import_dir: Option<String>,
    import_collection_id: Option<Uuid>,
    favourites_collection_id: Option<Uuid>,
    target_collection_id: Option<Uuid>,
    source_id: Option<Uuid>,
    sort_index: i32,
    pinned: bool,
    color: Option<String>,
    icon: Option<String>,
    folders: Vec<String>,
    collections: Vec<Uuid>,
    auto_import: Vec<String>,
}

impl From<WorkspaceRow> for Workspace {
    fn from(row: WorkspaceRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            settings: WorkspaceSettings {
                genre: row.genre,
                style_id: row.style_id,
                import_dir: row.import_dir,
                import_collection_id: row.import_collection_id,
                favourites_collection_id: row.favourites_collection_id,
                target_collection_id: row.target_collection_id,
                source_id: row.source_id,
            },
            folders: row.folders,
            collections: row.collections,
            auto_import: row.auto_import,
            sort_index: row.sort_index,
            style: CollectionStyle {
                pinned: row.pinned,
                color: row.color,
                icon: row.icon,
            },
        }
    }
}

const WORKSPACE_SELECT: &str = "SELECT w.id, w.name, w.genre, w.style_id, \
         w.import_dir, w.import_collection_id, w.favourites_collection_id, \
         w.target_collection_id, w.source_id, w.sort_index, w.pinned, w.color, w.icon, \
         COALESCE((SELECT array_agg(dir ORDER BY dir) FROM workspace_folder \
                   WHERE workspace_id = w.id), '{}') AS folders, \
         COALESCE((SELECT array_agg(collection_id ORDER BY collection_id) \
                   FROM workspace_collection WHERE workspace_id = w.id), '{}') AS collections, \
         COALESCE((SELECT array_agg(dir ORDER BY dir) FROM workspace_folder \
                   WHERE workspace_id = w.id AND auto_import), '{}') AS auto_import \
     FROM workspace w";

pub(crate) fn workspace_path(dir: &Path, id: Uuid) -> PathBuf {
    dir.join(format!("{id}.{WORKSPACE_FILE_EXT}"))
}

fn blank_workspace(name: &str) -> Workspace {
    Workspace {
        id: Uuid::now_v7(),
        name: name.to_string(),
        settings: WorkspaceSettings::default(),
        folders: Vec::new(),
        collections: Vec::new(),
        auto_import: Vec::new(),
        sort_index: 0,
        style: CollectionStyle::default(),
    }
}

/// Persist one workspace edited now, atomically and durably.
pub fn write_workspace_file(dir: &Path, workspace: &Workspace) -> Result<()> {
    write_workspace_document(
        dir,
        &WorkspaceFile {
            schema_version: WORKSPACE_SCHEMA_VERSION,
            updated_ts: Utc::now(),
            workspace: workspace.clone(),
        },
    )
}

/// Persist a document as it is, its clock included (a restore copies, it
/// does not edit).
pub fn write_workspace_document(dir: &Path, file: &WorkspaceFile) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let path = workspace_path(dir, file.workspace.id);
    keep_newer(&path, WORKSPACE_SCHEMA_VERSION)?;
    let json = serde_json::to_string_pretty(file)?;
    redlnx_common::canonical_io::atomic_write_canonical(&path, json.as_bytes())?;
    Ok(())
}

pub fn read_workspace_file(path: &Path) -> Result<WorkspaceFile> {
    let file: WorkspaceFile = serde_json::from_str(&std::fs::read_to_string(path)?)?;
    refuse_newer(path, file.schema_version, WORKSPACE_SCHEMA_VERSION)?;
    Ok(file)
}

/// Scan `dir` for workspace files, fail-soft: a malformed file is counted.
pub fn scan_workspace_dir(dir: &Path) -> (Vec<WorkspaceFile>, usize) {
    let mut out = Vec::new();
    let mut skipped = 0usize;
    let Ok(read) = std::fs::read_dir(dir) else {
        return (out, skipped);
    };
    for path in read.flatten().map(|entry| entry.path()) {
        if path.extension().and_then(|ext| ext.to_str()) != Some(WORKSPACE_FILE_EXT) {
            continue;
        }
        match read_workspace_file(&path) {
            Ok(file) => out.push(file),
            Err(error) => {
                skipped += 1;
                tracing::warn!("workspaces: skip malformed {} ({error})", path.display());
            }
        }
    }
    (out, skipped)
}

/// Two copies of one workspace: the header follows the newer document, the
/// folders and collections it names are the union of both.
pub fn merge_workspace_files(local: &WorkspaceFile, incoming: &WorkspaceFile) -> WorkspaceFile {
    let newer = if incoming.updated_ts > local.updated_ts {
        incoming
    } else {
        local
    };
    let mut merged = newer.clone();
    merged.workspace.folders = union(&local.workspace.folders, &incoming.workspace.folders);
    merged.workspace.auto_import = union(
        &local.workspace.auto_import,
        &incoming.workspace.auto_import,
    );
    merged.workspace.collections = union(
        &local.workspace.collections,
        &incoming.workspace.collections,
    );
    merged.updated_ts = local.updated_ts.max(incoming.updated_ts);
    merged
}

fn union<T: Clone + Ord>(left: &[T], right: &[T]) -> Vec<T> {
    let mut all: Vec<T> = left.iter().chain(right).cloned().collect();
    all.sort();
    all.dedup();
    all
}

/// A directory name that every filesystem accepts, from a workspace name.
fn export_dir_name(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|ch| {
            if ch.is_alphanumeric() || " -_".contains(ch) {
                ch
            } else {
                '_'
            }
        })
        .collect();
    let cleaned = cleaned.trim().to_string();
    if cleaned.is_empty() {
        "workspace".to_string()
    } else {
        cleaned
    }
}

/// AND of two filters with no field clash: `extra` goes into the `any` group
/// of `base`, or into every alternative of it when the group is taken, so
/// `base ∧ (a₁ ∨ a₂) ∧ extra = base ∧ ((a₁ ∧ extra) ∨ (a₂ ∧ extra))`.
fn conjoin(mut base: FacetFilter, extra: &FacetFilter) -> FacetFilter {
    if base.any.is_empty() {
        base.any = vec![extra.clone()];
    } else {
        base.any = base
            .any
            .into_iter()
            .map(|alternative| conjoin(alternative, extra))
            .collect();
    }
    base
}

impl Store {
    fn require_collections_dir(&self) -> Result<PathBuf> {
        self.collections_dir.clone().ok_or_else(|| {
            CatalogError::Invalid("workspaces need the collections directory".to_string())
        })
    }

    pub async fn workspace_list(&self) -> Result<Vec<Workspace>> {
        let rows: Vec<WorkspaceRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "{WORKSPACE_SELECT} ORDER BY w.pinned DESC, w.sort_index, lower(w.name), w.id"
        )))
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(Workspace::from).collect())
    }

    pub async fn workspace_get(&self, id: Uuid) -> Result<Option<Workspace>> {
        let row: Option<WorkspaceRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "{WORKSPACE_SELECT} WHERE w.id = $1"
        )))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Workspace::from))
    }

    /// The workspace as its file has it: a collection the index lacks (not
    /// imported here yet) is still named there, and an edit must not drop it.
    async fn require_workspace(&self, id: Uuid) -> Result<Workspace> {
        let dir = self.require_collections_dir()?;
        match read_workspace_file(&workspace_path(&dir, id)) {
            Ok(file) => Ok(file.workspace),
            Err(_) => self
                .workspace_get(id)
                .await?
                .ok_or_else(|| CatalogError::Invalid(format!("no workspace {id}"))),
        }
    }

    /// The catalog moved (`catalog_root`): every workspace file names its
    /// folders where they are now, by the same rule as the index.
    pub(crate) async fn workspaces_follow_root(&self, old: &str, new: &str) -> Result<()> {
        let Some(dir) = self.collections_dir.clone() else {
            return Ok(());
        };
        let _edit = WORKSPACE_EDIT.lock().await;
        let (files, _) = scan_workspace_dir(&dir);
        for file in files {
            let mut workspace = file.workspace;
            let before = workspace.clone();
            let follow = |path: &mut String| {
                if let Some(moved) = crate::catalog_root::followed(path, old, new) {
                    *path = moved;
                }
            };
            workspace.folders.iter_mut().for_each(follow);
            workspace.auto_import.iter_mut().for_each(follow);
            workspace.settings.import_dir.iter_mut().for_each(follow);
            if workspace != before {
                write_workspace_file(&dir, &workspace)?;
            }
        }
        Ok(())
    }

    pub async fn workspace_create(&self, name: &str) -> Result<Workspace> {
        let workspace = blank_workspace(name);
        self.workspace_write(&workspace).await?;
        Ok(workspace)
    }

    /// A workspace over what an lrcat import brought in, named after it:
    /// the root folders of its Folders panel that hold photos of this import
    /// (image paths start with the root's `absolutePath`), and the top-level
    /// collections the import created. From then on an ordinary workspace;
    /// asked again for the same catalog, the one made before.
    pub async fn workspace_from_source(&self, source_id: Uuid) -> Result<Workspace> {
        let _edit = WORKSPACE_EDIT.lock().await;
        let made: Option<(Uuid,)> =
            sqlx::query_as("SELECT id FROM workspace WHERE source_id = $1 ORDER BY id LIMIT 1")
                .bind(source_id)
                .fetch_optional(&self.pool)
                .await?;
        if let Some((id,)) = made {
            return self.require_workspace(id).await;
        }
        let (path, label): (String, String) =
            sqlx::query_as("SELECT normalized_path, label FROM catalog_source WHERE id = $1")
                .bind(source_id)
                .fetch_optional(&self.pool)
                .await?
                .ok_or_else(|| CatalogError::Invalid(format!("no catalog source {source_id}")))?;
        // The root folders live only in the catalog file, which may have moved
        // since the import.
        if !Path::new(&path).is_file() {
            return Err(CatalogError::Invalid(format!(
                "the Lightroom catalog {label} is no longer at {path}"
            )));
        }
        let roots = redlnx_interop::lrcat::list_root_folders(Path::new(&path))
            .map_err(CatalogError::LrcatRead)?;
        let mut folders = Vec::new();
        for root in roots {
            // lrcat stores `/` on every platform; on Unix a `\` belongs to the
            // name. A bare `/` root would name the whole disk.
            let dir = canonical_path_text(root.trim_end_matches('/'));
            if dir.is_empty() {
                continue;
            }
            let escaped = dir.replace('#', "##").replace('%', "#%").replace('_', "#_");
            let (holds,): (bool,) = sqlx::query_as(
                "SELECT EXISTS (SELECT 1 FROM catalog_asset_source cas \
                 JOIN file f ON f.asset_id = cas.asset_id \
                 WHERE cas.source_id = $1 AND f.path LIKE $2 ESCAPE '#')",
            )
            .bind(source_id)
            .bind(format!("{escaped}/%"))
            .fetch_one(&self.pool)
            .await?;
            if holds {
                folders.push(dir);
            }
        }
        self.relink_lost_source_collections(source_id).await?;
        let collections: Vec<(Uuid,)> = sqlx::query_as(
            "SELECT c.id FROM catalog_collection_source ccs \
             JOIN collection c ON c.id = ccs.collection_id \
             WHERE ccs.source_id = $1 AND c.parent_id IS NULL ORDER BY c.id",
        )
        .bind(source_id)
        .fetch_all(&self.pool)
        .await?;
        let mut workspace = Workspace {
            folders,
            collections: collections.into_iter().map(|(id,)| id).collect(),
            ..blank_workspace(&label)
        };
        workspace.settings.source_id = Some(source_id);
        self.workspace_write(&workspace).await?;
        Ok(workspace)
    }

    /// Replace a workspace's name, defaults and presentation; the folders and
    /// collections it names change only through their own calls.
    pub async fn workspace_update(&self, update: &Workspace) -> Result<Workspace> {
        let _edit = WORKSPACE_EDIT.lock().await;
        let mut workspace = self.require_workspace(update.id).await?;
        workspace.name = update.name.clone();
        workspace.settings = update.settings.clone();
        workspace.settings.import_dir = workspace
            .settings
            .import_dir
            .as_deref()
            .map(canonical_path_text);
        workspace.sort_index = update.sort_index;
        workspace.style = update.style.clone();
        self.workspace_write(&workspace).await?;
        Ok(workspace)
    }

    pub async fn workspace_delete(&self, id: Uuid) -> Result<()> {
        let _edit = WORKSPACE_EDIT.lock().await;
        let dir = self.require_collections_dir()?;
        let previous = read_workspace_file(&workspace_path(&dir, id)).ok();
        match std::fs::remove_file(workspace_path(&dir, id)) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        sqlx::query("DELETE FROM workspace WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        self.carry_workspace(previous.as_ref().map(|file| &file.workspace), None)
            .await;
        Ok(())
    }

    pub async fn workspace_set_folders(
        &self,
        id: Uuid,
        dirs: &[String],
        add: bool,
    ) -> Result<Workspace> {
        let _edit = WORKSPACE_EDIT.lock().await;
        let mut workspace = self.require_workspace(id).await?;
        let dirs: Vec<String> = dirs.iter().map(|dir| canonical_path_text(dir)).collect();
        if add {
            workspace.folders.extend(dirs);
            workspace.folders.sort();
            workspace.folders.dedup();
        } else {
            workspace.folders.retain(|dir| !dirs.contains(dir));
            workspace.auto_import.retain(|dir| !dirs.contains(dir));
        }
        self.workspace_write(&workspace).await?;
        Ok(workspace)
    }

    pub async fn workspace_set_collections(
        &self,
        id: Uuid,
        collection_ids: &[Uuid],
        add: bool,
    ) -> Result<Workspace> {
        let _edit = WORKSPACE_EDIT.lock().await;
        let mut workspace = self.require_workspace(id).await?;
        if add {
            workspace.collections.extend_from_slice(collection_ids);
            workspace.collections.sort();
            workspace.collections.dedup();
        } else {
            workspace
                .collections
                .retain(|id| !collection_ids.contains(id));
        }
        self.workspace_write(&workspace).await?;
        Ok(workspace)
    }

    /// File first, then the index rows.
    async fn workspace_write(&self, workspace: &Workspace) -> Result<()> {
        let dir = self.require_collections_dir()?;
        let previous = read_workspace_file(&workspace_path(&dir, workspace.id)).ok();
        write_workspace_file(&dir, workspace)?;
        let mut tx = self.pool.begin().await?;
        let known = upsert_workspace(&mut tx, workspace).await?;
        tx.commit().await?;
        self.carry_workspace(
            previous.as_ref().map(|file| &file.workspace),
            Some(workspace),
        )
        .await;
        if known < workspace.collections.len() {
            tracing::warn!(
                "workspaces: {} names {} collections with no row",
                workspace.id,
                workspace.collections.len() - known
            );
        }
        Ok(())
    }

    /// Workspaces naming any of `collection_ids` or holding them as a default:
    /// the files a collection delete rewrites. Read it before the delete.
    pub(crate) async fn workspaces_referencing(
        &self,
        collection_ids: &[Uuid],
    ) -> Result<Vec<Uuid>> {
        let rows: Vec<(Uuid,)> = sqlx::query_as(
            "SELECT DISTINCT w.id FROM workspace w \
             LEFT JOIN workspace_collection wc ON wc.workspace_id = w.id \
             WHERE wc.collection_id = ANY($1) OR w.import_collection_id = ANY($1) \
                OR w.favourites_collection_id = ANY($1) OR w.target_collection_id = ANY($1)",
        )
        .bind(collection_ids)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(|(id,)| id).collect())
    }

    /// Drop deleted collections from the workspaces in `workspace_ids`, file
    /// first, so a rebuild does not bring the reference back.
    pub(crate) async fn workspaces_forget_collections(
        &self,
        workspace_ids: &[Uuid],
        collection_ids: &[Uuid],
    ) -> Result<()> {
        if self.collections_dir.is_none() {
            return Ok(());
        }
        let _edit = WORKSPACE_EDIT.lock().await;
        let gone = |id: &mut Option<Uuid>| {
            if id.is_some_and(|id| collection_ids.contains(&id)) {
                *id = None;
            }
        };
        for id in workspace_ids {
            let mut workspace = self.require_workspace(*id).await?;
            workspace
                .collections
                .retain(|id| !collection_ids.contains(id));
            gone(&mut workspace.settings.import_collection_id);
            gone(&mut workspace.settings.favourites_collection_id);
            gone(&mut workspace.settings.target_collection_id);
            self.workspace_write(&workspace).await?;
        }
        Ok(())
    }

    /// Scan `dir` and make the workspace index match its files, in one
    /// transaction: rows without a file are pruned. Run after the collection
    /// rebuild, so the collections a file names already have their rows.
    pub async fn rebuild_workspaces_from_dir(&self, dir: &Path) -> Result<WorkspaceRebuildReport> {
        let (files, skipped) = scan_workspace_dir(dir);
        let mut report = WorkspaceRebuildReport {
            skipped_files: skipped,
            ..Default::default()
        };
        let mut tx = self.pool.begin().await?;
        let ids: Vec<Uuid> = files.iter().map(|file| file.workspace.id).collect();
        report.pruned_workspaces = sqlx::query("DELETE FROM workspace WHERE id != ALL($1)")
            .bind(&ids)
            .execute(&mut *tx)
            .await?
            .rows_affected() as usize;
        for file in &files {
            let known = upsert_workspace(&mut tx, &file.workspace).await?;
            report.workspaces += 1;
            report.folders += file.workspace.folders.len();
            report.collections += known;
            report.missing_collections += file.workspace.collections.len() - known;
        }
        tx.commit().await?;
        Ok(report)
    }

    /// Write a workspace as a portable folder `<dest>/<name>/`: its file and
    /// the files of every collection in the subtrees it names. The style
    /// travels as a pack, written by the app layer.
    pub async fn workspace_export(&self, id: Uuid, dest: &Path) -> Result<WorkspaceExport> {
        let workspace = self.require_workspace(id).await?;
        let target = dest.join(export_dir_name(&workspace.name));
        std::fs::create_dir_all(&target)?;
        write_workspace_file(&target, &workspace)?;
        let subtree: Vec<(Uuid,)> = sqlx::query_as(
            "SELECT DISTINCT cc.descendant FROM collection_closure cc \
             JOIN collection c ON c.id = cc.descendant WHERE cc.ancestor = ANY($1)",
        )
        .bind(&workspace.collections)
        .fetch_all(&self.pool)
        .await?;
        // A set's ancestors travel too, so the subtree lands where it was.
        let ancestors: Vec<(Uuid,)> = sqlx::query_as(
            "SELECT DISTINCT ancestor FROM collection_closure \
             WHERE descendant = ANY($1) AND depth > 0",
        )
        .bind(&workspace.collections)
        .fetch_all(&self.pool)
        .await?;
        let mut written = HashSet::new();
        for (collection_id,) in subtree.into_iter().chain(ancestors) {
            if written.insert(collection_id)
                && let Some(file) = self.build_collection_file(collection_id).await?
            {
                write_collection_file(&target, &file)?;
            }
        }
        Ok(WorkspaceExport {
            dir: target.to_string_lossy().to_string(),
            collections: written.len(),
        })
    }

    /// Merge an exported workspace folder into this catalog: collection files
    /// merge per member with the local copies (`merge_collection_files`), the
    /// workspace file merges with a local copy of the same id. Only the
    /// incoming files are ingested; the rest of the index is left alone.
    pub async fn workspace_import(&self, source: &Path) -> Result<WorkspaceImport> {
        let dir = self.require_collections_dir()?;
        // The catalog's own directory holds every collection file: "importing"
        // it would rewrite them all through a merge with themselves.
        if std::fs::canonicalize(source).ok() == std::fs::canonicalize(&dir).ok() {
            return Err(CatalogError::Invalid(format!(
                "{} is this catalog's own collections folder",
                source.display()
            )));
        }
        let _edit = WORKSPACE_EDIT.lock().await;
        let (workspaces, _) = scan_workspace_dir(source);
        let [incoming] = workspaces.as_slice() else {
            return Err(CatalogError::Invalid(format!(
                "{} holds {} workspace files, expected one",
                source.display(),
                workspaces.len()
            )));
        };
        let mut collections = Vec::new();
        for path in std::fs::read_dir(source)?
            .flatten()
            .map(|entry| entry.path())
        {
            if path.extension().and_then(|ext| ext.to_str()) == Some(COLLECTION_FILE_EXT) {
                collections.push(read_collection_file(&path)?);
            }
        }
        let (collections, ingested) = self.adopt_collection_files(collections).await?;
        let local = workspace_path(&dir, incoming.workspace.id);
        let merged = match read_workspace_file(&local) {
            Ok(existing) => merge_workspace_files(&existing, incoming),
            Err(_) => incoming.clone(),
        };
        self.workspace_write(&merged.workspace).await?;
        Ok(WorkspaceImport {
            workspace_id: merged.workspace.id,
            name: merged.workspace.name,
            collections,
            members: ingested.members,
            unmatched_members: ingested.unmatched_members,
        })
    }

    /// Collection files from elsewhere (an exported workspace, an imported
    /// folder): copies of one collection merge with each other and with the
    /// local file (`merge_collection_files`), are written canonical first and
    /// join the index beside the rows already there. Returns how many
    /// collections came in, with the ingest report.
    pub async fn adopt_collection_files(
        &self,
        incoming: Vec<CollectionFile>,
    ) -> Result<(usize, RebuildReport)> {
        let dir = self.require_collections_dir()?;
        let mut by_id: BTreeMap<Uuid, CollectionFile> = BTreeMap::new();
        for file in incoming {
            let file = match by_id.remove(&file.id) {
                Some(seen) => merge_collection_files(&seen, &file),
                None => file,
            };
            by_id.insert(file.id, file);
        }
        let mut collections = Vec::with_capacity(by_id.len());
        for file in by_id.into_values() {
            let merged = match read_collection_file(&collection_path(&dir, file.id)) {
                Ok(existing) => merge_collection_files(&existing, &file),
                Err(_) => file,
            };
            self.write_collection(&dir, &merged).await?;
            collections.push(merged);
        }
        let report = self.ingest_collection_files(&collections, false).await?;
        Ok((collections.len(), report))
    }

    /// Workspace files from elsewhere (an imported folder): copies of one
    /// workspace merge with each other and with the local file of the same
    /// id; one that `fuse` maps to a local workspace of another id (same name,
    /// made elsewhere, confirmed by the user) folds its folders and
    /// collections into that one, which keeps its name and defaults.
    pub async fn adopt_workspace_files(
        &self,
        incoming: Vec<WorkspaceFile>,
        fuse: &HashMap<Uuid, Uuid>,
    ) -> Result<Vec<Workspace>> {
        let dir = self.require_collections_dir()?;
        let _edit = WORKSPACE_EDIT.lock().await;
        let mut by_id: BTreeMap<Uuid, WorkspaceFile> = BTreeMap::new();
        for file in incoming {
            let file = match by_id.remove(&file.workspace.id) {
                Some(seen) => merge_workspace_files(&seen, &file),
                None => file,
            };
            by_id.insert(file.workspace.id, file);
        }
        let mut adopted = Vec::with_capacity(by_id.len());
        for file in by_id.into_values() {
            let workspace = match fuse.get(&file.workspace.id) {
                Some(local_id) => {
                    let mut local = self.require_workspace(*local_id).await?;
                    local.folders = union(&local.folders, &file.workspace.folders);
                    local.auto_import = union(&local.auto_import, &file.workspace.auto_import);
                    local.collections = union(&local.collections, &file.workspace.collections);
                    local
                }
                None => match read_workspace_file(&workspace_path(&dir, file.workspace.id)) {
                    Ok(existing) => merge_workspace_files(&existing, &file).workspace,
                    Err(_) => file.workspace,
                },
            };
            self.workspace_write(&workspace).await?;
            adopted.push(workspace);
        }
        Ok(adopted)
    }

    /// Watch (`on`) or stop watching one of the workspace's folders.
    pub async fn workspace_set_auto_import(
        &self,
        id: Uuid,
        dir: &str,
        on: bool,
    ) -> Result<Workspace> {
        let _edit = WORKSPACE_EDIT.lock().await;
        let mut workspace = self.require_workspace(id).await?;
        let dir = canonical_path_text(dir);
        if !workspace.folders.contains(&dir) {
            return Err(CatalogError::Invalid(format!(
                "{dir} is not a folder of the workspace"
            )));
        }
        workspace.auto_import.retain(|watched| *watched != dir);
        if on {
            workspace.auto_import.push(dir);
            workspace.auto_import.sort();
        }
        self.workspace_write(&workspace).await?;
        Ok(workspace)
    }

    /// Every watched folder, with where its new photos go.
    pub async fn auto_import_folders(&self) -> Result<Vec<AutoImportFolder>> {
        Ok(sqlx::query_as(
            "SELECT wf.workspace_id, wf.dir, w.import_collection_id \
             FROM workspace_folder wf JOIN workspace w ON w.id = wf.workspace_id \
             WHERE wf.auto_import ORDER BY wf.dir",
        )
        .fetch_all(&self.pool)
        .await?)
    }

    /// The directories of the tree watched from `root`, each with its time
    /// when the watch last listed it (migration 0066).
    pub async fn auto_import_dirs(&self, root: &str) -> Result<Vec<(String, DateTime<Utc>)>> {
        Ok(
            sqlx::query_as("SELECT dir, mtime FROM auto_import_dir WHERE root = $1")
                .bind(root)
                .fetch_all(&self.pool)
                .await?,
        )
    }

    /// Replace the tree watched from `root`.
    pub async fn set_auto_import_dirs(
        &self,
        root: &str,
        dirs: &[String],
        mtimes: &[DateTime<Utc>],
    ) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM auto_import_dir WHERE root = $1")
            .bind(root)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "INSERT INTO auto_import_dir (root, dir, mtime) \
             SELECT $1, dir, mtime FROM unnest($2::text[], $3::timestamptz[]) AS t(dir, mtime)",
        )
        .bind(root)
        .bind(dirs)
        .bind(mtimes)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// The folders exports wrote into (migration 0066).
    pub async fn export_destinations(&self) -> Result<Vec<String>> {
        Ok(sqlx::query_scalar("SELECT dir FROM export_destination")
            .fetch_all(&self.pool)
            .await?)
    }

    /// Record `dir` as a folder an export writes into: a watched folder above
    /// it leaves it out, with what is under it.
    pub async fn record_export_destination(&self, dir: &str) -> Result<()> {
        sqlx::query("INSERT INTO export_destination (dir) VALUES ($1) ON CONFLICT DO NOTHING")
            .bind(canonical_path_text(dir))
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// The files among `paths` (in the catalog's spelling) that left the
    /// catalog with a photo the user removed, each with its size and time then
    /// (migration 0066).
    pub async fn removed_files(
        &self,
        paths: &[String],
    ) -> Result<HashMap<String, (Option<i64>, Option<DateTime<Utc>>)>> {
        let rows: Vec<(String, Option<i64>, Option<DateTime<Utc>>)> =
            sqlx::query_as("SELECT path, bytes, mtime FROM removed_file WHERE path = ANY($1)")
                .bind(paths)
                .fetch_all(&self.pool)
                .await?;
        Ok(rows
            .into_iter()
            .map(|(path, bytes, mtime)| (path, (bytes, mtime)))
            .collect())
    }

    /// The query a `workspace_id` facet stands for: the photos under one of
    /// the workspace's folders, or in one of its collection subtrees, or
    /// matching the relational part of a smart collection there, ANDed with
    /// the caller's other facets. A workspace that names nothing matches
    /// nothing.
    pub(crate) async fn resolve_workspace_scope(&self, ir: &mut QueryIr) -> Result<()> {
        let Some(workspace_id) = ir.facets.workspace_id.take() else {
            return Ok(());
        };
        // A workspace gone since the UI chose it (deleted, another catalog
        // opened) scopes nothing.
        let Some(workspace) = self.workspace_get(workspace_id).await? else {
            tracing::warn!(%workspace_id, "library scope names no workspace; showing the catalog");
            return Ok(());
        };
        let smart: Vec<(Uuid,)> = sqlx::query_as(
            "SELECT DISTINCT c.id FROM collection_closure cc \
             JOIN collection c ON c.id = cc.descendant \
             WHERE cc.ancestor = ANY($1) AND c.kind = 'smart'",
        )
        .bind(&workspace.collections)
        .fetch_all(&self.pool)
        .await?;
        let smart: HashSet<Uuid> = smart.into_iter().map(|(id,)| id).collect();
        // Folders and plain collections as one alternative of two set
        // conditions; one alternative per name costs a subquery per photo.
        let mut alternatives = Vec::new();
        let lens_collections: Vec<Uuid> = workspace
            .collections
            .iter()
            .filter(|id| !smart.contains(id))
            .copied()
            .collect();
        if !workspace.folders.is_empty() || !lens_collections.is_empty() {
            alternatives.push(FacetFilter {
                lens_folders: workspace.folders.clone(),
                lens_collections,
                ..Default::default()
            });
        }
        for smart_id in smart {
            let scope = QueryIr {
                facets: FacetFilter {
                    collection_exact: Some(smart_id),
                    ..Default::default()
                },
                ..Default::default()
            };
            // An unreadable query is shown on its own row; here it adds nothing.
            let Ok(mut resolved) = self.expand_smart_scope(&scope).await else {
                continue;
            };
            // A smart of this workspace scoped to a workspace is already inside one.
            resolved.facets.workspace_id = None;
            alternatives.push(resolved.facets);
        }
        if alternatives.is_empty() {
            // `none` of an always-true entry: false for every photo.
            alternatives.push(FacetFilter {
                none: vec![FacetFilter::default()],
                ..Default::default()
            });
        }
        let lens = FacetFilter {
            any: alternatives,
            ..Default::default()
        };
        ir.facets = conjoin(std::mem::take(&mut ir.facets), &lens);
        Ok(())
    }
}

/// Upsert one workspace and replace the folders and collections it names;
/// returns how many named collections have a row (the others stay in the
/// file only).
async fn upsert_workspace(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    workspace: &Workspace,
) -> Result<usize> {
    let settings = &workspace.settings;
    let existing: Vec<(Uuid,)> = sqlx::query_as("SELECT id FROM collection WHERE id = ANY($1)")
        .bind(
            [
                settings.import_collection_id,
                settings.favourites_collection_id,
                settings.target_collection_id,
            ]
            .into_iter()
            .flatten()
            .chain(workspace.collections.iter().copied())
            .collect::<Vec<_>>(),
        )
        .fetch_all(&mut **tx)
        .await?;
    let existing: HashSet<Uuid> = existing.into_iter().map(|(id,)| id).collect();
    let known = |id: Option<Uuid>| id.filter(|id| existing.contains(id));
    sqlx::query(
        "INSERT INTO workspace (id, name, genre, style_id, import_dir, \
             import_collection_id, favourites_collection_id, target_collection_id, \
             sort_index, pinned, color, icon, source_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13) \
         ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name, genre = EXCLUDED.genre, \
             style_id = EXCLUDED.style_id, \
             import_dir = EXCLUDED.import_dir, \
             import_collection_id = EXCLUDED.import_collection_id, \
             favourites_collection_id = EXCLUDED.favourites_collection_id, \
             target_collection_id = EXCLUDED.target_collection_id, \
             source_id = EXCLUDED.source_id, \
             sort_index = EXCLUDED.sort_index, pinned = EXCLUDED.pinned, \
             color = EXCLUDED.color, icon = EXCLUDED.icon",
    )
    .bind(workspace.id)
    .bind(&workspace.name)
    .bind(settings.genre.as_deref())
    .bind(settings.style_id.as_deref())
    .bind(settings.import_dir.as_deref())
    .bind(known(settings.import_collection_id))
    .bind(known(settings.favourites_collection_id))
    .bind(known(settings.target_collection_id))
    .bind(workspace.sort_index)
    .bind(workspace.style.pinned)
    .bind(workspace.style.color.as_deref())
    .bind(workspace.style.icon.as_deref())
    .bind(settings.source_id)
    .execute(&mut **tx)
    .await?;
    // Upsert, not replace: a watched folder keeps the time it was last listed.
    sqlx::query("DELETE FROM workspace_folder WHERE workspace_id = $1 AND dir != ALL($2)")
        .bind(workspace.id)
        .bind(&workspace.folders)
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "INSERT INTO workspace_folder (workspace_id, dir, auto_import) \
         SELECT $1, dir, dir = ANY($3) FROM unnest($2::text[]) AS dir \
         ON CONFLICT (workspace_id, dir) DO UPDATE SET auto_import = EXCLUDED.auto_import",
    )
    .bind(workspace.id)
    .bind(&workspace.folders)
    .bind(&workspace.auto_import)
    .execute(&mut **tx)
    .await?;
    sqlx::query("DELETE FROM workspace_collection WHERE workspace_id = $1")
        .bind(workspace.id)
        .execute(&mut **tx)
        .await?;
    let named: Vec<Uuid> = workspace
        .collections
        .iter()
        .copied()
        .filter(|id| existing.contains(id))
        .collect();
    sqlx::query(
        "INSERT INTO workspace_collection (workspace_id, collection_id) \
         SELECT $1, id FROM unnest($2::uuid[]) AS id ON CONFLICT DO NOTHING",
    )
    .bind(workspace.id)
    .bind(&named)
    .execute(&mut **tx)
    .await?;
    Ok(named.len())
}
