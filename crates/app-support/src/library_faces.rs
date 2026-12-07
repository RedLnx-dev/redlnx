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

//! The people index's background pass, started by the user: recognition
//! (`faces-embed:<model_id>`), detecting the photos not scanned yet and
//! marking their scan (`faces-detect:<detector_id>`). Same structure as
//! [`crate::library_ingest`]: resumable `ingest_status` queue,
//! [`crate::job_runner::run_batch_job`], Governor quota.
//!
//! The decode workers turn each photo into its oriented 2048 px preview and
//! its slot of the detector's input, letterboxed. The consumer runs the detector four photos a
//! Run and writes each scan normalized to the photo; recognition aligns the
//! faces, gathers their crops across photos and runs the recognizer on whole
//! batches, a short one only when a page of the queue closes. A photo the
//! detector has scanned keeps its scan: recognition reads its points, and a
//! scanned photo without faces is not decoded. A recognition pass that
//! empties its queue then groups the faces into people
//! ([`crate::face_grouping`]).

use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use image::RgbImage;
use redlnx_catalog::{
    EmbeddingProgress, FaceVector, FacesScope, FacesWork, NewFaceDetection, PgPool, Store,
    faces_detect_stage, faces_embed_stage,
};
use redlnx_core::previews::{self, PreviewPixels, PreviewPurpose, PreviewSource};
use redlnx_ml::{
    DetectorInput, FACE_DETECTOR_BATCH, FaceIndexDetector, FaceRecognizer, IndexedFace, align_face,
    eye_distance, yaw_degrees,
};
use uuid::Uuid;

use crate::job_runner::{JobSink, PrepareOutcome, RunnerOptions, run_batch_job};

/// Side of the faces the people view draws while a pass runs: coarse on
/// purpose, they are shown as a mosaic and never as portraits.
pub const RECENT_FACE_SIDE: u32 = 32;

/// How many of the latest faces are kept, and how many a recognizer Run adds.
const RECENT_FACES: usize = 48;
const RECENT_PER_RUN: usize = 4;

static RECENT: Mutex<VecDeque<Vec<u8>>> = Mutex::new(VecDeque::new());

/// The latest faces the running pass recognized, oldest first and end to end,
/// each [`RECENT_FACE_SIDE`] squared RGB8.
pub fn recent_faces() -> Vec<u8> {
    RECENT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .iter()
        .flatten()
        .copied()
        .collect()
}

fn remember_faces(crops: &[RgbImage]) {
    let mut recent = RECENT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    for crop in crops.iter().take(RECENT_PER_RUN) {
        let small = image::imageops::thumbnail(crop, RECENT_FACE_SIDE, RECENT_FACE_SIDE);
        recent.push_back(small.into_raw());
    }
    while recent.len() > RECENT_FACES {
        recent.pop_front();
    }
}

/// Long side of the preview the faces are found and cropped on.
pub const FACES_FRAME_DIM: u32 = 2048;

/// A stored detection's id and its five points in the frame's pixels.
type DetectionPoints = (Uuid, [[f32; 2]; 5]);

/// Photos per consumed unit: two detector Runs between the points where the
/// pass pauses or hands the device over.
const CONSUME_BATCH: usize = 2 * FACE_DETECTOR_BATCH;

/// Declared size of a prepared photo before its decode: a 2048 x 1536 RGB
/// preview and its slot of the detector's input, three f32 planes of 1024².
const PREPARED_ESTIMATE: usize = 2048 * 1536 * 3 + 3 * 1024 * 1024 * 4;

/// The models of one pass: the detector always, the recognizer with its id
/// for a recognition pass.
pub struct FacesModels<'a> {
    pub detector: &'a FaceIndexDetector,
    pub detector_id: &'a str,
    pub recognizer: Option<(&'a FaceRecognizer, &'a str)>,
}

pub struct FacesOptions {
    pub scope: FacesScope,
    pub db_batch: i64,
    /// Bounded slice for proofs (`None` = run to queue exhaustion).
    pub max_assets: Option<usize>,
}

