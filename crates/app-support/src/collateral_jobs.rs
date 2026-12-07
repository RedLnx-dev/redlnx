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

//! Bounded, deferred persistence of fresh AI-NR planes.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

use redlnx_render::denoise_plane::PendingDenoiseCollateral;

struct Claim {
    path: PathBuf,
    key: String,
    disarmed: AtomicBool,
}

impl Claim {
    fn matches(&self, pending: &PendingDenoiseCollateral) -> bool {
        self.path == pending.store_path() && self.key == pending.key()
    }
}

#[derive(Default)]
struct Jobs {
    queued: VecDeque<PendingDenoiseCollateral>,
    current: Option<Arc<Claim>>,
    running: bool,
    stopping: bool,
}

#[derive(Default)]
struct Queue {
    jobs: Mutex<Jobs>,
    drained: Condvar,
}

fn queue() -> &'static Queue {
    static QUEUE: OnceLock<Queue> = OnceLock::new();
    QUEUE.get_or_init(Queue::default)
}

/// Planes waiting behind the one being encoded. Each holds a full sensor plane
/// in RAM (~0.5 GB at 40 MP); with a queue, browsing faster than one encode per
/// photo does not lose the earlier photos' AI NR.
const MAX_QUEUED: usize = 3;

/// Keep one encoding plane and up to [`MAX_QUEUED`] queued planes, oldest
/// first. A newer plane of the same photo replaces its older one, queued or
/// encoding; past the bound the oldest is dropped and stays derived data.
pub fn schedule(pending: &PendingDenoiseCollateral) {
    let mut jobs = queue().jobs.lock().unwrap_or_else(|e| e.into_inner());
    if jobs.stopping
        || jobs
            .current
            .as_ref()
            .is_some_and(|claim| claim.matches(pending) && !claim.disarmed.load(Ordering::Acquire))
        || jobs
            .queued
            .iter()
            .any(|job| job.store_path() == pending.store_path() && job.key() == pending.key())
    {
        return;
    }
    if let Some(current) = &jobs.current
        && current.path == pending.store_path()
    {
        current.disarmed.store(true, Ordering::Release);
    }
    jobs.queued
        .retain(|job| job.store_path() != pending.store_path());
    jobs.queued.push_back(pending.clone());
    if jobs.queued.len() > MAX_QUEUED {
        jobs.queued.pop_front();
    }
    if !jobs.running {
        jobs.running = true;
        tauri::async_runtime::spawn_blocking(run_queue);
    }
}

/// How long exit waits for the plane being encoded. An encode that never
/// returns would keep the process alive with no window, and the single-instance
/// plugin hands every later launch to it; an abandoned plane stays derived data.
const SHUTDOWN_GRACE: std::time::Duration = std::time::Duration::from_secs(10);

pub fn shutdown() {
    let mut jobs = queue().jobs.lock().unwrap_or_else(|e| e.into_inner());
    jobs.stopping = true;
    jobs.queued.clear();
    if let Some(current) = &jobs.current {
        current.disarmed.store(true, Ordering::Release);
    }
    let (_jobs, waited) = queue()
        .drained
        .wait_timeout_while(jobs, SHUTDOWN_GRACE, |jobs| jobs.running)
        .unwrap_or_else(|e| e.into_inner());
    if waited.timed_out() {
        tracing::error!(
            grace_s = SHUTDOWN_GRACE.as_secs(),
            "denoise collateral did not drain within the grace; exiting anyway"
        );
    }
}

struct Worker(bool);

impl Drop for Worker {
    fn drop(&mut self) {
        if !self.0 {
            return;
        }
        let mut jobs = queue().jobs.lock().unwrap_or_else(|e| e.into_inner());
        jobs.running = false;
        jobs.current = None;
        queue().drained.notify_all();
    }
}

fn run_queue() {
    let mut worker = Worker(true);
    loop {
        let next = {
            let mut jobs = queue().jobs.lock().unwrap_or_else(|e| e.into_inner());
            let next = jobs.queued.pop_front().map(|pending| {
                let claim = Arc::new(Claim {
                    path: pending.store_path().to_path_buf(),
                    key: pending.key().to_string(),
                    disarmed: AtomicBool::new(false),
                });
                jobs.current = Some(claim.clone());
                (pending, claim)
            });
            if next.is_none() {
                // Retire under the same lock schedule uses, so an enqueue
                // cannot get stranded behind a worker that is about to exit.
                jobs.running = false;
                jobs.current = None;
                queue().drained.notify_all();
                worker.0 = false;
                return;
            }
            next
        };
        if let Some((pending, claim)) = next {
            run_job(&pending, &claim);
        }
    }
}

fn run_job(pending: &PendingDenoiseCollateral, claim: &Claim) {
    let cancelled = || claim.disarmed.load(Ordering::Acquire);
    if !crate::governor::governor().yield_to_render(cancelled) {
        return;
    }
    let Some(memory) = redlnx_common::resource_budget::ram(
        redlnx_common::resource_budget::Part::Render,
    )
    .acquire(pending.encode_working_bytes(), || {
        let jobs = queue().jobs.lock().unwrap_or_else(|e| e.into_inner());
        cancelled() || jobs.stopping
    }) else {
        return;
    };
    let permit = match crate::governor::governor()
        .acquire_blocking(crate::governor::JobKind::CollateralEncode)
    {
        Ok(permit) => permit,
        Err(error) => {
            tracing::error!(%error, "governor refused collateral encoding");
            return;
        }
    };
    if cancelled() {
        return;
    }
    let result = crate::job_runner::build_worker_pool("nr-collateral", permit.decode_workers)
        .and_then(|pool| {
            pool.install(|| {
                pending.persist_with_commit(|path, encoded| {
                    let _jobs = queue().jobs.lock().unwrap_or_else(|e| e.into_inner());
                    if cancelled() {
                        Ok(None)
                    } else {
                        redlnx_render::denoise_plane::write_encoded_plane(path, encoded).map(Some)
                    }
                })
            })
        });
    match result {
        Ok(Some(bytes)) => tracing::info!(
            path = %pending.store_path().display(), bytes, "denoise plane collateral written"
        ),
        Ok(None) => {}
        Err(error) => tracing::error!(
            path = %pending.store_path().display(), %error,
            "could not store denoise plane; persistence remains pending"
        ),
    }
    drop(memory);
}
