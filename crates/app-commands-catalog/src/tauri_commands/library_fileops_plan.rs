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

//! The read-only half of the file operations: `plan`.
//!
//! The guardrails and the plan shape live in `redlnx_catalog::fileops_plan`;
//! this layer supplies the inputs: the catalog's folders as the allow-list, the
//! placement setting, and the destination volume's free space.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use redlnx_catalog::fileops_plan::{
    folder_case_insensitive, plan_move_with_pairs, plan_renames_with_pairs, validate_rename_stem,
};
use redlnx_catalog::{
    CatalogFileTarget, DestinationChoice, DestinationVolume, FileOpsPlan, MovePlanRequest,
    PlanInput, RawPair, RenamePlanRequest, Store, bind_move_pairs, folder_move_totals, room_for,
};
use tauri::Manager;

use super::library::library_pool;

fn comparable_path(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    #[cfg(windows)]
    return PathBuf::from(absolute.to_string_lossy().replace('/', "\\").to_lowercase());
    #[cfg(not(windows))]
    absolute
}

/// Shell-owned containers are never movable. Their descendants remain legal:
/// a shoot on Desktop is user data, while Desktop itself anchors unrelated data
/// and application shortcuts that a library gesture must not carry away.
fn is_protected_folder(path: &Path) -> bool {
    if path.as_os_str().is_empty() || path.parent().is_none() {
        return true;
    }
    let source = comparable_path(path);
    if let Some(home) = dirs::home_dir().map(|path| comparable_path(&path))
        && (source == home || home.starts_with(&source))
    {
        return true;
    }
    let known = [
        dirs::desktop_dir(),
        dirs::document_dir(),
        dirs::download_dir(),
        dirs::picture_dir(),
        dirs::audio_dir(),
        dirs::video_dir(),
        dirs::public_dir(),
    ];
    if known
        .into_iter()
        .flatten()
        .any(|folder| source == comparable_path(&folder))
    {
        return true;
    }
    let system_roots = [
        "SystemRoot",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramData",
    ];
    if system_roots
        .into_iter()
        .filter_map(|name| std::env::var_os(name).map(PathBuf::from))
        .map(|folder| comparable_path(&folder))
        .any(|folder| source == folder || source.starts_with(folder))
    {
        return true;
    }
    std::env::var_os("PUBLIC")
        .map(PathBuf::from)
        .is_some_and(|folder| source == comparable_path(&folder))
}

/// This check also runs at apply time because commands are a trust boundary;
/// disabling a drag target in Svelte cannot protect direct IPC callers.
pub(super) fn ensure_movable_folder(path: &Path) -> Result<(), String> {
    if is_protected_folder(path) {
        return Err(format!("system folder cannot be moved: {}", path.display()));
    }
    if std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
        return Err(format!(
            "folder symlink cannot be moved: {}",
            path.display()
        ));
    }
    Ok(())
}

pub(super) fn ensure_folder_move_paths(source: &Path, destination: &Path) -> Result<(), String> {
    ensure_movable_folder(source)?;
    let source = comparable_path(source);
    let destination = comparable_path(destination);
    if destination == source || destination.starts_with(&source) {
        return Err("a folder cannot be moved into itself".to_string());
    }
    Ok(())
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderMovePlan {
    pub destination: String,
    pub same_volume: bool,
    pub photos: usize,
    pub files: usize,
    pub bytes: u64,
    pub destination_available_bytes: Option<u64>,
}

/// What to move: explicit assets, or every photo directly in a folder.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileOpsSelection {
    #[serde(default)]
    pub asset_ids: Vec<String>,
    #[serde(default)]
    pub directory: Option<String>,
}

pub(crate) fn plan_inputs(targets: &[CatalogFileTarget]) -> Vec<PlanInput> {
    targets
        .iter()
        .map(|target| PlanInput {
            asset_id: target.asset_id,
            photo_path: PathBuf::from(&target.path),
            content_fingerprint: target
                .content_fingerprint
                .as_deref()
                .map(redlnx_common::fingerprint::tag_fingerprint),
        })
        .collect()
}

