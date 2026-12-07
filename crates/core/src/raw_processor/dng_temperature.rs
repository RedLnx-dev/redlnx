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
// Temperature/Tint <-> chromaticity, as the DNG SDK defines the two white
// balance sliders (`dng_temperature.cpp`): Robertson's method over the CIE 1960
// isotemperature lines, with Tint the signed distance along the isotherm scaled
// by -3000 (Tint +10 is 1/300 uv towards green). The table is Wyszecki &
// Stiles' Robertson table as the DNG SDK carries it, transcribed from
// RawTherapee `rtengine/dcp.cc` `xyCoordToTemperature` (GPL-3.0).
//
// These are the numbers `crs:Temperature` / `crs:Tint` store: tint 0 is the
// Planckian locus on every photo and one unit is the same distance everywhere.

/// (reciprocal megakelvin, u, v, isotherm slope dv/du).
const ROBERTSON: [(f64, f64, f64, f64); 31] = [
    (0.0, 0.18006, 0.26352, -0.24341),
    (10.0, 0.18066, 0.26589, -0.25479),
    (20.0, 0.18133, 0.26846, -0.26876),
    (30.0, 0.18208, 0.27119, -0.28539),
    (40.0, 0.18293, 0.27407, -0.30470),
    (50.0, 0.18388, 0.27709, -0.32675),
    (60.0, 0.18494, 0.28021, -0.35156),
    (70.0, 0.18611, 0.28342, -0.37915),
    (80.0, 0.18740, 0.28668, -0.40955),
    (90.0, 0.18880, 0.28997, -0.44278),
    (100.0, 0.19032, 0.29326, -0.47888),
    (125.0, 0.19462, 0.30141, -0.58204),
    (150.0, 0.19962, 0.30921, -0.70471),
    (175.0, 0.20525, 0.31647, -0.84901),
    (200.0, 0.21142, 0.32312, -1.0182),
    (225.0, 0.21807, 0.32909, -1.2168),
    (250.0, 0.22511, 0.33439, -1.4512),
    (275.0, 0.23247, 0.33904, -1.7298),
    (300.0, 0.24010, 0.34308, -2.0637),
    (325.0, 0.24702, 0.34655, -2.4681),
    (350.0, 0.25591, 0.34951, -2.9641),
    (375.0, 0.26400, 0.35200, -3.5814),
    (400.0, 0.27218, 0.35407, -4.3633),
    (425.0, 0.28039, 0.35577, -5.3762),
    (450.0, 0.28863, 0.35714, -6.7262),
    (475.0, 0.29685, 0.35823, -8.5955),
    (500.0, 0.30505, 0.35907, -11.324),
    (525.0, 0.31320, 0.35968, -15.628),
    (550.0, 0.32129, 0.36011, -23.325),
    (575.0, 0.32931, 0.36038, -40.770),
    (600.0, 0.33724, 0.36051, -116.45),
];

const TINT_SCALE: f64 = -3000.0;

/// Unit vector along the isotherm of slope `t` in (u, v).
fn isotherm(t: f64) -> (f64, f64) {
    let len = (1.0 + t * t).sqrt();
    (1.0 / len, t / len)
}

/// `crs:` (Temperature K, Tint) of a white chromaticity.
pub fn xy_to_temperature_tint(x: f64, y: f64) -> (f64, f64) {
    let denom = 1.5 - x + 6.0 * y;
    let (u, v) = (2.0 * x / denom, 3.0 * y / denom);
    let mut last_dt = 0.0;
    let mut last_dir = isotherm(ROBERTSON[0].3);
    for index in 1..ROBERTSON.len() {
        let (r, lu, lv, slope) = ROBERTSON[index];
        let dir = isotherm(slope);
        let dt = -(u - lu) * dir.1 + (v - lv) * dir.0;
        if dt <= 0.0 || index == ROBERTSON.len() - 1 {
            let dt = -dt.min(0.0);
            let f = if index == 1 { 0.0 } else { dt / (last_dt + dt) };
            let previous = ROBERTSON[index - 1];
            let temperature = 1.0e6 / (previous.0 * f + r * (1.0 - f));
            let uu = u - (previous.1 * f + lu * (1.0 - f));
            let vv = v - (previous.2 * f + lv * (1.0 - f));
            let (du, dv) = (
                dir.0 * (1.0 - f) + last_dir.0 * f,
                dir.1 * (1.0 - f) + last_dir.1 * f,
            );
            let len = du.hypot(dv);
            return (temperature, (uu * du + vv * dv) / len * TINT_SCALE);
        }
        last_dt = dt;
        last_dir = dir;
    }
    unreachable!("the last table row always resolves")
}

/// White chromaticity of a `crs:` (Temperature K, Tint) pair.
pub fn temperature_tint_to_xy(temperature: f64, tint: f64) -> (f64, f64) {
    let r = 1.0e6 / temperature;
    let offset = tint / TINT_SCALE;
    let last = ROBERTSON.len() - 2;
    let index = (0..last).find(|&i| r < ROBERTSON[i + 1].0).unwrap_or(last);
    let (lo, hi) = (ROBERTSON[index], ROBERTSON[index + 1]);
    let f = (hi.0 - r) / (hi.0 - lo.0);
    let u = lo.1 * f + hi.1 * (1.0 - f);
    let v = lo.2 * f + hi.2 * (1.0 - f);
    let (a, b) = (isotherm(lo.3), isotherm(hi.3));
    let (du, dv) = (a.0 * f + b.0 * (1.0 - f), a.1 * f + b.1 * (1.0 - f));
    let len = du.hypot(dv);
    let (u, v) = (u + du / len * offset, v + dv / len * offset);
    let denom = u - 4.0 * v + 2.0;
    (1.5 * u / denom, v / denom)
}

#[cfg(test)]
#[path = "dng_temperature_tests.rs"]
mod tests;
