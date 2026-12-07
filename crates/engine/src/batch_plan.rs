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

//! `plan_batch(selection, pack) -> BatchPlan`: the plan is a value.
//!
//! Planning reads RAW features and existing sidecars and writes nothing. The
//! same input yields byte-identical serialization: only ordered containers
//! reach the value (entries in selection order, groups from the total-order
//! sort in `event_grouping`) and no wall-clock is read (time lives in the
//! commit journal). `commit_batch` writes exactly what the plan says and
//! detects staleness through [`PlanEntry::sidecar_fingerprint`].

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use redlnx_common::{DevelopSettings, ImageFeatures, StyleProfile, Writer};
use serde::{Deserialize, Serialize};

use crate::ProcessingPipeline;
use crate::adaptive_model::work_anchors::{
    AnchorBinding, WorkAnchor, WorkAnchorInput, collect_work_anchors, is_hand_edit, log_bindings,
    read_job,
};
use crate::adaptive_model::{JOB_GAP_SECS, JOB_NEIGHBOURS, kind_scores, kind_top};
use crate::auto_white_sequences::{SeriesLight, probe_of, series_lights};
use crate::event_grouping::{EventGroup, GroupingPhoto, group_events};
use crate::predict_style::{PhotoCtx, ShootContext, StyleDecision, StyleVerdict, predict_style};
use crate::set_match::selection::SET_MATCH_PACK_ID;
use redlnx_xmp::existing_sidecar_path;

/// Bumped when the serialized shape of [`BatchPlan`] changes (v2 added `pack_hash`,
/// v4 the verdict's `shift` and `light`).
pub const PLAN_SCHEMA_VERSION: u32 = 4;

/// Version of the `crs:`→RedLnx translation seam the plan's adjustments are
/// expressed against (predictions travel in crs grammar).
pub use crate::lr_seam::TRANSLATION_SEAM_VERSION;

/// The plan's photo identity: an opaque caller-scoped string (catalog asset
/// UUID in the app, a path in tests/CLI), the same type as
/// [`crate::set_match::PhotoId`].
pub type PlanPhotoId = String;

/// One photo of the selection as handed to the planner. The caller resolves
/// ids, paths and catalog context; the planner never queries a store.
#[derive(Debug, Clone, Default)]
pub struct PlanPhotoInput {
    pub id: PlanPhotoId,
    pub raw_path: PathBuf,
    /// Grouping folder; defaults to `raw_path`'s parent directory.
    pub folder: Option<String>,
    /// Capture time, seconds since epoch (EXIF / catalog), for event pooling.
    pub capture_ts: Option<i64>,
    /// Precomputed features (skips the RAW decode in `predict_style`).
    pub features: Option<ImageFeatures>,
    /// The photo's current develop state (sidecar / catalog merge base).
    pub base: Option<DevelopSettings>,
}

/// The passes of a plan that read photos, in their order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanPhase {
    /// The features of the planned photos.
    Reading,
    /// The automatic white point of the light sequences.
    White,
    /// The style's verdict on each planned photo.
    Predicting,
    /// The set-match pre-stage (`uniform_set`).
    Balancing,
}

/// Watches a plan's passes over its photos: `on_photo` hears each photo of a
/// phase once done, with the photos the phase does in all, from the photo
/// threads; a raised `cancel` stops before the next photo and the plan comes
/// back `None`.
pub struct PlanWatch<'a> {
    pub cancel: &'a AtomicBool,
    pub on_photo: &'a (dyn Fn(PlanPhase, usize, &Path) + Sync),
    /// The passes that decode RAWs (the set-match pre-stage) and the verdicts
    /// run on its threads.
    pub decode: crate::photo_threads::DecodeAdmission<'a>,
}

impl PlanWatch<'_> {
    /// Photos a pass works on side by side: the watch's grant, else every
    /// worker of the current pool.
    fn threads(watch: Option<&Self>) -> usize {
        watch.map_or_else(rayon::current_num_threads, |watch| watch.decode.threads)
    }
}