/// The rows a selection names, and the RAW + JPEG pairs among them. A pair
/// moves as one photo, so naming either file brings the other.
pub(super) async fn selected_targets(
    store: &Store,
    selection: &FileOpsSelection,
) -> Result<(Vec<CatalogFileTarget>, Vec<RawPair>), String> {
    let (targets, pairs) = if let Some(directory) = &selection.directory {
        let targets = store
            .folder_file_targets(directory)
            .await
            .map_err(|error| error.to_string())?;
        let ids: Vec<_> = targets.iter().map(|target| target.asset_id).collect();
        let pairs = store
            .raw_pairs(&ids)
            .await
            .map_err(|error| error.to_string())?;
        (targets, pairs)
    } else {
        let ids = selection
            .asset_ids
            .iter()
            .map(|value| {
                value
                    .parse()
                    .map_err(|error| format!("bad asset id: {error}"))
            })
            .collect::<Result<Vec<_>, String>>()?;
        let (ids, pairs) = store
            .with_pair_partners(&ids)
            .await
            .map_err(|error| error.to_string())?;
        let targets = store
            .catalog_file_targets(&ids)
            .await
            .map_err(|error| error.to_string())?;
        (targets, pairs)
    };
    let named = |id| targets.iter().any(|target| target.asset_id == id);
    let pairs = pairs
        .into_iter()
        .filter(|pair| named(pair.raw) && named(pair.image))
        .collect();
    Ok((targets, pairs))
}

/// The plan and the rows it was built from. The apply needs both: the plan to
/// know what to carry, the rows to know which `file` id each photo repoints.
pub(super) struct PlannedMove {
    pub plan: FileOpsPlan,
    pub targets: Vec<CatalogFileTarget>,
    /// `(raw, image)` of every pair the plan carries whole.
    pub pairs: Vec<(uuid::Uuid, uuid::Uuid)>,
}

pub(super) async fn build_plan(
    app: &tauri::AppHandle,
    selection: &FileOpsSelection,
    destination: String,
    destination_chosen: bool,
) -> Result<PlannedMove, String> {
    if let Some(directory) = &selection.directory {
        ensure_movable_folder(Path::new(directory))?;
    }
    let placement = app
        .state::<crate::state::AppState>()
        .collateral_placement()?;
    let store = Store::new(library_pool().await?);
    let (targets, pairs) = selected_targets(&store, selection).await?;
    let roots: Vec<PathBuf> = store
        .folder_summary()
        .await
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|folder| PathBuf::from(folder.dir))
        .collect();

    let inputs = plan_inputs(&targets);
    let plan = tauri::async_runtime::spawn_blocking(move || {
        let destination = Path::new(&destination);
        super::folder_access::check_destination(destination)?;
        let mut plan = plan_move_with_pairs(
            MovePlanRequest {
                photos: &inputs,
                destination,
                destination_choice: if destination_chosen {
                    DestinationChoice::Chosen
                } else {
                    DestinationChoice::Derived
                },
                roots: &roots,
                placement: &placement,
                volume: &DestinationVolume::probe(destination),
            },
            &pairs,
        )
        .map_err(|error| error.to_string())?;
        bind_move_pairs(&mut plan, &pairs);
        Ok::<_, String>((plan, pairs))
    })
    .await
    .map_err(|error| format!("plan task failed: {error}"))??;
    let (plan, pairs) = plan;

    Ok(PlannedMove {
        plan,
        targets,
        pairs: pairs.iter().map(|pair| (pair.raw, pair.image)).collect(),
    })
}

/// A photo and the whole file name it is to take. The extension must be the
/// photo's own: it names the format, and a paired RAW or JPEG keeps its own.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoName {
    pub asset_id: String,
    pub name: String,
}

