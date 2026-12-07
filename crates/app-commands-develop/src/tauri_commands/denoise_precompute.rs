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
// AI denoise prepared ahead of the open: after a paste that turns it on for
// many photos, each first open would run the network (about 3 s on a 40 MP
// frame); planes prepared in the background make it a plane read. A plane's
// identity is the network's input, so each base is prepared as the develop
// session prepares it (DCP, lens profile, highlight and CA levers, native
// size). One photo at a time on the GPU token, only while no develop render
// runs.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use redlnx_app::denoise_precompute::{self as queue, DenoisePrecomputeProgress};
use redlnx_app::governor::{JobKind, governor};
use redlnx_app::job_runner::{JobSink, PrepareOutcome, RunnerOptions, run_batch_job};
use redlnx_render::denoise_plane::{
    DenoisePlaneOutcome, DenoisePlaneStore, PendingDenoiseCollateral,
};
use redlnx_render::operators::ai_denoise_bayer::{BayerExecutionMode, source_requested};
use redlnx_render::{RenderContext, prepare_preview_base_adjusted_with_denoise_cancellable};
use redlnx_xmp::XmpLoadState;
use tauri::{AppHandle, Emitter, Manager};

use crate::state::AppState;

/// How long the develop renders must have stayed idle before a photo starts,
/// as for the neighbour prefetch: a drag leaves gaps of a frame between renders.
const RENDER_QUIET_MS: u64 = 400;
const PROBE_LIMIT: usize = 60;

pub(crate) fn compatible_plane(path: &Path, model: redlnx_common::AiDenoiseModel) -> bool {
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut header = [0u8; 12];
    if file.read_exact(&mut header).is_err() || &header[..8] != b"RLNRPLN\0" {
        return false;
    }
    let min_bytes = match u16::from_le_bytes([header[8], header[9]]) {
        1 => 60,
        2 => 84,
        _ => return false,
    };
    if !file
        .metadata()
        .is_ok_and(|metadata| metadata.len() >= min_bytes)
    {
        return false;
    }
    let Ok(codec) =
        redlnx_render::denoise_plane::DenoisePlaneCodec::try_from(u16::from_le_bytes([
            header[10], header[11],
        ]))
    else {
        return false;
    };
    let sensor = matches!(
        codec,
        redlnx_render::denoise_plane::DenoisePlaneCodec::LosslessFloat
            | redlnx_render::denoise_plane::DenoisePlaneCodec::SensorJxlBayer
            | redlnx_render::denoise_plane::DenoisePlaneCodec::SensorJxlXtrans
    );
    match model {
        redlnx_common::AiDenoiseModel::RawNind => !sensor,
        // TreeNet keeps its camera RGB in JPEG XL, never a sensor plane.
        redlnx_common::AiDenoiseModel::TreeNet => {
            codec == redlnx_render::denoise_plane::DenoisePlaneCodec::Jxl
        }
        redlnx_common::AiDenoiseModel::Ansel => sensor,
    }
}

/// Check only the loaded develop page. The renderer validates a present
/// collateral's full identity when it opens the photo.
#[tauri::command]
pub async fn denoise_precompute_probe(
    app: AppHandle,
    paths: Vec<String>,
) -> Result<Vec<String>, String> {
    if paths.len() > PROBE_LIMIT {
        return Err(format!(
            "AI denoise probe is limited to {PROBE_LIMIT} photos"
        ));
    }
    let placement = app.state::<AppState>().collateral_placement()?;
    tauri::async_runtime::spawn_blocking(move || {
        let mut missing = Vec::new();
        for photo in paths {
            let path = Path::new(&photo);
            if !path.is_file() {
                continue;
            }
            let xmp_path = redlnx_core::files::get_xmp_path(path);
            let XmpLoadState::Parsed(adjustments) =
                redlnx_catalog::ImportedDevelop::load_sidecar(None, &xmp_path)
            else {
                continue;
            };
            if adjustments.ai_denoise.render_strength() == 0.0 {
                continue;
            }
            let Some(store) = redlnx_app::collateral::denoise_plane_store(&placement, path) else {
                continue;
            };
            if !compatible_plane(store.path(), adjustments.ai_denoise.model) {
                missing.push(photo);
            }
        }
        missing
    })
    .await
    .map_err(|error| format!("AI denoise probe failed: {error}"))
}

