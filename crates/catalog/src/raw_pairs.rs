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

//! A RAW and the JPEG or HEIC the camera wrote beside it are one photo: a stack
//! with the RAW on top. Nothing stores "pair": a stack is one when it holds a
//! RAW and a single camera image with the RAW's name in the RAW's folder, so the
//! stack tables, their views and their badge carry it as any other stack.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use redlnx_common::media::RAW_EXTENSIONS;
use sqlx::PgPool;
use uuid::Uuid;

use crate::Store;
use crate::collaterals::CollateralKind;
use crate::error::Result;
use crate::fileops_plan::{FileOpsPlan, PlanRefusal, RefusalReason, file_bytes};
use crate::fileops_trash::DeletePlan;
use crate::path_text::canonical_path_of;

/// Capture instants of one shot, RAW and camera image, differ by rounding only.
const SAME_SHOT_MS: i64 = 2_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PairSide {
    Raw,
    Image(&'static str),
}

fn side(extension: &str) -> Option<PairSide> {
    let extension = extension.to_ascii_lowercase();
    match extension.as_str() {
        "jpg" | "jpeg" => Some(PairSide::Image("raw_jpeg")),
        "heic" | "heif" => Some(PairSide::Image("raw_heic")),
        raw if RAW_EXTENSIONS.contains(&raw) => Some(PairSide::Raw),
        _ => None,
    }
}

/// `(folder, lowercase stem, side)` of a catalog path or a disk path.
fn split(path: &str) -> Option<(&str, String, PairSide)> {
    let cut = path.rfind(['/', '\\'])?;
    let (folder, name) = (&path[..cut], &path[cut + 1..]);
    let (stem, extension) = name.rsplit_once('.')?;
    Some((folder, stem.to_lowercase(), side(extension)?))
}

fn same_folder(left: &str, right: &str) -> bool {
    if cfg!(windows) {
        left.to_lowercase() == right.to_lowercase()
    } else {
        left == right
    }
}

/// `raw_jpeg` or `raw_heic` when `top` and `member` are a RAW and its camera
/// image: same folder, same name, nothing else decides.
pub fn pair_role(top: &str, member: &str) -> Option<&'static str> {
    let (top_folder, top_stem, top_side) = split(top)?;
    let (member_folder, member_stem, member_side) = split(member)?;
    match (top_side, member_side) {
        (PairSide::Raw, PairSide::Image(role))
            if top_stem == member_stem && same_folder(top_folder, member_folder) =>
        {
            Some(role)
        }
        _ => None,
    }
}

/// The RAW and camera image beside each candidate, from the folder as it is on
/// disk: exactly one of each under the name, or no pair.
fn sibling_pairs(candidates: &[PathBuf]) -> Vec<(PathBuf, PathBuf)> {
    let mut wanted: HashMap<&Path, HashSet<String>> = HashMap::new();
    for path in candidates {
        let text = path.to_string_lossy();
        if let (Some(folder), Some((_, stem, _))) = (path.parent(), split(&text)) {
            wanted.entry(folder).or_default().insert(stem);
        }
    }
    let mut pairs = Vec::new();
    for (folder, stems) in wanted {
        let Ok(entries) = std::fs::read_dir(folder) else {
            continue;
        };
        let mut groups: HashMap<String, (Vec<PathBuf>, Vec<PathBuf>)> = HashMap::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let Some((_, stem, side)) = split(&path.to_string_lossy()) else {
                continue;
            };
            if !stems.contains(&stem) || !entry.file_type().is_ok_and(|kind| kind.is_file()) {
                continue;
            }
            let group = groups.entry(stem).or_default();
            match side {
                PairSide::Raw => group.0.push(path),
                PairSide::Image(_) => group.1.push(path),
            }
        }
        for (raws, images) in groups.into_values() {
            if let ([raw], [image]) = (raws.as_slice(), images.as_slice()) {
                pairs.push((raw.clone(), image.clone()));
            }
        }
    }
    pairs
}

