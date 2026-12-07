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
// Neighbour RAW decodes for develop navigation: the filmstrip names the photos
// a next/previous step would open, and their frames are decoded before the
// click. `take` removes the entry, so the session owns the frame from the open
// on. Residency is bounded by count and bytes (a 40 MP frame is ~160 MB of f32).
// The next photo's decode starts at once; the others once no render of the
// open photo runs. A decode holds its background quota only while decoding,
// on a pool of that quota's size, and a resident frame holds the RAM preview
// part, whose pressure releases it. The photo the develop leaves stays
// decoded for a step back. A started decode runs to its end: the decoder
// cannot cancel.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use redlnx_app::governor::{JobKind, governor};
use redlnx_core::RawLinearFrame;
use tauri::{AppHandle, Manager};

use crate::state::AppState;

/// Two steps in either direction, still bounded by the same byte budget.
const MAX_RESIDENT: usize = 4;

/// How long the develop renders must have stayed idle before a decode starts:
/// a drag or a refine burst leaves gaps of a frame between renders, and a
/// decode slipped into one would run across the next render.
const RENDER_QUIET_MS: u64 = 400;

/// Prefetched neighbours keep an eighth of the RAM preview part.
fn budget_bytes() -> usize {
    use redlnx_common::resource_budget::{Part, ram};
    usize::try_from(ram(Part::Preview).capacity_bytes() / 8).unwrap_or(usize::MAX)
}

/// The RAM preview part a resident frame holds, so the frames count with
/// the editor's caches; `None` when the part has no room for it.
fn hold(bytes: usize) -> Option<redlnx_common::resource_budget::Permit> {
    use redlnx_common::resource_budget::{Part, ram};
    ram(Part::Preview).try_acquire(bytes as u64)
}

static APP: std::sync::OnceLock<AppHandle> = std::sync::OnceLock::new();

/// The decoded frames go first when the RAM preview part is short: the
/// release worker lets them go for a waiting need.
pub(crate) fn install(app: &AppHandle) {
    if APP.set(app.clone()).is_ok() {
        use redlnx_common::resource_budget::{Part, ram};
        ram(Part::Preview).register_reclaimer(reclaim);
    }
}

fn reclaim(need: u64) {
    if need == 0 {
        return;
    }
    if let Some(app) = APP.get() {
        let released = app.state::<AppState>().develop_prefetch.release();
        if released > 0 {
            redlnx_common::trace_event!(
                "prefetch_cancel",
                "released_mb={} need_mib={}",
                released / (1 << 20),
                need >> 20
            );
        }
    }
}

/// Resident bytes of one decoded frame: its sensor plane.
fn frame_bytes(frame: &RawLinearFrame) -> usize {
    std::mem::size_of_val(frame.data())
        + frame
            .bayer_model_source()
            .map_or(0, redlnx_core::BayerModelSource::resident_bytes)
}

/// Decoded neighbour frames waiting for the open that may claim them.
#[derive(Default)]
pub struct DecodedFrameStore {
    cache: Mutex<PrefetchCache>,
    /// Latest wins: a navigation bumps it and a job reading a stale value stops
    /// before decoding or storing, so a burst of steps queues no decodes.
    generation: AtomicU64,
    decode_gate: std::sync::Arc<tokio::sync::Mutex<()>>,
    /// Signalled when a neighbour decode ends, for an open waiting on it.
    decoded: tokio::sync::Notify,
    opens: AtomicU64,
    hits: AtomicU64,
}

#[derive(Default)]
struct PrefetchCache {
    wanted: Vec<PathBuf>,
    /// The neighbour being decoded right now.
    decoding: Option<PathBuf>,
    /// The photo an open waits for: its decode is kept whatever the
    /// navigation wants by then.
    claimed: Option<PathBuf>,
    /// Each frame with the RAM preview part it holds.
    resident: Vec<Resident>,
}

type Resident = (
    PathBuf,
    RawLinearFrame,
    super::mask_producer::MaskSourceFingerprint,
    redlnx_common::resource_budget::Permit,
);

