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

//! The RedLnx work an imported folder carries (decision
//! `catalog-portable-folder`). The scan finds it and names the incoming
//! workspaces that clash with one here, for the user to decide; the job adopts
//! it once its photos are in the catalog: collections and workspaces merged as
//! a workspace import merges them, Cull saves and copies taken in, history
//! brought along. A photo the catalog already holds keeps its develop when it
//! has one here; the incoming one becomes an External step.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use redlnx_catalog::folder_work::{
    FolderWork, WorkspaceClash, read_folder_work, workspace_clashes,
};
use redlnx_catalog::{
    CollateralPlacement, IncomingDevelop, Store, canonical_path_of, merge_sidecar,
    photo_sidecar_path,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::import_manifest::{ImportItemState, ImportManifest};

/// What a scan found: the before-import step shows it, the UI asks about the
/// clashes.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportWork {
    pub folders: usize,
    pub collections: usize,
    pub workspaces: usize,
    /// Incoming workspaces named like one made here: fused only when the start
    /// request lists their `incomingId` in `mergeWorkspaces`.
    pub clashes: Vec<WorkspaceClash>,
}

/// The job's share of the scan.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ImportWorkPlan {
    pub(super) folders: Vec<String>,
    /// Incoming workspace → the local one it folds into.
    pub(super) fuse: HashMap<Uuid, Uuid>,
    /// Copy / Move: the folder the photos land in, which the adopted
    /// workspaces name in place of the one they came from.
    pub(super) destination: Option<String>,
}

/// What the job adopted.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportWorkReport {
    pub collections: usize,
    pub members: usize,
    pub workspaces: usize,
    pub cull_choices: u64,
    pub copies: usize,
    pub developed_here_too: usize,
    pub error: Option<String>,
}

/// The work under the scan's inputs: every folder from an input down to a
/// photo folder is looked at, since a workspace copy sits in the folder it
/// names, which may hold only subfolders.
pub(super) fn find_work(inputs: &[PathBuf], photo_folders: &BTreeSet<PathBuf>) -> Vec<FolderWork> {
    let roots: Vec<&Path> = inputs
        .iter()
        .filter(|input| input.is_dir())
        .map(PathBuf::as_path)
        .collect();
    let mut folders: BTreeSet<PathBuf> = roots.iter().map(|root| root.to_path_buf()).collect();
    for folder in photo_folders {
        let mut current = Some(folder.as_path());
        while let Some(dir) = current {
            if !folders.insert(dir.to_path_buf())
                || !roots
                    .iter()
                    .any(|root| dir != *root && dir.starts_with(root))
            {
                break;
            }
            current = dir.parent();
        }
    }
    folders
        .iter()
        .filter_map(|folder| read_folder_work(folder))
        .collect()
}

pub(super) fn summary(work: &[FolderWork]) -> ImportWork {
    let workspaces: Vec<_> = work
        .iter()
        .flat_map(|found| found.workspaces.iter().cloned())
        .collect();
    let distinct = |ids: Vec<Uuid>| ids.into_iter().collect::<HashSet<_>>().len();
    ImportWork {
        folders: work.len(),
        collections: distinct(
            work.iter()
                .flat_map(|found| found.collections.iter().map(|file| file.id))
                .collect(),
        ),
        workspaces: distinct(workspaces.iter().map(|file| file.workspace.id).collect()),
        clashes: workspace_clashes(&super::library_collections::collections_dir(), &workspaces),
    }
}

/// The plan a start request makes of the scan's work and its answers.
pub(super) fn plan(
    work: &[FolderWork],
    merge_workspaces: &[String],
    destination: Option<&Path>,
) -> ImportWorkPlan {
    let fuse = summary(work)
        .clashes
        .into_iter()
        .filter(|clash| {
            merge_workspaces
                .iter()
                .any(|id| id.parse::<Uuid>().ok() == Some(clash.incoming_id))
        })
        .map(|clash| (clash.incoming_id, clash.local_id))
        .collect();
    ImportWorkPlan {
        folders: work
            .iter()
            .map(|found| found.folder.to_string_lossy().into_owned())
            .collect(),
        fuse,
        destination: destination.map(canonical_path_of),
    }
}

/// Where an imported photo is in this catalog now.
struct Landed {
    path: String,
    fingerprint: Option<String>,
    /// Set for a photo the catalog already held, which the job skipped.
    held: Option<Uuid>,
}

