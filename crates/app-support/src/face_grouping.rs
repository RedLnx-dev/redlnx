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

//! The people index's grouping, run when a recognition pass ends: the events
//! holding photos recognized since their last grouping are grouped again
//! (`redlnx_engine::faces`), each group keeps or finds its person, new
//! people are created, and the result replaces those photos' auto
//! assignments. The user's corrections reach the engine as links between
//! faces, found again on their photo and box.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use redlnx_catalog::faces::{ANCHOR_IOU, box_iou};
use redlnx_catalog::{
    AssignmentSource, ConstraintKind, GroupingFace, PersonConstraint, PgPool, SeedFloors, Store,
};
use redlnx_engine::faces::{
    EventFaces, FaceInput, FaceLinks, GroupedEvent, GroupingParams, KnownPrototypes, PersonRef,
    Recognizer, assign_people, group_event,
};
use redlnx_ml::RecognizerKind;
use uuid::Uuid;

/// One grouping at a time, and no correction while one runs: a grouping
/// reads the people and writes them back seconds later, so a merge or a "not
/// this person" made in between would be undone.
pub fn grouping_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

/// What a grouping is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum GroupingStep {
    /// Faces into groups, event by event; counted in photos.
    Faces,
    /// Groups into people, across events.
    People,
    Saving,
    /// The vector index the likeness queries read.
    Index,
}

/// Where the grouping that runs now stands; `total` is 0 for a step that is
/// not counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct GroupingProgress {
    pub step: GroupingStep,
    pub done: usize,
    pub total: usize,
}

static PROGRESS: Mutex<Option<GroupingProgress>> = Mutex::new(None);

/// The running grouping's progress; `None` when none runs.
pub fn grouping_progress() -> Option<GroupingProgress> {
    *PROGRESS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub(crate) fn show_grouping(step: GroupingStep, done: usize, total: usize) {
    *PROGRESS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) =
        Some(GroupingProgress { step, done, total });
}

/// The index build's progress, in blocks of the vectors' table.
pub(crate) fn show_index(done: i64, total: i64) {
    show_grouping(
        GroupingStep::Index,
        usize::try_from(done).unwrap_or(0),
        usize::try_from(total).unwrap_or(0),
    );
}

pub(crate) fn hide_grouping() {
    *PROGRESS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
}

/// What follows a grouping of the whole catalog, while it still has the
/// user's patience: the people are counted, so the list that follows reads
/// the count kept, and the vectors' index is built where it is not. `stop`
/// ends the index build.
pub(crate) fn after_grouping(
    runtime: &tokio::runtime::Runtime,
    store: &Store,
    model_id: &str,
    stop: &(dyn Fn() -> bool + Sync),
) {
    show_grouping(GroupingStep::Saving, 0, 0);
    let cut = crate::command_support::library::cut_face_crops();
    if let Err(error) = runtime.block_on(store.count_catalog_people(model_id, &cut)) {
        tracing::warn!(%error, "people count after grouping");
    }
    show_grouping(GroupingStep::Index, 0, 0);
    let indexed = runtime.block_on(store.ensure_face_hnsw_index_until(model_id, stop, &show_index));
    hide_grouping();
    match indexed {
        Ok(Some(seconds)) => tracing::info!(seconds, "face vector index built"),
        Ok(None) => {}
        Err(error) => tracing::warn!(%error, "face vector index"),
    }
}

/// Hides the progress when the grouping ends, however it ends.
struct Shown;

impl Drop for Shown {
    fn drop(&mut self) {
        hide_grouping();
    }
}

pub fn engine_recognizer(kind: RecognizerKind) -> Recognizer {
    match kind {
        RecognizerKind::ArcFaceR50 => Recognizer::ArcFaceR50,
        RecognizerKind::SFace => Recognizer::SFace,
    }
}

/// Photos of one grouped slice, and the Seed faces it holds: a longer or more
/// crowded event is grouped in slices of consecutive captures, so one slice's
/// exact similarities stay within a few hundred MB.
const EVENT_SLICE_PHOTOS: usize = 3000;
const EVENT_SLICE_SEEDS: usize = 12_000;

/// Photos whose faces are read at once while a slice fills; a divisor of
/// [`EVENT_SLICE_PHOTOS`]. One read that alone passes
/// [`EVENT_SLICE_SEEDS`] is a slice of its own.
const SLICE_LOAD_PHOTOS: usize = 250;

#[derive(Debug, Clone, serde::Serialize)]
pub struct GroupingSummary {
    pub events: usize,
    pub faces: usize,
    pub groups: usize,
    pub new_people: usize,
    pub threshold: f32,
    pub elapsed_s: f64,
}

