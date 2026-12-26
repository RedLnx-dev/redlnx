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

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::Serialize;
use sysinfo::Disks;
use uuid::Uuid;

use crate::collateral_path::{
    CollateralPlacement, collateral_dir_of, photo_denoise_plane_path, photo_folder,
    photo_retouch_fill_path, photo_sidecar_path,
};
use crate::collaterals::{
    Collateral, CollateralKind, SidecarRank, collaterals_with_xmp, destination_orphan_xmp,
    photo_sidecar_rank,
};
use crate::dedup::volume_key;
use crate::error::{CatalogError, Result};
use crate::fileops_journal::{FileOp, MovedFile};
use crate::raw_pairs::RawPair;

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
    plan_move_with_pairs(request, &[])
}

/// [`plan_move`] with RAW + JPEG/HEIC pair knowledge so shared XMP sidecars are
/// deduplicated before target-name claims run and orphan destination XMPs are
/// checked with pair ownership in mind.
pub fn plan_move_with_pairs(
    request: MovePlanRequest<'_>,
    pairs: &[RawPair],
) -> Result<FileOpsPlan> {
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

    let pair_info = pair_lookup(pairs);
    let mut outcomes = Vec::with_capacity(request.photos.len());
    for input in request.photos {
        let pair_has_higher_rank = pair_info
            .get(&input.asset_id)
            .is_some_and(|&(_, is_image)| is_image);
        outcomes.push(plan_one(
            input,
            destination,
            &request.volume.key,
            request.roots,
            request.placement,
            pair_has_higher_rank,
        )?);
    }
    dedup_pair_files(&mut outcomes, pairs);

    let mut photos = Vec::new();
    let mut refusals = Vec::new();
    let mut claimed = HashSet::new();
    let mut plain_xmp_owners = PlainXmpReservations::default();
    let mut ci_cache = HashMap::new();
    for planned in outcomes {
        match planned.and_then(|plan| {
            let folder = plan.target.parent().unwrap_or(destination);
            let ci = folder_case_insensitive_cached(folder, None, &mut ci_cache);
            claim_with_xmp(plan, &mut claimed, &mut plain_xmp_owners, ci, &pair_info)
        }) {
            Ok(plan) => photos.push(plan),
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

/// Map each paired asset id to `(partner_asset_id, is_image_side)`.
fn pair_lookup(pairs: &[RawPair]) -> HashMap<Uuid, (Uuid, bool)> {
    let mut map = HashMap::with_capacity(pairs.len() * 2);
    for pair in pairs {
        map.insert(pair.raw, (pair.image, false));
        map.insert(pair.image, (pair.raw, true));
    }
    map
}

/// Remove files already carried by a pair's RAW from its paired image before
/// target claims run, so a shared XMP never triggers a self-clash.
fn dedup_pair_files(outcomes: &mut [PhotoOutcome], pairs: &[RawPair]) {
    for pair in pairs {
        let raw_idx = outcomes
            .iter()
            .position(|outcome| outcome.as_ref().is_ok_and(|p| p.asset_id == pair.raw));
        let image_idx = outcomes
            .iter()
            .position(|outcome| outcome.as_ref().is_ok_and(|p| p.asset_id == pair.image));
        let (Some(raw_idx), Some(image_idx)) = (raw_idx, image_idx) else {
            continue;
        };
        let carried: HashSet<PathBuf> = outcomes[raw_idx]
            .as_ref()
            .expect("raw ok")
            .files
            .iter()
            .map(|file| normalized(&file.source))
            .collect();
        if let Ok(image_plan) = &mut outcomes[image_idx] {
            image_plan.files.retain(|file| {
                let shared = carried.contains(&normalized(&file.source));
                if shared {
                    image_plan.bytes = image_plan.bytes.saturating_sub(file_bytes(&file.source));
                }
                !shared
            });
        }
    }
}

#[derive(Default)]
struct PlainXmpReservations {
    /// `(normalized_folder, lowercase_stem)` -> `asset_id` of a CameraRaw/Dng
    /// photo that would take ownership of `<stem>.xmp` there.
    high_rank_photo: HashMap<(PathBuf, String), Uuid>,
    /// `(normalized_folder, lowercase_stem)` -> `(asset_id, target_xmp_path)` of
    /// a photo moving a plain `<stem>.xmp` there.
    plain_xmp_mover: HashMap<(PathBuf, String), (Uuid, PathBuf)>,
}

fn plain_stem_key(photo_target: &Path) -> Option<(PathBuf, String)> {
    let folder = photo_target.parent()?;
    let stem = photo_target.file_stem()?.to_string_lossy().to_lowercase();
    Some((normalized(folder), stem))
}

fn is_plain_xmp_for(xmp_target: &Path, photo_target: &Path) -> bool {
    let (Some(xmp_stem), Some(photo_stem)) = (xmp_target.file_stem(), photo_target.file_stem())
    else {
        return false;
    };
    xmp_target
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("xmp"))
        && xmp_stem
            .to_string_lossy()
            .eq_ignore_ascii_case(&photo_stem.to_string_lossy())
}

/// The file of `plan` that would land on a name an earlier photo of the same plan
/// already takes. The disk does not hold that name yet, so only the plan can see the
/// clash, and `fs::rename` would overwrite the first file with the second.
fn clash_with_claimed<'a>(
    plan: &'a PhotoPlan,
    claimed: &HashSet<PathBuf>,
    case_insensitive: bool,
) -> Option<&'a MovedFile> {
    plan.files
        .iter()
        .filter(|file| file.kind != CollateralKind::MaskRaster)
        .find(|file| claimed.contains(&claim_key(&file.target, case_insensitive)))
}

