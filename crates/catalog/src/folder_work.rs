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

//! The work a photo folder carries.
//! Beside the photos' sidecars, in `redlnx-edits-<Folder>/`,
//! sits a copy of every collection made in RedLnx that holds photos of the
//! folder, restricted to them (with its parent sets, so the subtree lands where
//! it was), and of every workspace that names the folder or one of those
//! collections, restricted the same way. Same formats and writers as the
//! catalog's own files: an import merges them like a workspace import does.
//!
//! The catalog's files stay canonical. A copy is written when the folder's
//! share of a collection or workspace changes — once per folder, never per
//! photo — and a copy that fails to write leaves the catalog edit standing.
//! Collections imported from an lrcat catalog stay with it, and nothing is
//! written into a photo folder when the collateral lives in the catalog.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use uuid::Uuid;

use crate::collateral_path::{CollateralPlacement, collateral_dir_of};
use crate::collection_file::{
    CollectionFile, CollectionKind, CollectionMember, PRIMARY_FILE_JOIN, collection_path,
    delete_collection_file, read_collection_file, scan_collection_dir, write_collection_file,
};
use crate::error::Result;
use crate::store::Store;
use crate::workspaces::{
    Workspace, WorkspaceFile, scan_workspace_dir, workspace_path, write_workspace_document,
};

/// A parent chain longer than this is a cycle in hand-edited files.
const MAX_DEPTH: usize = 64;

/// Collections that travel with their photos: the manual ones made in RedLnx.
fn carried(file: &CollectionFile) -> bool {
    file.kind == CollectionKind::Manual && file.origin == "native"
}

fn member_folder(member: &CollectionMember) -> Option<PathBuf> {
    Path::new(&member.path_hint).parent().map(Path::to_path_buf)
}

/// The members of `file` per photo folder, tombstones included: a deletion
/// travels so an import elsewhere does not bring the photo back.
fn shares(file: Option<&CollectionFile>) -> BTreeMap<PathBuf, Vec<&CollectionMember>> {
    let mut shares: BTreeMap<PathBuf, Vec<&CollectionMember>> = BTreeMap::new();
    for member in file.map(|file| file.members.as_slice()).unwrap_or_default() {
        if let Some(folder) = member_folder(member) {
            shares.entry(folder).or_default().push(member);
        }
    }
    shares
}

/// Everything but the members and the clock. Sibling order, pin, colour and
/// icon are excluded: they do not trigger a write to every folder, the copies
/// pick them up with the next change that does.
fn same_header(left: &CollectionFile, right: &CollectionFile) -> bool {
    left.name == right.name
        && left.parent_id == right.parent_id
        && left.origin == right.origin
        && left.source_refs == right.source_refs
        && left.kind == right.kind
        && left.query == right.query
        && left.cover == right.cover
}

/// `file` as the photo folder `folder` carries it.
fn share_in(file: &CollectionFile, folder: &Path) -> CollectionFile {
    let inside = |member: &&CollectionMember| member_folder(member).as_deref() == Some(folder);
    CollectionFile {
        schema_version: file.schema_version,
        id: file.id,
        name: file.name.clone(),
        parent_id: file.parent_id,
        origin: file.origin.clone(),
        source_refs: file.source_refs.clone(),
        kind: file.kind,
        updated_ts: file.updated_ts,
        members: file.members.iter().filter(inside).cloned().collect(),
        query: file.query.clone(),
        cover: file.cover.as_ref().filter(inside).cloned(),
        sort_index: file.sort_index,
        style: file.style.clone(),
    }
}