impl DecodedFrameStore {
    /// [`Self::take_with_source`] once the neighbour decode of `path` in
    /// flight, if any, has ended: the open takes that frame instead of
    /// decoding the RAW a second time beside it.
    pub async fn take_after_decode(
        &self,
        path: &Path,
    ) -> Option<(RawLinearFrame, super::mask_producer::MaskSourceFingerprint)> {
        let started = Instant::now();
        let mut waited = false;
        loop {
            let decoded = self.decoded.notified();
            {
                let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
                if cache.decoding.as_deref() != Some(path) {
                    break;
                }
                cache.claimed = Some(path.to_path_buf());
            }
            waited = true;
            decoded.await;
        }
        if waited {
            redlnx_common::trace_event!(
                "prefetch_wait",
                "photo={} wait_ms={}",
                path.display(),
                started.elapsed().as_millis()
            );
        }
        let frame = self.take_with_source(path);
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).claimed = None;
        frame
    }

    /// Keep the frame an open decoded before a newer navigation superseded
    /// it, when the navigation still wants it: a step back finds it.
    pub fn offer(
        &self,
        path: PathBuf,
        frame: RawLinearFrame,
        source: super::mask_producer::MaskSourceFingerprint,
    ) {
        self.insert_if_current_with_source(None, path, frame, source);
    }

    /// Keep the frame of the photo the develop just left: a step back opens
    /// it without a decode. The next navigation keeps it while it wants it.
    pub fn keep(
        &self,
        path: PathBuf,
        frame: RawLinearFrame,
        source: super::mask_producer::MaskSourceFingerprint,
    ) {
        let bytes = frame_bytes(&frame);
        let budget = budget_bytes();
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let resident = &mut cache.resident;
        resident.retain(|(known, _, _, _)| known != &path);
        if bytes > budget {
            return;
        }
        let Some(held) = hold(bytes) else {
            return;
        };
        resident.insert(0, (path, frame, source, held));
        while resident.len() > MAX_RESIDENT || resident_bytes(resident) > budget {
            if resident.pop().is_none() {
                break;
            }
        }
    }

    /// Let every decoded frame go, the navigation's demand kept: the frames
    /// are a decode the open can redo.
    fn release(&self) -> usize {
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let bytes = resident_bytes(&cache.resident);
        cache.resident.clear();
        bytes
    }

    fn decoding(&self, path: Option<PathBuf>) {
        let ended = path.is_none();
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .decoding = path;
        if ended {
            self.decoded.notify_waiters();
        }
    }

    pub fn take_with_source(
        &self,
        path: &Path,
    ) -> Option<(RawLinearFrame, super::mask_producer::MaskSourceFingerprint)> {
        let frame = self
            .take_cached(path)
            .filter(|(_, source)| source.validate(path).is_ok());
        let opens = self.opens.fetch_add(1, Ordering::Relaxed) + 1;
        let hits = self
            .hits
            .fetch_add(u64::from(frame.is_some()), Ordering::Relaxed)
            + u64::from(frame.is_some());
        redlnx_common::trace_event!(
            "prefetch_open",
            "photo={} hit={} opens={} hits={}",
            path.display(),
            frame.is_some(),
            opens,
            hits
        );
        frame
    }

    fn take_cached(
        &self,
        path: &Path,
    ) -> Option<(RawLinearFrame, super::mask_producer::MaskSourceFingerprint)> {
        let mut cache = self
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let resident = &mut cache.resident;
        // Claim the requested buffer before trimming optional neighbours: a
        // warm foreground open needs no new allocation and must not turn cold.
        let frame = resident
            .iter()
            .position(|(known, _, _, _)| known == path)
            .map(|index| {
                let (_, frame, source, _) = resident.remove(index);
                (frame, source)
            });
        let budget = budget_bytes();
        while resident_bytes(resident) > budget && resident.pop().is_some() {}
        frame
    }

    /// The resident frame of `path`, left in place for the open that may claim
    /// it: the sensor plane is shared, not copied.
    pub fn peek(&self, path: &Path) -> Option<RawLinearFrame> {
        let (frame, source) = self
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .resident
            .iter()
            .find(|(known, _, _, _)| known == path)
            .map(|(_, frame, source, _)| (frame.clone(), source.clone()))?;
        source.validate(path).is_ok().then_some(frame)
    }

    fn holds(&self, path: &Path) -> bool {
        self.cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .resident
            .iter()
            .any(|(known, _, _, _)| known == path)
    }

    /// Keep a completed decode if the current navigation still requests it,
    /// or an open waits for it. `clear` removes that demand under the same
    /// lock, so a closed session cannot regain a frame from an older job.
    /// `None`: only if the navigation requests it.
    fn insert_if_current_with_source(
        &self,
        generation: Option<u64>,
        path: PathBuf,
        frame: RawLinearFrame,
        source: super::mask_producer::MaskSourceFingerprint,
    ) -> bool {
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let budget = budget_bytes();
        let bytes = frame_bytes(&frame);
        if bytes > budget {
            redlnx_common::trace_event!(
                "prefetch_skip",
                "photo={} frame_mb={} budget_mb={}",
                path.display(),
                bytes / (1 << 20),
                budget / (1 << 20)
            );
            return false;
        }
        if generation != Some(self.generation())
            && !cache.wanted.contains(&path)
            && cache.claimed.as_ref() != Some(&path)
        {
            return false;
        }
        let PrefetchCache {
            wanted, resident, ..
        } = &mut *cache;
        resident.retain(|(known, _, _, _)| known != &path);
        let Some(held) = hold(bytes) else {
            return false;
        };
        let inserted_path = path.clone();
        resident.push((path, frame, source, held));
        resident.sort_by_key(|(path, _, _, _)| wanted.iter().position(|p| p == path));
        while resident.len() > MAX_RESIDENT || resident_bytes(resident) > budget {
            if resident.pop().is_none() {
                break;
            }
        }
        redlnx_common::trace_event!(
            "prefetch_residency",
            "resident={} resident_mb={} budget_mb={}",
            resident.len(),
            resident_bytes(resident) / (1 << 20),
            budget / (1 << 20)
        );
        resident
            .iter()
            .any(|(path, _, _, _)| path == &inserted_path)
    }

    fn request(&self, wanted: Vec<PathBuf>) -> Option<u64> {
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if cache.wanted == wanted {
            return None;
        }
        let generation = self.bump();
        cache
            .resident
            .retain(|(path, _, _, _)| wanted.contains(path));
        cache
            .resident
            .sort_by_key(|(path, _, _, _)| wanted.iter().position(|p| p == path));
        cache.wanted = wanted;
        Some(generation)
    }

    fn make_room(&self, path: &Path, generation: u64) -> bool {
        let Some((width, height)) = redlnx_core::image_dimensions::probe_dimensions(path) else {
            return false;
        };
        // A decoded CFA has at least one f32 per source pixel. Do not start a
        // farther neighbour that cannot fit even this lower bound.
        let (Ok(width), Ok(height)) = (usize::try_from(width), usize::try_from(height)) else {
            return false;
        };
        let minimum = width
            .saturating_mul(height)
            .saturating_mul(size_of::<f32>());
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if self.generation() != generation {
            return false;
        }
        let Some(priority) = cache.wanted.iter().position(|wanted| wanted == path) else {
            return false;
        };
        let budget = budget_bytes();
        while resident_bytes(&cache.resident).saturating_add(minimum) > budget {
            let farther = cache.resident.last().is_some_and(|(path, _, _, _)| {
                cache
                    .wanted
                    .iter()
                    .position(|wanted| wanted == path)
                    .is_none_or(|known| known > priority)
            });
            if !farther {
                return false;
            }
            cache.resident.pop();
        }
        true
    }

    fn bump(&self) -> u64 {
        self.generation.fetch_add(1, Ordering::SeqCst) + 1
    }

    fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    /// Invalidate every pending job and drop the decoded frames: the develop
    /// session is their only consumer. The generation bump stops a job before
    /// its next decode (checked at the top of every iteration).
    pub fn clear(&self) {
        let mut cache = self
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.bump();
        let dropped = cache.resident.len();
        let dropped_mb = resident_bytes(&cache.resident) / (1 << 20);
        cache.resident.clear();
        cache.wanted.clear();
        self.opens.store(0, Ordering::Relaxed);
        self.hits.store(0, Ordering::Relaxed);
        redlnx_common::trace_event!(
            "prefetch_cancel",
            "dropped={} dropped_mb={}",
            dropped,
            dropped_mb
        );
    }
}

