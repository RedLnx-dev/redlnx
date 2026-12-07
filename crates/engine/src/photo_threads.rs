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

//! Per-photo fan-out on threads of its own, off the rayon pools.
//!
//! A photo's work can hold the device admission of the export chain while its
//! operators run rayon loops. A rayon worker waiting in such a loop runs other
//! queued jobs meanwhile: on a pool that also queues photos, the next photo,
//! which then waits for the admission held further down the same stack, and
//! the pool hangs. Photos on threads of their own leave rayon the pixel work
//! alone.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

/// How a pass that decodes RAWs shares the machine: the photos it decodes
/// side by side (the Governor's grant lowered to what the RAM budget holds,
/// as an export sizes its batch) and the memory each photo holds in the RAM
/// budget while decoded.
pub struct DecodeAdmission<'a> {
    pub threads: usize,
    /// `None` once the pass is cancelled while waiting for the memory.
    pub admit:
        &'a (dyn Fn(&std::path::Path) -> Option<redlnx_common::resource_budget::Permit> + Sync),
}

/// `work(index)` for every index below `count`, results in index order, on
/// as many threads as the current rayon pool has ([`map_on`]).
pub fn map<T: Send>(count: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    map_on(rayon::current_num_threads(), count, work)
}

/// [`map`] on at most `threads` threads (at least one), at most one per
/// photo, each taking the next index once done; each has the stack ONNX
/// inference needs and the subnormal flush of the rayon workers it stands in
/// for.
pub fn map_on<T: Send>(threads: usize, count: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let slots: Vec<Mutex<Option<T>>> = (0..count).map(|_| Mutex::new(None)).collect();
    std::thread::scope(|scope| {
        for _ in 0..threads.max(1).min(count) {
            std::thread::Builder::new()
                .name("redlnx-photo".to_string())
                .stack_size(redlnx_ml::ONNX_INFERENCE_STACK_BYTES)
                .spawn_scoped(scope, || {
                    redlnx_render::fp_mode::flush_this_thread();
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(slot) = slots.get(index) else {
                            break;
                        };
                        let value = work(index);
                        *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(value);
                    }
                })
                .expect("spawn photo thread");
        }
    });
    slots
        .into_iter()
        .map(|slot| {
            slot.into_inner()
                .unwrap_or_else(PoisonError::into_inner)
                .expect("every photo index ran")
        })
        .collect()
}
