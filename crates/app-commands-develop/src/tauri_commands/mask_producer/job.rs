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
// One photo's raster job: the producer passes and the passes behind them that
// draw into one session store, from the first that starts to the last that
// ends. A pass holds the model files it will load until it has the device, so
// a session another pass of the photo loaded first stays for it; a hold left
// unused, and the end of the job, let go of what no pass holds.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Instant;

use redlnx_engine::raster_store::RasterStore;

/// A raster job in flight: its store, its passes started and not ended, and
/// how many passes it has had.
struct Job {
    store: Weak<RasterStore>,
    running: usize,
    pieces: usize,
    started: Instant,
}

static JOBS: Mutex<Vec<Job>> = Mutex::new(Vec::new());

/// One pass of a photo's raster job, from its start to its end.
pub(super) struct JobPiece {
    store: Weak<RasterStore>,
    photo: PathBuf,
    holds: Vec<PathBuf>,
}

impl JobPiece {
    /// A pass on `store`, the session of the photo at `photo`, that will load
    /// the models at `holds`.
    pub(super) fn enter(store: &Arc<RasterStore>, photo: &Path, holds: Vec<PathBuf>) -> Self {
        for model in &holds {
            redlnx_ml::hold_session(model);
        }
        let store = Arc::downgrade(store);
        let mut jobs = JOBS.lock().unwrap_or_else(PoisonError::into_inner);
        match jobs.iter_mut().find(|job| job.store.ptr_eq(&store)) {
            Some(job) => {
                job.running += 1;
                job.pieces += 1;
            }
            None => jobs.push(Job {
                store: store.clone(),
                running: 1,
                pieces: 1,
                started: Instant::now(),
            }),
        }
        drop(jobs);
        Self {
            store,
            photo: photo.to_path_buf(),
            holds,
        }
    }

    /// The pass has the device and loads what it held: its own Runs drop
    /// those sessions at their end, unless another pass still holds them.
    pub(super) fn consume(&mut self) {
        for model in self.holds.drain(..) {
            redlnx_ml::release_session_hold(&model);
        }
    }
}

/// The job of `store` loses a pass; the job, when that was its last.
fn leave(store: &Weak<RasterStore>) -> Option<Job> {
    let mut jobs = JOBS.lock().unwrap_or_else(PoisonError::into_inner);
    let at = jobs.iter().position(|job| job.store.ptr_eq(store))?;
    jobs[at].running -= 1;
    (jobs[at].running == 0).then(|| jobs.swap_remove(at))
}

impl Drop for JobPiece {
    fn drop(&mut self) {
        let mut unused = false;
        for model in self.holds.drain(..) {
            unused |= redlnx_ml::release_session_hold(&model);
        }
        let ended = leave(&self.store);
        if let Some(job) = &ended {
            redlnx_common::trace_event!(
                "raster_job",
                "photo={} pieces={} job_ms={}",
                self.photo.display(),
                job.pieces,
                job.started.elapsed().as_millis() as u64
            );
        }
        // Off the async runtime: freeing a session's device memory waits on
        // the device.
        if (unused || ended.is_some())
            && let Err(error) = redlnx_ml::spawn_onnx_inference_thread(
                "mask-model-release",
                super::models::release_unheld_models,
            )
        {
            tracing::warn!(
                target: "redlnx_app::mask_producer",
                %error,
                "mask model release did not start"
            );
        }
    }
}