/// Adopt the work the job's folders carry. Runs on the import worker once the
/// last batch is committed; a failure leaves the imported photos standing.
pub(super) fn adopt_work(
    runtime: &tokio::runtime::Runtime,
    pool: &redlnx_catalog::PgPool,
    placement: &CollateralPlacement,
    manifest: &ImportManifest,
) -> ImportWorkReport {
    let mut report = ImportWorkReport::default();
    if let Err(error) = runtime.block_on(adopt(pool, placement, manifest, &mut report)) {
        tracing::warn!(%error, "import: the folder's RedLnx work was not all adopted");
        report.error = Some(error);
    }
    report
}

async fn adopt(
    pool: &redlnx_catalog::PgPool,
    placement: &CollateralPlacement,
    manifest: &ImportManifest,
    report: &mut ImportWorkReport,
) -> Result<(), String> {
    let beside = CollateralPlacement::BesidePhotos;
    let folders: HashSet<&Path> = manifest
        .items
        .iter()
        .filter_map(|item| Path::new(&item.source).parent())
        .collect();
    let carrying: HashSet<&Path> = folders
        .into_iter()
        .filter(|folder| {
            redlnx_catalog::collateral_path::collateral_dir_of(folder, &beside).is_dir()
        })
        .collect();
    if carrying.is_empty() && manifest.work.folders.is_empty() {
        return Ok(());
    }
    let store = Store::new(pool.clone())
        .with_collections_dir(Some(super::library_collections::collections_dir()))
        .with_folder_work(placement.clone());
    let landed = landed(&store, manifest).await?;
    for item in &manifest.items {
        let source = Path::new(&item.source);
        if !source
            .parent()
            .is_some_and(|folder| carrying.contains(folder))
        {
            continue;
        }
        let Some(here) = landed.get(&canonical_path_of(source)) else {
            continue;
        };
        let incoming = photo_sidecar_path(source, &beside).map_err(|error| error.to_string())?;
        if !incoming.is_file() {
            continue;
        }
        let photo = Path::new(&here.path);
        let sidecar = photo_sidecar_path(photo, placement).map_err(|error| error.to_string())?;
        match here.held {
            None => {
                merge_sidecar(&incoming, &sidecar).map_err(|error| error.to_string())?;
                take_photo(&store, photo, &sidecar, report).await?;
            }
            Some(_) if photo == source => {}
            Some(asset_id) => {
                take_held_photo(
                    &store, pool, source, photo, asset_id, &incoming, &sidecar, report,
                )
                .await?;
            }
        }
    }
    let mut collections = Vec::new();
    let mut workspaces = Vec::new();
    for folder in &manifest.work.folders {
        let Some(found) = read_folder_work(Path::new(folder)) else {
            continue;
        };
        for mut file in found.collections {
            for member in file.members.iter_mut().chain(file.cover.as_mut()) {
                let Some(name) = Path::new(&member.path_hint).file_name() else {
                    continue;
                };
                if let Some(here) = landed.get(&canonical_path_of(&found.folder.join(name))) {
                    member.path_hint = here.path.clone();
                    if member.fingerprint.is_none() {
                        member.fingerprint = here.fingerprint.clone();
                    }
                }
            }
            collections.push(file);
        }
        for mut file in found.workspaces {
            // The folders it named are where the photos were; it names where
            // they are now. A watch belongs to the machine that set it.
            if !file.workspace.folders.is_empty() {
                file.workspace.folders = vec![
                    manifest
                        .work
                        .destination
                        .clone()
                        .unwrap_or_else(|| canonical_path_of(&found.folder)),
                ];
            }
            file.workspace.auto_import.clear();
            workspaces.push(file);
        }
    }
    if !collections.is_empty() {
        let (count, ingested) = store
            .adopt_collection_files(collections)
            .await
            .map_err(|error| error.to_string())?;
        report.collections = count;
        report.members = ingested.members;
    }
    if !workspaces.is_empty() {
        report.workspaces = store
            .adopt_workspace_files(workspaces, &manifest.work.fuse)
            .await
            .map_err(|error| error.to_string())?
            .len();
    }
    tracing::info!(?report, "import adopted the folder's RedLnx work");
    Ok(())
}

