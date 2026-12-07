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

// SPDX-License-Identifier: AGPL-3.0-only
//
//! Folder run of the look extractor: a directory of finished JPEGs in, the
//! scene-keyed look prior + `.cube` assets + the canonical alter-ego document
//! out, plus a report that accounts for every file read or skipped.
//! The detected grade picks the leg — C2 fits its LUTs from SOOC->edit pairs,
//! C3 bakes distributionally. No RAW means no per-photo state, so what this
//! writes carries looks only.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rayon::prelude::*;

use redlnx_common::{
    ALTER_EGO_FILE_NAME, AlterEgo, DeclaredContext, ProvenanceSummary, SourceGrade,
    TRAIN_SOURCE_JPG_ONLY, TRAIN_SOURCE_JPG_PAIRS, detect_jpg_folder_grade,
};

use crate::adaptive_model::software_provenance::{
    self, SoftwareProvenance, SoftwareProvenanceCounts,
};

use super::lut_fit::PixelPair;
use super::pairs::PairSkip;
use super::phase::{self, PhaseHit, PhaseModel};
use super::signature::{self, LookSignature};
use super::{
    ExtractOptions, GroupFit, LookPrior, SceneLabeler, SignatureGroups, c2, look_entries, lut,
    native_key, pairs, pixels, slug,
};

/// JPEG only: this source is material with no RAW behind it.
const JPG_EXTENSIONS: &[&str] = &["jpg", "jpeg"];

/// Why a file did not become look material.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SkipReason {
    /// EXIF software stamp reads as camera firmware: straight out of camera,
    /// zero look weight.
    StraightOutOfCamera,
    /// Suffix-matched pair excluded by the ambiguity rules (see [`c2`]).
    AmbiguousPair,
    /// The two sides of a pair do not share geometry. Never aligned.
    GeometryMismatch,
    Decode(String),
    Classify(String),
}

impl std::fmt::Display for SkipReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::StraightOutOfCamera => write!(f, "straight out of camera"),
            Self::AmbiguousPair => write!(f, "ambiguous pair"),
            Self::GeometryMismatch => write!(f, "geometry mismatch"),
            Self::Decode(error) => write!(f, "decode: {error}"),
            Self::Classify(error) => write!(f, "classify: {error}"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct SkippedFile {
    pub path: PathBuf,
    pub reason: SkipReason,
}

/// The folder before any model runs: file count, detected grade and the
/// EXIF-software provenance split.
#[derive(Clone, Debug)]
pub struct FolderScan {
    pub root: PathBuf,
    pub grade: SourceGrade,
    pub software: SoftwareProvenanceCounts,
    /// Every JPEG under `root`, sorted, with its EXIF-software class.
    pub files: Vec<(PathBuf, SoftwareProvenance)>,
}

impl FolderScan {
    pub fn total_files(&self) -> usize {
        self.files.len()
    }

    /// Files that carry look weight — what the run will actually learn from.
    pub fn look_files(&self) -> usize {
        self.files
            .iter()
            .filter(|(_, class)| class.look_weight() > 0.0)
            .count()
    }
}

/// One phase CLIP named in the folder through the declared genre's
/// vocabulary, whether or not it became a look.
#[derive(Clone, Debug)]
pub struct PhaseSeen {
    pub label: String,
    pub photos: usize,
    /// False = under [`phase::PHASE_MIN_CLUSTER_SUPPORT`]: the photos went back
    /// to their `event` cluster and no LUT was invented for them.
    pub kept: bool,
    /// Mean cosine of the phase's photos to their own centroid — how tight the
    /// group is, next to how big it is.
    pub cohesion_mean: f32,
    /// Same, 5th percentile: the loosest members, which is what a render-time
    /// cosine floor has to clear.
    pub cohesion_p05: f32,
    /// Mean SigLIP cosine against the label's own prompt. Informative only:
    /// the band is narrow; only the ranking carries information.
    pub mean_score: f32,
}

/// Every file accounted for: what entered the look, what did not, and why.
#[derive(Clone, Debug)]
pub struct FolderRunReport {
    /// `ProvenanceSummary.source` value of the leg that ran.
    pub source: &'static str,
    pub grade: SourceGrade,
    pub files_seen: usize,
    pub software: SoftwareProvenanceCounts,
    /// Images per look key, the shape of the material.
    pub scene_distribution: BTreeMap<String, usize>,
    pub skipped: Vec<SkippedFile>,
    pub valid_pairs: usize,
    pub unpaired_look: usize,
    /// Clusters left OUT for standing under the abstention floor.
    pub dropped_clusters: Vec<String>,
    pub fits: Vec<GroupFit>,
    /// Genre vocabulary that named the phases, and whether a human has ever
    /// read it. `None` = the run keyed on the scene alone.
    pub phase_genre: Option<String>,
    pub phase_vocabulary_status: Option<String>,
    pub phases: Vec<PhaseSeen>,
}

impl FolderRunReport {
    pub fn look_images(&self) -> usize {
        self.scene_distribution.values().sum()
    }
}

pub struct FolderRun {
    pub prior: LookPrior,
    pub report: FolderRunReport,
    /// Phase centroids by look key, written into the pack so the render side
    /// can find a phase by cosine. Empty on a run with no phase layer.
    pub prototypes: BTreeMap<String, redlnx_common::StyleSemanticSignature>,
}

/// One photo as the run saw it. `key` is `None` when the photo was skipped.
pub struct PhotoSeen<'a> {
    pub index: usize,
    pub total: usize,
    pub path: &'a Path,
    pub key: Option<&'a str>,
}