/// A photo as a rename finds it: under its own asset, the file of its pair
/// that takes the same name.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RenamablePhoto {
    pub asset_id: String,
    pub path: String,
    pub partner: Option<PhotoPartner>,
    pub on_disk: bool,
    /// Still to be fingerprinted: the rename would refuse it.
    pub indexing: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoPartner {
    pub asset_id: String,
    pub path: String,
}

#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RenameScope {
    pub photos: Vec<RenamablePhoto>,
    /// Every name in each folder of the photos, by the folder as the photos'
    /// paths spell it: what a new name can clash with.
    pub folders: HashMap<String, Vec<String>>,
    /// Whether each folder's volume matches filenames case-insensitively,
    /// keyed by the same folder string as `folders`.
    pub case_insensitive_folders: HashMap<String, bool>,
}

fn names_in(folder: &Path) -> Vec<String> {
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect()
}

/// What a rename of `asset_ids` has to reckon with, read once so the window
/// can answer every keystroke on its own. The apply checks again.
#[tauri::command]
pub async fn library_rename_scope(asset_ids: Vec<String>) -> Result<RenameScope, String> {
    let store = Store::new(library_pool().await?);
    let selection = FileOpsSelection {
        asset_ids,
        directory: None,
    };
    let (targets, pairs) = selected_targets(&store, &selection).await?;
    tauri::async_runtime::spawn_blocking(move || {
        let by_id: HashMap<uuid::Uuid, &CatalogFileTarget> = targets
            .iter()
            .map(|target| (target.asset_id, target))
            .collect();
        let mut partners = HashMap::new();
        for pair in &pairs {
            partners.insert(pair.raw, pair.image);
            partners.insert(pair.image, pair.raw);
        }
        let mut scope = RenameScope::default();
        for target in &targets {
            let photo = Path::new(&target.path);
            if let Some(folder) = photo.parent() {
                let key = folder.to_string_lossy().into_owned();
                scope
                    .folders
                    .entry(key.clone())
                    .or_insert_with(|| names_in(folder));
                scope
                    .case_insensitive_folders
                    .entry(key)
                    .or_insert_with(|| folder_case_insensitive(folder, Some(photo)));
            }
            let partner = partners
                .get(&target.asset_id)
                .and_then(|id| by_id.get(id).copied());
            scope.photos.push(RenamablePhoto {
                asset_id: target.asset_id.to_string(),
                path: target.path.clone(),
                partner: partner.map(|partner| PhotoPartner {
                    asset_id: partner.asset_id.to_string(),
                    path: partner.path.clone(),
                }),
                on_disk: photo.is_file(),
                indexing: target.content_fingerprint.is_none()
                    || partner.is_some_and(|partner| partner.content_fingerprint.is_none()),
            });
        }
        scope
    })
    .await
    .map_err(|error| format!("rename scope task failed: {error}"))
}

