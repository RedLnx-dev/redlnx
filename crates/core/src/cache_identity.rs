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

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::UNIX_EPOCH;

fn sampled_fingerprint(path: &Path, len: u64) -> u64 {
    let mut hasher = DefaultHasher::new();
    len.hash(&mut hasher);

    const WINDOW: usize = 64 * 1024;
    if let Ok(mut file) = std::fs::File::open(path) {
        let mut buffer = [0u8; WINDOW];
        if let Ok(read) = file.read(&mut buffer) {
            buffer[..read].hash(&mut hasher);
        }
        if len > WINDOW as u64
            && file.seek(SeekFrom::End(-(WINDOW as i64))).is_ok()
            && let Ok(read) = file.read(&mut buffer)
        {
            buffer[..read].hash(&mut hasher);
        }
    }
    hasher.finish()
}

pub fn content_identity(path: &Path) -> Option<u64> {
    let metadata = std::fs::metadata(path).ok()?;
    let len = metadata.len();
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);

    let mut hasher = DefaultHasher::new();
    len.hash(&mut hasher);
    sampled_fingerprint(path, len).hash(&mut hasher);
    modified.hash(&mut hasher);
    Some(hasher.finish())
}

#[cfg(test)]
#[path = "cache_identity_tests.rs"]
mod tests;