/// Stack every RAW beside a candidate with its camera image, RAW on top, when
/// both are registered, neither sits in a stack yet, and the catalog holds the
/// same capture time for both; a missing time leaves two photos, and so does a
/// pair unstacked by hand (`raw_pair_separated`). Idempotent: a pair already
/// stacked is left as it is, and so is a photo that belongs to any other stack.
/// Returns how many pairs it stacked.
pub(crate) async fn stack_raw_pairs(pool: &PgPool, candidates: &[PathBuf]) -> Result<usize> {
    let pairs = sibling_pairs(candidates);
    if pairs.is_empty() {
        return Ok(0);
    }
    let paths: Vec<String> = pairs
        .iter()
        .flat_map(|(raw, image)| [canonical_path_of(raw), canonical_path_of(image)])
        .collect();
    let rows: Vec<(String, Uuid, Option<DateTime<Utc>>, bool)> = sqlx::query_as(
        "SELECT f.path, a.id, a.capture_ts, \
                EXISTS (SELECT 1 FROM stack_member sm WHERE sm.asset_id = a.id) \
                OR EXISTS (SELECT 1 FROM stack s WHERE s.pick_asset_id = a.id) \
         FROM file f JOIN asset a ON a.primary_file_id = f.id WHERE f.path = ANY($1)",
    )
    .bind(&paths)
    .fetch_all(pool)
    .await?;
    let assets: HashMap<String, (Uuid, Option<DateTime<Utc>>, bool)> = rows
        .into_iter()
        .map(|(path, asset_id, capture, stacked)| (path, (asset_id, capture, stacked)))
        .collect();
    let unstacked: Vec<(Uuid, Uuid)> = pairs
        .iter()
        .filter_map(|(raw, image)| {
            let (
                Some(&(raw_id, raw_capture, raw_stacked)),
                Some(&(image_id, image_capture, image_stacked)),
            ) = (
                assets.get(&canonical_path_of(raw)),
                assets.get(&canonical_path_of(image)),
            )
            else {
                return None;
            };
            let same_shot = matches!((raw_capture, image_capture),
                (Some(raw), Some(image)) if (raw - image).num_milliseconds().abs() <= SAME_SHOT_MS);
            (!raw_stacked && !image_stacked && raw_id != image_id && same_shot)
                .then_some((raw_id, image_id))
        })
        .collect();
    if unstacked.is_empty() {
        return Ok(0);
    }
    let raws: Vec<Uuid> = unstacked.iter().map(|(raw, _)| *raw).collect();
    let separated: HashSet<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT raw_asset_id, image_asset_id FROM raw_pair_separated \
         WHERE raw_asset_id = ANY($1)",
    )
    .bind(&raws)
    .fetch_all(pool)
    .await?
    .into_iter()
    .collect();
    let mut stacked = 0;
    for (raw_id, image_id) in unstacked {
        if separated.contains(&(raw_id, image_id)) {
            continue;
        }
        let ids = [raw_id, image_id];
        let mut tx = pool.begin().await?;
        // Another ingress over the same folder may have stacked them meanwhile.
        sqlx::query("SELECT 1 FROM asset WHERE id = ANY($1) ORDER BY id FOR UPDATE")
            .bind(&ids[..])
            .execute(&mut *tx)
            .await?;
        let taken: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM stack_member WHERE asset_id = ANY($1)) \
                 OR EXISTS (SELECT 1 FROM stack WHERE pick_asset_id = ANY($1))",
        )
        .bind(&ids[..])
        .fetch_one(&mut *tx)
        .await?;
        if taken {
            continue;
        }
        crate::asset_lineage::insert_stack(&mut tx, raw_id, &[image_id]).await?;
        tx.commit().await?;
        stacked += 1;
    }
    Ok(stacked)
}

/// A closed pair as the catalog holds it.
#[derive(Debug, Clone)]
pub struct RawPair {
    pub stack_id: Uuid,
    pub raw: Uuid,
    pub image: Uuid,
    pub raw_path: String,
    pub image_path: String,
    pub role: &'static str,
    /// The grading the pair shows: its RAW's.
    pub flags: Option<i32>,
}

impl RawPair {
    pub fn partner_of(&self, asset_id: Uuid) -> Option<Uuid> {
        if asset_id == self.raw {
            Some(self.image)
        } else if asset_id == self.image {
            Some(self.raw)
        } else {
            None
        }
    }
}