/// Write `file`'s share into the folder's copy directory, with the parent sets
/// it hangs from (read from the catalog's own files), or drop its copy.
fn carry_into(
    collections_dir: &Path,
    copy_dir: &Path,
    folder: &Path,
    id: Uuid,
    current: Option<&CollectionFile>,
) -> Result<()> {
    match current {
        Some(file) => {
            write_collection_file(copy_dir, &share_in(file, folder))?;
            let mut seen = HashSet::from([file.id]);
            let mut parent = file.parent_id;
            while let Some(parent_id) = parent {
                if !seen.insert(parent_id) || seen.len() > MAX_DEPTH {
                    break;
                }
                let Ok(above) = read_collection_file(&collection_path(collections_dir, parent_id))
                else {
                    break;
                };
                write_collection_file(copy_dir, &share_in(&above, folder))?;
                parent = above.parent_id;
            }
        }
        None => delete_collection_file(copy_dir, id)?,
    }
    settle_collections(copy_dir)
}

/// Keep in a copy directory only the collections holding a photo of the
/// folder and the sets above them.
fn settle_collections(copy_dir: &Path) -> Result<()> {
    let (copies, _) = scan_collection_dir(copy_dir);
    let parents: HashMap<Uuid, Option<Uuid>> = copies
        .iter()
        .map(|copy| (copy.id, copy.parent_id))
        .collect();
    let mut needed = HashSet::new();
    for copy in copies.iter().filter(|copy| !copy.members.is_empty()) {
        let mut next = Some(copy.id);
        while let Some(id) = next {
            if !needed.insert(id) {
                break;
            }
            next = parents.get(&id).copied().flatten();
        }
    }
    for copy in copies.iter().filter(|copy| !needed.contains(&copy.id)) {
        delete_collection_file(copy_dir, copy.id)?;
    }
    Ok(())
}

/// Make the folder's workspace copies match the catalog's workspaces: each one
/// naming the folder (or a folder above it) or a collection the folder now
/// carries, restricted to those; the rest go.
fn settle_workspaces(catalog: &[WorkspaceFile], folder: &Path, copy_dir: &Path) -> Result<()> {
    let (collections, _) = scan_collection_dir(copy_dir);
    let present: HashSet<Uuid> = collections.iter().map(|copy| copy.id).collect();
    let (existing, _) = scan_workspace_dir(copy_dir);
    let mut produced = HashSet::new();
    for file in catalog {
        let workspace = &file.workspace;
        let folders: Vec<String> = workspace
            .folders
            .iter()
            .filter(|dir| folder.starts_with(Path::new(dir.as_str())))
            .cloned()
            .collect();
        let named: Vec<Uuid> = workspace
            .collections
            .iter()
            .filter(|id| present.contains(id))
            .copied()
            .collect();
        if folders.is_empty() && named.is_empty() {
            continue;
        }
        let share = WorkspaceFile {
            schema_version: file.schema_version,
            updated_ts: file.updated_ts,
            workspace: Workspace {
                auto_import: workspace
                    .auto_import
                    .iter()
                    .filter(|dir| folders.contains(*dir))
                    .cloned()
                    .collect(),
                folders,
                collections: named,
                ..workspace.clone()
            },
        };
        produced.insert(workspace.id);
        // The catalog file's clock moves on every write of the workspace; a
        // copy with the same content stays as it is.
        let current = existing.iter().any(|copy| {
            copy.schema_version == share.schema_version && copy.workspace == share.workspace
        });
        if !current {
            write_workspace_document(copy_dir, &share)?;
        }
    }
    for stale in existing
        .iter()
        .filter(|copy| !produced.contains(&copy.workspace.id))
    {
        std::fs::remove_file(workspace_path(copy_dir, stale.workspace.id))?;
    }
    Ok(())
}

/// The work a folder brought: the collection and workspace copies in its
/// `redlnx-edits-<Folder>/`.
#[derive(Debug, Clone)]
pub struct FolderWork {
    pub folder: PathBuf,
    pub collections: Vec<CollectionFile>,
    pub workspaces: Vec<WorkspaceFile>,
}

