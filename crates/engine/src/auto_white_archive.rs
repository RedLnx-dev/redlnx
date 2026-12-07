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

//! What the probe of a light sequence reads off its decoded photo, kept
//! across runs: the Develop's automatic white point and the photo's light
//! measured at that white.
//!
//! Each reading depends only on the photo's bytes and on the algorithm that
//! reads it, so it is keyed by content identity under that algorithm's
//! version alone: a new feature extractor, scene model, provider or preview
//! size leaves it valid, and a photo is decoded for it once. Only computed
//! readings are kept, those of light sequences' probes
//! ([`crate::auto_white_sequences`]); the other photos of a sequence take
//! their probe's when planned.
//!
//! One line per photo, `<identity> <value> ...`, appended to a file named
//! after the versions, in the folder the app or a bench sets ([`set_dir`]).
//! Without it the archives are off.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// Bump when `auto_white_point` reads a photo differently: the new files
/// start empty and every photo is computed again.
const ALGORITHM_VERSION: u32 = 1;

/// Version of what [`crate::auto_develop::measure`] measures, raised only when
/// that changes, never for a change to how a style uses the measures: the
/// light archive starts empty, every probe is measured again, and a measure
/// of another version takes no part in a light fit or a prediction.
pub const MEASURE_VERSION: u32 = 1;

static DIR: OnceLock<PathBuf> = OnceLock::new();

struct Archive<const N: usize> {
    path: PathBuf,
    readings: HashMap<u64, [f32; N]>,
}

/// One archive of `N` values per photo.
pub(crate) struct Lines<const N: usize> {
    file_name: fn() -> String,
    archive: OnceLock<Option<Mutex<Archive<N>>>>,
}

/// The automatic white point: Kelvin, tint.
pub(crate) static WHITE: Lines<2> = Lines {
    file_name: || format!("auto-white-points-v{ALGORITHM_VERSION}.txt"),
    archive: OnceLock::new(),
};

/// The light measured at that white point ([`crate::auto_develop::measure`]):
/// subject, highlights, shadows, headroom, scene light, face. Read under the
/// measure's version and the white point's.
pub(crate) static LIGHT: Lines<6> = Lines {
    file_name: || format!("light-measures-v{MEASURE_VERSION}-white-v{ALGORITHM_VERSION}.txt"),
    archive: OnceLock::new(),
};

/// Keep this process's archives in `dir`. Before the first lookup.
pub fn set_dir(dir: PathBuf) {
    let _ = DIR.set(dir);
}

/// Later lines win; a torn or foreign line is skipped.
fn parse<const N: usize>(text: &str) -> HashMap<u64, [f32; N]> {
    text.lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let identity = u64::from_str_radix(fields.next()?, 16).ok()?;
            let mut reading = [0.0f32; N];
            for value in &mut reading {
                *value = fields.next()?.parse().ok()?;
            }
            (fields.next().is_none() && reading.iter().all(|value| value.is_finite()))
                .then_some((identity, reading))
        })
        .collect()
}

/// The photo's key in the archives; `None` when they are off or the file
/// cannot be read.
pub(crate) fn key(path: &Path) -> Option<u64> {
    DIR.get()?;
    redlnx_core::cache_identity::content_identity(path)
}

impl<const N: usize> Lines<N> {
    fn archive(&self) -> Option<&Mutex<Archive<N>>> {
        self.archive
            .get_or_init(|| {
                let path = DIR.get()?.join((self.file_name)());
                let readings = std::fs::read_to_string(&path)
                    .map(|text| parse(&text))
                    .unwrap_or_default();
                Some(Mutex::new(Archive { path, readings }))
            })
            .as_ref()
    }

    pub(crate) fn lookup(&self, key: u64) -> Option<[f32; N]> {
        self.archive()?.lock().ok()?.readings.get(&key).copied()
    }

    /// Best-effort: a failed write means the next run computes the reading
    /// again.
    pub(crate) fn record(&self, key: u64, reading: [f32; N]) {
        let Some(archive) = self.archive() else {
            return;
        };
        let Ok(mut archive) = archive.lock() else {
            return;
        };
        if reading.iter().any(|value| !value.is_finite())
            || archive.readings.insert(key, reading) == Some(reading)
        {
            return;
        }
        if let Some(dir) = archive.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // One write per line: an append from another process cannot split it.
        let values: Vec<String> = reading.iter().map(f32::to_string).collect();
        let line = format!("{key:016x} {}\n", values.join(" "));
        let _ = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&archive.path)
            .and_then(|mut file| file.write_all(line.as_bytes()));
    }
}
