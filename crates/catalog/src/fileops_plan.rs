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

//! What a file operation would do, and what it refuses. Writes nothing.
//!
//! Refusals cover the silent-loss cases: an unregistered path, a symlink, a copy
//! that does not fit, a taken target name (`fs::rename` overwrites). The
//! allow-list is derived from the catalog's own folders
//! ([`crate::store::Store::folder_summary`]), never a blacklist.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::Serialize;
use sysinfo::Disks;
use uuid::Uuid;

use crate::collateral_path::{
    CollateralPlacement, collateral_dir_of, photo_denoise_plane_path, photo_folder,
    photo_retouch_fill_path, photo_sidecar_path,
};
use crate::collaterals::{Collateral, CollateralKind, collaterals_of};
use crate::dedup::volume_key;
use crate::error::{CatalogError, Result};
use crate::fileops_journal::{FileOp, MovedFile};

/// Where the destination came from. A folder the user picked is legal anywhere
/// writable; one the app derived (a drop target, a rename) must stay inside the
/// catalog's roots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DestinationChoice {
    Chosen,
    Derived,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanInput {
    pub asset_id: Uuid,
    pub photo_path: PathBuf,
    /// `blake3:<hex>` when the backfill has reached the photo.
    pub content_fingerprint: Option<String>,
}

/// A warning short of a refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PlanConstraint {
    /// Until the backfill reaches it, a photo is keyed by path in collection
    /// files and sidecars: it waits for the fingerprint, or its path hints move
    /// with it.
    MissingFingerprint,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "reason", rename_all = "camelCase")]
pub enum RefusalReason {
    SourceOutsideRoots {
        path: PathBuf,
    },
    DestinationOutsideRoots {
        path: PathBuf,
    },
    SourceIsSymlink {
        path: PathBuf,
    },
    SourceMissing {
        path: PathBuf,
    },
    AlreadyAtDestination {
        path: PathBuf,
    },
    TargetOccupied {
        source: PathBuf,
        target: PathBuf,
    },
    /// The RAW or the JPEG/HEIC of a pair stays because the other one cannot go.
    PairPartnerRefused {
        path: PathBuf,
    },
    #[serde(rename_all = "camelCase")]
    NotEnoughSpace {
        needed_bytes: u64,
        available_bytes: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanRefusal {
    /// Absent for a refusal about the operation as a whole.
    pub asset_id: Option<Uuid>,
    #[serde(flatten)]
    pub reason: RefusalReason,
}

/// One photo's share of the operation. The fields line up with
/// [`crate::fileops_journal::PhotoRecord`]: the plan is what gets journalled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoPlan {
    pub asset_id: Uuid,
    pub content_fingerprint: Option<String>,
    pub source: PathBuf,
    pub target: PathBuf,
    pub files: Vec<MovedFile>,
    /// A same-volume move is a rename: instant, and it needs no free space.
    pub same_volume: bool,
    pub bytes: u64,
    pub constraints: Vec<PlanConstraint>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanTotals {
    pub photos: usize,
    pub files: usize,
    pub bytes_to_move: u64,
    /// None when no mounted volume claims the destination; the space refusal
    /// never fires on an unknown.
    pub destination_available_bytes: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileOpsPlan {
    pub op: FileOp,
    pub destination: PathBuf,
    pub photos: Vec<PhotoPlan>,
    pub refusals: Vec<PlanRefusal>,
    pub totals: PlanTotals,
}

/// Which disk would receive the photos and how much room it has, passed in as
/// data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DestinationVolume {
    pub key: String,
    /// None when no mounted volume claims the destination: an unknown, and an
    /// unknown never refuses.
    pub available_bytes: Option<u64>,
}

impl DestinationVolume {
    /// The destination need not exist yet: its nearest existing ancestor
    /// answers for it.
    pub fn probe(destination: &Path) -> Self {
        let anchor = existing_ancestor(destination).unwrap_or_else(|| destination.to_path_buf());
        // The list only fails on a platform sysinfo does not support: no disks.
        let available_bytes = Disks::new_with_refreshed_list()
            .iter()
            .flatten()
            .filter(|disk| anchor.starts_with(disk.mount_point()))
            .max_by_key(|disk| disk.mount_point().as_os_str().len())
            .map(|disk| disk.available_space());
        Self {
            key: volume_key(&anchor),
            available_bytes,
        }
    }
}

pub struct MovePlanRequest<'a> {
    pub photos: &'a [PlanInput],
    pub destination: &'a Path,
    pub destination_choice: DestinationChoice,
    /// Every directory the catalog holds photos in.
    pub roots: &'a [PathBuf],
    pub placement: &'a CollateralPlacement,
    pub volume: &'a DestinationVolume,
}

pub fn plan_move(request: MovePlanRequest<'_>) -> Result<FileOpsPlan> {
    let destination = request.destination;
    let available_bytes = request.volume.available_bytes;
    if request.destination_choice == DestinationChoice::Derived
        && !under_any_root(destination, request.roots)
    {
        return Ok(plan_of(
            destination,
            Vec::new(),
            vec![PlanRefusal {
                asset_id: None,
                reason: RefusalReason::DestinationOutsideRoots {
                    path: destination.to_path_buf(),
                },
            }],
            available_bytes,
        ));
    }

    let mut photos = Vec::new();
    let mut refusals = Vec::new();
    let mut claimed = HashSet::new();
    for input in request.photos {
        match plan_one(
            input,
            destination,
            &request.volume.key,
            request.roots,
            request.placement,
        )? {
            Ok(plan) => match clash_with_claimed(&plan, &claimed) {
                Some(file) => refusals.push(PlanRefusal {
                    asset_id: Some(plan.asset_id),
                    reason: RefusalReason::TargetOccupied {
                        source: file.source.clone(),
                        target: file.target.clone(),
                    },
                }),
                None => {
                    claim_targets(&plan, &mut claimed);
                    photos.push(plan);
                }
            },
            Err(refusal) => refusals.push(refusal),
        }
    }

    // Only a crossing needs room: a same-volume rename consumes none.
    let needed: u64 = photos
        .iter()
        .filter(|photo| !photo.same_volume)
        .map(|photo| photo.bytes)
        .sum();
    if let Some(available) = available_bytes
        && needed > available
    {
        refusals.push(PlanRefusal {
            asset_id: None,
            reason: RefusalReason::NotEnoughSpace {
                needed_bytes: needed,
                available_bytes: available,
            },
        });
        photos.retain(|photo| photo.same_volume);
    }

    Ok(plan_of(destination, photos, refusals, available_bytes))
}

/// The file of `plan` that would land on a name an earlier photo of the same plan
/// already takes. The disk does not hold that name yet, so only the plan can see the
/// clash, and `fs::rename` would overwrite the first file with the second.
fn clash_with_claimed<'a>(
    plan: &'a PhotoPlan,
    claimed: &HashSet<PathBuf>,
) -> Option<&'a MovedFile> {
    plan.files
        .iter()
        .filter(|file| file.kind != CollateralKind::MaskRaster)
        .find(|file| claimed.contains(&normalized(&file.target)))
}