impl PlanWatch<'_> {
    fn cancelled(watch: Option<&Self>) -> bool {
        watch.is_some_and(|watch| watch.cancel.load(Ordering::Relaxed))
    }
}

/// How the verdicts of this plan were produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlanSource {
    /// Per-photo prediction through the `predict_style` door.
    Predicted,
    /// Fixed settings carried to every photo (settings paste, set match):
    /// `Apply` at confidence 1, through the same preview, commit and undo.
    FixedPreset,
}

/// Per-photo line of the plan: what would be written, and the evidence to
/// detect staleness at commit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanEntry {
    pub photo: PlanPhotoId,
    /// The RAW path as given by the caller, verbatim.
    pub raw_path: String,
    /// The door's verdict: adjustments (`crs:` grammar), confidence, decision.
    pub verdict: StyleVerdict,
    /// Tagged BLAKE3 of the develop sidecar at plan time (`None` without one).
    /// Commit skips the photo on mismatch instead of overwriting blind.
    pub sidecar_fingerprint: Option<String>,
    /// Id of the [`PlanGroup`] this photo belongs to.
    pub group: String,
}

/// One detected event: a review lens only; writes stay per photo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanGroup {
    /// Ordinal id, `event-001`, `event-002`, … in (time, folder) order.
    pub id: String,
    /// Folders contributing to the event, sorted.
    pub folders: Vec<String>,
    /// Member photos in (capture time, id) order.
    pub photos: Vec<PlanPhotoId>,
    /// The three transparency numbers (contract, constraint 2).
    pub applied: usize,
    pub prior: usize,
    pub abstained: usize,
}

/// The plan value. Provenance fields carried here are the ones known at plan
/// time (`pack_id`, `pack_hash`, `model_id`, `seam_version`); `batch_id` and
/// `ts` belong to the commit, which fills them into the journal row
/// ([`BatchPlan::applied_by`]) and into the write on the develop's record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BatchPlan {
    pub schema_version: u32,
    pub source: PlanSource,
    /// The pack this plan applies (= the preset id in fixed-preset mode).
    pub pack_id: String,
    /// Canonical hash of the pack content ([`crate::pack_hash::canonical_pack_hash`]).
    pub pack_hash: String,
    /// The concrete style profile that produced the verdicts.
    pub model_id: String,
    pub seam_version: String,
    /// Selection order preserved.
    pub entries: Vec<PlanEntry>,
    pub groups: Vec<PlanGroup>,
    /// Photos of the job already edited by hand, planned or read as context
    /// (the job's recipe). At zero the batch delivers the pack look, and the
    /// UI must say so.
    #[serde(default)]
    pub work_anchors: u32,
}

impl BatchPlan {
    /// Canonical serialization: what the determinism gate compares and the
    /// identity hash covers.
    pub fn canonical_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("BatchPlan serialization is infallible")
    }

    /// Tagged BLAKE3 identity of the canonical serialization. Stable across
    /// runs for the same input by the determinism contract.
    pub fn fingerprint(&self) -> String {
        redlnx_core::content_identity::fingerprint_bytes_tagged(&self.canonical_bytes())
    }

    /// Journal provenance of one entry: plan-time fields from the plan,
    /// `batch_id` and `ts` from the commit, `confidence` from the verdict.
    pub fn applied_by(
        &self,
        entry: &PlanEntry,
        batch_id: &str,
        ts: &str,
    ) -> redlnx_common::AppliedByProvenance {
        redlnx_common::AppliedByProvenance {
            pack_id: self.pack_id.clone(),
            pack_hash: self.pack_hash.clone(),
            model_id: self.model_id.clone(),
            seam_version: self.seam_version.clone(),
            batch_id: batch_id.to_string(),
            ts: ts.to_string(),
            confidence: entry.verdict.confidence,
        }
    }

    /// Who writes one entry's levers on the develop's record: the style of a
    /// predicted plan, else the fixed preset the plan carries.
    pub fn writer(&self, entry: &PlanEntry) -> Writer {
        match self.source {
            PlanSource::Predicted => Writer::Style {
                pack_id: self.pack_id.clone(),
                pack_hash: self.pack_hash.clone(),
                model_id: self.model_id.clone(),
                seam_version: self.seam_version.clone(),
                confidence: entry.verdict.confidence,
            },
            _ if self.pack_id == SET_MATCH_PACK_ID => Writer::SetMatch,
            _ => Writer::Paste,
        }
    }

    /// The plan-wide transparency numbers: (applied, prior, abstained).
    pub fn decision_counts(&self) -> (usize, usize, usize) {
        self.entries
            .iter()
            .fold((0, 0, 0), |(apply, prior, abstain), entry| {
                match entry.verdict.decision {
                    StyleDecision::Apply => (apply + 1, prior, abstain),
                    StyleDecision::Prior { .. } => (apply, prior + 1, abstain),
                    StyleDecision::Abstain { .. } => (apply, prior, abstain + 1),
                }
            })
    }
}

