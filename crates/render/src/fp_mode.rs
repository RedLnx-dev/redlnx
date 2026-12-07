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
// Floating-point mode of the render threads: FTZ + DAZ, installed structurally.
//
// Scene-linear shadows carry near-zero values through per-pixel `powf`/`exp`;
// on x86 a subnormal operand costs a 10-100x microcode assist on every worker.
// Subnormal energy in a scene-linear render is noise, so flushing it is
// correct (darktable does the same, per thread).
//
// FTZ/DAZ is per-thread, and `rayon::broadcast` runs only in the current pool,
// so a one-off broadcast leaves other pools (the global one included)
// unflushed: run-to-run ULP noise. `install` builds the global pool with a
// flushing `start_handler`. Other pools must add
// `.start_handler(|_| fp_mode::flush_this_thread())` themselves; the production
// ones do.

use std::sync::OnceLock;

/// Flush subnormal (denormal) f32 values to zero on the calling thread.
// `_mm_*csr` is deprecated as a cross-thread footgun; here per-thread FTZ+DAZ
// is the intent.
#[cfg(target_arch = "x86_64")]
#[allow(deprecated)]
pub fn flush_this_thread() {
    use std::arch::x86_64::{_mm_getcsr, _mm_setcsr};
    // MXCSR bit 15 (0x8000) = FTZ: flush subnormal results to zero.
    // MXCSR bit  6 (0x0040) = DAZ: treat subnormal inputs as zero.
    // std::arch has no DAZ helper, so both bits are set on MXCSR directly.
    // SAFETY: x86_64 guarantees SSE2; MXCSR is this thread's FP control word,
    // no memory effect. DAZ is honoured on every x86_64 CPU in practice and
    // ignored otherwise.
    unsafe {
        _mm_setcsr(_mm_getcsr() | 0x8040);
    }
}

#[cfg(not(target_arch = "x86_64"))]
pub fn flush_this_thread() {}

/// Set FTZ/DAZ on the caller and, once per process, on every worker of the
/// rayon global pool, which this builds with a flushing `start_handler`.
/// Idempotent: call from `main` and any library entry that may run first.
pub fn install() {
    static GLOBAL_POOL: OnceLock<()> = OnceLock::new();
    flush_this_thread();
    GLOBAL_POOL.get_or_init(|| {
        if let Err(error) = rayon::ThreadPoolBuilder::new()
            .start_handler(|_| flush_this_thread())
            .build_global()
        {
            // The global pool was built elsewhere: its workers keep denormals
            // for the whole process.
            tracing::warn!(
                "fp_mode: global rayon pool already built ({error}), FTZ/DAZ not set on its workers"
            );
        }
    });
}