fn claim_targets(plan: &PhotoPlan, claimed: &mut HashSet<PathBuf>) {
    claimed.extend(plan.files.iter().map(|file| normalized(&file.target)));
}

fn plan_of(
    destination: &Path,
    photos: Vec<PhotoPlan>,
    refusals: Vec<PlanRefusal>,
    available_bytes: Option<u64>,
) -> FileOpsPlan {
    let totals = PlanTotals {
        photos: photos.len(),
        files: photos.iter().map(|photo| photo.files.len()).sum(),
        bytes_to_move: photos.iter().map(|photo| photo.bytes).sum(),
        destination_available_bytes: available_bytes,
    };
    FileOpsPlan {
        op: FileOp::Move,
        destination: destination.to_path_buf(),
        photos,
        refusals,
        totals,
    }
}

type PhotoOutcome = std::result::Result<PhotoPlan, PlanRefusal>;

fn plan_one(
    input: &PlanInput,
    destination: &Path,
    destination_volume: &str,
    roots: &[PathBuf],
    placement: &CollateralPlacement,
) -> Result<PhotoOutcome> {
    let source = input.photo_path.as_path();
    let refuse = |reason| {
        Ok(Err(PlanRefusal {
            asset_id: Some(input.asset_id),
            reason,
        }))
    };

    if !under_any_root(source, roots) {
        return refuse(RefusalReason::SourceOutsideRoots {
            path: source.to_path_buf(),
        });
    }
    let folder = photo_folder(source)?;
    if normalized(folder) == normalized(destination) {
        return refuse(RefusalReason::AlreadyAtDestination {
            path: source.to_path_buf(),
        });
    }

    let collaterals = collaterals_of(source, placement)?;
    if let Some(reason) = unmovable(&collaterals, source) {
        return refuse(reason);
    }

    let source_dir = collateral_dir_of(folder, placement);
    let target_dir = collateral_dir_of(destination, placement);
    let mut files = Vec::new();
    let mut bytes = 0u64;
    for collateral in collaterals.iter().filter(|entry| entry.exists) {
        let target = target_of(collateral, destination, &source_dir, &target_dir)?;
        // A raster's name is its content address: a taken name holds the same bytes.
        if collateral.kind != CollateralKind::MaskRaster && target.exists() {
            return refuse(RefusalReason::TargetOccupied {
                source: collateral.path.clone(),
                target,
            });
        }
        bytes += file_bytes(&collateral.path);
        files.push(MovedFile {
            kind: collateral.kind,
            source: collateral.path.clone(),
            target,
        });
    }

    let constraints = match input.content_fingerprint {
        Some(_) => Vec::new(),
        None => vec![PlanConstraint::MissingFingerprint],
    };
    Ok(Ok(PhotoPlan {
        asset_id: input.asset_id,
        content_fingerprint: input.content_fingerprint.clone(),
        source: source.to_path_buf(),
        target: destination.join(file_name(source)?),
        files,
        same_volume: volume_key(folder) == destination_volume,
        bytes,
        constraints,
    }))
}