/// The people the engine sees, as dense numbers.
#[derive(Default)]
struct PeopleIndex {
    ids: Vec<Uuid>,
    numbers: HashMap<Uuid, u32>,
}

impl PeopleIndex {
    fn number(&mut self, id: Uuid) -> u32 {
        *self.numbers.entry(id).or_insert_with(|| {
            self.ids.push(id);
            (self.ids.len() - 1) as u32
        })
    }
}

/// The user's corrections anchored on a photo and a box, by photo.
#[derive(Default)]
struct Corrections {
    confirmed: HashMap<Uuid, Vec<(Uuid, [f32; 4])>>,
    rejected: HashMap<Uuid, Vec<(Uuid, [f32; 4])>>,
    not_faces: HashMap<Uuid, Vec<[f32; 4]>>,
    apart: Vec<(Uuid, Uuid)>,
}

impl Corrections {
    fn new(constraints: Vec<(Uuid, PersonConstraint)>) -> Self {
        let mut corrections = Self::default();
        for (_, constraint) in constraints {
            let anchor = constraint.asset_id.zip(constraint.bbox_norm);
            match (constraint.kind, constraint.person_id, anchor) {
                (ConstraintKind::Confirm, Some(person), Some((asset, bbox))) => corrections
                    .confirmed
                    .entry(asset)
                    .or_default()
                    .push((person, bbox)),
                (ConstraintKind::Reject, Some(person), Some((asset, bbox))) => corrections
                    .rejected
                    .entry(asset)
                    .or_default()
                    .push((person, bbox)),
                (ConstraintKind::NotAFace, _, Some((asset, bbox))) => {
                    corrections.not_faces.entry(asset).or_default().push(bbox)
                }
                (ConstraintKind::NeverMerge, Some(person), _) => {
                    if let Some(other) = constraint.other_person_id {
                        corrections.apart.push((person, other));
                    }
                }
                _ => {}
            }
        }
        corrections
    }

    fn not_a_face(&self, face: &GroupingFace) -> bool {
        self.not_faces.get(&face.asset_id).is_some_and(|boxes| {
            boxes
                .iter()
                .any(|bbox| box_iou(bbox, &face.bbox_norm) >= ANCHOR_IOU)
        })
    }

    /// The people of the photo's corrections whose box is the face's.
    fn anchored<'a>(
        list: &'a HashMap<Uuid, Vec<(Uuid, [f32; 4])>>,
        face: &'a GroupingFace,
    ) -> impl Iterator<Item = Uuid> + 'a {
        list.get(&face.asset_id)
            .into_iter()
            .flatten()
            .filter(|(_, bbox)| box_iou(bbox, &face.bbox_norm) >= ANCHOR_IOU)
            .map(|(person, _)| *person)
    }
}

/// One grouped slice of an event and the detections behind its faces.
struct Slice {
    detections: Vec<Uuid>,
    links: FaceLinks,
}

fn face_input(face: &GroupingFace, photo: u32) -> FaceInput {
    FaceInput {
        photo,
        score: face.score,
        eye_px: face.eye_px,
        yaw: face.yaw,
        norm: face.norm,
    }
}

/// What the user and the last grouping say of the slice's faces; with
/// `kept`, the last grouping speaks only for those people.
fn face_links(
    faces: &[GroupingFace],
    corrections: &Corrections,
    people: &mut PeopleIndex,
    kept: Option<&HashSet<Uuid>>,
) -> FaceLinks {
    let mut links = FaceLinks::default();
    for (index, face) in faces.iter().enumerate() {
        let user = face
            .person
            .filter(|(_, source)| *source != AssignmentSource::Auto)
            .map(|(person, _)| person);
        let confirmed = user.or_else(|| Corrections::anchored(&corrections.confirmed, face).next());
        links
            .pinned
            .push(confirmed.map(|person| people.number(person)));
        links.previous.push(
            face.person
                .map(|(person, _)| person)
                .filter(|person| kept.is_none_or(|kept| kept.contains(person)))
                .map(|person| people.number(person)),
        );
        for person in Corrections::anchored(&corrections.rejected, face) {
            links.rejected.push((index, people.number(person)));
        }
    }
    links.rejected.sort_unstable();
    links.apart = corrections
        .apart
        .iter()
        .map(|&(a, b)| {
            let (a, b) = (people.number(a), people.number(b));
            (a.min(b), a.max(b))
        })
        .collect();
    links.apart.sort_unstable();
    links
}

