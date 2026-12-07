// File - noise_profiles_db.rs - bundled measured noise profiles (PhotonsToPhotos.net sensors, darktable) -> RedLnx MeasuredProfiles.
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
// Measured per-camera data for the noise model in `noise_model.rs`: the bundled
// darktable noiseprofiles.json, gzipped by build.rs into OUT_DIR, embedded and
// decoded once into `MeasuredProfiles`.
//
// LICENCE: the data (assets/noiseprofiles/noiseprofiles.json) is darktable
// GPL-3.0-or-later (NOTICE + LICENSE.GPL-3.0 in that directory); GPLv3 §13 and
// AGPLv3 §13 make it bundleable in this AGPL-3.0 work, with attribution kept.
// No darktable code is used: clean-room parser over the published JSON.
//
// The measured sensors (assets/noiseprofiles/sensors.json) are PhotonsToPhotos.net
// data by Bill Claff (https://www.photonstophotos.net), used with his
// permission; attribution in assets/noiseprofiles/NOTICE and the root NOTICE.
// Thanks to Bill Claff for measuring and publishing them.
//
// Conversion from darktable (src/iop/denoiseprofile.c, GPL-3):
//
//  1. Swapped coefficients. darktable's `V(X) = a · E[X] + b`
//     (denoiseprofile.c:968-972) has `a` = slope, `b` = floor; `NoiseCoeffs`
//     is `var = a + b·signal`:
//         RedLnx.a (floor) = darktable.b      RedLnx.b (slope) = darktable.a
//
//  2. Green channel as scalar. darktable's `a`/`b` are RGB arrays; its v2 VST
//     path reduces to green too (`d->a[1]`, `d->b[1]`, denoiseprofile.c:1531,
//     1540,1686,1698,1729,1740).
//
//  3. Scale. darktable fits on the raw signal (white = 1); RedLnx reads variance
//     on the scene-linear buffer after WB, camera matrix and exposure
//     normalisation. Measured over the pack, raw-referred `sigma_midgray` is
//     ~3.2x lower than the analytic family (median of 432 bodies x ISO
//     400..12800; p25 2.6, p75 4.1); unscaled, a covered body would seed less NR
//     than an unknown one. `DT_SIGMA_GAIN` is that fitted gauge, tying both
//     families to the `noise_model::SIGMA_FLOOR`/`SIGMA_REF` calibration.
//
//  4. Buckets stay as measured. Extended-ISO buckets are not monotone (190 of
//     432 bodies have a bucket whose `sigma_midgray` drops below the one under
//     it: in-camera NR, a RAW not scaled past the analog range), and the NR
//     thresholds read the noise the RAW holds; only the Auto seed reads them
//     through a running maximum (`noise_model::iso_seed`).
//
//  5. Measured sensors. For the bodies in assets/noiseprofiles/sensors.json
//     the buckets come from the sensor's read noise and full-well capacity per
//     ISO instead of the pack, carried onto the pack's footing by
//     `MEASURED_SIGMA_SHARE`. A body in neither keeps the analytic model.

use std::io::Read;
use std::sync::LazyLock;

use flate2::read::GzDecoder;
use serde::Deserialize;

use crate::noise_model::{CameraNoiseProfile, MeasuredProfiles};

/// The darktable noiseprofiles JSON, gzipped by build.rs into OUT_DIR; decoded
/// once in [`bundled_profiles`]. Data is darktable GPL-3.0-or-later
/// (assets/noiseprofiles/NOTICE).
const PROFILES_GZ: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/noiseprofiles.json.gz"));

// ── serde shapes mirroring data/noiseprofiles.json ───────────────────────────
// { "version": 0, "noiseprofiles": [ { "maker", "models": [ { "model",
//   "profiles": [ { "iso", "a":[r,g,b], "b":[r,g,b] } ] } ] } ] }
// `name`/`comment` fields are ignored.

#[derive(Deserialize)]
struct DtRoot {
    noiseprofiles: Vec<DtMaker>,
}

#[derive(Deserialize)]
struct DtMaker {
    maker: String,
    models: Vec<DtModel>,
}

#[derive(Deserialize)]
struct DtModel {
    model: String,
    profiles: Vec<DtProfile>,
}

#[derive(Deserialize)]
struct DtProfile {
    /// darktable stores ISO as a JSON double; round to the integer bucket.
    iso: f64,
    /// Per-channel [R, G, B] Poisson slope (darktable's `a`).
    a: [f64; 3],
    /// Per-channel [R, G, B] floor (darktable's `b`).
    b: [f64; 3],
}

/// Green-channel index of the darktable `[R, G, B]` coefficient arrays.
const GREEN: usize = 1;

/// Raw-referred -> scene-linear gain on `sigma` (point 3 above). Fitted; retune
/// with `noise_model::SIGMA_FLOOR`/`SIGMA_REF` or the whole seed curve moves.
const DT_SIGMA_GAIN: f32 = 3.2;