/// Live progress snapshot (the wire shape of the sibling passes, plus the
/// faces found).
#[derive(Debug, Clone, serde::Serialize)]
pub struct FacesProgress {
    pub phase: String,
    pub done: i64,
    pub total: i64,
    pub failed: i64,
    pub faces: usize,
    pub img_per_s: f64,
    pub eta_s: f64,
    pub ep: String,
}

/// End-of-pass accounting, with the time of each step.
#[derive(Debug, Clone, serde::Serialize)]
pub struct FacesPassSummary {
    pub processed: usize,
    pub done: usize,
    pub failed: usize,
    pub faces: usize,
    pub paused: bool,
    pub elapsed_s: f64,
    /// Summed over the decode workers.
    pub decode_cpu_s: f64,
    pub fit_cpu_s: f64,
    pub detect_s: f64,
    pub recognize_s: f64,
    pub write_s: f64,
    pub img_per_s: f64,
    pub ep: String,
}

/// One photo out of the decode workers.
struct FacesInput {
    /// The oriented preview's size.
    frame: (u32, u32),
    /// The detector's input, unless the photo is scanned already.
    detector: Option<DetectorInput>,
    /// The preview itself, kept for the crops of a recognition pass.
    preview: Option<RgbImage>,
}

#[derive(Default)]
struct PrepareTimes {
    decode_ns: AtomicU64,
    fit_ns: AtomicU64,
}

#[derive(Default)]
struct ConsumeTimes {
    detect: Duration,
    recognize: Duration,
    write: Duration,
}

/// Aligned faces waiting for a recognizer Run, across photos, and the photos
/// waiting on them.
#[derive(Default)]
struct CropQueue {
    crops: Vec<RgbImage>,
    detections: Vec<Uuid>,
    /// Each photo with crops queued, and how many, in the crops' order.
    photos: VecDeque<(Uuid, usize)>,
}

impl CropQueue {
    fn push(&mut self, asset_id: Uuid, faces: impl Iterator<Item = (Uuid, RgbImage)>) {
        let before = self.crops.len();
        for (detection, crop) in faces {
            self.detections.push(detection);
            self.crops.push(crop);
        }
        if self.crops.len() > before {
            self.photos.push_back((asset_id, self.crops.len() - before));
        }
    }

    /// The first `count` crops, their detections and the photos whose last
    /// crop they hold.
    fn take(&mut self, count: usize) -> (Vec<RgbImage>, Vec<Uuid>, Vec<Uuid>) {
        let crops = self.crops.drain(..count).collect();
        let detections = self.detections.drain(..count).collect();
        let mut left = count;
        let mut finished = Vec::new();
        while let Some((asset_id, queued)) = self.photos.front_mut() {
            if *queued > left {
                *queued -= left;
                break;
            }
            left -= *queued;
            finished.push(*asset_id);
            self.photos.pop_front();
        }
        (crops, detections, finished)
    }
}

/// The photo's oriented preview, its long side at most [`FACES_FRAME_DIM`].
pub(crate) fn decode_preview(path: &Path) -> Option<RgbImage> {
    let purpose = PreviewPurpose::Viewer {
        max_dim: FACES_FRAME_DIM,
    };
    match previews::resolve(PreviewSource::new(path), purpose).ok()? {
        PreviewPixels::DynamicImage(image) => Some(image.into_rgb8()),
        // A store-less source never returns encoded bytes.
        PreviewPixels::Encoded { bytes, .. } => image::load_from_memory(&bytes)
            .ok()
            .map(|image| image.into_rgb8()),
    }
}