/// Plan a selection: one verdict per photo (`Predicted` or fixed preset), then
/// events pooled. Read-only; determinism contract in the module docs.
pub fn plan_batch(
    pipeline: &ProcessingPipeline,
    pack: &StyleProfile,
    photos: &[PlanPhotoInput],
) -> BatchPlan {
    plan_batch_with_uniform(pipeline, pack, photos, &[], false, None)
        .expect("an unwatched plan is never cancelled")
        .0
}

/// The features of a predicted plan's job (its first `planned` photos are the
/// plan's, the rest their context), read on the photo threads
/// ([`crate::photo_threads`]) in job order. A cancelled `watch` skips the
/// photos not read yet; it hears the planned photos only.
fn materialize_features<'p>(
    pipeline: &ProcessingPipeline,
    job: &[&PlanPhotoInput],
    planned: usize,
    profile_of: impl Fn(usize) -> &'p StyleProfile + Sync,
    watch: Option<&PlanWatch<'_>>,
) -> Vec<Option<ImageFeatures>> {
    crate::photo_threads::map(job.len(), |index| {
        if PlanWatch::cancelled(watch) {
            return None;
        }
        let photo = job[index];
        let features = photo.features.clone().or_else(|| {
            pipeline
                .extract_features_for_style(&photo.raw_path, profile_of(index))
                .ok()
        });
        if let Some(watch) = watch.filter(|_| index < planned) {
            (watch.on_photo)(PlanPhase::Reading, planned, &photo.raw_path);
        }
        features
    })
}

/// Writes the automatic white point of the job's light sequences into
/// `features`, with the light measures when `pack` answers it, and returns
/// each photo's sequence light. Only a sequence that holds a planned photo or
/// a hand-edited one is probed: the others move nothing. `None` once `watch`
/// cancels.
fn sequence_lights(
    pipeline: &ProcessingPipeline,
    pack: &StyleProfile,
    job: &[&PlanPhotoInput],
    planned: usize,
    features: &mut [Option<ImageFeatures>],
    watch: Option<&PlanWatch<'_>>,
) -> Option<Vec<Option<SeriesLight>>> {
    let read: Vec<usize> = (0..job.len())
        .filter(|&index| features[index].is_some())
        .collect();
    let mut sequence: Vec<(&Path, &mut ImageFeatures)> = job
        .iter()
        .zip(features.iter_mut())
        .filter_map(|(photo, features)| Some((photo.raw_path.as_path(), features.as_mut()?)))
        .collect();
    let probed: HashSet<&Path> = read
        .iter()
        .zip(probe_of(&sequence))
        .filter(|(index, _)| {
            **index < planned || job[**index].base.as_ref().is_some_and(is_hand_edit)
        })
        .map(|(_, probe)| sequence[probe].0)
        .collect();
    pipeline.record_white_points(&mut sequence, pack, &|path| {
        let probe = probed.contains(path) && !PlanWatch::cancelled(watch);
        if let Some(watch) = watch.filter(|_| probe) {
            (watch.on_photo)(PlanPhase::White, probed.len(), path);
        }
        probe
    });
    if PlanWatch::cancelled(watch) {
        return None;
    }
    let mut lights = vec![None; job.len()];
    for (index, light) in read.into_iter().zip(series_lights(&sequence)) {
        lights[index] = light;
    }
    Some(lights)
}

