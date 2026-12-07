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

//! CPU-pinned session loader for the consumers that never want the provider
//! fallback chain (scene classifier, face detector).
//!
//! It owns no session policy: optimization level, host threads and the
//! optimized-graph cache come from `runtime::build_session`, the path the
//! accelerated consumers take, so no model runs on ORT's defaults (every
//! core, spin-wait on).

use redlnx_common::Result;
use std::path::Path;

use crate::inference_session::PreferredSession;
use crate::runtime::{InferenceSession, cpu_threads_for_pool, load_cpu_session_pinned};

pub fn load_cpu_session(
    model_path: &Path,
    consumer: &'static str,
) -> Result<(InferenceSession, String)> {
    load_cpu_session_pooled(model_path, consumer, 1)
}

/// One session of a pool of `pool_size` sharing the machine: the pool size
/// splits the thread budget, or eight sessions each taking every physical
/// core oversubscribe it eightfold.
pub fn load_cpu_session_pooled(
    model_path: &Path,
    consumer: &'static str,
    pool_size: usize,
) -> Result<(InferenceSession, String)> {
    let (session, provider) = load_cpu_session_pinned(model_path, consumer, pool_size)?;
    Ok((
        InferenceSession::cpu(session, model_path, consumer).with_cpu_budget(
            cpu_threads_for_pool(pool_size),
            pool_size,
            cpu_threads_for_pool(pool_size),
        ),
        provider,
    ))
}