/// The gain on variance (`sigma^2`): both coefficients scale by the square.
const DT_VARIANCE_GAIN: f32 = DT_SIGMA_GAIN * DT_SIGMA_GAIN;

/// Convert one darktable model into a [`CameraNoiseProfile`]: green channel, a/b
/// swap, convention gain, buckets sorted by ISO with duplicate ISOs dropped
/// (first kept, so log-ISO interpolation never sees a zero-width bracket).
fn to_camera_profile(maker: &str, m: DtModel) -> Option<CameraNoiseProfile> {
    let mut buckets: Vec<(u32, f32, f32)> = m
        .profiles
        .iter()
        .map(|p| {
            let iso = p.iso.round().max(1.0) as u32;
            // RedLnx.a (floor) = darktable.b[green]; RedLnx.b (slope) = darktable.a[green].
            let red_a = p.b[GREEN] as f32 * DT_VARIANCE_GAIN;
            let red_b = p.a[GREEN] as f32 * DT_VARIANCE_GAIN;
            (iso, red_a, red_b)
        })
        .collect();
    buckets.sort_by_key(|&(iso, _, _)| iso);
    buckets.dedup_by_key(|&mut (iso, _, _)| iso);
    if buckets.is_empty() {
        return None;
    }
    Some(CameraNoiseProfile {
        make: maker.to_string(),
        model: m.model,
        buckets,
    })
}

/// Parse the embedded blob. Panics on a corrupt asset: a build-time guarantee,
/// covered by the unit tests.
fn parse_bundled() -> MeasuredProfiles {
    let mut json = String::new();
    GzDecoder::new(PROFILES_GZ)
        .read_to_string(&mut json)
        .expect("bundled noiseprofiles blob must gunzip to UTF-8");
    let root: DtRoot =
        serde_json::from_str(&json).expect("bundled noiseprofiles.json must parse as DtRoot");

    // The measured sensors come first: the lookup takes the first match.
    let sensors: SensorRoot =
        serde_json::from_str(SENSORS_JSON).expect("bundled sensors.json must parse as SensorRoot");
    let profiles = sensors
        .sensors
        .into_iter()
        .flat_map(MeasuredSensor::profiles)
        .chain(root.noiseprofiles.into_iter().flat_map(|mk| {
            let maker = mk.maker;
            mk.models
                .into_iter()
                .filter_map(move |m| to_camera_profile(&maker, m))
        }))
        .collect();
    MeasuredProfiles::with_profiles(profiles)
}

/// The pack's mid-grey sigma over the measured sensor's on the same body and
/// ISO: the median of 4,317 analog-range ISOs over the 292 bodies both cover
/// (per body p10 0.22, p90 0.31, each body steady across its ISOs). Carries a
/// measured sensor onto the pack's footing, so the NR thresholds and the seed
/// keep their calibration.
const MEASURED_SIGMA_SHARE: f32 = 0.275;

/// Measured sensors, embedded: per body, the full-well capacity at each ISO's
/// gain and the input-referred read noise, both in electrons, from
/// PhotonsToPhotos.net (Bill Claff), used with permission. Past the analog
/// range a RAW that is not scaled keeps the last analog full well; one scaled
/// digitally halves it per stop.
const SENSORS_JSON: &str = include_str!("../assets/noiseprofiles/sensors.json");

#[derive(Deserialize)]
struct SensorRoot {
    sensors: Vec<MeasuredSensor>,
}

#[derive(Deserialize)]
struct MeasuredSensor {
    make: String,
    /// Every name the body reaches the lookup by: rawler's clean model, the
    /// EXIF model and the regional aliases.
    models: Vec<String>,
    /// `[iso, full_well_e, read_noise_e]`, ascending ISO.
    points: Vec<[f32; 3]>,
}

impl MeasuredSensor {
    /// The Poisson-Gauss buckets on the RAW scale (white = 1), one profile per
    /// name: a signal `s` holds `s · full_well` electrons, so its variance is
    /// `(read_noise / full_well)² + s / full_well`.
    fn profiles(self) -> impl Iterator<Item = CameraNoiseProfile> {
        let gauge = (DT_SIGMA_GAIN * MEASURED_SIGMA_SHARE).powi(2);
        let buckets: Vec<(u32, f32, f32)> = self
            .points
            .iter()
            .map(|&[iso, full_well, read_noise]| {
                (
                    iso as u32,
                    gauge * (read_noise / full_well).powi(2),
                    gauge / full_well,
                )
            })
            .collect();
        let make = self.make;
        self.models
            .into_iter()
            .map(move |model| CameraNoiseProfile {
                make: make.clone(),
                model,
                buckets: buckets.clone(),
            })
    }
}

/// The bundled profiles, measured sensors first, then the darktable pack,
/// parsed once; the measured layer of the NR noise model and of
/// `detail::noise_reduction::seed_from_iso`.
pub fn bundled_profiles() -> &'static MeasuredProfiles {
    static DB: LazyLock<MeasuredProfiles> = LazyLock::new(parse_bundled);
    &DB
}
