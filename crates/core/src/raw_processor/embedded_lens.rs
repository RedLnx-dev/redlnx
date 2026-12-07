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
// Optical calibration from typed TIFF SubIFD values, not display-formatted EXIF.
// rawler parses offsets and endianness; there is no EXIF/RAW pixel decode here.
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use rawler::formats::tiff::{IFD, Value};
use rawler::tags::ExifTag;
use redlnx_common::{EmbeddedLensCorrection, LensSpline};

fn sony_values(ifd: &IFD, tag: ExifTag, limit: usize) -> Option<Vec<i16>> {
    let entry = ifd.get_entry(tag)?;
    let values = match &entry.value {
        Value::SShort(values) => values.clone(),
        Value::Short(values) => values.iter().map(|v| *v as i16).collect(),
        _ => return None,
    };
    let count = usize::try_from(*values.first()?).ok()?;
    if !(2..=limit).contains(&count)
        || values.len() < count + 1
        || values.len() > limit + 1
        || values[count + 1..].iter().any(|value| *value != 0)
    {
        return None;
    }
    Some(values[1..=count].to_vec())
}

fn sony_from_ifd(ifd: &IFD) -> Option<EmbeddedLensCorrection> {
    let dist = sony_values(ifd, ExifTag::DistortionCorrParams, 16);
    let ca = sony_values(ifd, ExifTag::ChromaticAberrationCorrParams, 32);
    let vig = sony_values(ifd, ExifTag::VignettingCorrParams, 16);
    let count = dist
        .as_ref()
        .map(Vec::len)
        .or_else(|| vig.as_ref().map(Vec::len))
        .or_else(|| ca.as_ref().map(|v| v.len() / 2))?;
    if !(2..=16).contains(&count) {
        return None;
    }
    let knots: Vec<f32> = (0..count)
        .map(|i| (i as f32 + 0.5) / (count as f32 - 1.0))
        .collect();
    let curve = |values: &[i16], convert: &dyn Fn(i16) -> f32| -> Option<LensSpline> {
        (values.len() == count).then_some(())?;
        LensSpline::new(
            &knots,
            &values.iter().map(|v| convert(*v)).collect::<Vec<_>>(),
        )
    };
    let distortion = dist
        .as_deref()
        .and_then(|v| curve(v, &|v| 1.0 + f32::from(v) * 2.0_f32.powi(-14)));
    let (ca_red, ca_blue) = match ca.as_deref().filter(|v| v.len() == count * 2) {
        Some(values) => (
            curve(&values[..count], &|v| {
                1.0 + f32::from(v) * 2.0_f32.powi(-21)
            }),
            curve(&values[count..], &|v| {
                1.0 + f32::from(v) * 2.0_f32.powi(-21)
            }),
        ),
        None => (None, None),
    };
    // RawTherapee/darktable Sony model: gain = 1 / 2^(0.5 - 2^(v/8192-1)).
    let vignetting = vig.as_deref().and_then(|v| {
        curve(v, &|v| {
            2.0_f32.powf(2.0_f32.powf(f32::from(v) * 2.0_f32.powi(-13) - 1.0) - 0.5)
        })
    });
    let correction = EmbeddedLensCorrection {
        distortion,
        ca_red,
        ca_blue,
        vignetting,
    };
    correction.has_any().then_some(correction)
}

fn sony_preview_distortion_off(ifd: &IFD) -> Option<bool> {
    // Off=0. Unknown/malformed values never grant permission to warp.
    match &ifd.get_entry(ExifTag::DistortionCorrection)?.value {
        Value::Short(values) if values.len() == 1 => Some(values[0] == 0),
        Value::SShort(values) if values.len() == 1 => Some(values[0] == 0),
        _ => None,
    }
}

