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

//! Whether an ONNX Runtime core on disk carries the WebGPU execution provider.
//!
//! `libonnxruntime_providers_webgpu.so` is not evidence: built-in layouts make
//! that name a symlink to the core, and the plugin ORT 1.24.2 ships never
//! registers. Dawn strings sit in both layouts. Only the provider factory
//! symbol is emitted when the EP is compiled in. Scanning costs a full read of
//! the core, so this answers a staging gate, never a directory listing.

use std::fs::File;
use std::io::Read;
use std::path::Path;

const WEBGPU_FACTORY_SYMBOL: &[u8] = b"WebGpuProviderFactoryCreator";

/// Read size per scan step. The core is tens of megabytes and the answer is
/// needed once per install, so throughput matters more than footprint.
const SCAN_CHUNK: usize = 1 << 20;

pub fn core_registers_webgpu(core: &Path) -> bool {
    File::open(core).is_ok_and(|file| stream_contains(file, WEBGPU_FACTORY_SYMBOL))
}

/// Substring search over a reader. The last `needle.len() - 1` bytes of every
/// step are carried into the next one, so a match straddling a read boundary
/// is still found.
fn stream_contains<R: Read>(mut source: R, needle: &[u8]) -> bool {
    let overlap = needle.len() - 1;
    let mut buffer = vec![0u8; overlap + SCAN_CHUNK];
    let mut carried = 0usize;
    loop {
        let read = match source.read(&mut buffer[carried..]) {
            Ok(0) | Err(_) => return false,
            Ok(count) => count,
        };
        let filled = carried + read;
        if buffer[..filled]
            .windows(needle.len())
            .any(|window| window == needle)
        {
            return true;
        }
        carried = overlap.min(filled);
        buffer.copy_within(filled - carried..filled, 0);
    }
}