/// Per-photo hook. Returning `false` stops the run at the next photo — the
/// caller's cancel signal.
pub type PhotoSink<'a> = &'a mut dyn FnMut(PhotoSeen<'_>) -> bool;

const CANCELLED: &str = "run cancelled";

/// Collect the JPEGs, classify each one's EXIF software stamp, detect the
/// grade. No model, no pixel decode.
pub fn scan_folder(root: &Path) -> FolderScan {
    let mut paths = collect_jpgs(root);
    paths.sort();

    // Heuristic, not a certain filter: a known editor stamp = edited (full
    // look weight); any other stamp = camera firmware (SOOC), excluded from
    // look material (C2: the input side of a pair; C3: contamination); no
    // stamp = unknown, half weight.
    let files: Vec<(PathBuf, SoftwareProvenance)> = paths
        .par_iter()
        .map(|path| {
            let software = redlnx_core::exif_normalizer::extract_normalized(path)
                .ok()
                .and_then(|metadata| metadata.software);
            (
                path.clone(),
                software_provenance::classify_software(software.as_deref()),
            )
        })
        .collect();

    let mut software = SoftwareProvenanceCounts::default();
    for (_, class) in &files {
        software.add(*class);
    }
    // SOOC files are what make a folder C2: detect on the full list.
    let grade = detect_jpg_folder_grade(
        files
            .iter()
            .filter_map(|(path, _)| path.file_stem().and_then(|stem| stem.to_str())),
    );

    FolderScan {
        root: root.to_path_buf(),
        grade,
        software,
        files,
    }
}

/// Run the extraction the scanned folder's grade calls for. `phases` present =
/// CLIP groups the run and the declared genre's vocabulary names the groups;
/// absent = the look keys on the scene axis alone.
pub fn run_scan<L: SceneLabeler + Sync>(
    scan: &FolderScan,
    labeler: &L,
    phases: Option<&PhaseModel>,
    opts: &ExtractOptions,
    on_photo: PhotoSink<'_>,
) -> Result<FolderRun, String> {
    if scan.files.is_empty() {
        return Err(format!("no .jpg/.jpeg under {}", scan.root.display()));
    }
    match scan.grade {
        SourceGrade::C2 => run_pairs(scan, labeler, phases, opts, on_photo),
        _ => run_bake(scan, labeler, phases, opts, on_photo),
    }
}

/// One photo's sampled look material: its scene key, its scene-linear sample,
/// and the reduced buffer CLIP reads ([`phase::clip_sample`], absent when the
/// run has no phase layer).
type Sampled = Result<(String, Vec<[f32; 3]>, Option<image::DynamicImage>), SkipReason>;
/// The same after the parallel stage, back with the file it came from and that
/// file's provenance weight.
type SampledFile = (PathBuf, f32, Sampled);

/// One photo folded into the run. The key is decided after the last photo: a
/// phase under the support floor sends its photos back to their event cluster.
struct PhotoRecord {
    event_key: String,
    phase: Option<PhaseHit>,
    signature: LookSignature,
    weight: f32,
}

/// What the run has folded in so far. Signatures accumulate; pixels do not.
#[derive(Default)]
struct RunState {
    photos: Vec<PhotoRecord>,
    skipped: Vec<SkippedFile>,
    index: usize,
    total: usize,
}

/// The run with every key decided: what the pack is built from.
#[derive(Default)]
struct Resolved {
    groups: SignatureGroups,
    distribution: BTreeMap<String, usize>,
    prototypes: BTreeMap<String, redlnx_common::StyleSemanticSignature>,
    phases: Vec<PhaseSeen>,
    /// Final key per [`RunState::photos`] index — how the C2 leg finds the
    /// cluster its pixel pairs belong to.
    keys: Vec<String>,
}

impl RunState {
    /// Fold one photo in and report it. `Err` = the sink asked to stop; `Ok`
    /// carries the photo's index, or `None` when the photo was skipped.
    fn record(
        &mut self,
        path: &Path,
        weight: f32,
        sampled: Sampled,
        phase: Option<PhaseHit>,
        on_photo: PhotoSink<'_>,
    ) -> Result<Option<usize>, String> {
        self.index += 1;
        let recorded = match sampled {
            Ok((_, pixels, _)) if pixels.is_empty() => {
                // An empty sample carries no look and is not counted.
                None
            }
            Ok((event_key, pixels, _)) => {
                self.photos.push(PhotoRecord {
                    event_key,
                    phase,
                    signature: signature::signature_from_linear(&pixels),
                    weight,
                });
                Some(self.photos.len() - 1)
            }
            Err(reason) => {
                self.skipped.push(SkippedFile {
                    path: path.to_path_buf(),
                    reason,
                });
                None
            }
        };
        let key = recorded.map(|index| provisional_key(&self.photos[index]));
        match on_photo(PhotoSeen {
            index: self.index,
            total: self.total,
            path,
            key: key.as_deref(),
        }) {
            true => Ok(recorded),
            false => Err(CANCELLED.to_string()),
        }
    }

    /// Decode, classify and sample `files` a chunk at a time, folding each
    /// chunk in before the next is read. CLIP runs once per chunk, batched,
    /// on one session.
    fn absorb<L: SceneLabeler + Sync>(
        &mut self,
        files: &[(PathBuf, f32)],
        labeler: &L,
        phases: Option<&PhaseModel>,
        opts: &ExtractOptions,
        on_photo: PhotoSink<'_>,
    ) -> Result<(), String> {
        for chunk in files.chunks(chunk_width()) {
            let sampled: Vec<SampledFile> = chunk
                .par_iter()
                .map(|(path, weight)| {
                    (
                        path.clone(),
                        *weight,
                        label_file(path, labeler, phases.is_some(), opts),
                    )
                })
                .collect();
            let mut sampled = sampled;
            let mut hits =
                named_batch(sampled.iter_mut().map(|(_, _, outcome)| outcome), phases)?.into_iter();
            for (path, weight, outcome) in sampled {
                let phase = hits.next().flatten();
                self.record(&path, weight, outcome, phase, on_photo)?;
            }
        }
        Ok(())
    }

    /// Decide every photo's key: `phase:<label>` where the phase reached the
    /// support floor, the photo's own `event:<value>` otherwise.
    fn resolve(self) -> Resolved {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for photo in &self.photos {
            if let Some(hit) = &photo.phase {
                *counts.entry(hit.label.clone()).or_default() += 1;
            }
        }

        let mut resolved = Resolved::default();
        let mut embeddings: BTreeMap<String, Vec<Vec<f32>>> = BTreeMap::new();
        let mut scores: BTreeMap<String, Vec<f32>> = BTreeMap::new();
        for photo in &self.photos {
            let kept = photo.phase.as_ref().filter(|hit| {
                counts.get(&hit.label).copied().unwrap_or(0) >= phase::PHASE_MIN_CLUSTER_SUPPORT
            });
            let key = match kept {
                Some(hit) => {
                    embeddings
                        .entry(hit.label.clone())
                        .or_default()
                        .push(hit.embedding.clone());
                    scores.entry(hit.label.clone()).or_default().push(hit.score);
                    native_key(phase::LOOK_AXIS_PHASE, &hit.label)
                }
                None => photo.event_key.clone(),
            };
            resolved
                .groups
                .push_signature(&key, photo.signature.clone(), photo.weight);
            *resolved.distribution.entry(key.clone()).or_default() += 1;
            resolved.keys.push(key);
        }

        for (label, photos) in counts {
            let members = embeddings.get(&label);
            let signature = members.and_then(|members| phase::prototype(members));
            let (cohesion_mean, cohesion_p05) = match (&signature, members) {
                (Some(signature), Some(members)) => {
                    phase::cohesion_stats(members, &signature.embedding)
                }
                _ => (0.0, 0.0),
            };
            if let Some(signature) = signature {
                resolved
                    .prototypes
                    .insert(native_key(phase::LOOK_AXIS_PHASE, &label), signature);
            }
            let mean_score = scores
                .get(&label)
                .map(|scores| scores.iter().sum::<f32>() / scores.len().max(1) as f32)
                .unwrap_or(0.0);
            resolved.phases.push(PhaseSeen {
                kept: photos >= phase::PHASE_MIN_CLUSTER_SUPPORT,
                label,
                photos,
                cohesion_mean,
                cohesion_p05,
                mean_score,
            });
        }
        resolved.phases.sort_by(|left, right| {
            right
                .photos
                .cmp(&left.photos)
                .then_with(|| left.label.cmp(&right.label))
        });
        resolved
    }
}

/// The key a photo reports while the run is going: its phase candidate, or the
/// scene key. Abstention back to `event` is decided after the last photo.
fn provisional_key(photo: &PhotoRecord) -> String {
    match &photo.phase {
        Some(hit) => native_key(phase::LOOK_AXIS_PHASE, &hit.label),
        None => photo.event_key.clone(),
    }
}

/// Name a chunk's images in one batched CLIP pass, aligned with `sampled`
/// (`None` for photos with no image). A failure fails the run: a partial
/// batch would misalign names and photos.
fn named_batch<'a>(
    outcomes: impl IntoIterator<Item = &'a mut Sampled>,
    phases: Option<&PhaseModel>,
) -> Result<Vec<Option<PhaseHit>>, String> {
    let outcomes: Vec<&mut Sampled> = outcomes.into_iter().collect();
    let total = outcomes.len();
    let Some(phases) = phases else {
        return Ok(vec![None; total]);
    };
    let mut slots = Vec::new();
    let mut images = Vec::new();
    for (index, outcome) in outcomes.into_iter().enumerate() {
        if let Ok((_, _, image)) = outcome
            && let Some(image) = image.take()
        {
            slots.push(index);
            images.push(image);
        }
    }
    let mut named: Vec<Option<PhaseHit>> = vec![None; total];
    for (slot, hit) in slots.into_iter().zip(phases.name_batch(&images)?) {
        named[slot] = Some(hit);
    }
    Ok(named)
}