fn read_sony_header(path: &Path) -> Option<(EmbeddedLensCorrection, bool)> {
    let mut file = std::fs::File::open(path).ok()?;
    let root = IFD::new_root(&mut file, 0).ok()?;
    let mut candidates = Vec::new();
    collect_ifds(&root, &mut candidates);
    // Sony keeps status in SubIFD and the spline in SR2SubIFD; they need not
    // be entries of the same IFD. Conflicting statuses must not double-warp.
    let mut statuses = candidates
        .iter()
        .filter_map(|ifd| sony_preview_distortion_off(ifd));
    let off = statuses.next().unwrap_or(false) && statuses.all(|other| other);
    candidates
        .into_iter()
        .find_map(|ifd| sony_from_ifd(ifd).map(|correction| (correction, off)))
}

fn collect_ifds<'a>(ifd: &'a IFD, out: &mut Vec<&'a IFD>) {
    out.push(ifd);
    for child in &ifd.chain {
        collect_ifds(child, out);
    }
    for children in ifd.sub_ifds().values() {
        for child in children {
            collect_ifds(child, out);
        }
    }
}

fn interpolate(knots: &[f32], values: &[f32], radius: f32) -> f32 {
    if radius <= knots[0] {
        return values[0];
    }
    for i in 1..knots.len() {
        if radius <= knots[i] {
            let t = (radius - knots[i - 1]) / (knots[i] - knots[i - 1]);
            return values[i - 1] + t * (values[i] - values[i - 1]);
        }
    }
    values[values.len() - 1]
}

fn fuji_rationals(ifd: &IFD, tag: u16, count: usize) -> Option<Vec<f32>> {
    let entry = ifd.get_entry(tag)?;
    let Value::SRational(values) = &entry.value else {
        return None;
    };
    (values.len() == count).then_some(())?;
    values
        .iter()
        .map(|v| {
            (v.d != 0)
                .then(|| v.n as f32 / v.d as f32)
                .filter(|f| f.is_finite())
        })
        .collect()
}

fn fuji_from_ifd(ifd: &IFD) -> Option<EmbeddedLensCorrection> {
    // X-Trans IV/V: 9 source-radius knots, 9 distortion/vignette samples,
    // 9+9 CA samples. Earlier layouts (23/31/23) are intentionally rejected.
    let dist = fuji_rationals(ifd, 0xf00b, 19)?;
    let ca = fuji_rationals(ifd, 0xf00f, 29)?;
    let vig = fuji_rationals(ifd, 0xf010, 19)?;
    let source_knots = &dist[1..10];
    if source_knots != &ca[1..10]
        || source_knots != &vig[1..10]
        || source_knots[0] <= 0.0
        || source_knots.windows(2).any(|pair| pair[0] >= pair[1])
        || vig[10..19].iter().any(|value| *value <= 0.0)
    {
        return None;
    }
    let mut src_r = vec![0.0];
    src_r.extend_from_slice(source_knots);
    let mut src_dist = vec![1.0];
    src_dist.extend(dist[10..19].iter().map(|value| 1.0 + value / 100.0));
    let mut src_red = vec![0.0];
    src_red.extend_from_slice(&ca[10..19]);
    let mut src_blue = vec![0.0];
    src_blue.extend_from_slice(&ca[19..28]);
    let mut vignette = vec![1.0];
    vignette.extend(vig[10..19].iter().map(|value| 100.0 / value));
    let vignetting = LensSpline::new(&src_r, &vignette);
    // The Fuji geometry values address SOURCE radii; invert once into
    // destination-radius correction curves shared by CPU and GPU.
    let mut dest_r = Vec::with_capacity(16);
    let mut correction = Vec::with_capacity(16);
    let mut red = Vec::with_capacity(16);
    let mut blue = Vec::with_capacity(16);
    for i in 0..16 {
        let rin = i as f32 / 8.0;
        let factor = interpolate(&src_r, &src_dist, rin);
        if factor <= 0.0 {
            return None;
        }
        dest_r.push(rin / factor);
        correction.push(factor);
        red.push(1.0 + interpolate(&src_r, &src_red, rin));
        blue.push(1.0 + interpolate(&src_r, &src_blue, rin));
    }
    let result = EmbeddedLensCorrection {
        distortion: LensSpline::new(&dest_r, &correction),
        ca_red: LensSpline::new(&dest_r, &red),
        ca_blue: LensSpline::new(&dest_r, &blue),
        vignetting,
    };
    result.has_any().then_some(result)
}

