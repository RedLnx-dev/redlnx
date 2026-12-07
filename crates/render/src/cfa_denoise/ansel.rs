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

use ort::value::Tensor;
use redlnx_core::RawLinearFrame;
use serde_json::Value;
use std::sync::LazyLock;
static PROFILES: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../assets/nr/noiseprofiles.json"))
        .expect("bundled noise profiles")
});
static LEVELS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../assets/nr/rawspeed_levels.json"))
        .expect("bundled raw levels")
});
fn reflect(i: isize, n: usize) -> usize {
    if n == 1 {
        return 0;
    }
    let n = n as isize;
    let mut v = i;
    while v < 0 || v >= n {
        v = if v < 0 { -v } else { 2 * n - 2 - v };
    }
    v as usize
}
fn levels(table: &Value, camera: &str, iso: u32, white: f32) -> Option<(f32, f32)> {
    let lower = camera.to_ascii_lowercase();
    let mut tokens = Vec::new();
    for t in lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
    {
        if ["corporation", "corp", "co", "ltd", "gmbh"].contains(&t) || tokens.last() == Some(&t) {
            continue;
        }
        tokens.push(t);
    }
    let mut candidates = Vec::new();
    for variant in table["cameras"][tokens.join(" ")].as_array()? {
        let sensors = variant["sensors"].as_array()?;
        let matches = |s: &&Value| {
            s["iso_list"].as_array().is_some_and(|v| {
                v.iter()
                    .any(|v| (v.as_f64().unwrap() - iso as f64).abs() < 0.5)
            }) || ((s.get("iso_min").is_some() || s.get("iso_max").is_some())
                && s["iso_min"].as_f64().is_none_or(|v| iso as f64 >= v)
                && s["iso_max"].as_f64().is_none_or(|v| iso as f64 <= v))
        };
        let selected = sensors.iter().find(matches).or_else(|| {
            sensors.iter().find(|s| {
                s.get("iso_list").is_none()
                    && s.get("iso_min").is_none()
                    && s.get("iso_max").is_none()
            })
        });
        if let Some(s) = selected {
            let b = s["black"].as_f64()? as f32;
            let w = s["white"].as_f64()? as f32;
            if w > b {
                candidates.push((b, w));
            }
        }
    }
    let best = candidates.into_iter().min_by(|a, b| {
        (a.1 / white - 1.)
            .abs()
            .total_cmp(&(b.1 / white - 1.).abs())
    })?;
    if (0.6..=1.25).contains(&(best.1 / white)) {
        Some(best)
    } else {
        None
    }
}
fn profile(db: &Value, make: &str, model: &str, iso: u32) -> (Vec<f32>, Vec<f32>, String) {
    for maker in db["noiseprofiles"].as_array().unwrap() {
        if !make
            .to_ascii_lowercase()
            .contains(&maker["maker"].as_str().unwrap().to_ascii_lowercase())
        {
            continue;
        }
        for camera in maker["models"].as_array().unwrap() {
            if camera["model"].as_str().unwrap() != model {
                continue;
            }
            let mut ps: Vec<_> = camera["profiles"].as_array().unwrap().iter().collect();
            ps.sort_by(|a, b| {
                a["iso"]
                    .as_f64()
                    .unwrap()
                    .total_cmp(&b["iso"].as_f64().unwrap())
            });
            let mut lo = ps[0];
            let mut hi = ps[ps.len() - 1];
            if iso as f64 <= lo["iso"].as_f64().unwrap() {
                hi = lo;
            } else if iso as f64 >= hi["iso"].as_f64().unwrap() {
                lo = hi;
            } else {
                for pair in ps.windows(2) {
                    if pair[0]["iso"].as_f64().unwrap() <= iso as f64
                        && iso as f64 <= pair[1]["iso"].as_f64().unwrap()
                    {
                        lo = pair[0];
                        hi = pair[1];
                        break;
                    }
                }
            }
            let t = if lo == hi {
                0.0
            } else {
                (iso as f64 - lo["iso"].as_f64().unwrap())
                    / (hi["iso"].as_f64().unwrap() - lo["iso"].as_f64().unwrap())
            };
            let interp = |key: &str| {
                (0..3)
                    .map(|c| {
                        ((1.0 - t) * lo[key][c].as_f64().unwrap()
                            + t * hi[key][c].as_f64().unwrap()) as f32
                    })
                    .collect()
            };
            return (
                interp("a"),
                interp("b"),
                format!(
                    "{make} {model}: ISO {iso}, brackets {} / {}",
                    lo["iso"], hi["iso"]
                ),
            );
        }
    }
    (
        vec![0.0001; 3],
        vec![0.0; 3],
        "upstream generic Poisson profile (camera missing)".into(),
    )
}