/// Queue `paths` for background preparation; the photos already waiting are
/// not queued twice.
#[tauri::command]
pub fn denoise_precompute_enqueue(app: AppHandle, paths: Vec<String>) -> Result<(), String> {
    if queue::enqueue(paths.into_iter().map(PathBuf::from)) {
        std::thread::Builder::new()
            .name("denoise-precompute".into())
            .spawn(move || run(app))
            .map_err(|error| {
                queue::cancel();
                queue::pass_ended();
                format!("denoise precompute thread: {error}")
            })?;
    }
    Ok(())
}

#[tauri::command]
pub fn denoise_precompute_cancel() {
    queue::cancel();
}

#[tauri::command]
pub fn denoise_precompute_progress() -> DenoisePrecomputeProgress {
    queue::progress()
}

/// The user's go for the open photo's held Sensor Denoise: its session runs it
/// now, as an open without the hold would have.
#[tauri::command]
pub fn denoise_hold_release(app: AppHandle, photo_path: String) -> Result<(), String> {
    let state = app.state::<AppState>();
    {
        let mut guard = state
            .manual_edit
            .0
            .lock()
            .map_err(|_| "manual-edit session lock poisoned")?;
        match guard.as_mut() {
            Some(session)
                if session.photo_path == Path::new(&photo_path)
                    && session.denoise_held.is_some() =>
            {
                session.denoise_held = None;
            }
            _ => return Ok(()),
        }
    }
    super::render_session::republish_latest(&state);
    Ok(())
}

/// A photo decoded ahead of its GPU stage.
struct Decoded {
    frame: redlnx_core::RawLinearFrame,
    ctx: RenderContext,
    adjustments: redlnx_common::DevelopSettings,
    strength: f32,
    store: DenoisePlaneStore,
    /// Held from before the decode to the end of the base.
    claim: super::export_perf::PhotoClaim,
}

enum Prepared {
    Frame(Box<Decoded>),
    /// Nothing to prepare: no AI denoise on it, no sidecar, not a RAW, a plane
    /// of its model already written, or the photo is open and its session
    /// prepares it.
    Skipped,
}

/// The collateral encode of the previous photo, CPU work that overlaps the
/// next photo's inference on the GPU. At most one is in flight, so the queue
/// never holds more than one extra full-resolution plane.
struct Encoding {
    photo: String,
    handle: tauri::async_runtime::JoinHandle<Result<Option<DenoisePlaneOutcome>, String>>,
}

async fn settle(encoding: &mut Option<Encoding>) {
    let Some(Encoding { photo, handle }) = encoding.take() else {
        return;
    };
    match handle
        .await
        .map_err(|error| format!("denoise persistence panicked: {error}"))
        .and_then(|result| result)
    {
        Ok(Some(outcome)) => super::denoise_census::record(vec![(photo, outcome)]).await,
        Ok(None) => {}
        Err(error) => tracing::warn!(
            target: "redlnx_app::denoise_precompute",
            photo,
            %error,
            "denoise collateral persistence failed; the open will run it"
        ),
    }
}

/// Photos claimed per pass batch: one sensor group at most.
const CLAIM_BATCH: i64 = 256;

/// The queue on the batch runner: decodes run ahead on the Governor's share,
/// each admitted by the RAM budget, while the GPU stage takes one photo at a
/// time.
fn run(app: AppHandle) {
    // The ncnn network loads once for the queue instead of once per photo.
    let _network = redlnx_render::NcnnBatchHold::take();
    let mut sink = PrecomputeSink {
        app: app.clone(),
        renders: governor().render_signal(),
        quiet_ready: false,
        encoding: None,
        last_finish: Instant::now(),
        engines: Vec::new(),
    };
    loop {
        if let Err(error) = run_pass(&app, &mut sink) {
            tracing::warn!(
                target: "redlnx_app::denoise_precompute",
                %error,
                "denoise precompute pass failed; the opens will run it"
            );
            queue::cancel();
        }
        tauri::async_runtime::block_on(settle(&mut sink.encoding));
        if !queue::pass_ended() {
            break;
        }
    }
    let _ = app.emit("denoise-precompute-current", "");
}