impl Store {
    /// The closed pairs any of `asset_ids` belongs to, as RAW or as image.
    pub async fn raw_pairs(&self, asset_ids: &[Uuid]) -> Result<Vec<RawPair>> {
        if asset_ids.is_empty() {
            return Ok(Vec::new());
        }
        let rows: Vec<(Uuid, Uuid, Uuid, String, String, Option<i32>)> = sqlx::query_as(
            "SELECT s.id, s.pick_asset_id, sm.asset_id, tf.path, mf.path, rf.flags \
             FROM stack s \
             JOIN stack_member sm ON sm.stack_id = s.id AND sm.asset_id <> s.pick_asset_id \
             JOIN asset t ON t.id = s.pick_asset_id JOIN file tf ON tf.id = t.primary_file_id \
             JOIN asset m ON m.id = sm.asset_id JOIN file mf ON mf.id = m.primary_file_id \
             LEFT JOIN ratings_flags rf ON rf.asset_id = s.pick_asset_id \
             WHERE s.id IN (SELECT stack_id FROM stack_member WHERE asset_id = ANY($1)) \
               AND (SELECT count(*) FROM stack_member c WHERE c.stack_id = s.id) = 2",
        )
        .bind(asset_ids)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .filter_map(|(stack_id, raw, image, raw_path, image_path, flags)| {
                let role = pair_role(&raw_path, &image_path)?;
                Some(RawPair {
                    stack_id,
                    raw,
                    image,
                    raw_path,
                    image_path,
                    role,
                    flags,
                })
            })
            .collect())
    }

    /// `asset_ids` with the other file of every closed pair among them, and
    /// those pairs: a pair moves as one photo.
    pub async fn with_pair_partners(
        &self,
        asset_ids: &[Uuid],
    ) -> Result<(Vec<Uuid>, Vec<RawPair>)> {
        let pairs = self.raw_pairs(asset_ids).await?;
        let mut ids = asset_ids.to_vec();
        for pair in &pairs {
            for id in [pair.raw, pair.image] {
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
        Ok((ids, pairs))
    }

    /// After `erased` left the disk, a pair left with one file is a photo again
    /// and keeps the grading the pair showed. Pairs that lost nothing stay.
    pub async fn dissolve_raw_pairs(&self, pairs: &[RawPair], erased: &[Uuid]) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        for pair in pairs {
            let (raw_gone, image_gone) = (erased.contains(&pair.raw), erased.contains(&pair.image));
            if !raw_gone && !image_gone {
                continue;
            }
            sqlx::query("DELETE FROM stack WHERE id = $1")
                .bind(pair.stack_id)
                .execute(&mut *tx)
                .await?;
            if raw_gone && !image_gone {
                match pair.flags {
                    Some(flags) => {
                        sqlx::query(
                            "INSERT INTO ratings_flags (asset_id, flags) VALUES ($1, $2) \
                             ON CONFLICT (asset_id) DO UPDATE SET flags = EXCLUDED.flags",
                        )
                        .bind(pair.image)
                        .bind(flags)
                        .execute(&mut *tx)
                        .await?;
                    }
                    None => {
                        sqlx::query("DELETE FROM ratings_flags WHERE asset_id = $1")
                            .bind(pair.image)
                            .execute(&mut *tx)
                            .await?;
                    }
                }
            }
        }
        tx.commit().await?;
        Ok(())
    }
}

/// A delete that takes one file of a pair leaves the RAW's XMP (`IMG.xmp`): a
/// JPEG left alone with no sidecar of its own reads its grading from it.
pub fn keep_partner_xmp(plan: &mut DeletePlan, pairs: &[RawPair], leaving: &[Uuid]) {
    let kept: HashSet<PathBuf> = pairs
        .iter()
        .filter(|pair| leaving.contains(&pair.raw) != leaving.contains(&pair.image))
        .map(|pair| redlnx_xmp::resolve_sidecar_path(Path::new(&pair.raw_path)))
        .collect();
    if kept.is_empty() {
        return;
    }
    for photo in &mut plan.photos {
        photo.files.retain(|file| {
            let shared = file.kind == CollateralKind::Xmp && kept.contains(&file.source);
            if shared {
                photo.bytes = photo.bytes.saturating_sub(file_bytes(&file.source));
            }
            !shared
        });
    }
    plan.totals.files = plan.photos.iter().map(|photo| photo.files.len()).sum();
    plan.totals.bytes = plan.photos.iter().map(|photo| photo.bytes).sum();
}

/// A pair moves whole or stays: a file whose partner the plan refuses is refused
/// with it, and the XMP the two share travels once, with the RAW.
pub fn bind_move_pairs(plan: &mut FileOpsPlan, pairs: &[RawPair]) {
    for pair in pairs {
        let raw = plan
            .photos
            .iter()
            .position(|photo| photo.asset_id == pair.raw);
        let image = plan
            .photos
            .iter()
            .position(|photo| photo.asset_id == pair.image);
        match (raw, image) {
            (Some(raw), Some(image)) => {
                let carried: HashSet<PathBuf> = plan.photos[raw]
                    .files
                    .iter()
                    .map(|file| file.source.clone())
                    .collect();
                let photo = &mut plan.photos[image];
                photo.files.retain(|file| {
                    let shared = carried.contains(&file.source);
                    if shared {
                        photo.bytes = photo.bytes.saturating_sub(file_bytes(&file.source));
                    }
                    !shared
                });
            }
            (Some(alone), None) | (None, Some(alone)) => {
                let photo = plan.photos.remove(alone);
                plan.refusals.push(PlanRefusal {
                    asset_id: Some(photo.asset_id),
                    reason: RefusalReason::PairPartnerRefused { path: photo.source },
                });
            }
            (None, None) => {}
        }
    }
    plan.totals.photos = plan.photos.len();
    plan.totals.files = plan.photos.iter().map(|photo| photo.files.len()).sum();
    plan.totals.bytes_to_move = plan.photos.iter().map(|photo| photo.bytes).sum();
}