/// [`plan_batch`] with the photos' job and the optional set-match pre-stage,
/// and the features it read of the job (planned photos and context), by photo
/// id; a photo it could not read is absent.
///
/// `context` holds other photos of the job: read for the light sequences and
/// the hand edits the planned photos follow, never planned or written; one
/// whose path is planned is left out.
///
/// With `uniform_set`, each event group of 2+ photos is matched on the states
/// the style starts its members from and the deltas compose into the verdict
/// adjustments, so the plan entry stays the only writer. A group that cannot
/// be tapped or refuses to match keeps its verdicts, with a warning.
pub fn plan_batch_with_uniform(
    pipeline: &ProcessingPipeline,
    pack: &StyleProfile,
    photos: &[PlanPhotoInput],
    context: &[PlanPhotoInput],
    uniform_set: bool,
    watch: Option<&PlanWatch<'_>>,
) -> Option<(BatchPlan, Vec<(PlanPhotoId, ImageFeatures)>)> {
    let events = grouped_events(photos);
    let planned = photos.len();
    let job: Vec<&PlanPhotoInput> = photos
        .iter()
        .chain(
            context
                .iter()
                .filter(|extra| photos.iter().all(|photo| photo.raw_path != extra.raw_path)),
        )
        .collect();
    let auto_preset = pack.uses_auto_preset();
    let (mut materialized_features, lights) = if auto_preset {
        (vec![None; job.len()], vec![None; job.len()])
    } else {
        let mut features = materialize_features(pipeline, &job, planned, |_| pack, watch);
        let lights = sequence_lights(pipeline, pack, &job, planned, &mut features, watch)?;
        log_feature_block_accounting(&features[..planned]);
        (features, lights)
    };
    let white_points = white_points(&materialized_features);
    let capture_times = capture_times(&job, &materialized_features);
    let anchors = if auto_preset {
        Vec::new()
    } else {
        job_anchors(&job, planned, &white_points, &capture_times, &lights)
    };
    let bindings = if pack.adaptive_model.is_some() && !anchors.is_empty() {
        let develops = |photos: Vec<usize>| {
            pack_develops(pipeline, &job, &materialized_features, &photos, |_| pack)
        };
        job_bindings(
            &anchors,
            &develops(anchors.iter().map(|anchor| anchor.photo).collect()),
            develops((0..planned).collect()),
            &white_points,
            &capture_times,
            &lights,
        )
    } else {
        vec![None; planned]
    };
    log_bindings(&anchors, &bindings);
    let job_events = if auto_preset {
        vec![None; planned]
    } else {
        job_events(pack, &materialized_features, &capture_times, planned)
    };
    let shoot_contexts = shoot_contexts(bindings, job_events);
    // On the photo threads: each verdict reads its photo's features and
    // context alone. Auto-preset plans decode RAWs here, so they hold the
    // watch's render-RAM admission while working.
    let verdicts: Vec<Option<StyleVerdict>> =
        crate::photo_threads::map_on(PlanWatch::threads(watch), photos.len(), |index| {
            if PlanWatch::cancelled(watch) {
                return None;
            }
            let photo = &photos[index];
            let _memory = match watch.filter(|_| auto_preset) {
                Some(watch) => Some((watch.decode.admit)(&photo.raw_path)?),
                None => None,
            };
            let ctx = PhotoCtx {
                raw_path: Some(&photo.raw_path),
                features: materialized_features[index].as_ref(),
                base: photo.base.as_ref(),
                shoot: shoot_contexts[index].clone(),
            };
            let verdict = predict_style(pipeline, &ctx, pack);
            if let Some(watch) = watch {
                (watch.on_photo)(PlanPhase::Predicting, photos.len(), &photo.raw_path);
            }
            Some(verdict)
        });
    let mut verdicts = verdicts.into_iter().collect::<Option<Vec<_>>>()?;
    if PlanWatch::cancelled(watch) {
        return None;
    }
    if uniform_set && !compose_uniform_pre_stage(photos, &events, &mut verdicts, watch) {
        return None;
    }
    let plan = assemble_plan(
        pack,
        photos,
        verdicts,
        &events,
        PlanFacts {
            seam: pipeline.lr_seam_version(),
            work_anchors: anchors.len() as u32,
        },
    );
    let read = job
        .iter()
        .zip(materialized_features.drain(..))
        .filter_map(|(photo, features)| Some((photo.id.clone(), features?)))
        .collect();
    Some((plan, read))
}