/// Why a photo's files cannot be carried at all, whatever the operation.
fn unmovable(collaterals: &[Collateral], source: &Path) -> Option<RefusalReason> {
    // Present or not: a dangling symlink is still a link, and never followed.
    if let Some(link) = collaterals.iter().find(|entry| is_symlink(&entry.path)) {
        return Some(RefusalReason::SourceIsSymlink {
            path: link.path.clone(),
        });
    }
    if !collaterals
        .iter()
        .any(|entry| entry.kind == CollateralKind::Photo && entry.exists)
    {
        return Some(RefusalReason::SourceMissing {
            path: source.to_path_buf(),
        });
    }
    None
}

pub struct RenamePlanRequest<'a> {
    pub photos: &'a [PlanInput],
    /// The new name without its extension. Each photo keeps its own extension,
    /// so a RAW and the JPEG paired with it take the same new stem.
    pub stem: &'a str,
    /// Every directory the catalog holds photos in.
    pub roots: &'a [PathBuf],
    pub placement: &'a CollateralPlacement,
}

/// Rename photos in their own folder, carrying every collateral under the new
/// name. Same refusals as a move; a name that is already taken is a
/// `TargetOccupied`, because `fs::rename` would overwrite it.
pub fn plan_rename(request: RenamePlanRequest<'_>) -> Result<FileOpsPlan> {
    let stem = request.stem;
    if stem.is_empty()
        || stem == "."
        || stem == ".."
        || stem.contains(['/', '\\', '\0'])
        || stem.trim() != stem
    {
        return Err(CatalogError::Invalid(format!(
            "not a usable file name: {stem:?}"
        )));
    }
    let mut photos = Vec::new();
    let mut refusals = Vec::new();
    for input in request.photos {
        match rename_one(input, stem, request.roots, request.placement)? {
            Ok(plan) => photos.push(plan),
            Err(refusal) => refusals.push(refusal),
        }
    }
    let folder = request
        .photos
        .first()
        .and_then(|input| input.photo_path.parent())
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let mut plan = plan_of(&folder, photos, refusals, None);
    plan.op = FileOp::Rename;
    Ok(plan)
}

fn rename_one(
    input: &PlanInput,
    stem: &str,
    roots: &[PathBuf],
    placement: &CollateralPlacement,
) -> Result<PhotoOutcome> {
    let source = input.photo_path.as_path();
    let refuse = |reason| {
        Ok(Err(PlanRefusal {
            asset_id: Some(input.asset_id),
            reason,
        }))
    };

    if !under_any_root(source, roots) {
        return refuse(RefusalReason::SourceOutsideRoots {
            path: source.to_path_buf(),
        });
    }
    let mut name = std::ffi::OsString::from(stem);
    if let Some(extension) = source.extension() {
        name.push(".");
        name.push(extension);
    }
    let renamed = photo_folder(source)?.join(name);
    if renamed == source {
        return refuse(RefusalReason::AlreadyAtDestination {
            path: source.to_path_buf(),
        });
    }

    let collaterals = collaterals_of(source, placement)?;
    if let Some(reason) = unmovable(&collaterals, source) {
        return refuse(reason);
    }
    let mut files = Vec::new();
    let mut bytes = 0u64;
    for collateral in collaterals.iter().filter(|entry| entry.exists) {
        let target = renamed_collateral(collateral, source, &renamed, placement)?;
        // Rasters live in a folder-wide store keyed by content: nothing to rename.
        if target == collateral.path {
            continue;
        }
        if target.exists() {
            return refuse(RefusalReason::TargetOccupied {
                source: collateral.path.clone(),
                target,
            });
        }
        bytes += file_bytes(&collateral.path);
        files.push(MovedFile {
            kind: collateral.kind,
            source: collateral.path.clone(),
            target,
        });
    }

    let constraints = match input.content_fingerprint {
        Some(_) => Vec::new(),
        None => vec![PlanConstraint::MissingFingerprint],
    };
    Ok(Ok(PhotoPlan {
        asset_id: input.asset_id,
        content_fingerprint: input.content_fingerprint.clone(),
        source: source.to_path_buf(),
        target: renamed,
        files,
        same_volume: true,
        bytes,
        constraints,
    }))
}