/// Group one slice: its faces less the boxes the user said hold none.
fn group_slice(
    mut faces: Vec<GroupingFace>,
    corrections: &Corrections,
    people: &mut PeopleIndex,
    kept: Option<&HashSet<Uuid>>,
    params: &GroupingParams,
    threshold: f32,
) -> Result<(Slice, GroupedEvent, usize), String> {
    faces.retain(|face| !corrections.not_a_face(face));
    let dim = faces.first().map_or(0, |face| face.embedding.len());
    if faces.iter().any(|face| face.embedding.len() != dim) {
        return Err("face vectors of two sizes in one grouping".to_string());
    }
    let mut photos: Vec<Uuid> = Vec::new();
    let inputs: Vec<FaceInput> = faces
        .iter()
        .map(|face| {
            let photo = photos
                .iter()
                .position(|known| *known == face.asset_id)
                .unwrap_or_else(|| {
                    photos.push(face.asset_id);
                    photos.len() - 1
                });
            face_input(face, photo as u32)
        })
        .collect();
    let vectors: Vec<f32> = faces
        .iter()
        .flat_map(|face| face.embedding.iter().copied())
        .collect();
    let links = face_links(&faces, corrections, people, kept);
    let event = EventFaces {
        faces: &inputs,
        vectors: &vectors,
        dim,
        links: &links,
    };
    let grouped = GroupedEvent::new(&event, params, group_event(&event, params, threshold));
    let detections = faces.iter().map(|face| face.detection_id).collect();
    Ok((Slice { detections, links }, grouped, dim))
}

/// Group again the events with photos `model_id` recognized since their last
/// grouping and write the result. `fresh` groups from scratch: only named
/// and hidden people and the user's corrections carry over. `None` when
/// `pause` stopped it before the write, which leaves the catalog as it was.
pub fn regroup_faces(
    runtime: &tokio::runtime::Runtime,
    store: &Store,
    model_id: &str,
    detector_id: &str,
    recognizer: Recognizer,
    fresh: bool,
    pause: &AtomicBool,
) -> Result<Option<GroupingSummary>, String> {
    let _held = grouping_lock().blocking_lock();
    let _shown = Shown;
    let started = Instant::now();
    let catalog = |error: redlnx_catalog::CatalogError| format!("faces grouping: {error}");
    let params = GroupingParams::for_recognizer(recognizer);
    let floors = SeedFloors {
        score: params.seed_score,
        eye_px: params.seed_eye_px,
        yaw: params.seed_yaw,
        norm: params.seed_norm,
    };
    let events = runtime
        .block_on(store.face_events_to_group(model_id, detector_id))
        .map_err(catalog)?;
    if events.is_empty() {
        return Ok(Some(GroupingSummary {
            events: 0,
            faces: 0,
            groups: 0,
            new_people: 0,
            threshold: params.default_threshold,
            elapsed_s: started.elapsed().as_secs_f64(),
        }));
    }
    let same_photo = runtime
        .block_on(store.face_same_photo_similarities(model_id, detector_id, floors))
        .map_err(catalog)?;
    let threshold = params.calibrated_threshold(same_photo);
    let corrections = Corrections::new(
        runtime
            .block_on(store.person_constraints())
            .map_err(catalog)?,
    );
    let kept: Option<HashSet<Uuid>> = if fresh {
        Some(
            runtime
                .block_on(store.kept_people())
                .map_err(catalog)?
                .into_iter()
                .collect(),
        )
    } else {
        None
    };
    let mut people = PeopleIndex::default();
    let (mut slices, mut grouped, mut dim, mut faces) = (Vec::new(), Vec::new(), 0, 0);
    let photos: Vec<Uuid> = events
        .iter()
        .flat_map(|(_, photos)| photos.iter().copied())
        .collect();
    let mut group = |rows: Vec<GroupingFace>| -> Result<(), String> {
        let (slice, slice_grouped, slice_dim) = group_slice(
            rows,
            &corrections,
            &mut people,
            kept.as_ref(),
            &params,
            threshold,
        )?;
        dim = dim.max(slice_dim);
        slices.push(slice);
        grouped.push(slice_grouped);
        Ok(())
    };
    let mut read = 0;
    show_grouping(GroupingStep::Faces, read, photos.len());
    for (_, event_photos) in &events {
        let mut slice: Vec<GroupingFace> = Vec::new();
        let (mut slice_photos, mut slice_seeds) = (0, 0);
        for loaded in event_photos.chunks(SLICE_LOAD_PHOTOS) {
            if pause.load(Ordering::SeqCst) {
                return Ok(None);
            }
            let rows = runtime
                .block_on(store.face_grouping_faces(model_id, detector_id, loaded))
                .map_err(catalog)?;
            faces += rows.len();
            let seeds = rows
                .iter()
                .filter(|face| params.is_seed(&face_input(face, 0)))
                .count();
            if slice_photos > 0
                && (slice_photos + loaded.len() > EVENT_SLICE_PHOTOS
                    || slice_seeds + seeds > EVENT_SLICE_SEEDS)
            {
                group(std::mem::take(&mut slice))?;
                (slice_photos, slice_seeds) = (0, 0);
            }
            slice.extend(rows);
            slice_photos += loaded.len();
            slice_seeds += seeds;
            read += loaded.len();
            show_grouping(GroupingStep::Faces, read, photos.len());
        }
        group(slice)?;
    }
    show_grouping(GroupingStep::People, 0, 0);
    let known: Vec<KnownPrototypes> = runtime
        .block_on(store.person_prototypes(model_id, detector_id, floors, &photos))
        .map_err(catalog)?
        .into_iter()
        .map(|set| KnownPrototypes {
            person: people.number(set.person_id),
            prototypes: set.embeddings.concat(),
        })
        .collect();
    let matched = assign_people(&mut grouped, &known, dim, &params, &|done, whole| {
        show_grouping(GroupingStep::People, done, whole)
    });
    let new_people: Vec<Uuid> = (0..matched).map(|_| Uuid::now_v7()).collect();
    let mut assignments = Vec::new();
    for (slice, grouped) in slices.iter().zip(&grouped) {
        for (detection, person) in slice
            .detections
            .iter()
            .zip(grouped.face_people(&slice.links))
        {
            let person = match person {
                Some(PersonRef::Known(number)) => people.ids[number as usize],
                Some(PersonRef::New(index)) => new_people[index],
                None => continue,
            };
            assignments.push((*detection, person));
        }
    }
    if pause.load(Ordering::SeqCst) {
        return Ok(None);
    }
    show_grouping(GroupingStep::Saving, 0, 0);
    runtime
        .block_on(store.apply_face_grouping(model_id, &photos, &new_people, &assignments))
        .map_err(catalog)?;
    Ok(Some(GroupingSummary {
        events: events.len(),
        faces,
        groups: grouped.iter().map(|event| event.groups.len()).sum(),
        new_people: new_people.len(),
        threshold,
        elapsed_s: started.elapsed().as_secs_f64(),
    }))
}