/// Set-match pre-stage: per event group of 2+ photos, solve on the states the
/// style starts the members from (tap on `base` started over on the neutral
/// develop, as `predict_style` starts it over; the neutral develop when absent)
/// and compose each delta into the verdict. `allow_split = false`: event
/// pooling already grouped the set. `false` once `watch` cancels.
fn compose_uniform_pre_stage(
    photos: &[PlanPhotoInput],
    events: &[EventGroup],
    verdicts: &mut [StyleVerdict],
    watch: Option<&PlanWatch<'_>>,
) -> bool {
    use crate::set_match::stats_tap::photo_tap_reading;
    use crate::set_match::{SetMatchOptions, SetMatchOutcome, solve_set_match};

    let neutral = DevelopSettings::default();
    let heard = |index: usize| {
        if let Some(watch) = watch {
            (watch.on_photo)(PlanPhase::Balancing, photos.len(), &photos[index].raw_path);
        }
    };
    let (sets, lone): (Vec<&EventGroup>, Vec<&EventGroup>) = events
        .iter()
        .partition(|event| event.photo_indices.len() >= 2);
    lone.iter()
        .flat_map(|event| &event.photo_indices)
        .for_each(|&index| heard(index));
    // Every photo of every set in one pass on the photo threads, as the
    // feature pass reads the photos.
    let members: Vec<usize> = sets
        .iter()
        .flat_map(|event| event.photo_indices.iter().copied())
        .collect();
    let tapped = crate::photo_threads::map_on(PlanWatch::threads(watch), members.len(), |slot| {
        if PlanWatch::cancelled(watch) {
            return None;
        }
        let index = members[slot];
        let photo = &photos[index];
        let _memory = match watch {
            Some(watch) => Some((watch.decode.admit)(&photo.raw_path)?),
            None => None,
        };
        let reading = match &photo.base {
            Some(develop) => crate::settings_paste::reset_develop(develop, &neutral),
            None => Ok(neutral.clone()),
        }
        .and_then(|start| photo_tap_reading(&photo.raw_path, &start));
        heard(index);
        Some(reading)
    });
    let Some(tapped) = tapped.into_iter().collect::<Option<Vec<_>>>() else {
        return false;
    };
    let mut rest = tapped.as_slice();
    for event in sets {
        let (group, after) = rest.split_at(event.photo_indices.len());
        rest = after;
        let readings = match group
            .iter()
            .map(Result::as_ref)
            .collect::<Result<Vec<_>, _>>()
        {
            Ok(readings) => readings,
            Err(error) => {
                tracing::warn!(
                    target: "redlnx_engine::batch_plan",
                    %error,
                    "set-match pre-stage: tap failed — group keeps un-normalized verdicts"
                );
                continue;
            }
        };
        let stats: Vec<_> = readings
            .iter()
            .map(|reading| reading.stats.clone())
            .collect();
        let plan = match solve_set_match(
            &stats,
            &SetMatchOptions {
                hero: None,
                allow_split: false,
            },
        ) {
            SetMatchOutcome::Matched(plan) => plan,
            SetMatchOutcome::MultiEnvironment { .. } => unreachable!("split disabled"),
        };
        for ((&index, reading), (_, delta)) in event
            .photo_indices
            .iter()
            .zip(&readings)
            .zip(&plan.per_photo)
        {
            // Quantized: the live tap carries run-to-run ULP noise that would
            // break the byte-identical plan.
            let delta = crate::set_match::selection::quantize_delta(delta);
            if delta.is_zero() {
                continue;
            }
            let verdict = &mut verdicts[index];
            verdict.adjustments = delta.apply_to(&verdict.adjustments, reading.as_shot_kelvin);
        }
        if plan.hetero_warning {
            tracing::warn!(
                target: "redlnx_engine::batch_plan",
                group_size = event.photo_indices.len(),
                "set-match pre-stage: most deltas hit the caps (diffuse set) — match is bounded"
            );
        }
    }
    true
}