/// Decode what the photo needs: the detector's input when it is not
/// scanned, the preview when recognition may find faces on it.
fn prepare_photo(
    work: &FacesWork,
    recognize: bool,
    times: &PrepareTimes,
) -> PrepareOutcome<FacesInput> {
    let detect = !work.scanned;
    let crop = recognize && (detect || work.faces > 0);
    if !detect && !crop {
        return PrepareOutcome::Ready(FacesInput {
            frame: (0, 0),
            detector: None,
            preview: None,
        });
    }
    let path = Path::new(&work.path);
    if !path.exists() {
        return PrepareOutcome::Failed("missing");
    }
    let started = Instant::now();
    let decoded = decode_preview(path);
    times
        .decode_ns
        .fetch_add(started.elapsed().as_nanos() as u64, Ordering::Relaxed);
    let Some(preview) = decoded else {
        return PrepareOutcome::Failed(crate::job_runner::source_failure(path, "decode"));
    };
    let started = Instant::now();
    let detector = detect.then(|| DetectorInput::new(&preview));
    times
        .fit_ns
        .fetch_add(started.elapsed().as_nanos() as u64, Ordering::Relaxed);
    PrepareOutcome::Ready(FacesInput {
        frame: preview.dimensions(),
        detector,
        preview: crop.then_some(preview),
    })
}

/// The serial (Store + GPU) side of the pass.
struct FacesSink<'pass> {
    runtime: &'pass tokio::runtime::Runtime,
    store: &'pass Store,
    models: &'pass FacesModels<'pass>,
    scope: &'pass FacesScope,
    /// The stage the pass claims by, and the detection stage it completes
    /// for every photo it holds (the same key for a detection pass).
    stage: &'pass str,
    detect_stage: &'pass str,
    baseline: EmbeddingProgress,
    queue: CropQueue,
    times: ConsumeTimes,
    faces: usize,
    /// Pages claimed, and the page of the last grouping the pass started.
    pages: u32,
    grouped_page: u32,
    database_url: &'pass str,
    /// The grouping of a running pass, on a thread of its own so the GPU
    /// keeps working, and the flag that stops it.
    grouping: Option<(std::thread::JoinHandle<()>, Arc<AtomicBool>)>,
}

impl Drop for FacesSink<'_> {
    fn drop(&mut self) {
        self.join_grouping();
    }
}

/// Pages of the queue between two groupings of a running pass, at least,
/// and the share of the photos recognized so far that a grouping waits for.
/// A grouping reads every person of the catalog: at a fixed step a pass would
/// pay for them the square of its length.
const GROUP_EVERY_PAGES: u32 = 5;
const GROUP_EVERY_SHARE: f64 = 0.1;