/// Each imported photo where it is in this catalog now, by its source path:
/// the target of a registered one, the live file of the asset a skipped
/// duplicate matched.
async fn landed(
    store: &Store,
    manifest: &ImportManifest,
) -> Result<HashMap<String, Landed>, String> {
    let fingerprint_of = |item: &super::import_manifest::ImportManifestItem| {
        item.fingerprint
            .as_deref()
            .and_then(redlnx_common::fingerprint::parse_fingerprint)
    };
    let skipped: Vec<Vec<u8>> = manifest
        .items
        .iter()
        .filter(|item| item.state == ImportItemState::Skipped)
        .filter_map(fingerprint_of)
        .collect();
    let matches = store
        .matching_fingerprints(&skipped)
        .await
        .map_err(|error| error.to_string())?;
    let assets: Vec<Uuid> = matches
        .values()
        .copied()
        .chain(
            manifest
                .items
                .iter()
                .filter_map(|item| item.existing_asset_id),
        )
        .collect();
    let mut live: HashMap<Uuid, String> = HashMap::new();
    for target in store
        .catalog_file_targets(&assets)
        .await
        .map_err(|error| error.to_string())?
    {
        if Path::new(&target.path).is_file() {
            live.entry(target.asset_id).or_insert(target.path);
        }
    }
    let mut landed = HashMap::new();
    for item in &manifest.items {
        let place = match item.state {
            ImportItemState::Registered => Landed {
                path: item.target.clone(),
                fingerprint: item.fingerprint.clone(),
                held: None,
            },
            ImportItemState::Skipped => {
                let Some(asset_id) = item
                    .existing_asset_id
                    .or_else(|| fingerprint_of(item).and_then(|fp| matches.get(&fp).copied()))
                else {
                    continue;
                };
                let Some(path) = live.get(&asset_id) else {
                    continue;
                };
                Landed {
                    path: path.clone(),
                    fingerprint: item.fingerprint.clone(),
                    held: Some(asset_id),
                }
            }
            ImportItemState::Pending => continue,
        };
        landed.insert(canonical_path_of(Path::new(&item.source)), place);
    }
    Ok(landed)
}

/// A photo whose sidecar is now the incoming one: its copies and Cull saves
/// join the index.
async fn take_photo(
    store: &Store,
    photo: &Path,
    sidecar: &Path,
    report: &mut ImportWorkReport,
) -> Result<(), String> {
    report.copies += store
        .project_sidecar_variants(photo)
        .await
        .map_err(|error| error.to_string())?;
    let records = redlnx_catalog::cull_choice::read_cull_records(sidecar)
        .map_err(|error| error.to_string())?;
    report.cull_choices += store
        .adopt_cull_records(&canonical_path_of(photo), &records)
        .await
        .map_err(|error| error.to_string())?;
    Ok(())
}

/// A photo the catalog already held. Never developed here (no develop, no
/// XMP): the incoming develop, history and copies become its own. Developed
/// here: it stays as it is, and a different incoming develop is an External
/// step. The Cull saves come in either way.
#[allow(clippy::too_many_arguments)]
async fn take_held_photo(
    store: &Store,
    pool: &redlnx_catalog::PgPool,
    source: &Path,
    photo: &Path,
    asset_id: Uuid,
    incoming: &Path,
    sidecar: &Path,
    report: &mut ImportWorkReport,
) -> Result<(), String> {
    let incoming_xmp = redlnx_xmp::existing_sidecar_path(source);
    let develop = incoming_xmp.as_deref().and_then(|xmp| {
        let redlnx_xmp::XmpLoadState::Parsed(adjustments) = redlnx_xmp::load_xmp(xmp) else {
            return None;
        };
        let modified = std::fs::metadata(xmp)
            .and_then(|meta| meta.modified())
            .ok()?;
        Some((
            *adjustments,
            chrono::DateTime::<chrono::Utc>::from(modified),
        ))
    });
    let taken = match develop {
        Some((adjustments, changed_at)) => store
            .take_incoming_develop(photo, adjustments, changed_at)
            .await
            .map_err(|error| error.to_string())?,
        None => IncomingDevelop::Same,
    };
    match taken {
        IncomingDevelop::Adopt => {
            redlnx_app::import_grading::prepare_import_grading(
                Some(source.to_path_buf()),
                photo.to_path_buf(),
                Default::default(),
            )
            .await?
            .index(pool, asset_id)
            .await?;
            merge_sidecar(incoming, sidecar).map_err(|error| error.to_string())?;
            return take_photo(store, photo, sidecar, report).await;
        }
        IncomingDevelop::External => report.developed_here_too += 1,
        IncomingDevelop::Same => {}
    }
    let records = redlnx_catalog::cull_choice::read_cull_records(incoming)
        .map_err(|error| error.to_string())?;
    if !records.is_empty() {
        redlnx_catalog::cull_choice::append_cull_records(sidecar, &records)
            .map_err(|error| error.to_string())?;
        report.cull_choices += store
            .adopt_cull_records(&canonical_path_of(photo), &records)
            .await
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}