fn grouped_events(photos: &[PlanPhotoInput]) -> Vec<EventGroup> {
    let folders: Vec<String> = photos.iter().map(default_folder).collect();
    let grouping: Vec<GroupingPhoto<'_>> = photos
        .iter()
        .enumerate()
        .map(|(index, photo)| GroupingPhoto {
            index,
            id: &photo.id,
            folder: &folders[index],
            capture_ts: photo.capture_ts,
            embedding: None,
        })
        .collect();
    group_events(&grouping)
}

/// The photos of the job edited by hand that the plan does not restyle (its
/// context). A planned photo is never an anchor: applying a style starts it
/// over, so its develop is being replaced, not followed.
fn job_anchors(
    job: &[&PlanPhotoInput],
    planned: usize,
    white_points: &[Option<f32>],
    capture_times: &[Option<i64>],
    lights: &[Option<SeriesLight>],
) -> Vec<WorkAnchor> {
    let inputs: Vec<WorkAnchorInput<'_>> = job
        .iter()
        .enumerate()
        .map(|(index, photo)| WorkAnchorInput {
            adjustments: photo.base.as_ref().filter(|_| index >= planned),
            white_point: white_points[index],
            capture_ts: capture_times[index],
            light: lights[index],
        })
        .collect();
    collect_work_anchors(&inputs)
}

/// Every planned photo follows the job its anchors read, from the pack's
/// develop of it (`photo_packs`, one per planned photo); none without
/// anchors.
fn job_bindings(
    anchors: &[WorkAnchor],
    anchor_packs: &[DevelopSettings],
    photo_packs: Vec<DevelopSettings>,
    white_points: &[Option<f32>],
    capture_times: &[Option<i64>],
    lights: &[Option<SeriesLight>],
) -> Vec<Option<AnchorBinding>> {
    let job = read_job(anchors, anchor_packs);
    photo_packs
        .into_iter()
        .enumerate()
        .map(|(index, pack)| {
            job.clone().map(|job| AnchorBinding {
                job,
                pack,
                capture_ts: capture_times[index],
                white_point: white_points[index],
                light: lights[index],
            })
        })
        .collect()
}

/// Capture time of each photo, seconds since epoch: the caller's, else the
/// EXIF date of its features.
fn capture_times(job: &[&PlanPhotoInput], features: &[Option<ImageFeatures>]) -> Vec<Option<i64>> {
    job.iter()
        .zip(features)
        .map(|(photo, features)| {
            photo.capture_ts.or_else(|| {
                let date = features.as_ref()?.exif.date_taken.as_deref()?;
                chrono::NaiveDateTime::parse_from_str(date.trim(), "%Y:%m:%d %H:%M:%S")
                    .ok()
                    .map(|date| date.and_utc().timestamp())
            })
        })
        .collect()
}