/// The copies `folder` carries; `None` when it carries none.
pub fn read_folder_work(folder: &Path) -> Option<FolderWork> {
    let copy_dir = collateral_dir_of(folder, &CollateralPlacement::BesidePhotos);
    if !copy_dir.is_dir() {
        return None;
    }
    let (collections, _) = scan_collection_dir(&copy_dir);
    let (workspaces, _) = scan_workspace_dir(&copy_dir);
    (!collections.is_empty() || !workspaces.is_empty()).then(|| FolderWork {
        folder: folder.to_path_buf(),
        collections,
        workspaces,
    })
}

/// An incoming workspace named like a local one but with another id: they
/// fuse only if the user confirms.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceClash {
    pub incoming_id: Uuid,
    pub local_id: Uuid,
    pub name: String,
}

/// The clashes between `incoming` workspaces and the catalog's own.
pub fn workspace_clashes(
    collections_dir: &Path,
    incoming: &[WorkspaceFile],
) -> Vec<WorkspaceClash> {
    let (local, _) = scan_workspace_dir(collections_dir);
    let key = |name: &str| name.trim().to_lowercase();
    let mut clashes: Vec<WorkspaceClash> = Vec::new();
    for file in incoming {
        let incoming = &file.workspace;
        if local.iter().any(|own| own.workspace.id == incoming.id)
            || clashes.iter().any(|clash| clash.incoming_id == incoming.id)
        {
            continue;
        }
        if let Some(own) = local
            .iter()
            .find(|own| key(&own.workspace.name) == key(&incoming.name))
        {
            clashes.push(WorkspaceClash {
                incoming_id: incoming.id,
                local_id: own.workspace.id,
                name: own.workspace.name.clone(),
            });
        }
    }
    clashes
}

impl Store {
    /// The catalog's collections directory when this store carries work into
    /// the photo folders and `dir` is that directory.
    fn carry_dir(&self, dir: Option<&Path>) -> Option<PathBuf> {
        let own = self.collections_dir.as_deref()?;
        (self.carry_work
            && self.collateral == CollateralPlacement::BesidePhotos
            && dir.is_none_or(|dir| dir == own))
        .then(|| own.to_path_buf())
    }

    /// Canonical write of one collection file, then its copies in the photo
    /// folders whose share of it changed.
    pub(crate) async fn write_collection(&self, dir: &Path, file: &CollectionFile) -> Result<()> {
        let carry = self.carry_dir(Some(dir)).filter(|_| carried(file));
        let previous = carry
            .as_ref()
            .and_then(|dir| read_collection_file(&collection_path(dir, file.id)).ok());
        write_collection_file(dir, file)?;
        if let Some(dir) = carry {
            self.carry_collection(&dir, previous.as_ref(), Some(file))
                .await;
        }
        Ok(())
    }

    /// Canonical delete of one collection file, then of its folder copies.
    pub(crate) async fn delete_collection(&self, dir: &Path, id: Uuid) -> Result<()> {
        let carry = self.carry_dir(Some(dir));
        let previous = carry
            .as_ref()
            .and_then(|dir| read_collection_file(&collection_path(dir, id)).ok())
            .filter(carried);
        delete_collection_file(dir, id)?;
        if let (Some(dir), Some(previous)) = (carry, previous) {
            self.carry_collection(&dir, Some(&previous), None).await;
        }
        Ok(())
    }