fn run_pass(app: &AppHandle, sink: &mut PrecomputeSink) -> Result<(), String> {
    let mut quota = governor().acquire_blocking(JobKind::DevelopPreview)?;
    sink.last_finish = Instant::now();
    run_batch_job(
        sink,
        |path: &PathBuf| decode_ahead(app, path),
        &mut quota,
        &RunnerOptions {
            db_batch: CLAIM_BATCH,
            consume_batch: 1,
            max_items: None,
            // Each decode holds its photo's claim on the RAM budget instead.
            prepared_bytes_budget: 0,
        },
        queue::cancel_flag(),
        |()| {},
    )
    .map(|_| ())
}

struct PrecomputeSink {
    app: AppHandle,
    renders: tokio::sync::watch::Receiver<bool>,
    quiet_ready: bool,
    encoding: Option<Encoding>,
    /// End of the previous photo: the interval to the next one is the queue's
    /// real per-photo throughput, decodes overlapped.
    last_finish: Instant,
    /// The sensor models and sensors (Bayer or not) whose vendor engine this
    /// queue already compiled, or found compiled.
    engines: Vec<(redlnx_common::AiDenoiseModel, bool)>,
}

impl JobSink for PrecomputeSink {
    type Work = PathBuf;
    type Prepared = Prepared;
    type Progress = ();

    fn kind(&self) -> &'static str {
        "denoise"
    }

    fn next_batch(&mut self, limit: i64) -> Result<Vec<PathBuf>, String> {
        rank_pending();
        Ok(queue::claim(usize::try_from(limit).unwrap_or(0)))
    }

    fn mark_failed(&mut self, work: &PathBuf, _reason: &'static str) -> Result<(), String> {
        queue::fail_claimed(work);
        Ok(())
    }

    fn consume(&mut self, batch: Vec<(PathBuf, Prepared)>) -> Result<(), String> {
        for (path, prepared) in batch {
            self.develop(path, prepared);
        }
        Ok(())
    }

    fn snapshot(&mut self, _phase: &str, _done: usize, _failed: usize, _elapsed: Duration) {}

    fn pending_after_run(&mut self) -> Result<i64, String> {
        Ok(0)
    }

    fn finalize(
        &mut self,
        _emit: &mut dyn FnMut(&mut Self, &str) -> Result<(), String>,
        _pause: &AtomicBool,
    ) -> Result<bool, String> {
        Ok(true)
    }
}

impl PrecomputeSink {
    fn develop(&mut self, path: PathBuf, prepared: Prepared) {
        // A cancel drops the photos already decoded: the count left them.
        if queue::is_cancelled() {
            return;
        }
        let photo = path.display().to_string();
        queue::begin(&path);
        let _ = self.app.emit("denoise-precompute-current", &photo);
        let decoded = match prepared {
            // Opened since its decode: the session prepares it.
            Prepared::Frame(decoded) if !is_open(&self.app, &path) => Some(decoded),
            _ => None,
        };
        if let Some(decoded) = decoded {
            self.compile_engine(&decoded);
            tauri::async_runtime::block_on(render_quiet(&mut self.renders, &mut self.quiet_ready));
            match base(*decoded) {
                Ok(Some((pending, store))) => self.finish_plane(photo, pending, store),
                Ok(None) => queue::abandon_one(),
                Err(error) => {
                    tracing::warn!(
                        target: "redlnx_app::denoise_precompute",
                        photo,
                        %error,
                        "denoise plane preparation failed; the open will run it"
                    );
                    queue::finish_one(false, None);
                }
            }
        } else {
            queue::finish_one(true, None);
        }
        self.last_finish = Instant::now();
        let _ = self.app.emit("denoise-precompute-current", "");
    }

    /// The vendor engine this photo's model runs on for its sensor, compiled
    /// before the queue's first photo of them: the whole queue then runs on it
    /// instead of the generic engine until the next rest compiles it.
    fn compile_engine(&mut self, decoded: &Decoded) {
        let (Some(plan), Some(cfa)) = (decoded.ctx.nr_plan.as_deref(), decoded.frame.cfa()) else {
            return;
        };
        // The sensors cfa_denoise runs: RGB Bayer and X-Trans.
        let bayer = cfa.width == 2 && cfa.height == 2 && cfa.is_rgb();
        if !bayer && !(cfa.width == 6 && cfa.height == 6 && cfa.is_rgb()) {
            return;
        }
        let engine = (decoded.adjustments.ai_denoise.model, bayer);
        if self.engines.contains(&engine) {
            return;
        }
        redlnx_app::engine_compile::compile_for_denoise(
            plan,
            engine.0,
            engine.1,
            queue::is_cancelled,
        );
        // A cancelled wait compiled nothing: a paste resuming this queue asks again.
        if !queue::is_cancelled() {
            self.engines.push(engine);
        }
    }