/// C3 leg: finished photos only, LUT baked from each cluster's distribution.
fn run_bake<L: SceneLabeler + Sync>(
    scan: &FolderScan,
    labeler: &L,
    phases: Option<&PhaseModel>,
    opts: &ExtractOptions,
    on_photo: PhotoSink<'_>,
) -> Result<FolderRun, String> {
    let look_files: Vec<(PathBuf, f32)> = scan
        .files
        .iter()
        .map(|(path, class)| (path.clone(), class.look_weight()))
        .filter(|(_, weight)| *weight > 0.0)
        .collect();
    if look_files.is_empty() {
        return Err(
            "every JPG classifies as straight out of camera by its EXIF software stamp — \
no edited look material in the folder"
                .to_string(),
        );
    }

    let mut run = RunState {
        total: look_files.len(),
        skipped: scan
            .files
            .iter()
            .filter(|(_, class)| class.look_weight() <= 0.0)
            .map(|(path, _)| SkippedFile {
                path: path.clone(),
                reason: SkipReason::StraightOutOfCamera,
            })
            .collect(),
        ..Default::default()
    };
    run.absorb(&look_files, labeler, phases, opts, on_photo)?;
    let skipped = std::mem::take(&mut run.skipped);
    let resolved = run.resolve();

    if resolved.groups.is_empty() {
        return Err(format!(
            "no usable look material ({} files skipped)",
            skipped.len()
        ));
    }
    Ok(FolderRun {
        prior: resolved.groups.bake(opts),
        report: FolderRunReport {
            source: TRAIN_SOURCE_JPG_ONLY,
            grade: scan.grade,
            files_seen: scan.files.len(),
            software: scan.software,
            scene_distribution: resolved.distribution,
            skipped,
            valid_pairs: 0,
            unpaired_look: 0,
            dropped_clusters: Vec::new(),
            fits: Vec::new(),
            phase_genre: phases.map(|phases| phases.genre().to_string()),
            phase_vocabulary_status: phases.map(|phases| phases.status().to_string()),
            phases: resolved.phases,
        },
        prototypes: resolved.prototypes,
    })
}

