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

//! The process-wide training state, owned by the backend.
//!
//! One value feeds both surfaces: the pipeline mutates it, the Tauri adapter
//! pushes it as an event and answers the read-only query with the same struct.
//! A frontend that mounts late, reloads, or crashes reads the current state
//! instead of missing the events it was not there for; the Rust job never
//! depends on a listener existing.
//!
//! `run_id` increments per run so a stale event from a finished run cannot
//! overwrite a newer one on the consumer side. A completed result stays
//! readable until the next run begins.

use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use crate::types::{PackTrainingResult, TrainingSnapshot};

pub const STATUS_IDLE: &str = "idle";
pub const STATUS_RUNNING: &str = "running";
pub const STATUS_PAUSED: &str = "paused";
pub const STATUS_CANCELLED: &str = "cancelled";
pub const STATUS_FAILED: &str = "failed";
pub const STATUS_COMPLETED: &str = "completed";

/// The live state plus the single clock behind `step_elapsed_seconds`.
///
/// The clock lives here, not in the events, since most emitters have no
/// elapsed to report. It restarts when the step changes and is read at read
/// time, so a poll during a silent stretch tells a stalled run from a slow one.
struct Live {
    snapshot: TrainingSnapshot,
    step_started_at: Instant,
}

fn cell() -> &'static Mutex<Live> {
    static CELL: OnceLock<Mutex<Live>> = OnceLock::new();
    CELL.get_or_init(|| {
        Mutex::new(Live {
            snapshot: TrainingSnapshot {
                status: STATUS_IDLE.to_string(),
                ..TrainingSnapshot::default()
            },
            step_started_at: Instant::now(),
        })
    })
}

/// A poisoned lock must not take the UI down with it.
fn live() -> std::sync::MutexGuard<'static, Live> {
    cell()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn stamped(live: &mut Live) -> TrainingSnapshot {
    live.snapshot.step_elapsed_seconds = Some(live.step_started_at.elapsed().as_secs());
    live.snapshot.clone()
}

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

pub fn current() -> TrainingSnapshot {
    stamped(&mut live())
}

/// Clear the previous run — including its result and error — and start a new
/// one. Returns the id the run must stamp on every later update.
pub fn begin_run() -> u64 {
    let mut guard = live();
    let run_id = guard.snapshot.run_id.wrapping_add(1);
    guard.snapshot = TrainingSnapshot {
        run_id,
        status: STATUS_RUNNING.to_string(),
        phase: "starting".to_string(),
        updated_at: now_unix(),
        ..TrainingSnapshot::default()
    };
    guard.step_started_at = Instant::now();
    run_id
}

/// Mutate the live snapshot and hand the caller a clone to push. Updates from
/// a finished or superseded run are dropped rather than resurrecting it.
pub fn update(run_id: u64, mutate: impl FnOnce(&mut TrainingSnapshot)) -> Option<TrainingSnapshot> {
    let mut guard = live();
    if guard.snapshot.run_id != run_id {
        return None;
    }
    let previous_step = guard.snapshot.step.clone();
    mutate(&mut guard.snapshot);
    if guard.snapshot.step != previous_step {
        guard.step_started_at = Instant::now();
    }
    guard.snapshot.updated_at = now_unix();
    Some(stamped(&mut guard))
}

/// Enter a stage with no measurable denominator: the previous stage's percent
/// is cleared instead of hanging on the bar.
pub fn enter_indeterminate_stage(run_id: u64, phase: &str, step: &str) -> Option<TrainingSnapshot> {
    update(run_id, |snapshot| {
        snapshot.phase = phase.to_string();
        snapshot.step = Some(step.to_string());
        snapshot.stage_processed = 0;
        snapshot.stage_total = 0;
        snapshot.stage_percentage = None;
        snapshot.throughput_per_second = None;
        snapshot.eta_seconds = None;
        snapshot.current_file = None;
        snapshot.current_raw_path = None;
    })
}

/// Reflect the pause flag the user just flipped. Addressed by state, not by
/// run id: pause arrives on its own command while the run owns the pipeline
/// thread, and a paused run must not keep reporting `running`.
pub fn set_paused(paused: bool) -> Option<TrainingSnapshot> {
    let mut guard = live();
    let status = &guard.snapshot.status;
    if status != STATUS_RUNNING && status != STATUS_PAUSED {
        return None;
    }
    guard.snapshot.status = if paused {
        STATUS_PAUSED
    } else {
        STATUS_RUNNING
    }
    .to_string();
    guard.snapshot.updated_at = now_unix();
    Some(stamped(&mut guard))
}

pub fn finish(run_id: u64, status: &str, error: Option<String>) -> Option<TrainingSnapshot> {
    update(run_id, |snapshot| {
        snapshot.status = status.to_string();
        snapshot.stage_percentage = None;
        snapshot.stage_processed = 0;
        snapshot.stage_total = 0;
        if error.is_some() {
            snapshot.error = error.clone();
        }
    })
}

pub fn complete(run_id: u64, result: PackTrainingResult) -> Option<TrainingSnapshot> {
    update(run_id, |snapshot| {
        snapshot.status = STATUS_COMPLETED.to_string();
        snapshot.phase = "completed".to_string();
        snapshot.step = None;
        snapshot.stage_processed = 0;
        snapshot.stage_total = 0;
        snapshot.stage_percentage = Some(100.0);
        snapshot.error = None;
        snapshot.result = Some(result);
    })
}