fn resident_bytes(resident: &[Resident]) -> usize {
    resident
        .iter()
        .map(|(_, frame, _, _)| frame_bytes(frame))
        .sum()
}

/// Decode the develop neighbours in the background; the open then finds the
/// frame instead of decoding it. The latest call wins; an earlier job stops at
/// its next generation check.
#[tauri::command]
pub fn prefetch_develop_neighbours(app: AppHandle, paths: Vec<String>) -> Result<(), String> {
    let mut wanted = Vec::new();
    for path in paths
        .into_iter()
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
    {
        if !wanted.contains(&path) {
            wanted.push(path);
        }
        if wanted.len() == MAX_RESIDENT {
            break;
        }
    }
    install(&app);
    let Some(generation) = app
        .state::<AppState>()
        .develop_prefetch
        .request(wanted.clone())
    else {
        return Ok(());
    };
    tauri::async_runtime::spawn(async move {
        prefetch_frames(app, wanted, generation).await;
    });
    Ok(())
}

async fn prefetch_frames(app: AppHandle, wanted: Vec<PathBuf>, generation: u64) {
    // The first neighbour is the step the user most likely takes next: its
    // decode starts beside the open photo's first renders. The others wait
    // for them.
    for (rank, path) in wanted.into_iter().enumerate() {
        if rank > 0 && !render_quiet(&app, generation).await {
            return;
        }
        if !path.is_file() || skip_path(&app, &path) {
            continue;
        }
        if !app
            .state::<AppState>()
            .develop_prefetch
            .make_room(&path, generation)
        {
            continue;
        }
        // Held only across the decode: waiting for the renders to settle
        // must not sit on a background share another job could use.
        let gate = app.state::<AppState>().develop_prefetch.decode_gate.clone();
        let decode_guard = gate.lock_owned().await;
        if rank > 0 && !render_quiet(&app, generation).await {
            return;
        }
        if skip_path(&app, &path) {
            continue;
        }
        let quota = governor().acquire(JobKind::DevelopPrefetch).await;
        if !still_wanted(&app, generation) {
            return;
        }
        let workers = quota.decode_workers.max(1);
        let decode_path = path.clone();
        let task_app = app.clone();
        let started = Instant::now();
        let _decoding = Decoding::start(&app, &path);
        let decoded = tauri::async_runtime::spawn_blocking(move || {
            let _decode_guard = decode_guard;
            let _quota = quota;
            // The blocking pool may start this late: a close or a newer
            // navigation in between makes the decode pointless.
            if !still_wanted(&task_app, generation) {
                return None;
            }
            let cost = redlnx_app::export_budget::estimate_photo(&decode_path, &[None])?;
            let _memory =
                redlnx_common::resource_budget::ram(redlnx_common::resource_budget::Part::Preview)
                    .try_acquire(cost)?;
            // The decoder's parallel passes run on a pool of the quota's
            // size, not on the global one the open photo's render uses.
            let decode = || {
                let source = super::mask_producer::MaskSourceIdentity::for_decoded(&decode_path)?;
                let frame = redlnx_render::nonraw::decode_photo_frame(
                    &decode_path,
                    None,
                    Default::default(),
                )
                .map_err(|e| e.to_string())?;
                source.validate(&decode_path)?;
                Ok((frame, source))
            };
            Some(
                redlnx_app::job_runner::build_worker_pool("prefetch", workers)
                    .and_then(|pool| pool.install(decode)),
            )
        })
        .await;
        let decode_ms = started.elapsed().as_millis() as u64;
        match decoded {
            Ok(None) => return,
            Ok(Some(Ok((frame, source)))) => {
                let frame_mb = frame_bytes(&frame) / (1 << 20);
                let photo = path.display().to_string();
                if !app
                    .state::<AppState>()
                    .develop_prefetch
                    .insert_if_current_with_source(Some(generation), path, frame, source)
                {
                    redlnx_common::trace_event!(
                        "prefetch_decode",
                        "photo={} decode_ms={}",
                        photo,
                        decode_ms
                    );
                    return;
                }
                redlnx_common::trace_event!(
                    "prefetch_decode",
                    "photo={} decode_ms={} frame_mb={} workers={}",
                    photo,
                    decode_ms,
                    frame_mb,
                    workers
                );
            }
            Ok(Some(Err(error))) => tracing::debug!(
                target: "redlnx_app::develop_prefetch",
                photo = %path.display(),
                %error,
                "neighbour decode failed; the open will decode it itself"
            ),
            Err(error) => tracing::debug!(
                target: "redlnx_app::develop_prefetch",
                photo = %path.display(),
                %error,
                "neighbour decode task panicked"
            ),
        }
    }
}