impl FacesSink<'_> {
    fn ep(&self) -> String {
        match self.models.recognizer {
            Some((recognizer, _)) => recognizer.execution_provider().to_string(),
            None => self.models.detector.execution_provider().to_string(),
        }
    }

    fn timed<T>(
        &mut self,
        write: impl std::future::Future<Output = redlnx_catalog::Result<T>>,
    ) -> Result<T, String> {
        let started = Instant::now();
        let result = self
            .runtime
            .block_on(write)
            .map_err(|error| format!("faces catalog write: {error}"));
        self.times.write += started.elapsed();
        result
    }

    /// The faces of the photos that carry a detector input, by Runs of
    /// [`FACE_DETECTOR_BATCH`]; `None` for the others.
    fn detect(
        &mut self,
        batch: &[(FacesWork, FacesInput)],
    ) -> Result<Vec<Option<Vec<IndexedFace>>>, String> {
        let mut found = vec![None; batch.len()];
        let wanted: Vec<(usize, &DetectorInput)> = batch
            .iter()
            .enumerate()
            .filter_map(|(index, (_, input))| input.detector.as_ref().map(|photo| (index, photo)))
            .collect();
        for chunk in wanted.chunks(FACE_DETECTOR_BATCH) {
            let photos: Vec<&DetectorInput> = chunk.iter().map(|(_, photo)| *photo).collect();
            let started = Instant::now();
            let faces = self
                .models
                .detector
                .detect(&photos)
                .map_err(|error| format!("face detection: {error}"))?;
            self.times.detect += started.elapsed();
            for ((index, _), faces) in chunk.iter().zip(faces) {
                found[*index] = Some(faces);
            }
        }
        Ok(found)
    }

    /// Store the photo's scan; its detections' ids and five points in the
    /// frame's pixels.
    fn save_scan(
        &mut self,
        asset_id: Uuid,
        (width, height): (u32, u32),
        faces: &[IndexedFace],
    ) -> Result<Vec<DetectionPoints>, String> {
        let points: Vec<[[f32; 2]; 5]> = faces
            .iter()
            .map(|face| face.points(width, height))
            .collect();
        let detections: Vec<NewFaceDetection> = faces
            .iter()
            .zip(&points)
            .map(|(face, points)| NewFaceDetection {
                bbox_norm: face.bbox,
                landmarks_norm: std::array::from_fn(|index| face.landmarks[index / 2][index % 2]),
                score: face.score,
                yaw: yaw_degrees(points),
                eye_px: eye_distance(points),
            })
            .collect();
        let (store, detector_id) = (self.store, self.models.detector_id);
        let frame = (width as i32, height as i32);
        let ids = self.timed(store.save_face_scan(asset_id, detector_id, frame, &detections))?;
        self.faces += ids.len();
        Ok(ids.into_iter().zip(points).collect())
    }

    /// The five points of the photo's stored scan, in the frame's pixels.
    fn stored_points(
        &mut self,
        asset_id: Uuid,
        (width, height): (u32, u32),
    ) -> Result<Vec<DetectionPoints>, String> {
        let (store, detector_id) = (self.store, self.models.detector_id);
        let Some(scan) = self.timed(store.face_scan(asset_id, detector_id))? else {
            return Ok(Vec::new());
        };
        Ok(scan
            .detections
            .into_iter()
            .filter_map(|detection| {
                let marks = <[f32; 10]>::try_from(detection.landmarks_norm?.as_slice()).ok()?;
                let points = std::array::from_fn(|point| {
                    [
                        marks[point * 2] * width as f32,
                        marks[point * 2 + 1] * height as f32,
                    ]
                });
                Some((detection.id, points))
            })
            .collect())
    }

    /// One recognizer Run over the first `count` queued crops; the photos it
    /// completes are done.
    fn recognize(&mut self, count: usize) -> Result<(), String> {
        let Some((recognizer, model_id)) = self.models.recognizer else {
            return Ok(());
        };
        let (crops, detections, finished) = self.queue.take(count);
        remember_faces(&crops);
        let started = Instant::now();
        let vectors = recognizer
            .embed(&crops)
            .map_err(|error| format!("face recognition: {error}"))?;
        self.times.recognize += started.elapsed();
        if vectors.len() != detections.len() {
            return Err(format!(
                "face recognizer returned {} vectors for {} faces",
                vectors.len(),
                detections.len()
            ));
        }
        let rows: Vec<FaceVector> = detections
            .into_iter()
            .zip(vectors)
            .map(|(detection_id, vector)| FaceVector {
                detection_id,
                embedding: vector.vector,
                norm: vector.norm,
            })
            .collect();
        let (store, stage) = (self.store, self.stage);
        self.timed(store.save_face_embeddings(model_id, &rows))?;
        self.timed(store.mark_faces_done(stage, &finished))
    }

    /// Group the events with photos recognized since their last grouping.
    fn group(&mut self, pause: &AtomicBool) -> Result<bool, String> {
        let Some((recognizer, model_id)) = self.models.recognizer else {
            return Ok(true);
        };
        let grouped = crate::face_grouping::regroup_faces(
            self.runtime,
            self.store,
            model_id,
            self.models.detector_id,
            crate::face_grouping::engine_recognizer(recognizer.kind()),
            false,
            pause,
        )?;
        if let Some(summary) = &grouped {
            tracing::info!(?summary, "faces grouped");
        }
        Ok(grouped.is_some())
    }

    /// A pass over the whole catalog with a recognizer other than the one
    /// that last grouped the people: its vectors now cover every photo.
    fn switched_recognizer(&mut self) -> Result<bool, String> {
        let Some((_, model_id)) = self.models.recognizer else {
            return Ok(false);
        };
        if *self.scope != FacesScope::default() {
            return Ok(false);
        }
        let last = self
            .runtime
            .block_on(self.store.face_grouping_model())
            .map_err(|error| format!("faces grouping model: {error}"))?;
        Ok(last.as_deref() != Some(model_id))
    }

    /// Pages between two groupings at this point of the pass, a page being
    /// `page` photos.
    fn grouping_step(&self, page: i64) -> u32 {
        let recognized = self.baseline.done + i64::from(self.pages) * page;
        let share = recognized as f64 * GROUP_EVERY_SHARE / page.max(1) as f64;
        (share as u32).max(GROUP_EVERY_PAGES)
    }

    /// Start a grouping of what the pass recognized so far, unless the last
    /// one still runs; whether it started.
    fn group_in_background(&mut self) -> bool {
        let Some((recognizer, model_id)) = self.models.recognizer else {
            return false;
        };
        if self
            .grouping
            .as_ref()
            .is_some_and(|(handle, _)| !handle.is_finished())
        {
            return false;
        }
        self.join_grouping();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let database_url = self.database_url.to_string();
        let model_id = model_id.to_string();
        let detector_id = self.models.detector_id.to_string();
        let kind = crate::face_grouping::engine_recognizer(recognizer.kind());
        let spawned = std::thread::Builder::new()
            .name("faces-grouping".to_string())
            .spawn(move || {
                match crate::face_grouping::regroup_at(
                    &database_url,
                    &model_id,
                    &detector_id,
                    kind,
                    &flag,
                ) {
                    Ok(Some(summary)) => tracing::info!(?summary, "faces grouped during the pass"),
                    Ok(None) => {}
                    Err(error) => tracing::warn!(%error, "faces grouping during the pass failed"),
                }
            });
        match spawned {
            Ok(handle) => {
                self.grouping = Some((handle, stop));
                true
            }
            Err(error) => {
                tracing::warn!(%error, "faces grouping thread");
                false
            }
        }
    }

    /// Stop the pass's grouping thread and wait for it: a stopped grouping
    /// writes nothing, and the next one takes its events again.
    fn join_grouping(&mut self) {
        if let Some((handle, stop)) = self.grouping.take() {
            stop.store(true, Ordering::SeqCst);
            let _ = handle.join();
        }
    }

    /// Every queued crop, the last Run short.
    fn recognize_queued(&mut self) -> Result<(), String> {
        let Some((recognizer, _)) = self.models.recognizer else {
            return Ok(());
        };
        while !self.queue.crops.is_empty() {
            self.recognize(self.queue.crops.len().min(recognizer.batch()))?;
        }
        Ok(())
    }
}

