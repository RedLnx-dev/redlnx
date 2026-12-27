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

//! DNG profile HSV tables and hue-preserving profile tone curves.
//! Algorithm: DNG specification chapters 4/6; RawTherapee 5.12 dcp.cc
//! (Oliver Duis and contributors, GPL-3.0-or-later) is the interpolation oracle.

use crate::{
    color::{self, OutputProfile},
    pipeline::LinearImage,
};
use rayon::prelude::*;
use redlnx_common::{DcpHsvTable, DcpLook};

/// Bind the selected DCP's look, or else the measured film look of the
/// develop's Fuji simulation (`film_looks`); either replaces the native preset.
/// The positive of a film negative takes no DCP look: it is made for the scene
/// colours the camera saw.
pub fn bind_look<'a>(
    adj: &'a redlnx_common::DevelopSettings,
    look: Option<&std::sync::Arc<DcpLook>>,
) -> std::borrow::Cow<'a, redlnx_common::DevelopSettings> {
    let measured;
    let look = look.filter(|_| super::basic::film_negative::is_identity(&adj.film_negative));
    let look = match look {
        Some(look) => look,
        None => match super::film_looks::for_adjustments(adj) {
            Some(found) => {
                measured = found;
                &measured
            }
            None => return std::borrow::Cow::Borrowed(adj),
        },
    };
    let mut bound = adj.clone();
    bound.dcp_look = Some(look.clone());
    bound.film_simulation = None;
    if !matches!(
        bound.camera_profile,
        redlnx_common::CameraProfile::Custom(_)
    ) {
        bound.camera_profile = redlnx_common::CameraProfile::Custom("resolved-dcp".into());
    }
    std::borrow::Cow::Owned(bound)
}

/// A camera profile's HueSatMap, applied where the DNG pipeline applies it: to
/// the balanced camera colour, so right after the white balance row rather than
/// in the decode. A surface the white balance makes grey then reaches the table
/// grey and stays grey.
#[derive(Clone, Debug)]
pub struct CameraHueSat {
    pub table: std::sync::Arc<DcpHsvTable>,
    /// The decode's scene-grey gain: the table reads the colour before it.
    pub gain: f32,
}

impl CameraHueSat {
    pub fn for_frame(frame: &redlnx_core::RawLinearFrame) -> Option<Self> {
        let table = frame
            .dcp_profile()?
            .hue_sat_at(frame.dcp_temperature()? as f32)?;
        let (_, gain) = super::demosaic::colour_matrix_terms(frame);
        (gain.is_finite() && gain > 0.0).then(|| Self {
            table: std::sync::Arc::new(table),
            gain,
        })
    }

    pub fn apply(&self, image: &mut LinearImage) {
        let (to, from) = matrices(OutputProfile::Rec2020);
        let to = to.map(|row| row.map(|v| v * (1.0 / self.gain)));
        image.pixels.par_iter_mut().for_each(|px| {
            let mapped = map_hsv(&self.table, color::mat3_mul_vec3(&to, *px));
            *px = color::mat3_mul_vec3(&from, mapped).map(|v| v * self.gain);
        });
    }
}

// DNG reference ProPhoto primaries, D50. Derived inverse is shared by CPU/GPU.
pub(crate) const PROPHOTO_TO_XYZ: [[f32; 3]; 3] = [
    [0.7976749, 0.1351917, 0.0313534],
    [0.2880402, 0.7118741, 0.0000857],
    [0.0, 0.0, 0.82521],
];

pub fn matrices(space: OutputProfile) -> ([[f32; 3]; 3], [[f32; 3]; 3]) {
    let to = color::mat3_mul_mat3(
        &color::inv3(&PROPHOTO_TO_XYZ).unwrap(),
        &color::mat3_mul_mat3(
            &color::inv3(&color::BRADFORD_D50_TO_D65).unwrap(),
            &space.rgb_to_xyz(),
        ),
    );
    (to, color::inv3(&to).unwrap())
}

/// Scene-linear HueSatMap: retain overrange ProPhoto RGB while bounding only
/// the table's value coordinate. This extends the DNG SDR mapping to RedLnx's
/// scene buffer; it is not the ProfileDynamicRange HDR encoding from DNG 1.7.1.
pub fn map_hsv(table: &DcpHsvTable, rgb: [f32; 3]) -> [f32; 3] {
    map_hsv_in_domain(table, rgb, true)
}