fn connect(database_url: &str) -> Result<(tokio::runtime::Runtime, Store), String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("faces runtime: {error}"))?;
    let pool = runtime
        .block_on(PgPool::connect(database_url))
        .map_err(|error| format!("faces pool: {error}"))?;
    Ok((runtime, Store::new(pool)))
}

/// [`regroup_faces`] on a connection of its own, for a thread outside the
/// pass's.
pub fn regroup_at(
    database_url: &str,
    model_id: &str,
    detector_id: &str,
    recognizer: Recognizer,
    pause: &AtomicBool,
) -> Result<Option<GroupingSummary>, String> {
    let (runtime, store) = connect(database_url)?;
    regroup_faces(
        &runtime,
        &store,
        model_id,
        detector_id,
        recognizer,
        false,
        pause,
    )
}

/// Group every recognized photo again from its saved vectors and record
/// `model_id` as the recognizer that grouped the people: named and hidden
/// people, merged people and the user's corrections stay, other anonymous
/// people form anew. `None` when `pause` stopped it.
pub(crate) fn regroup_fresh(
    runtime: &tokio::runtime::Runtime,
    store: &Store,
    model_id: &str,
    detector_id: &str,
    recognizer: Recognizer,
    pause: &AtomicBool,
) -> Result<Option<GroupingSummary>, String> {
    runtime
        .block_on(store.reset_face_grouping(model_id))
        .map_err(|error| format!("faces grouping: {error}"))?;
    let grouped = regroup_faces(
        runtime,
        store,
        model_id,
        detector_id,
        recognizer,
        true,
        pause,
    )?;
    if grouped.is_some() {
        runtime
            .block_on(store.set_face_grouping_model(model_id))
            .map_err(|error| format!("faces grouping model: {error}"))?;
    }
    Ok(grouped)
}

/// [`regroup_fresh`] on a connection of its own, then what follows a grouping.
pub fn regroup_catalog(
    database_url: &str,
    model_id: &str,
    detector_id: &str,
    kind: RecognizerKind,
) -> Result<Option<GroupingSummary>, String> {
    let (runtime, store) = connect(database_url)?;
    let grouped = regroup_fresh(
        &runtime,
        &store,
        model_id,
        detector_id,
        engine_recognizer(kind),
        &AtomicBool::new(false),
    )?;
    after_grouping(&runtime, &store, model_id, &|| false);
    Ok(grouped)
}