/// Takes the names `plan` lands on, or refuses it when an earlier photo of the
/// same plan has one of them or would hijack its plain `<stem>.xmp`.
fn claim_with_xmp(
    plan: PhotoPlan,
    claimed: &mut HashSet<PathBuf>,
    plain_xmp: &mut PlainXmpReservations,
    case_insensitive: bool,
    pair_info: &HashMap<Uuid, (Uuid, bool)>,
) -> PhotoOutcome {
    if let Some(file) = clash_with_claimed(&plan, claimed, case_insensitive) {
        return Err(PlanRefusal {
            asset_id: Some(plan.asset_id),
            reason: RefusalReason::TargetOccupied {
                source: file.source.clone(),
                target: file.target.clone(),
            },
        });
    }
    let partner_id = pair_info.get(&plan.asset_id).map(|&(partner, _)| partner);
    let rank = photo_sidecar_rank(&plan.target).unwrap_or(SidecarRank::Other);
    let moved_plain_xmp = plan.files.iter().find(|file| {
        file.kind == CollateralKind::Xmp && is_plain_xmp_for(&file.target, &plan.target)
    });

    if let Some(stem_key) = plain_stem_key(&plan.target) {
        if rank > SidecarRank::Other
            && let Some((owner_id, xmp_target)) = plain_xmp.plain_xmp_mover.get(&stem_key)
            && Some(*owner_id) != partner_id
        {
            return Err(PlanRefusal {
                asset_id: Some(plan.asset_id),
                reason: RefusalReason::TargetOccupied {
                    source: plan.source,
                    target: xmp_target.clone(),
                },
            });
        }
        if let Some(xmp_file) = moved_plain_xmp
            && let Some(&owner_id) = plain_xmp.high_rank_photo.get(&stem_key)
            && Some(owner_id) != partner_id
        {
            return Err(PlanRefusal {
                asset_id: Some(plan.asset_id),
                reason: RefusalReason::TargetOccupied {
                    source: xmp_file.source.clone(),
                    target: xmp_file.target.clone(),
                },
            });
        }
        if rank > SidecarRank::Other {
            plain_xmp
                .high_rank_photo
                .entry(stem_key.clone())
                .or_insert(plan.asset_id);
        }
        if let Some(xmp_file) = moved_plain_xmp {
            plain_xmp
                .plain_xmp_mover
                .entry(stem_key)
                .or_insert_with(|| (plan.asset_id, xmp_file.target.clone()));
        }
    }

    claimed.extend(
        plan.files
            .iter()
            .map(|file| claim_key(&file.target, case_insensitive)),
    );
    Ok(plan)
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
    pair_has_higher_rank: bool,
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

    let (collaterals, ambiguous_xmp) = collaterals_with_xmp(source, placement)?;
    if let Some(reason) = unmovable(&collaterals, source) {
        return refuse(reason);
    }
    if let Some(xmp) = ambiguous_xmp {
        return refuse(RefusalReason::TargetOccupied {
            source: xmp.clone(),
            target: xmp,
        });
    }

    let source_dir = collateral_dir_of(folder, placement);
    let target_dir = collateral_dir_of(destination, placement);
    let target_photo = destination.join(file_name(source)?);
    let mut files: Vec<MovedFile> = Vec::new();
    let mut bytes = 0u64;
    for collateral in collaterals.iter().filter(|entry| entry.exists) {
        let mut target = target_of(collateral, destination, &source_dir, &target_dir)?;
        if collateral.kind == CollateralKind::Xmp {
            target = landing_xmp(&target_photo, target, &collateral.path, &files);
        }
        // A raster's name is its content address: a taken name holds the same bytes.
        if collateral.kind != CollateralKind::MaskRaster && path_occupied(&target) {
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

    let moved_xmps: Vec<PathBuf> = files
        .iter()
        .filter(|file| file.kind == CollateralKind::Xmp)
        .map(|file| file.target.clone())
        .collect();
    let source_paths: Vec<PathBuf> = files.iter().map(|file| file.source.clone()).collect();
    if let Some(orphan) = destination_orphan_xmp(
        &target_photo,
        &moved_xmps,
        &source_paths,
        pair_has_higher_rank,
    ) {
        return refuse(RefusalReason::TargetOccupied {
            source: source.to_path_buf(),
            target: orphan,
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
        target: target_photo,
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
    plan_renames(&[request])
}

/// [`plan_rename`] for photos that each take a stem of their own, as one
/// operation. A name an earlier photo of the plan takes is occupied, and so is
/// one a later photo would leave: the operation is undone photo by photo.
pub fn plan_renames(requests: &[RenamePlanRequest<'_>]) -> Result<FileOpsPlan> {
    plan_renames_with_pairs(requests, &[])
}

/// [`plan_renames`] with RAW + JPEG/HEIC pair knowledge so shared XMP sidecars
/// are deduplicated before target claims run and orphan destination XMPs are
/// checked with pair ownership in mind.
pub fn plan_renames_with_pairs(
    requests: &[RenamePlanRequest<'_>],
    pairs: &[RawPair],
) -> Result<FileOpsPlan> {
    let pair_info = pair_lookup(pairs);
    let mut outcomes = Vec::new();
    for request in requests {
        let stem = request.stem;
        validate_rename_stem(stem)?;
        for input in request.photos {
            let pair_has_higher_rank = pair_info
                .get(&input.asset_id)
                .is_some_and(|&(_, is_image)| is_image);
            outcomes.push(rename_one(
                input,
                stem,
                request.roots,
                request.placement,
                pair_has_higher_rank,
            )?);
        }
    }
    dedup_pair_files(&mut outcomes, pairs);

    let mut photos = Vec::new();
    let mut refusals = Vec::new();
    let mut claimed = HashSet::new();
    let mut plain_xmp_owners = PlainXmpReservations::default();
    let mut ci_cache = HashMap::new();
    for planned in outcomes {
        match planned.and_then(|plan| {
            let folder = plan.target.parent().unwrap_or_else(|| Path::new(""));
            let ci = folder_case_insensitive_cached(folder, Some(&plan.source), &mut ci_cache);
            claim_with_xmp(plan, &mut claimed, &mut plain_xmp_owners, ci, &pair_info)
        }) {
            Ok(plan) => photos.push(plan),
            Err(refusal) => refusals.push(refusal),
        }
    }
    let folder = requests
        .iter()
        .flat_map(|request| request.photos)
        .next()
        .and_then(|input| input.photo_path.parent())
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let mut plan = plan_of(&folder, photos, refusals, None);
    plan.op = FileOp::Rename;
    Ok(plan)
}

const WINDOWS_RESERVED: &[&str] = &[
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

fn is_illegal_name_char(ch: char) -> bool {
    matches!(
        ch,
        '\0'..='\x1f' | '\x7f' | '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
    )
}

/// Enforce cross-platform filename safety rules (illegal/control characters,
/// trailing dots or spaces, dot segments, and Windows reserved device names)
/// on the backend boundary as well as in the UI.
pub fn validate_rename_stem(stem: &str) -> Result<()> {
    if stem.is_empty()
        || stem == "."
        || stem == ".."
        || stem.trim() != stem
        || stem.ends_with('.')
        || stem.chars().any(is_illegal_name_char)
    {
        return Err(CatalogError::Invalid(format!(
            "not a usable file name: {stem:?}"
        )));
    }
    let base = stem.split('.').next().unwrap_or("").trim_end();
    if WINDOWS_RESERVED
        .iter()
        .any(|reserved| base.eq_ignore_ascii_case(reserved))
    {
        return Err(CatalogError::Invalid(format!(
            "not a usable file name (reserved name): {stem:?}"
        )));
    }
    Ok(())
}

fn exceeds_path_limits(file_name: &str, full_path: &Path) -> bool {
    let full_text = full_path.to_string_lossy();
    #[cfg(windows)]
    {
        let name_units = file_name.encode_utf16().count();
        let full_units = full_text.encode_utf16().count();
        let extended = full_text.starts_with(r"\\?\");
        name_units > 255 || (!extended && full_units > 259)
    }
    #[cfg(target_os = "macos")]
    {
        file_name.len() > 255 || full_text.len() >= 1024
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        file_name.len() > 255 || full_text.len() >= 4096
    }
}

fn validate_rename_lengths(renamed: &Path, stem: &str, moved_targets: &[PathBuf]) -> Result<()> {
    let name = file_name(renamed)?.to_string_lossy();
    let longest_name = format!("{name}.rlxfill");
    let longest_in_folder = renamed.with_file_name(&longest_name);
    if exceeds_path_limits(&longest_name, &longest_in_folder) {
        return Err(CatalogError::Invalid(format!(
            "not a usable file name (name or path too long): {stem:?}"
        )));
    }
    for target in moved_targets {
        let target_name = file_name(target)?.to_string_lossy();
        if exceeds_path_limits(&target_name, target) {
            return Err(CatalogError::Invalid(format!(
                "not a usable file name (collateral path too long): {stem:?}"
            )));
        }
    }
    Ok(())
}

fn rename_one(
    input: &PlanInput,
    stem: &str,
    roots: &[PathBuf],
    placement: &CollateralPlacement,
    pair_has_higher_rank: bool,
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

    let (collaterals, ambiguous_xmp) = collaterals_with_xmp(source, placement)?;
    if let Some(reason) = unmovable(&collaterals, source) {
        return refuse(reason);
    }
    if let Some(xmp) = ambiguous_xmp {
        return refuse(RefusalReason::TargetOccupied {
            source: xmp.clone(),
            target: xmp,
        });
    }
    let mut files: Vec<MovedFile> = Vec::new();
    let mut bytes = 0u64;
    for collateral in collaterals.iter().filter(|entry| entry.exists) {
        let mut target = renamed_collateral(collateral, source, &renamed, placement)?;
        if collateral.kind == CollateralKind::Xmp {
            target = landing_xmp(&renamed, target, &collateral.path, &files);
        }
        // Rasters live in a folder-wide store keyed by content: nothing to rename.
        if target == collateral.path {
            continue;
        }
        // A case-only rename on a case-insensitive volume points at the same
        // directory entry and is carried through a journaled temp hop.
        if path_occupied(&target) && !same_directory_entry(&collateral.path, &target) {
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

    let moved_targets: Vec<PathBuf> = files.iter().map(|file| file.target.clone()).collect();
    validate_rename_lengths(&renamed, stem, &moved_targets)?;

    let moved_xmps: Vec<PathBuf> = files
        .iter()
        .filter(|file| file.kind == CollateralKind::Xmp)
        .map(|file| file.target.clone())
        .collect();
    let source_paths: Vec<PathBuf> = files.iter().map(|file| file.source.clone()).collect();
    if let Some(orphan) =
        destination_orphan_xmp(&renamed, &moved_xmps, &source_paths, pair_has_higher_rank)
    {
        return refuse(RefusalReason::TargetOccupied {
            source: source.to_path_buf(),
            target: orphan,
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

/// Where the XMP at `held`, named `named`, goes with the photo that lands at `photo`: under the
/// name that photo reads there and no other does. Of two sidecars of one photo
/// (`carried` holds what is placed already) the second keeps the name it had.
pub(crate) fn landing_xmp(
    photo: &Path,
    named: PathBuf,
    held: &Path,
    carried: &[MovedFile],
) -> PathBuf {
    let landing = redlnx_xmp::landing_sidecar(photo, named.clone(), held);
    let taken = carried
        .iter()
        .any(|file| file.target == landing || file.source == landing);
    if taken { named } else { landing }
}

/// Where a collateral goes when its photo takes a new name: re-derived from
/// the naming rule that produced it, so the renamed photo finds it again.
pub(crate) fn renamed_collateral(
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

/// True when any directory entry (including a dangling symlink) occupies `path`.
pub(crate) fn path_occupied(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

#[cfg(unix)]
fn file_identity(path: &Path) -> Option<(u64, u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::symlink_metadata(path).ok()?;
    Some((meta.dev(), meta.ino(), meta.nlink()))
}

#[cfg(windows)]
fn file_identity(path: &Path) -> Option<(u64, u64, u64)> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, CreateFileW, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        GetFileInformationByHandle, OPEN_EXISTING,
    };

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: `wide` is NUL-terminated; desired access 0 queries metadata without opening data.
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return None;
    }
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: `handle` is open and `info` is valid for writes.
    let ok = unsafe { GetFileInformationByHandle(handle, &mut info) };
    // SAFETY: `handle` is closed once.
    unsafe { CloseHandle(handle) };
    if ok == 0 {
        return None;
    }
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    if info.dwVolumeSerialNumber == 0 && index == 0 {
        return None;
    }
    Some((
        u64::from(info.dwVolumeSerialNumber),
        index,
        u64::from(info.nNumberOfLinks),
    ))
}

#[cfg(not(any(unix, windows)))]
fn file_identity(_path: &Path) -> Option<(u64, u64, u64)> {
    None
}

/// The volume of the file at `path` and its place there, which a rename keeps.
pub(crate) fn entry_of(path: &Path) -> Option<(u64, u64)> {
    file_identity(path).map(|(volume, index, _)| (volume, index))
}

/// True when `a` and `b` live in the same folder and resolve to the exact same
/// directory entry (e.g. differing only by case on NTFS/APFS or Unicode
/// normalization on APFS/HFS+), rather than two distinct hardlinks.
pub(crate) fn same_directory_entry(a: &Path, b: &Path) -> bool {
    let (Some(pa), Some(pb)) = (a.parent(), b.parent()) else {
        return false;
    };
    if pa != pb && normalized(pa) != normalized(pb) {
        return false;
    }
    let (Some((va, ia, la)), Some((vb, ib, lb))) = (file_identity(a), file_identity(b)) else {
        return false;
    };
    if va != vb || ia != ib {
        return false;
    }
    if la == 1 && lb == 1 {
        return true;
    }
    match (a.file_name(), b.file_name()) {
        (Some(na), Some(nb)) => {
            na.to_string_lossy().to_lowercase() == nb.to_string_lossy().to_lowercase()
        }
        _ => false,
    }
}

fn toggle_name_case(name: &str) -> Option<String> {
    let lower = name.to_lowercase();
    if lower != name {
        return Some(lower);
    }
    let upper = name.to_uppercase();
    if upper != name {
        return Some(upper);
    }
    None
}

/// Read-only probe of whether `dir`'s volume matches filenames case-insensitively.
/// Writes nothing; falls back to platform defaults if no cased entry exists yet.
pub fn folder_case_insensitive(dir: &Path, sample_file: Option<&Path>) -> bool {
    let probe = |entry: &Path| -> Option<bool> {
        let name = entry.file_name()?.to_string_lossy();
        let toggled = toggle_name_case(&name)?;
        let alt = dir.join(toggled);
        if !path_occupied(&alt) {
            return Some(false);
        }
        Some(same_directory_entry(entry, &alt))
    };
    if let Some(sample) = sample_file
        && sample.parent() == Some(dir)
        && path_occupied(sample)
        && let Some(result) = probe(sample)
    {
        return result;
    }
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            if let Some(result) = probe(&entry.path()) {
                return result;
            }
        }
    }
    cfg!(any(windows, target_os = "macos"))
}

fn folder_case_insensitive_cached(
    dir: &Path,
    sample_file: Option<&Path>,
    cache: &mut HashMap<PathBuf, bool>,
) -> bool {
    let key = normalized(dir);
    if let Some(&value) = cache.get(&key) {
        return value;
    }
    let value = folder_case_insensitive(dir, sample_file);
    cache.insert(key, value);
    value
}

fn claim_key(path: &Path, case_insensitive: bool) -> PathBuf {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return normalized(path);
    };
    let parent_key = normalized(parent);
    let leaf = name.to_string_lossy();
    if case_insensitive {
        parent_key.join(leaf.to_lowercase())
    } else {
        parent_key.join(leaf.as_ref())
    }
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