/// The plan for giving photos new names in their own folders. The two files of
/// a pair take one name: the RAW's, or the image's when the RAW was given none.
pub(super) async fn build_rename_plan(
    app: &tauri::AppHandle,
    names: &[PhotoName],
) -> Result<PlannedMove, String> {
    let placement = app
        .state::<crate::state::AppState>()
        .collateral_placement()?;
    let store = Store::new(library_pool().await?);
    let selection = FileOpsSelection {
        asset_ids: names.iter().map(|photo| photo.asset_id.clone()).collect(),
        directory: None,
    };
    let (targets, pairs) = selected_targets(&store, &selection).await?;
    let paths: HashMap<String, &CatalogFileTarget> = targets
        .iter()
        .map(|target| (target.asset_id.to_string(), target))
        .collect();
    let mut stems = HashMap::new();
    for PhotoName { asset_id, name } in names {
        let named = paths
            .get(asset_id)
            .ok_or_else(|| format!("photo not in the catalog: {asset_id}"))?;
        let current = Path::new(&named.path);
        let requested = Path::new(name);
        let same_extension = match (current.extension(), requested.extension()) {
            (Some(old), Some(new)) => old.eq_ignore_ascii_case(new),
            (None, None) => true,
            _ => false,
        };
        if !same_extension || requested.file_name() != Some(requested.as_os_str()) {
            return Err(format!(
                "not a valid new name for {}: {name}",
                current.display()
            ));
        }
        let stem = requested
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .ok_or_else(|| format!("not a valid new name: {name}"))?;
        validate_rename_stem(&stem).map_err(|error| error.to_string())?;
        stems.insert(named.asset_id, stem);
    }
    for pair in &pairs {
        let given = stems.get(&pair.raw).or_else(|| stems.get(&pair.image));
        if let Some(stem) = given.cloned() {
            stems.insert(pair.raw, stem.clone());
            stems.insert(pair.image, stem);
        }
    }
    let roots: Vec<PathBuf> = store
        .folder_summary()
        .await
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|folder| PathBuf::from(folder.dir))
        .collect();

    let inputs = plan_inputs(&targets);
    let (plan, pairs) = tauri::async_runtime::spawn_blocking(move || {
        let requests: Vec<RenamePlanRequest<'_>> = inputs
            .iter()
            .filter_map(|input| {
                Some(RenamePlanRequest {
                    photos: std::slice::from_ref(input),
                    stem: stems.get(&input.asset_id)?,
                    roots: &roots,
                    placement: &placement,
                })
            })
            .collect();
        let mut plan =
            plan_renames_with_pairs(&requests, &pairs).map_err(|error| error.to_string())?;
        bind_move_pairs(&mut plan, &pairs);
        Ok::<_, String>((plan, pairs))
    })
    .await
    .map_err(|error| format!("rename plan task failed: {error}"))??;

    Ok(PlannedMove {
        plan,
        targets,
        pairs: pairs.iter().map(|pair| (pair.raw, pair.image)).collect(),
    })
}

/// What moving `selection` into `destination` would do, and what it refuses,
/// for the confirmation dialog. Nothing is written.
#[tauri::command]
pub async fn library_fileops_plan(
    app: tauri::AppHandle,
    selection: FileOpsSelection,
    destination: String,
    destination_chosen: bool,
) -> Result<FileOpsPlan, String> {
    build_plan(&app, &selection, destination, destination_chosen)
        .await
        .map(|planned| planned.plan)
}

#[tauri::command]
pub async fn library_fileops_plan_folder(
    app: tauri::AppHandle,
    from: String,
    to: String,
) -> Result<FolderMovePlan, String> {
    let placement = app
        .state::<crate::state::AppState>()
        .collateral_placement()?;
    let source = PathBuf::from(&from);
    let destination = PathBuf::from(&to);
    let (totals, same_volume, destination_volume) =
        tauri::async_runtime::spawn_blocking(move || {
            ensure_folder_move_paths(&source, &destination)?;
            if destination.exists() {
                return Err(format!(
                    "destination already exists: {}",
                    destination.display()
                ));
            }
            super::folder_access::check_destination(&destination)?;
            let destination_volume = DestinationVolume::probe(&destination);
            let same_volume = DestinationVolume::probe(&source).key == destination_volume.key;
            let totals = folder_move_totals(&source, &destination, &placement)
                .map_err(|error| error.to_string())?;
            if !same_volume {
                room_for(totals.bytes, destination_volume.available_bytes)
                    .map_err(|error| error.to_string())?;
            }
            Ok::<_, String>((totals, same_volume, destination_volume))
        })
        .await
        .map_err(|error| format!("folder plan task failed: {error}"))??;
    let photos = Store::new(library_pool().await?)
        .folder_tree_file_targets(&from)
        .await
        .map_err(|error| error.to_string())?
        .len();
    Ok(FolderMovePlan {
        destination: to,
        same_volume,
        photos,
        files: totals.files,
        bytes: totals.bytes,
        destination_available_bytes: destination_volume.available_bytes,
    })
}