/// The neighbour decode in flight, for an open of the same photo to wait on
/// rather than decode it again; ended, kept or not, when dropped.
struct Decoding(AppHandle);

impl Decoding {
    fn start(app: &AppHandle, path: &Path) -> Self {
        app.state::<AppState>()
            .develop_prefetch
            .decoding(Some(path.to_path_buf()));
        Self(app.clone())
    }
}

impl Drop for Decoding {
    fn drop(&mut self) {
        self.0.state::<AppState>().develop_prefetch.decoding(None);
    }
}

/// Wait until no develop render has run for [`RENDER_QUIET_MS`]: the open
/// photo's refine or drag goes first, and the prefetch resumes as soon as it
/// ends. `false` = the request was superseded or its session closed.
async fn render_quiet(app: &AppHandle, generation: u64) -> bool {
    render_quiet_for(|| still_wanted(app, generation)).await
}

/// [`render_quiet`] for any background step that decodes photos: `wanted`
/// says whether the step still has a reason to run.
pub(crate) async fn render_quiet_for(wanted: impl Fn() -> bool) -> bool {
    let mut renders = governor().render_signal();
    loop {
        if !wanted() {
            return false;
        }
        if renders.wait_for(|active| !*active).await.is_err() {
            return wanted();
        }
        renders.mark_unchanged();
        tokio::time::sleep(Duration::from_millis(RENDER_QUIET_MS)).await;
        if !renders.has_changed().unwrap_or(false) {
            return wanted();
        }
    }
}
fn is_current(app: &AppHandle, generation: u64) -> bool {
    app.state::<AppState>().develop_prefetch.generation() == generation
}

/// Still worth decoding: the request was not superseded and the develop
/// session that asked for it is open.
fn still_wanted(app: &AppHandle, generation: u64) -> bool {
    is_current(app, generation) && has_session(app)
}

fn has_session(app: &AppHandle) -> bool {
    app.state::<AppState>()
        .render_session
        .lock()
        .is_ok_and(|slot| slot.is_some())
}

/// Already resident, or the photo the session has open.
fn skip_path(app: &AppHandle, path: &Path) -> bool {
    let state = app.state::<AppState>();
    if state.develop_prefetch.holds(path) {
        return true;
    }
    state
        .manual_edit
        .0
        .lock()
        .ok()
        .and_then(|guard| guard.as_ref().map(|session| session.photo_path == path))
        .unwrap_or(false)
}
