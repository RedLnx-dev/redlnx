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

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

static SESSION_STARTED: OnceLock<Instant> = OnceLock::new();
static THUMBNAILS: OnceLock<Mutex<ThumbnailBatch>> = OnceLock::new();

pub struct PhaseTimer {
    phase: &'static str,
    started: Instant,
}

impl PhaseTimer {
    pub fn start(phase: &'static str) -> Self {
        let started = Instant::now();
        SESSION_STARTED.get_or_init(|| started);
        Self { phase, started }
    }
}

impl Drop for PhaseTimer {
    fn drop(&mut self) {
        redlnx_common::trace_event!(
            "library_phase",
            "phase={} elapsed_ms={} since_start_ms={}",
            self.phase,
            duration_ms(self.started.elapsed()),
            since_start_ms()
        );
    }
}

#[derive(Default)]
struct ThumbnailBatch {
    first_started: Option<Instant>,
    completed: u32,
    failed: u32,
    service_total: Duration,
    service_max: Duration,
}

pub struct ThumbnailTimer {
    started: Instant,
}

impl ThumbnailTimer {
    pub fn start() -> Self {
        let started = Instant::now();
        SESSION_STARTED.get_or_init(|| started);
        Self { started }
    }

    pub fn finish(self, success: bool) {
        let service = self.started.elapsed();
        let batch = THUMBNAILS.get_or_init(|| Mutex::new(ThumbnailBatch::default()));
        let Ok(mut batch) = batch.lock() else {
            return;
        };
        let first_started = *batch.first_started.get_or_insert(self.started);
        batch.completed += 1;
        batch.failed += u32::from(!success);
        batch.service_total += service;
        batch.service_max = batch.service_max.max(service);
        if matches!(batch.completed, 8 | 16 | 32 | 64 | 100) {
            redlnx_common::trace_event!(
                "library_thumbnails",
                "phase={} completed={} failed={} wall_ms={} service_total_ms={} service_max_ms={} since_start_ms={}",
                "thumbnails",
                batch.completed,
                batch.failed,
                duration_ms(first_started.elapsed()),
                duration_ms(batch.service_total),
                duration_ms(batch.service_max),
                since_start_ms()
            );
        }
    }
}

fn since_start_ms() -> f64 {
    SESSION_STARTED
        .get()
        .map_or(0.0, |started| duration_ms(started.elapsed()))
}

fn duration_ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1_000.0
}