/// Trilinear interpolation with periodic hue and saturation-fast storage.
fn map_hsv_in_domain(table: &DcpHsvTable, rgb: [f32; 3], scene_linear: bool) -> [f32; 3] {
    let rgb = rgb.map(|v| {
        if scene_linear {
            v.max(0.0)
        } else {
            v.clamp(0.0, 1.0)
        }
    });
    let max = rgb[0].max(rgb[1]).max(rgb[2]);
    let min = rgb[0].min(rgb[1]).min(rgb[2]);
    let delta = max - min;
    let mut hue = if delta <= 1e-10 {
        0.0
    } else if max == rgb[0] {
        (rgb[1] - rgb[2]) / delta
    } else if max == rgb[1] {
        2.0 + (rgb[2] - rgb[0]) / delta
    } else {
        4.0 + (rgb[0] - rgb[1]) / delta
    };
    hue = hue.rem_euclid(6.0);
    let saturation = if max > 0.0 { delta / max } else { 0.0 };
    let encoded = table.srgb_encoding && table.dims[2] > 1;
    let value = if encoded {
        if scene_linear && max > 1.0 {
            // The display encoder clamps at white; extend its power branch
            // here so an identity encoded HueSatMap retains scene headroom.
            1.055 * max.powf(1.0 / 2.4) - 0.055
        } else {
            color::srgb_encode(max)
        }
    } else {
        max
    };
    let [nh, ns, nv] = table.dims.map(|v| v as usize);
    let h = hue * nh as f32 / 6.0;
    let s = saturation * (ns - 1) as f32;
    let v = value.min(1.0) * (nv - 1) as f32;
    let h0 = (h.floor() as usize).min(nh - 1);
    let h1 = (h0 + 1) % nh;
    let s0 = (s.floor() as usize).min(ns - 2);
    let v0 = (v.floor() as usize).min(nv.saturating_sub(2));
    let ht = h - h0 as f32;
    let st = s - s0 as f32;
    let vt = if nv > 1 { v - v0 as f32 } else { 0.0 };
    let mut out = [0.0; 3];
    for (vi, vw) in [(v0, 1.0 - vt), ((v0 + 1).min(nv - 1), vt)] {
        for (hi, hw) in [(h0, 1.0 - ht), (h1, ht)] {
            for (si, sw) in [(s0, 1.0 - st), (s0 + 1, st)] {
                let entry = table.entries[(vi * nh + hi) * ns + si];
                for c in 0..3 {
                    out[c] += entry[c] * vw * hw * sw;
                }
            }
        }
    }
    let h = (hue + out[0] / 60.0).rem_euclid(6.0);
    let s = (saturation * out[1]).clamp(0.0, 1.0);
    let v = value * out[2];
    let v = if scene_linear {
        v.max(0.0)
    } else {
        v.clamp(0.0, 1.0)
    };
    let v = if encoded { color::srgb_decode(v) } else { v };
    let c = v * s;
    let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
    let m = v - c;
    let rgb = match h as u32 {
        0 => [c, x, 0.0],
        1 => [x, c, 0.0],
        2 => [0.0, c, x],
        3 => [0.0, x, c],
        4 => [x, 0.0, c],
        _ => [c, 0.0, x],
    };
    rgb.map(|c| c + m)
}

/// Natural cubic spline sampled in linear light. The same table is uploaded
/// to the GPU, so spline construction does not acquire a second implementation.
pub fn tone_lut(points: &[[f32; 2]]) -> Vec<f32> {
    if points.is_empty() {
        return Vec::new();
    }
    let spline = crate::spline::NaturalSpline::new(points.to_vec());
    (0..4096)
        .map(|k| spline.sample(k as f64 / 4095.0))
        .collect()
}
fn sample(lut: &[f32], x: f32) -> f32 {
    let f = x.clamp(0.0, 1.0) * (lut.len() - 1) as f32;
    let i = f as usize;
    let t = f - i as f32;
    lut[i] * (1.0 - t) + lut[(i + 1).min(lut.len() - 1)] * t
}
pub fn map_tone(lut: &[f32], rgb: [f32; 3]) -> [f32; 3] {
    if lut.is_empty() {
        return rgb;
    }
    let rgb = rgb.map(|c| c.clamp(0.0, 1.0));
    let lo = rgb[0].min(rgb[1]).min(rgb[2]);
    let hi = rgb[0].max(rgb[1]).max(rgb[2]);
    let a = sample(lut, lo);
    let b = sample(lut, hi);
    if hi - lo < 1e-10 {
        return [a; 3];
    }
    rgb.map(|c| a + (c - lo) / (hi - lo) * (b - a))
}
pub fn apply_look(image: &mut LinearImage, look: &DcpLook, space: OutputProfile) {
    if look.table.is_none() && look.tone_curve.is_empty() {
        return;
    }
    let (to, from) = matrices(space);
    let lut = tone_lut(&look.tone_curve);
    image.pixels.par_iter_mut().for_each(|px| {
        let mut rgb = color::mat3_mul_vec3(&to, *px);
        if let Some(table) = &look.table {
            rgb = map_hsv_in_domain(table, rgb, false);
        }
        *px = color::mat3_mul_vec3(&from, map_tone(&lut, rgb));
    });
}

/// Standalone display seam, used when the surrounding CAM run cannot remain
/// resident. The ordinary preview/export path carries this op in its GPU run.
pub fn apply_render_look(image: &mut LinearImage, look: &DcpLook, space: OutputProfile) {
    if look.table.is_none() && look.tone_curve.is_empty() {
        return;
    }
    #[cfg(feature = "gpu")]
    if let Some(ctx) = crate::gpu::context::current() {
        let result = crate::gpu::spatial::GpuImage::upload(&ctx, image).and_then(|resident| {
            crate::gpu::spatial::ops::dcp::apply_resident(&ctx, &resident, look, space, 1.0)?;
            resident.download_into(&ctx, image)
        });
        match result {
            Ok(_) => return,
            Err(error) => tracing::warn!(%error, "DCP display GPU fallback"),
        }
    }
    apply_look(image, look, space);
}