    async fn carry_collection(
        &self,
        collections_dir: &Path,
        previous: Option<&CollectionFile>,
        current: Option<&CollectionFile>,
    ) {
        let Some(id) = current.or(previous).map(|file| file.id) else {
            return;
        };
        let before = shares(previous);
        let after = shares(current);
        let header_moved = match (previous, current) {
            (Some(previous), Some(current)) => !same_header(previous, current),
            _ => true,
        };
        let mut touched: BTreeSet<PathBuf> = before
            .keys()
            .chain(after.keys())
            .filter(|folder| header_moved || before.get(*folder) != after.get(*folder))
            .cloned()
            .collect();
        // A set's own copies sit beside its children's photos.
        if header_moved {
            match self.carried_member_folders(&[id], 1).await {
                Ok(folders) => touched.extend(folders),
                Err(error) => tracing::warn!(%id, %error, "folder work: subtree folders unread"),
            }
        }
        let collections_dir = collections_dir.to_path_buf();
        let current = current.cloned();
        // Folder I/O, possibly on a NAS: on the blocking pool, the catalog's
        // workspaces read once for every folder.
        let carried = tokio::task::spawn_blocking(move || {
            let (catalog, _) = scan_workspace_dir(&collections_dir);
            for folder in touched.into_iter().filter(|folder| folder.is_dir()) {
                let copy_dir = collateral_dir_of(&folder, &CollateralPlacement::BesidePhotos);
                let carried =
                    carry_into(&collections_dir, &copy_dir, &folder, id, current.as_ref())
                        .and_then(|()| settle_workspaces(&catalog, &folder, &copy_dir));
                if let Err(error) = carried {
                    tracing::warn!(folder = %folder.display(), %error, "folder work: collection copy not written");
                }
            }
        })
        .await;
        if let Err(error) = carried {
            tracing::warn!(%id, %error, "folder work: collection copy task failed");
        }
    }

    /// After a workspace file changed: its copies in the folders it names and
    /// in the folders of its carried collections, before and after.
    pub(crate) async fn carry_workspace(
        &self,
        previous: Option<&Workspace>,
        current: Option<&Workspace>,
    ) {
        let Some(collections_dir) = self.carry_dir(None) else {
            return;
        };
        let named = previous.into_iter().chain(current);
        let mut folders: BTreeSet<PathBuf> = named
            .clone()
            .flat_map(|workspace| workspace.folders.iter().map(PathBuf::from))
            .collect();
        let roots: Vec<Uuid> = named
            .flat_map(|workspace| workspace.collections.iter().copied())
            .collect();
        match self.carried_member_folders(&roots, 0).await {
            Ok(found) => folders.extend(found),
            Err(error) => tracing::warn!(%error, "folder work: workspace folders unread"),
        }
        let settled = tokio::task::spawn_blocking(move || {
            let (catalog, _) = scan_workspace_dir(&collections_dir);
            for folder in folders.into_iter().filter(|folder| folder.is_dir()) {
                let copy_dir = collateral_dir_of(&folder, &CollateralPlacement::BesidePhotos);
                if let Err(error) = settle_workspaces(&catalog, &folder, &copy_dir) {
                    tracing::warn!(folder = %folder.display(), %error, "folder work: workspace copy not written");
                }
            }
        })
        .await;
        if let Err(error) = settled {
            tracing::warn!(%error, "folder work: workspace copy task failed");
        }
    }

    /// The photo folders of the members of the carried collections at least
    /// `min_depth` below `roots`.
    async fn carried_member_folders(
        &self,
        roots: &[Uuid],
        min_depth: i32,
    ) -> Result<BTreeSet<PathBuf>> {
        if roots.is_empty() {
            return Ok(BTreeSet::new());
        }
        let paths: Vec<(String,)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT DISTINCT f.path FROM collection_closure cc \
             JOIN collection c ON c.id = cc.descendant \
             JOIN collection_member cm ON cm.collection_id = c.id \
             JOIN asset a ON a.id = cm.asset_id {PRIMARY_FILE_JOIN} \
             WHERE cc.ancestor = ANY($1) AND cc.depth >= $2 \
               AND c.kind = 'manual' AND c.origin = 'native'"
        )))
        .bind(roots)
        .bind(min_depth)
        .fetch_all(&self.pool)
        .await?;
        Ok(paths
            .iter()
            .filter_map(|(path,)| Path::new(path).parent().map(Path::to_path_buf))
            .collect())
    }
}