    fn finish_plane(
        &mut self,
        photo: String,
        pending: Option<Arc<PendingDenoiseCollateral>>,
        store: DenoisePlaneStore,
    ) {
        // The previous collateral lands before this one queues, so the
        // elapsed time is the real per-photo throughput of the queue.
        tauri::async_runtime::block_on(settle(&mut self.encoding));
        let reused = store.outcome().is_some_and(|outcome| outcome.reused);
        tracing::info!(
            target: "redlnx_app::denoise_precompute",
            photo,
            reused,
            "denoise plane prepared"
        );
        let computed = (!reused).then(|| self.last_finish.elapsed());
        queue::finish_one(true, computed);
        match pending {
            Some(pending) => {
                let handle = tauri::async_runtime::spawn_blocking(move || {
                    pending.persist()?;
                    Ok(store.outcome())
                });
                self.encoding = Some(Encoding { photo, handle });
            }
            None => {
                if let Some(outcome) = store.outcome() {
                    tauri::async_runtime::block_on(super::denoise_census::record(vec![(
                        photo, outcome,
                    )]));
                }
            }
        }
    }
}

/// Group the waiting photos by sensor, X-Trans before Bayer, from the RAW
/// header alone: each sensor's network then loads once. Only a Fuji file can
/// be X-Trans, so only those are opened: on a NAS each header is a round trip.
fn rank_pending() {
    let ranked = queue::unranked().into_iter().map(|path| {
        let fuji = path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("raf"));
        let rank = match fuji
            .then(|| redlnx_core::raw_cfa::cfa_width(&path))
            .flatten()
        {
            Some(6) => 0,
            _ => 1,
        };
        (path, rank)
    });
    queue::set_ranks(ranked.collect::<Vec<_>>());
}

/// Wait until no develop render has run for [`RENDER_QUIET_MS`].
async fn render_quiet(renders: &mut tokio::sync::watch::Receiver<bool>, quiet_ready: &mut bool) {
    if *quiet_ready && !*renders.borrow() && !renders.has_changed().unwrap_or(true) {
        return;
    }
    loop {
        if queue::is_cancelled() || renders.wait_for(|active| !*active).await.is_err() {
            return;
        }
        renders.mark_unchanged();
        tokio::time::sleep(Duration::from_millis(RENDER_QUIET_MS)).await;
        if !renders.has_changed().unwrap_or(false) {
            *quiet_ready = true;
            return;
        }
    }
}

fn is_open(app: &AppHandle, path: &Path) -> bool {
    app.state::<AppState>()
        .manual_edit
        .0
        .lock()
        .ok()
        .and_then(|guard| guard.as_ref().map(|session| session.photo_path == path))
        .unwrap_or(false)
}

/// The runner's prepare stage, on its pool at the Governor's share.
fn decode_ahead(app: &AppHandle, path: &Path) -> PrepareOutcome<Prepared> {
    let decoded = redlnx_render::admission_lane::scope(
        redlnx_render::admission_lane::Lane::Background,
        || decode(app, path),
    );
    match decoded {
        Ok(Some(prepared)) => PrepareOutcome::Ready(prepared),
        Ok(None) => PrepareOutcome::Skipped,
        Err(error) => {
            tracing::warn!(
                target: "redlnx_app::denoise_precompute",
                photo = %path.display(),
                %error,
                "denoise plane preparation failed; the open will run it"
            );
            PrepareOutcome::Failed("decode")
        }
    }
}