fn read_fuji(path: &Path) -> Option<EmbeddedLensCorrection> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut signature = [0u8; 16];
    file.read_exact(&mut signature).ok()?;
    if &signature != b"FUJIFILMCCD-RAW " {
        return None;
    }
    file.seek(SeekFrom::Start(100)).ok()?;
    let mut bytes = [0u8; 4];
    file.read_exact(&mut bytes).ok()?;
    let base = u32::from_be_bytes(bytes);
    let root = IFD::new_root_with_correction(&mut file, 0, base, 0, 10, &[0xf000]).ok()?;
    let mut candidates = Vec::new();
    collect_ifds(&root, &mut candidates);
    candidates.into_iter().find_map(fuji_from_ifd)
}

/// Metadata-only optical correction read before the first frame. Other makers
/// remain untouched unless their numeric calibration and inverse model are known.
pub fn read_embedded_lens(path: &Path) -> Option<EmbeddedLensCorrection> {
    let ext = path.extension()?.to_str()?;
    if ext.eq_ignore_ascii_case("raf") {
        return read_fuji(path);
    }
    if !ext.eq_ignore_ascii_case("arw") {
        return None;
    }
    read_sony_header(path).map(|(correction, _)| correction)
}

/// How a camera JPEG relates to the RAW's embedded distortion.
/// CA/vignette are independent and never reapplied from the distortion switch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CameraPreviewDistortion {
    /// The camera left distortion Off: the JPEG still needs this warp.
    Unapplied(LensSpline),
    /// The JPEG already carries the full-strength warp, cropped to fill. It
    /// must never be warped again.
    InCamera,
    /// The RAW carries a correction, but the JPEG geometry was not verified
    /// to match either the corrected or the uncorrected frame.
    Unverified,
}

pub fn read_camera_preview_distortion(path: &Path) -> Option<CameraPreviewDistortion> {
    let ext = path.extension()?.to_str()?;
    if ext.eq_ignore_ascii_case("raf") {
        return read_fuji_preview_distortion(path);
    }
    if !ext.eq_ignore_ascii_case("arw") {
        return None;
    }
    let (correction, off) = read_sony_header(path)?;
    let distortion = correction.distortion?;
    Some(if off {
        CameraPreviewDistortion::Unapplied(distortion)
    } else {
        CameraPreviewDistortion::InCamera
    })
}

fn read_fuji_preview_distortion(path: &Path) -> Option<CameraPreviewDistortion> {
    let distortion = read_fuji(path)?.distortion?;
    if distortion.values[..distortion.count as usize]
        .iter()
        .all(|value| (value - 1.0).abs() < 1e-6)
    {
        return None;
    }
    // Measured on the Windows corpus: an XF50-140 camera JPEG sits within
    // 0.5 px of the corrected developed frame and 5-8 px from the uncorrected
    // one, while a Sigma 17-40 JPEG matches neither.
    let lens = crate::RawProcessor::new().extract_exif_metadata(path).lens;
    let fujinon = lens.as_deref().is_some_and(|lens| {
        ["XF", "XC", "GF"]
            .iter()
            .any(|prefix| lens.trim_start().starts_with(prefix))
    });
    Some(if fujinon {
        CameraPreviewDistortion::InCamera
    } else {
        CameraPreviewDistortion::Unverified
    })
}
#[cfg(test)]
#[path = "embedded_lens_tests.rs"]
mod tests;
