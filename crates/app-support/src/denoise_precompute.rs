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

//! Queue and progress of the AI-denoise planes prepared in the background after
//! a paste. `app-commands-develop` runs the job; the governor panel and the
//! jobs list read its state from here.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DenoisePrecomputeProgress {
    pub total: usize,
    pub done: usize,
    pub failed: usize,
    pub running: bool,
    pub current_path: Option<String>,
    pub previous_path: Option<String>,
    pub next_paths: Vec<String>,
    pub average_millis_per_photo: Option<u64>,
    /// Photos actually computed so far, the sample behind the average.
    pub measured_photos: usize,
}

struct Queue {
    pending: VecDeque<PathBuf>,
    pending_set: BTreeSet<PathBuf>,
    /// The sensor group of each waiting photo, lowest first: photos of one
    /// sensor run together and keep its loaded network.
    ranks: BTreeMap<PathBuf, u8>,
    /// Taken by the runner and being decoded; still listed as next.
    claimed: VecDeque<PathBuf>,
    progress: DenoisePrecomputeProgress,
    in_flight: bool,
    current: Option<PathBuf>,
    previous: Option<PathBuf>,
    durations: VecDeque<u64>,
}

/// The runner's stop flag, read by its decode workers and GPU stage.
static CANCELLED: AtomicBool = AtomicBool::new(false);

static QUEUE: Mutex<Queue> = Mutex::new(Queue {
    pending: VecDeque::new(),
    pending_set: BTreeSet::new(),
    ranks: BTreeMap::new(),
    claimed: VecDeque::new(),
    progress: DenoisePrecomputeProgress {
        total: 0,
        done: 0,
        failed: 0,
        running: false,
        current_path: None,
        previous_path: None,
        next_paths: Vec::new(),
        average_millis_per_photo: None,
        measured_photos: 0,
    },
    in_flight: false,
    current: None,
    previous: None,
    durations: VecDeque::new(),
});

fn queue() -> std::sync::MutexGuard<'static, Queue> {
    QUEUE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Queue `paths`, skipping the ones already waiting. A queue that had stopped
/// starts a new count. Returns true when the caller must start the runner.
pub fn enqueue(paths: impl IntoIterator<Item = PathBuf>) -> bool {
    let mut queue = queue();
    if !queue.progress.running {
        queue.progress = DenoisePrecomputeProgress::default();
        queue.previous = None;
    }
    // A paste after a cancel is a new request, even while the photo the
    // cancel let finish is still running.
    CANCELLED.store(false, Ordering::SeqCst);
    for path in paths {
        if queue.current.as_ref() != Some(&path) && queue.pending_set.insert(path.clone()) {
            queue.pending.push_back(path);
            queue.progress.total += 1;
        }
    }
    let start = !queue.progress.running && !queue.pending.is_empty();
    if start {
        queue.progress.running = true;
    }
    start
}

/// The waiting photos without a sensor group yet.
pub fn unranked() -> Vec<PathBuf> {
    let queue = queue();
    queue
        .pending
        .iter()
        .filter(|path| !queue.ranks.contains_key(*path))
        .cloned()
        .collect()
}

pub fn set_ranks(ranks: impl IntoIterator<Item = (PathBuf, u8)>) {
    let mut queue = queue();
    for (path, rank) in ranks {
        if queue.pending_set.contains(&path) {
            queue.ranks.insert(path, rank);
        }
    }
}

/// Up to `limit` waiting photos of the lowest sensor group, in queue order:
/// a batch never mixes sensors, so each network loads once. They stay listed
/// as next until [`begin`]. Empty ends the runner's pass.
pub fn claim(limit: usize) -> Vec<PathBuf> {
    let mut queue = queue();
    if CANCELLED.load(Ordering::SeqCst) {
        return Vec::new();
    }
    let Queue {
        pending,
        ranks,
        claimed,
        ..
    } = &mut *queue;
    let rank = |path: &PathBuf| ranks.get(path).copied().unwrap_or(u8::MAX);
    let Some(lowest) = pending.iter().map(rank).min() else {
        return Vec::new();
    };
    let mut batch = Vec::new();
    pending.retain(|path| {
        let take = batch.len() < limit && rank(path) == lowest;
        if take {
            batch.push(path.clone());
        }
        !take
    });
    for path in &batch {
        ranks.remove(path);
    }
    claimed.extend(batch.iter().cloned());
    batch
}

/// The claimed photo whose GPU stage starts now.
pub fn begin(path: &Path) {
    let mut queue = queue();
    queue.claimed.retain(|claimed| claimed != path);
    queue.pending_set.remove(path);
    queue.in_flight = true;
    queue.current = Some(path.to_path_buf());
}

/// A claimed photo whose decode failed.
pub fn fail_claimed(path: &Path) {
    let mut queue = queue();
    queue.claimed.retain(|claimed| claimed != path);
    queue.pending_set.remove(path);
    queue.progress.failed += 1;
}

/// The runner's pass ended: true when photos queued meanwhile need another
/// pass, otherwise the queue stops.
pub fn pass_ended() -> bool {
    let mut queue = queue();
    let again = !CANCELLED.load(Ordering::SeqCst) && !queue.pending.is_empty();
    if !again {
        queue.pending.clear();
        queue.pending_set.clear();
        queue.ranks.clear();
        queue.claimed.clear();
        queue.in_flight = false;
        queue.current = None;
        queue.progress.running = false;
    }
    again
}

pub fn finish_one(prepared: bool, duration: Option<Duration>) {
    let mut queue = queue();
    queue.in_flight = false;
    queue.previous = queue.current.take();
    if let Some(duration) = duration {
        queue
            .durations
            .push_back(duration.as_millis().min(u128::from(u64::MAX)) as u64);
        if queue.durations.len() > 8 {
            queue.durations.pop_front();
        }
        queue.progress.measured_photos += 1;
    }
    if prepared {
        queue.progress.done += 1;
    } else {
        queue.progress.failed += 1;
    }
}

/// The photo in progress stopped half way (a cancel): it leaves the count.
pub fn abandon_one() {
    let mut queue = queue();
    queue.in_flight = false;
    queue.current = None;
    queue.progress.total = queue.progress.total.saturating_sub(1);
}

/// Stop after the photo in progress; the ones still waiting are dropped.
pub fn cancel() {
    let mut queue = queue();
    CANCELLED.store(true, Ordering::SeqCst);
    queue.pending.clear();
    queue.pending_set.clear();
    queue.ranks.clear();
    queue.claimed.clear();
    queue.progress.total =
        queue.progress.done + queue.progress.failed + usize::from(queue.in_flight);
}

pub fn is_cancelled() -> bool {
    CANCELLED.load(Ordering::SeqCst)
}

/// The stop flag the runner's pass watches.
pub fn cancel_flag() -> &'static AtomicBool {
    &CANCELLED
}

pub fn progress() -> DenoisePrecomputeProgress {
    let queue = queue();
    let mut progress = queue.progress.clone();
    progress.current_path = queue
        .current
        .as_ref()
        .map(|path| path.to_string_lossy().into_owned());
    progress.previous_path = queue
        .previous
        .as_ref()
        .map(|path| path.to_string_lossy().into_owned());
    progress.next_paths = queue
        .claimed
        .iter()
        .chain(&queue.pending)
        .take(2)
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    progress.average_millis_per_photo = (!queue.durations.is_empty())
        .then(|| queue.durations.iter().sum::<u64>() / queue.durations.len() as u64);
    progress
}

pub fn is_running() -> bool {
    queue().progress.running
}