/// The pack's develop of each listed photo of the job, as a photo with no
/// develop under it gets it: what the job's residuals are measured against on
/// the anchors, and what they move on the planned photos.
fn pack_develops<'a>(
    pipeline: &ProcessingPipeline,
    job: &[&PlanPhotoInput],
    features: &[Option<ImageFeatures>],
    photos: &[usize],
    profile_of: impl Fn(usize) -> &'a StyleProfile,
) -> Vec<DevelopSettings> {
    photos
        .iter()
        .map(|&index| {
            let ctx = PhotoCtx {
                raw_path: Some(&job[index].raw_path),
                features: features[index].as_ref(),
                base: None,
                shoot: None,
            };
            predict_style(pipeline, &ctx, profile_of(index)).adjustments
        })
        .collect()
}

/// Each photo's camera as-shot white point, in mired.
fn white_points(features: &[Option<ImageFeatures>]) -> Vec<Option<f32>> {
    features
        .iter()
        .map(|features| {
            let cct = features.as_ref()?.color_distribution.camera_neutral_cct as f32;
            (cct > 0.0).then(|| 1e6 / cct)
        })
        .collect()
}

/// Each planned photo's job majority on the pack's conditioning axis, as the
/// Auto's Smart option reads a job's kind: [`kind_scores`] over the photo and
/// the [`JOB_NEIGHBOURS`] photos of the job taken nearest to it within
/// [`JOB_GAP_SECS`], among those the scene model read. `None` without a
/// capture time or a neighbour the scene model read.
fn job_events(
    pack: &StyleProfile,
    features: &[Option<ImageFeatures>],
    capture_times: &[Option<i64>],
    planned: usize,
) -> Vec<Option<String>> {
    let Some(axis) = pack
        .adaptive_model
        .as_ref()
        .map(|model| model.conditioning.axis.as_str())
    else {
        return vec![None; planned];
    };
    let scores = |index: usize| {
        features[index]
            .as_ref()
            .map(|features| features.axis_scores.as_slice())
            .filter(|scores| !scores.is_empty())
    };
    (0..planned)
        .map(|index| {
            let at = capture_times[index]?;
            let mut near: Vec<(i64, usize)> = (0..features.len())
                .filter(|&other| other != index && scores(other).is_some())
                .filter_map(|other| Some(((capture_times[other]? - at).abs(), other)))
                .filter(|(gap, _)| *gap <= JOB_GAP_SECS)
                .collect();
            if near.is_empty() {
                return None;
            }
            near.sort_unstable();
            near.truncate(JOB_NEIGHBOURS);
            let job = std::iter::once(index).chain(near.into_iter().map(|(_, other)| other));
            kind_top(&kind_scores(job.filter_map(&scores)), axis)
        })
        .collect()
}

/// Each photo's job context: the anchor bound to it and its job's majority
/// value, when it has either.
fn shoot_contexts(
    bindings: Vec<Option<AnchorBinding>>,
    job_events: Vec<Option<String>>,
) -> Vec<Option<ShootContext>> {
    bindings
        .into_iter()
        .zip(job_events)
        .map(|(work_anchor, job_event)| {
            (work_anchor.is_some() || job_event.is_some()).then_some(ShootContext {
                work_anchor,
                job_event,
            })
        })
        .collect()
}

fn log_feature_block_accounting(features: &[Option<ImageFeatures>]) {
    let extracted = features.iter().flatten().count();
    let histogram = features
        .iter()
        .flatten()
        .filter(|features| features.histogram.is_some())
        .count();
    let message = format!(
        "batch feature blocks: requested={} extracted={} histogram_present={}",
        features.len(),
        extracted,
        histogram
    );
    if extracted < features.len() || histogram < extracted {
        tracing::warn!("{message}");
    } else {
        tracing::info!("{message}");
    }
}

/// What the run knew, as opposed to what the photos are.
struct PlanFacts {
    seam: crate::lr_seam::SeamVersion,
    work_anchors: u32,
}

