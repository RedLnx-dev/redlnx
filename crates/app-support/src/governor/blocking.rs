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

//! Blocking jobs own their quota until execution ends, including panic unwinding.
//! Cancelling an async waiter cannot stop an already running blocking job.
//! GPU admission and core accounting must therefore outlive that waiter.

use super::Quota;
use std::time::Instant;

impl Quota {
    pub fn run<T>(&mut self, job: impl FnOnce(&mut Self) -> T) -> T {
        redlnx_ml::with_cpu_thread_limit(self.onnx_cpu_threads(), || job(self))
    }

    pub fn spawn_blocking<T, F>(mut self, label: &'static str, job: F) -> tokio::task::JoinHandle<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Self) -> T + Send + 'static,
    {
        let submitted = Instant::now();
        tokio::task::spawn_blocking(move || {
            let started = Instant::now();
            let result = self.run(job);
            redlnx_common::trace_event!(
                "blocking_job",
                "job={} blocking_queue_ms={} work_ms={}",
                label,
                started.duration_since(submitted).as_millis() as u64,
                started.elapsed().as_millis() as u64
            );
            result
        })
    }
}