impl JobSink for FacesSink<'_> {
    type Work = FacesWork;
    type Prepared = FacesInput;
    type Progress = FacesProgress;

    fn kind(&self) -> &'static str {
        "faces"
    }

    fn next_batch(&mut self, limit: i64) -> Result<Vec<FacesWork>, String> {
        // A page closes: the photos still waiting on crops are claimable
        // until their vectors land.
        self.recognize_queued()?;
        // People show while a long pass runs: the events touched so far are
        // grouped, and grouped again when more of them comes.
        self.pages += 1;
        tracing::debug!(
            page = self.pages,
            faces = self.faces,
            detect_s = self.times.detect.as_secs_f64(),
            recognize_s = self.times.recognize.as_secs_f64(),
            write_s = self.times.write.as_secs_f64(),
            "faces page"
        );
        if self.pages - self.grouped_page >= self.grouping_step(limit) && self.group_in_background()
        {
            self.grouped_page = self.pages;
        }
        self.runtime
            .block_on(self.store.next_faces_batch(
                self.stage,
                self.models.detector_id,
                self.scope,
                limit,
            ))
            .map_err(|error| format!("next batch: {error}"))
    }

    fn mark_failed(&mut self, work: &FacesWork, reason: &'static str) -> Result<(), String> {
        self.runtime
            .block_on(
                self.store
                    .mark_faces_failed(work.asset_id, self.stage, reason),
            )
            .map_err(|error| format!("mark failed: {error}"))
    }

    fn consume(&mut self, batch: Vec<(FacesWork, FacesInput)>) -> Result<(), String> {
        let found = self.detect(&batch)?;
        let mut scanned = Vec::with_capacity(batch.len());
        let mut finished = Vec::new();
        for ((work, input), faces) in batch.into_iter().zip(found) {
            let points = match faces {
                Some(faces) => self.save_scan(work.asset_id, input.frame, &faces)?,
                None if input.preview.is_some() => {
                    self.stored_points(work.asset_id, input.frame)?
                }
                None => Vec::new(),
            };
            scanned.push(work.asset_id);
            match input.preview {
                Some(preview) if !points.is_empty() => self.queue.push(
                    work.asset_id,
                    points
                        .into_iter()
                        .map(|(id, points)| (id, align_face(&preview, &points))),
                ),
                _ => finished.push(work.asset_id),
            }
        }
        let store = self.store;
        self.timed(store.mark_faces_done(self.detect_stage, &scanned))?;
        let Some((recognizer, _)) = self.models.recognizer else {
            return Ok(());
        };
        self.timed(store.mark_faces_done(self.stage, &finished))?;
        while self.queue.crops.len() >= recognizer.batch() {
            self.recognize(recognizer.batch())?;
        }
        Ok(())
    }

    fn snapshot(
        &mut self,
        phase: &str,
        done_run: usize,
        failed_run: usize,
        elapsed: Duration,
    ) -> FacesProgress {
        let phase = if phase == "running" { "faces" } else { phase };
        let done = self.baseline.done + done_run as i64;
        let failed = self.baseline.failed + failed_run as i64;
        let pending = (self.baseline.total - done - failed).max(0);
        let img_per_s = (done_run + failed_run) as f64 / elapsed.as_secs_f64().max(0.001);
        FacesProgress {
            phase: phase.to_string(),
            done,
            total: self.baseline.total,
            failed,
            faces: self.faces,
            img_per_s,
            eta_s: if img_per_s > 0.0 {
                pending as f64 / img_per_s
            } else {
                0.0
            },
            ep: self.ep(),
        }
    }

    fn pending_after_run(&mut self) -> Result<i64, String> {
        self.runtime
            .block_on(
                self.store
                    .faces_progress(self.stage, self.models.detector_id, self.scope),
            )
            .map(|progress| progress.pending)
            .map_err(|error| format!("final progress: {error}"))
    }

    fn prepare_peak_bytes(work: &FacesWork) -> Result<u64, &'static str> {
        if work.scanned && work.faces == 0 {
            return Ok(0);
        }
        crate::export_budget::estimate_preview_decode(
            Path::new(&work.path),
            (work.width, work.height),
        )
        .ok_or_else(|| crate::job_runner::source_failure(Path::new(&work.path), "decode"))
    }

    /// A recognition pass that reached the end of its queue groups the
    /// faces it recognized; a pause leaves them for the next pass.
    fn finalize(
        &mut self,
        emit: &mut dyn FnMut(&mut Self, &str) -> Result<(), String>,
        pause: &AtomicBool,
    ) -> Result<bool, String> {
        let Some((recognizer, model_id)) = self.models.recognizer else {
            return Ok(true);
        };
        emit(self, "people")?;
        self.join_grouping();
        let grouped = if self.switched_recognizer()? {
            let summary = crate::face_grouping::regroup_fresh(
                self.runtime,
                self.store,
                model_id,
                self.models.detector_id,
                crate::face_grouping::engine_recognizer(recognizer.kind()),
                pause,
            )?;
            if let Some(summary) = &summary {
                tracing::info!(?summary, "faces regrouped for a new recognizer");
            }
            summary.is_some()
        } else {
            self.group(pause)?
        };
        if grouped {
            crate::face_grouping::after_grouping(self.runtime, self.store, model_id, &|| {
                pause.load(Ordering::SeqCst)
            });
        }
        Ok(grouped)
    }

    fn estimate_bytes(work: &FacesWork) -> usize {
        if work.scanned && work.faces == 0 {
            0
        } else {
            PREPARED_ESTIMATE
        }
    }

    fn prepared_bytes(input: &FacesInput) -> usize {
        input.detector.as_ref().map_or(0, DetectorInput::bytes)
            + input
                .preview
                .as_ref()
                .map_or(0, |preview| preview.as_raw().len())
    }
}