/// Shared assembly tail: grouping, per-group counts, provenance-known fields.
fn assemble_plan(
    pack: &StyleProfile,
    photos: &[PlanPhotoInput],
    verdicts: Vec<StyleVerdict>,
    events: &[EventGroup],
    facts: PlanFacts,
) -> BatchPlan {
    let PlanFacts { seam, work_anchors } = facts;
    let mut group_of_photo = vec![String::new(); photos.len()];
    let groups: Vec<PlanGroup> = events
        .iter()
        .enumerate()
        .map(|(ordinal, event)| plan_group(ordinal, event, photos, &verdicts, &mut group_of_photo))
        .collect();

    let entries: Vec<PlanEntry> = photos
        .iter()
        .zip(verdicts)
        .zip(group_of_photo)
        .map(|((photo, verdict), group)| PlanEntry {
            photo: photo.id.clone(),
            raw_path: photo.raw_path.to_string_lossy().into_owned(),
            verdict,
            sidecar_fingerprint: sidecar_fingerprint(photo),
            group,
        })
        .collect();

    let mut plan = BatchPlan {
        schema_version: PLAN_SCHEMA_VERSION,
        source: PlanSource::Predicted,
        pack_id: pack.pack_id.clone().unwrap_or_else(|| pack.id.to_string()),
        pack_hash: crate::pack_hash::canonical_pack_hash(pack),
        model_id: pack.id.to_string(),
        // "lr-native-v1" only with the v1 seam active.
        seam_version: seam.provenance_tag().to_string(),
        entries,
        groups,
        work_anchors,
    };
    // The style's levers go on the record whoever applies the plan.
    for index in 0..plan.entries.len() {
        let by = plan.writer(&plan.entries[index]);
        let verdict = &mut plan.entries[index].verdict;
        if !matches!(verdict.decision, StyleDecision::Abstain { .. }) {
            crate::develop_record::stamp(&mut verdict.adjustments, by, |_| true);
            if let Some(write) = verdict
                .adjustments
                .record
                .as_mut()
                .and_then(|record| record.writes.last_mut())
            {
                write.shift = verdict.shift.clone();
                write.light = verdict.light.clone();
            }
        }
    }
    plan
}

fn plan_group(
    ordinal: usize,
    event: &EventGroup,
    photos: &[PlanPhotoInput],
    verdicts: &[StyleVerdict],
    group_of_photo: &mut [String],
) -> PlanGroup {
    let id = format!("event-{:03}", ordinal + 1);
    let (mut applied, mut prior, mut abstained) = (0, 0, 0);
    for &index in &event.photo_indices {
        group_of_photo[index] = id.clone();
        match verdicts[index].decision {
            StyleDecision::Apply => applied += 1,
            StyleDecision::Prior { .. } => prior += 1,
            StyleDecision::Abstain { .. } => abstained += 1,
        }
    }
    PlanGroup {
        id,
        folders: event.folders.clone(),
        photos: event
            .photo_indices
            .iter()
            .map(|&index| photos[index].id.clone())
            .collect(),
        applied,
        prior,
        abstained,
    }
}

fn default_folder(photo: &PlanPhotoInput) -> String {
    photo.folder.clone().unwrap_or_else(|| {
        photo
            .raw_path
            .parent()
            .map(|parent| parent.to_string_lossy().into_owned())
            .unwrap_or_default()
    })
}

/// Tagged BLAKE3 of the photo's develop sidecar; `None` when absent or
/// unreadable (commit surfaces the error, the plan does not fail).
fn sidecar_fingerprint(photo: &PlanPhotoInput) -> Option<String> {
    sidecar_fingerprint_for_raw(&photo.raw_path)
}

/// The staleness evidence: `plan_batch` records it, `commit_batch` recomputes
/// it and skips on mismatch.
pub(crate) fn sidecar_fingerprint_for_raw(raw_path: &Path) -> Option<String> {
    let xmp_path = existing_sidecar_path(raw_path)?;
    redlnx_core::content_identity::fingerprint_file_tagged(&xmp_path).ok()
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)] // fixtures build config/features field-by-field
#[path = "batch_plan_tests.rs"]
mod tests;