pub(super) fn tile_core(width: usize, height: usize) -> usize {
    [832usize, 1088, 1344, 1600, 1856]
        .into_iter()
        .min_by_key(|&core| {
            width.div_ceil(core * 2) * height.div_ceil(core * 2) * (core + 192).pow(2)
        })
        .unwrap()
}
pub(super) fn infer(
    session: &mut super::Engine<'_>,
    frame: &RawLinearFrame,
    decoded: &rawler::RawImage,
    iso: u32,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Option<Vec<f32>>, String> {
    let (w, h) = (frame.width, frame.height);
    let cfa = frame.cfa().ok_or("missing CFA")?;
    let bayer = cfa.width == 2 && cfa.height == 2;
    let black = decoded.blacklevel.as_bayer_array();
    let core_black = |x: usize, y: usize| {
        if bayer {
            black[(y % 2) * 2 + x % 2]
        } else {
            decoded.blacklevel.levels[0].as_f32()
        }
    };
    let white = super::raw_white(decoded);
    let upstream = levels(
        &LEVELS,
        &format!("{} {}", decoded.clean_make, decoded.clean_model),
        iso,
        white,
    );
    let (a, b, _) = profile(&PROFILES, frame.camera_make(), frame.camera_model(), iso);
    let (ox, oy) = frame.crop_offset();
    let mut mosaic = vec![0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let i = (y + oy) * decoded.width + x + ox;
            let adu = match &decoded.data {
                rawler::RawImageData::Integer(v) => v[i] as f32,
                rawler::RawImageData::Float(v) => v[i],
            };
            let (ub, uw) = upstream.unwrap_or((core_black(x + ox, y + oy), white));
            mosaic[y * w + x] = (adu - ub) / (uw - ub);
        }
    }
    let core = tile_core(w, h);
    let halo = 96;
    let size = core + 2 * halo;
    let plane = size * size;
    let calibration = [2.82f32, 3.94, 2.96];
    let mut output = vec![0f32; w * h];
    for ty in (0..h).step_by(core) {
        for tx in (0..w).step_by(core) {
            if cancelled() {
                return Ok(None);
            }
            let mut input = vec![0f32; 5 * plane];
            for yy in 0..size {
                let sy = reflect(ty as isize + yy as isize - halo as isize, h);
                for xx in 0..size {
                    let sx = reflect(tx as isize + xx as isize - halo as isize, w);
                    let i = yy * size + xx;
                    let v = mosaic[sy * w + sx];
                    let c = cfa.color_at(sy, sx).min(2);
                    input[i] = v;
                    input[(c + 1) * plane + i] = 1.;
                    input[4 * plane + i] =
                        calibration[c] * (a[c] * v.max(0.) + b[c]).max(1e-12).sqrt();
                }
            }
            let mut use_result = |result: &[f32]| -> Result<(), String> {
                if result.len() != plane || result.iter().any(|v| !v.is_finite()) {
                    return Err("invalid Ansel output".into());
                }
                for yy in 0..core.min(h - ty) {
                    for xx in 0..core.min(w - tx) {
                        output[(ty + yy) * w + tx + xx] = result[(yy + halo) * size + xx + halo];
                    }
                }
                Ok(())
            };
            match session {
                super::Engine::Ort(session) => {
                    let tensor =
                        Tensor::from_array(([1usize, 5, size, size], input.into_boxed_slice()))
                            .map_err(|e| e.to_string())?;
                    let values = session
                        .run(ort::inputs![tensor])
                        .map_err(|e| e.to_string())?;
                    let (_, result) = values[0]
                        .try_extract_tensor::<f32>()
                        .map_err(|e| e.to_string())?;
                    use_result(result)?;
                }
                super::Engine::Ncnn(session) => {
                    let result = session.infer(&mut input, 5, size, None, 1)?;
                    use_result(&result)?;
                }
            }
        }
    }
    for y in 0..h {
        for x in 0..w {
            let bl = core_black(x + ox, y + oy);
            let (ub, uw) = upstream.unwrap_or((bl, white));
            output[y * w + x] = (output[y * w + x] * (uw - ub) + ub - bl) / (white - bl);
        }
    }
    Ok(Some(output))
}