/// Run one resumable faces pass: recognition when `models` carries a
/// recognizer, detection otherwise. Blocking: call from a dedicated thread.
/// `pause` stops it at the next consumed unit; crops still queued then are
/// dropped and their photos stay claimable.
pub fn run_faces_pass(
    mut quota: crate::governor::Quota,
    database_url: &str,
    models: &FacesModels<'_>,
    options: &FacesOptions,
    pause: &AtomicBool,
    mut progress: impl FnMut(FacesProgress),
) -> Result<FacesPassSummary, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("faces runtime: {error}"))?;
    let pool = runtime
        .block_on(PgPool::connect(database_url))
        .map_err(|error| format!("faces pool: {error}"))?;
    let store = Store::new(pool.clone());
    let detect_stage = faces_detect_stage(models.detector_id);
    let stage = models.recognizer.map_or_else(
        || detect_stage.clone(),
        |(_, model_id)| faces_embed_stage(model_id),
    );
    let baseline = runtime
        .block_on(store.faces_progress(&stage, models.detector_id, &options.scope))
        .map_err(|error| format!("faces progress: {error}"))?;
    RECENT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clear();
    let started = Instant::now();
    let prepare_times = PrepareTimes::default();
    let recognize = models.recognizer.is_some();

    let mut sink = FacesSink {
        runtime: &runtime,
        store: &store,
        models,
        scope: &options.scope,
        stage: &stage,
        detect_stage: &detect_stage,
        baseline,
        queue: CropQueue::default(),
        times: ConsumeTimes::default(),
        faces: 0,
        pages: 0,
        grouped_page: 0,
        database_url,
        grouping: None,
    };
    let summary = run_batch_job(
        &mut sink,
        |work: &FacesWork| prepare_photo(work, recognize, &prepare_times),
        &mut quota,
        &RunnerOptions {
            db_batch: options.db_batch,
            consume_batch: CONSUME_BATCH,
            max_items: options.max_assets,
            prepared_bytes_budget: usize::try_from(
                redlnx_common::resource_budget::ram(redlnx_common::resource_budget::Part::Render)
                    .capacity_bytes()
                    / 8,
            )
            .unwrap_or(usize::MAX)
            .max(1),
        },
        pause,
        &mut progress,
    )?;
    let ep = sink.ep();
    let (times, faces) = (std::mem::take(&mut sink.times), sink.faces);
    runtime.block_on(pool.close());

    let elapsed = started.elapsed();
    let processed = summary.done + summary.failed;
    let seconds = |counter: &AtomicU64| counter.load(Ordering::Relaxed) as f64 / 1e9;
    Ok(FacesPassSummary {
        processed,
        done: summary.done,
        failed: summary.failed,
        faces,
        paused: summary.paused,
        elapsed_s: elapsed.as_secs_f64(),
        decode_cpu_s: seconds(&prepare_times.decode_ns),
        fit_cpu_s: seconds(&prepare_times.fit_ns),
        detect_s: times.detect.as_secs_f64(),
        recognize_s: times.recognize.as_secs_f64(),
        write_s: times.write.as_secs_f64(),
        img_per_s: processed as f64 / elapsed.as_secs_f64().max(0.001),
        ep,
    })
}