/// C2 leg: SOOC->edit pairs become per-pixel (input, target) pairs and
/// pair-rich clusters get a fitted LUT. Unpaired edited material is baked;
/// clusters under the abstention floor stay out of the pack.
fn run_pairs<L: SceneLabeler + Sync>(
    scan: &FolderScan,
    labeler: &L,
    phases: Option<&PhaseModel>,
    opts: &ExtractOptions,
    on_photo: PhotoSink<'_>,
) -> Result<FolderRun, String> {
    let pairing = c2::pair_c2_files(&scan.files);
    let mut run = RunState {
        total: pairing.pairs.len() + pairing.unpaired_look.len(),
        ..Default::default()
    };
    // Pixel pairs travel with the photo: keys are decided after the last
    // photo (phase abstention), then pairs are grouped.
    let mut pairs_by_photo: Vec<(usize, Vec<PixelPair>)> = Vec::new();

    for chunk in pairing.pairs.chunks(chunk_width()) {
        let sampled: Vec<(PathBuf, f32, Sampled, Vec<PixelPair>)> = chunk
            .par_iter()
            .map(|pair| {
                let (sampled, pixel_pairs) = match pairs::image_pairs_for_jpeg_pair(
                    &pair.sooc,
                    &pair.edit,
                    opts.max_sample_dim,
                ) {
                    Ok((target, pixel_pairs)) => {
                        let rgb = redlnx_render::pipeline::to_srgb_u8(&target);
                        let developed = image::DynamicImage::ImageRgb8(rgb);
                        match labeler.label(&developed) {
                            Ok(key) => {
                                // CLIP reads the pair's target sample. No
                                // bottom crop on this leg: a watermark strip
                                // reaches the embedding as it does the pairs.
                                let clip = phases.map(|_| phase::clip_sample(&developed, 0));
                                (Ok((key, target.pixels, clip)), pixel_pairs)
                            }
                            Err(error) => (Err(SkipReason::Classify(error)), Vec::new()),
                        }
                    }
                    Err(PairSkip::Geometry) => (Err(SkipReason::GeometryMismatch), Vec::new()),
                    Err(PairSkip::Failed(error)) => (Err(SkipReason::Decode(error)), Vec::new()),
                    Err(_) => (Err(SkipReason::AmbiguousPair), Vec::new()),
                };
                (pair.edit.clone(), pair.edit_weight, sampled, pixel_pairs)
            })
            .collect();
        let mut sampled = sampled;
        let mut hits =
            named_batch(sampled.iter_mut().map(|(_, _, outcome, _)| outcome), phases)?.into_iter();
        for (path, weight, outcome, pixel_pairs) in sampled {
            let phase = hits.next().flatten();
            if let Some(index) = run.record(&path, weight, outcome, phase, on_photo)? {
                pairs_by_photo.push((index, pixel_pairs));
            }
        }
    }

    // Unpaired edited/unknown files: C3-style bake material, support without
    // pixel pairs.
    run.absorb(&pairing.unpaired_look, labeler, phases, opts, on_photo)?;

    let skipped = std::mem::take(&mut run.skipped);
    let resolved = run.resolve();
    if resolved.groups.is_empty() {
        return Err(format!(
            "no usable C2 material ({} ambiguous pairs excluded, {} files skipped)",
            pairing.ambiguous,
            skipped.len()
        ));
    }
    let mut pairs_by_key: BTreeMap<String, Vec<PixelPair>> = BTreeMap::new();
    for (index, pixel_pairs) in pairs_by_photo {
        if let Some(key) = resolved.keys.get(index) {
            pairs_by_key
                .entry(key.clone())
                .or_default()
                .extend(pixel_pairs);
        }
    }

    let (prior, fits) = resolved.groups.bake_with_pairs(&pairs_by_key, opts);
    let (prior, fits, dropped_clusters) =
        c2::apply_support_floor(&prior, &fits, c2::C2_MIN_CLUSTER_SUPPORT);
    if prior.clusters.is_empty() {
        return Err(format!(
            "every cluster stands under the abstention floor (support < {}) — \
the pack gets NO looks (honest abstention, not a thin pack)",
            c2::C2_MIN_CLUSTER_SUPPORT
        ));
    }
    let mut scene_distribution = resolved.distribution;
    let mut prototypes = resolved.prototypes;
    for key in &dropped_clusters {
        scene_distribution.remove(key);
        prototypes.remove(key);
    }

    Ok(FolderRun {
        prior,
        report: FolderRunReport {
            source: TRAIN_SOURCE_JPG_PAIRS,
            grade: scan.grade,
            files_seen: scan.files.len(),
            software: scan.software,
            scene_distribution,
            skipped,
            valid_pairs: pairing.pairs.len(),
            unpaired_look: pairing.unpaired_look.len(),
            dropped_clusters,
            fits,
            phase_genre: phases.map(|phases| phases.genre().to_string()),
            phase_vocabulary_status: phases.map(|phases| phases.status().to_string()),
            phases: resolved.phases,
        },
        prototypes,
    })
}