/// `None` = cancelled.
fn decode(app: &AppHandle, path: &Path) -> Result<Option<Prepared>, String> {
    let state = app.state::<AppState>();
    if is_open(app, path) || !path.is_file() {
        return Ok(Some(Prepared::Skipped));
    }
    // A paste writes the sidecar, and the session opens the photo from it.
    let xmp_path = redlnx_core::files::get_xmp_path(path);
    let XmpLoadState::Parsed(adjustments) =
        redlnx_catalog::ImportedDevelop::load_sidecar(None, &xmp_path)
    else {
        return Ok(Some(Prepared::Skipped));
    };
    let adjustments = *adjustments;
    let strength = adjustments.ai_denoise.render_strength();
    if strength == 0.0 {
        return Ok(Some(Prepared::Skipped));
    }
    let placement = state.collateral_placement()?;
    let Some(store) = redlnx_app::collateral::denoise_plane_store(&placement, path) else {
        return Ok(Some(Prepared::Skipped));
    };
    // The probe's rule: a plane of this model is not run again before its RAW
    // read; the open validates its full identity.
    if compatible_plane(store.path(), adjustments.ai_denoise.model) {
        return Ok(Some(Prepared::Skipped));
    }
    let nr_plan = state.nr_plan();
    let memory =
        redlnx_app::export_budget::estimate_photo_memory(path, &[None]).unwrap_or_default();
    // A background decode: the editor's part stays the open photo's.
    let Some(claim) = super::export_perf::claim_slot(memory, queue::is_cancelled) else {
        return Ok(None);
    };
    let dcp = redlnx_app::camera_looks::resolve_imported_dcp(&adjustments.camera_profile);
    let frame = redlnx_render::nonraw::decode_photo_frame(
        path,
        dcp.as_deref(),
        redlnx_core::RawDecodeOptions {
            bayer_model_source: adjustments.ai_denoise.model
                == redlnx_common::AiDenoiseModel::RawNind
                && source_requested(strength, Some(nr_plan.as_ref())),
        },
    )
    .map_err(|error| format!("RAW decode failed: {error}"))?;
    if frame.skips_sensor_denoise() {
        return Ok(Some(Prepared::Skipped));
    }
    let exif = redlnx_core::RawProcessor::new().extract_exif_metadata(path);
    let aspect = if frame.height > 0 {
        frame.width as f64 / frame.height as f64
    } else {
        1.5
    };
    let lens_profile = redlnx_engine::lens_profile::resolve_for_source(
        path,
        &exif,
        aspect,
        adjustments.lens_corrections.profile_override.as_deref(),
    )
    .map(|(_, correction)| correction);
    let ctx = RenderContext {
        exif_orientation: exif.orientation,
        max_dimension: Some(frame.width.max(frame.height) as u32),
        denoise: false,
        lens_profile,
        denoise_plane: Some(store.clone()),
        nr_plan: Some(nr_plan),
        nr_model: Some(adjustments.ai_denoise.model),
        source_path: Some(path.to_path_buf()),
        ..RenderContext::from_exif(&exif)
    };
    Ok(Some(Prepared::Frame(Box::new(Decoded {
        frame,
        ctx,
        adjustments,
        strength,
        store,
        claim,
    }))))
}

/// A prepared plane: the encode still to run, and its store.
type Plane = (Option<Arc<PendingDenoiseCollateral>>, DenoisePlaneStore);

/// The GPU stage of a decoded photo; `None` = cancelled.
fn base(decoded: Decoded) -> Result<Option<Plane>, String> {
    let Decoded {
        frame,
        ctx,
        adjustments,
        strength,
        store,
        claim,
    } = decoded;
    // The device token covers the base alone: a render waiting for it never
    // waits on this photo's sidecar, RAM or RAW read.
    let Some(device) =
        governor().acquire_blocking_cancellable(JobKind::Denoise, queue::is_cancelled)?
    else {
        return Ok(None);
    };
    let cancelled = || queue::is_cancelled();
    // The base runs on the background share of the cores: on the global pool
    // it would queue the open photo's render behind it.
    let workers = governor().current_cpu_workers(false);
    let base = redlnx_app::job_runner::build_worker_pool("denoise", workers)?
        .install(|| {
            redlnx_render::admission_lane::scope(
                redlnx_render::admission_lane::Lane::Background,
                || {
                    claim.run(|| {
                        prepare_preview_base_adjusted_with_denoise_cancellable(
                            &frame,
                            &ctx,
                            &adjustments,
                            strength,
                            BayerExecutionMode::ProduceOrReuse,
                            &cancelled,
                            &cancelled,
                        )
                    })
                },
            )
        })
        .map_err(|error| format!("base preparation failed: {error}"))?;
    // The encode is CPU work the runner overlaps with the next photo: the GPU
    // token goes back here.
    drop(device);
    Ok(base.map(|base| (base.pending_collateral.clone(), store)))
}
