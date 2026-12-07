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

//! Selective lrcat import manifest and union-scope projection.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use redlnx_interop::lrcat::{LrcatImageRecord, LrcatSnapshot};

use crate::error::{CatalogError, Result};

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LrcatImportScope {
    #[serde(default)]
    pub folder_ids: Vec<String>,
    #[serde(default)]
    pub collection_ids: Vec<i64>,
}

impl LrcatImportScope {
    pub fn is_all(&self) -> bool {
        self.folder_ids.is_empty() && self.collection_ids.is_empty()
    }
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LrcatFolderNode {
    pub id: String,
    pub parent_id: Option<String>,
    pub name: String,
    pub path: String,
    pub photo_count: usize,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LrcatCollectionNode {
    pub id: i64,
    pub parent_id: Option<i64>,
    pub name: String,
    pub photo_count: usize,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LrcatImportManifest {
    pub path: String,
    pub label: String,
    pub total_photos: usize,
    pub folders: Vec<LrcatFolderNode>,
    pub collections: Vec<LrcatCollectionNode>,
    pub history: super::history::LrcatHistoryPreflight,
}

pub fn inspect_lrcat(path: &Path) -> Result<LrcatImportManifest> {
    let history = super::history::inspect_lrcat_history(path)?;
    let snapshot =
        redlnx_interop::lrcat::load_catalog_snapshot(path).map_err(CatalogError::LrcatRead)?;
    Ok(manifest_from_snapshot(path, &snapshot, history))
}

pub(crate) fn manifest_from_snapshot(
    path: &Path,
    snapshot: &LrcatSnapshot,
    history: super::history::LrcatHistoryPreflight,
) -> LrcatImportManifest {
    LrcatImportManifest {
        path: path.to_string_lossy().into_owned(),
        label: super::source::source_label(path),
        total_photos: snapshot
            .images
            .iter()
            .filter(|image| image.master_image.is_none())
            .count(),
        folders: folder_nodes(&snapshot.images),
        collections: collection_nodes(snapshot),
        history,
    }
}

fn normalized_parent_path(raw_path: &str) -> Option<String> {
    let normalized = raw_path.trim().replace('\\', "/");
    let (parent, _) = normalized.rsplit_once('/')?;
    let parent = parent.trim_end_matches('/');
    (!parent.is_empty()).then(|| parent.to_string())
}

fn path_name(path: &str) -> String {
    path.rsplit('/')
        .find(|part| !part.trim().is_empty())
        .unwrap_or("Folder")
        .to_string()
}

fn parent_folder_path(path: &str) -> Option<String> {
    let (parent, _) = path.trim_end_matches('/').rsplit_once('/')?;
    let parent = parent.trim_end_matches('/');
    (!parent.is_empty() && !parent.ends_with(':')).then(|| parent.to_string())
}

fn master_local_id(image: &LrcatImageRecord) -> i64 {
    image.master_image.unwrap_or(image.image_id)
}

fn hierarchy_ids_with_ancestors(
    nodes: &[(i64, Option<i64>, String)],
    direct_ids: impl IntoIterator<Item = i64>,
) -> HashSet<i64> {
    let parents: HashMap<i64, Option<i64>> =
        nodes.iter().map(|(id, parent, _)| (*id, *parent)).collect();
    let mut retained: HashSet<i64> = direct_ids.into_iter().collect();
    let mut frontier: Vec<i64> = retained.iter().copied().collect();
    while let Some(id) = frontier.pop() {
        if let Some(parent) = parents.get(&id).copied().flatten()
            && retained.insert(parent)
        {
            frontier.push(parent);
        }
    }
    retained
}

fn folder_nodes(images: &[LrcatImageRecord]) -> Vec<LrcatFolderNode> {
    let mut actual_id_by_path = HashMap::<String, String>::new();
    let mut direct_by_path = HashMap::<String, HashSet<i64>>::new();
    for image in images.iter().filter(|image| image.master_image.is_none()) {
        let (Some(id), Some(path)) = (
            image.folder_external_id.as_ref(),
            image.raw_path.as_deref().and_then(normalized_parent_path),
        ) else {
            continue;
        };
        actual_id_by_path
            .entry(path.to_lowercase())
            .or_insert_with(|| id.clone());
        direct_by_path
            .entry(path)
            .or_default()
            .insert(image.image_id);
    }

    let mut all_paths: HashSet<String> = direct_by_path.keys().cloned().collect();
    for path in direct_by_path.keys() {
        let mut current = parent_folder_path(path);
        while let Some(parent) = current {
            all_paths.insert(parent.clone());
            current = parent_folder_path(&parent);
        }
    }
    let id_by_path: HashMap<String, String> = all_paths
        .iter()
        .map(|path| {
            let key = path.to_lowercase();
            let id = actual_id_by_path
                .get(&key)
                .cloned()
                .unwrap_or_else(|| format!("derived-path:{key}"));
            (key, id)
        })
        .collect();
    let path_by_id: HashMap<String, String> = all_paths
        .into_iter()
        .map(|path| (id_by_path[&path.to_lowercase()].clone(), path))
        .collect();
    let direct: HashMap<String, HashSet<i64>> = direct_by_path
        .into_iter()
        .map(|(path, photos)| (id_by_path[&path.to_lowercase()].clone(), photos))
        .collect();
    let parent_by_id: HashMap<String, Option<String>> = path_by_id
        .iter()
        .map(|(id, path)| {
            let parent = parent_folder_path(path)
                .and_then(|parent| id_by_path.get(&parent.to_lowercase()))
                .cloned();
            (id.clone(), parent)
        })
        .collect();

    let mut subtree = direct.clone();
    for (id, photos) in &direct {
        let mut current = parent_by_id.get(id).and_then(Clone::clone);
        let mut visited = HashSet::new();
        while let Some(parent) = current {
            if !visited.insert(parent.clone()) {
                break;
            }
            subtree
                .entry(parent.clone())
                .or_default()
                .extend(photos.iter().copied());
            current = parent_by_id.get(&parent).and_then(Clone::clone);
        }
    }

    let mut nodes: Vec<LrcatFolderNode> = path_by_id
        .into_iter()
        .map(|(id, path)| LrcatFolderNode {
            parent_id: parent_by_id.get(&id).and_then(Clone::clone),
            name: path_name(&path),
            photo_count: subtree.get(&id).map_or(0, HashSet::len),
            id,
            path,
        })
        .collect();
    nodes.sort_by_key(|node| node.path.to_lowercase());
    nodes
}

fn collection_nodes(snapshot: &LrcatSnapshot) -> Vec<LrcatCollectionNode> {
    let parent_by_id: HashMap<i64, Option<i64>> = snapshot
        .collection_tree
        .collections
        .iter()
        .map(|(id, parent, _)| (*id, *parent))
        .collect();
    let image_by_id: HashMap<i64, &LrcatImageRecord> = snapshot
        .images
        .iter()
        .map(|image| (image.image_id, image))
        .collect();
    let mut photos = HashMap::<i64, HashSet<i64>>::new();
    for (collection_id, image_id) in &snapshot.collection_tree.memberships {
        let Some(image) = image_by_id.get(image_id) else {
            continue;
        };
        let master = master_local_id(image);
        let mut current = Some(*collection_id);
        let mut visited = HashSet::new();
        while let Some(id) = current {
            if !visited.insert(id) {
                break;
            }
            photos.entry(id).or_default().insert(master);
            current = parent_by_id.get(&id).copied().flatten();
        }
    }

    snapshot
        .collection_tree
        .collections
        .iter()
        .map(|(id, parent_id, name)| LrcatCollectionNode {
            id: *id,
            parent_id: *parent_id,
            name: name.clone(),
            photo_count: photos.get(id).map_or(0, HashSet::len),
        })
        .collect()
}

pub(crate) fn apply_scope(
    mut snapshot: LrcatSnapshot,
    scope: &LrcatImportScope,
) -> Result<LrcatSnapshot> {
    if scope.is_all() {
        return Ok(snapshot);
    }

    let selected_folders: HashSet<&str> = scope.folder_ids.iter().map(String::as_str).collect();
    let selected_collections: HashSet<i64> = scope.collection_ids.iter().copied().collect();
    let folder_manifest = folder_nodes(&snapshot.images);
    let selected_folder_paths: Vec<String> = folder_manifest
        .iter()
        .filter(|folder| selected_folders.contains(folder.id.as_str()))
        .map(|folder| folder.path.to_lowercase())
        .collect();

    let parent_by_collection: HashMap<i64, Option<i64>> = snapshot
        .collection_tree
        .collections
        .iter()
        .map(|(id, parent, _)| (*id, *parent))
        .collect();
    let image_by_id: HashMap<i64, &LrcatImageRecord> = snapshot
        .images
        .iter()
        .map(|image| (image.image_id, image))
        .collect();
    let mut selected_masters = HashSet::new();

    for image in snapshot
        .images
        .iter()
        .filter(|image| image.master_image.is_none())
    {
        let in_folder = image
            .raw_path
            .as_deref()
            .and_then(normalized_parent_path)
            .map(|path| path.to_lowercase())
            .is_some_and(|path| {
                selected_folder_paths.iter().any(|selected| {
                    path == *selected
                        || path
                            .strip_prefix(selected)
                            .is_some_and(|rest| rest.starts_with('/'))
                })
            });
        if in_folder {
            selected_masters.insert(image.image_id);
        }
    }

    for (collection_id, image_id) in &snapshot.collection_tree.memberships {
        let mut current = Some(*collection_id);
        let mut included = false;
        let mut visited = HashSet::new();
        while let Some(id) = current {
            if !visited.insert(id) {
                break;
            }
            if selected_collections.contains(&id) {
                included = true;
                break;
            }
            current = parent_by_collection.get(&id).copied().flatten();
        }
        if included && let Some(image) = image_by_id.get(image_id) {
            selected_masters.insert(master_local_id(image));
        }
    }

    if selected_masters.is_empty() {
        return Err(CatalogError::Invalid(
            "the selected Lightroom scope contains no photos".to_string(),
        ));
    }

    let selected_image_ids: HashSet<i64> = snapshot
        .images
        .iter()
        .filter(|image| selected_masters.contains(&master_local_id(image)))
        .map(|image| image.image_id)
        .collect();
    snapshot
        .images
        .retain(|image| selected_image_ids.contains(&image.image_id));
    snapshot
        .develop_records
        .retain(|record| selected_image_ids.contains(&record.image_id));
    snapshot
        .keyword_tree
        .memberships
        .retain(|(image_id, _)| selected_image_ids.contains(image_id));
    let retained_keywords = hierarchy_ids_with_ancestors(
        &snapshot.keyword_tree.keywords,
        snapshot
            .keyword_tree
            .memberships
            .iter()
            .map(|(_, keyword_id)| *keyword_id),
    );
    snapshot
        .keyword_tree
        .keywords
        .retain(|(id, _, _)| retained_keywords.contains(id));
    snapshot
        .collection_tree
        .memberships
        .retain(|(_, image_id)| selected_image_ids.contains(image_id));
    let retained_collections = hierarchy_ids_with_ancestors(
        &snapshot.collection_tree.collections,
        snapshot
            .collection_tree
            .memberships
            .iter()
            .map(|(collection_id, _)| *collection_id),
    );
    snapshot
        .collection_tree
        .collections
        .retain(|(id, _, _)| retained_collections.contains(id));
    for stack in &mut snapshot.stacks {
        stack
            .members
            .retain(|(image_id, _)| selected_image_ids.contains(image_id));
    }
    snapshot.stacks.retain(|stack| !stack.members.is_empty());
    Ok(snapshot)
}