/// Where a collateral goes when its photo takes a new name: re-derived from
/// the naming rule that produced it, so the renamed photo finds it again.
fn renamed_collateral(
    collateral: &Collateral,
    source: &Path,
    renamed: &Path,
    placement: &CollateralPlacement,
) -> Result<PathBuf> {
    match collateral.kind {
        CollateralKind::Photo => Ok(renamed.to_path_buf()),
        CollateralKind::Xmp => Ok(renamed_xmp(&collateral.path, source, renamed)),
        CollateralKind::Sidecar => photo_sidecar_path(renamed, placement),
        CollateralKind::DenoisePlane => photo_denoise_plane_path(renamed, placement),
        CollateralKind::RetouchFill => photo_retouch_fill_path(renamed, placement),
        CollateralKind::MaskRaster => Ok(collateral.path.clone()),
    }
}

/// `DSC.RAF.xmp` follows the photo's whole name and `DSC.xmp` its stem; the
/// renamed sidecar keeps the convention it was found in.
pub fn renamed_xmp(xmp: &Path, source: &Path, renamed: &Path) -> PathBuf {
    let text = |name: Option<&std::ffi::OsStr>| name.map(|n| n.to_string_lossy().into_owned());
    let name = text(xmp.file_name()).unwrap_or_default();
    let swapped = [
        (text(source.file_name()), text(renamed.file_name())),
        (text(source.file_stem()), text(renamed.file_stem())),
    ]
    .into_iter()
    .find_map(|(old, new)| {
        Some(format!(
            "{}{}",
            new?,
            strip_prefix_ascii_case(&name, &old?)?
        ))
    });
    xmp.with_file_name(
        swapped.unwrap_or_else(|| format!("{}.xmp", text(renamed.file_name()).unwrap_or_default())),
    )
}

/// XMP names match their photo regardless of ASCII case on every filesystem
/// the sidecar resolver accepts, so the prefix is matched the same way.
fn strip_prefix_ascii_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

/// The photo and its XMP sit beside each other in the destination folder; the
/// sidecar and the rasters keep their position inside the collateral directory,
/// which both placements re-derive from the folder that holds it.
fn target_of(
    collateral: &Collateral,
    destination: &Path,
    source_dir: &Path,
    target_dir: &Path,
) -> Result<PathBuf> {
    match collateral.kind {
        CollateralKind::Photo | CollateralKind::Xmp => {
            Ok(destination.join(file_name(&collateral.path)?))
        }
        CollateralKind::Sidecar
        | CollateralKind::MaskRaster
        | CollateralKind::DenoisePlane
        | CollateralKind::RetouchFill => {
            let relative = collateral.path.strip_prefix(source_dir).map_err(|_| {
                CatalogError::Invalid(format!(
                    "collateral outside its own directory: {}",
                    collateral.path.display()
                ))
            })?;
            Ok(target_dir.join(relative))
        }
    }
}

fn file_name(path: &Path) -> Result<&std::ffi::OsStr> {
    path.file_name()
        .ok_or_else(|| CatalogError::Invalid(format!("path has no file name: {}", path.display())))
}

pub(crate) fn file_bytes(path: &Path) -> u64 {
    std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0)
}

fn is_symlink(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
}

fn existing_ancestor(path: &Path) -> Option<PathBuf> {
    path.ancestors()
        .find(|candidate| candidate.is_dir())
        .map(Path::to_path_buf)
}

pub(crate) fn under_any_root(path: &Path, roots: &[PathBuf]) -> bool {
    let path = normalized(path);
    roots.iter().any(|root| path.starts_with(normalized(root)))
}

/// One spelling for comparing paths: the catalog's separator, and on Windows
/// one case, because the filesystem there matches without regard to it.
pub(crate) fn normalized(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let text = crate::path_text::canonical_path_of(&absolute);
    #[cfg(windows)]
    let text = text.to_lowercase();
    PathBuf::from(text)
}

/// Exercise the OS access check, including ACLs, read-only mounts and macOS
/// privacy restrictions. A permission bit alone cannot answer this question.
pub fn check_destination_writable(destination: &Path) -> std::io::Result<()> {
    let mut directory = destination;
    loop {
        match std::fs::metadata(directory) {
            Ok(metadata) if metadata.is_dir() => break,
            Ok(_) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::NotADirectory,
                    "destination is not a folder",
                ));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                directory = directory.parent().ok_or(error)?;
            }
            Err(error) => return Err(error),
        }
    }
    tempfile::Builder::new()
        .prefix(".redlnx-access-")
        .tempfile_in(directory)?
        .close()
}