/// Write the `.cube` assets + the canonical alter-ego document into `out`.
/// This writer owns the `looks` block and the sources line; an existing
/// document keeps its parametric block (the two writers merge).
pub fn write_run(
    run: &FolderRun,
    declared: &DeclaredContext,
    out: &Path,
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(out).map_err(|error| format!("mkdir {}: {error}", out.display()))?;
    for cluster in &run.prior.clusters {
        let cube = out.join(format!("{}.cube", slug(&cluster.key)));
        lut::write_lut_file(&cluster.lut, &cube)?;
    }

    let path = out.join(ALTER_EGO_FILE_NAME);
    let existing = AlterEgo::load(&path).ok();
    let created_at_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0);
    let report = &run.report;
    let doc = AlterEgo {
        created_at_unix,
        ..Default::default()
    }
    .with_looks(look_entries(
        &run.prior,
        &report.fits,
        Some(report.grade),
        &run.prototypes,
    ))
    .with_sources(ProvenanceSummary {
        total_photos: report.files_seen as u32,
        source: report.source.to_string(),
        source_grade: Some(report.grade),
        software_edited: report.software.edited,
        software_sooc: report.software.sooc,
        software_unknown: report.software.unknown,
        declared_context: declared.normalized(),
        ..Default::default()
    })
    .merged_preserving(existing);
    doc.save(&path)
        .map_err(|error| format!("write {}: {error}", path.display()))?;
    Ok(path)
}

/// Decode, classify, sample: the unit both legs parallelize over. The CLIP
/// buffer is reduced here: a chunk of full-resolution decodes held for the
/// batch would be gigabytes.
fn label_file<L: SceneLabeler>(
    path: &Path,
    labeler: &L,
    with_phase: bool,
    opts: &ExtractOptions,
) -> Sampled {
    let img = image::open(path).map_err(|error| SkipReason::Decode(error.to_string()))?;
    let key = labeler.label(&img).map_err(SkipReason::Classify)?;
    Ok((
        key,
        pixels::linear_pixels(&img, opts.max_sample_dim, opts.crop_bottom_px),
        with_phase.then(|| phase::clip_sample(&img, opts.crop_bottom_px)),
    ))
}

/// Photos decoded concurrently before the accumulator folds them in: the
/// pool's width. Peak memory is this many sampled images.
fn chunk_width() -> usize {
    rayon::current_num_threads().max(1) * 4
}

fn collect_jpgs(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path
                .extension()
                .and_then(|ext| ext.to_str())
                .map(|ext| JPG_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
                .unwrap_or(false)
            {
                out.push(path);
            }
        }
    }
    out
}
