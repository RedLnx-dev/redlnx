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

//! DCP camera profiles (DNG specification, chapters 4 and 6).
//! Both TIFF byte orders are supported. Present but malformed colour data fails
//! the import atomically; absent optional tables are identity operations. Every
//! tag is read from IFD0: a profile that chains a secondary IFD or hides a table
//! in a SubIFD is rejected rather than parsed partially.

use redlnx_common::{DcpHsvTable, DcpLook};
use std::{collections::BTreeMap, path::Path, sync::Arc};

#[derive(Clone, Debug)]
pub struct DcpProfile {
    pub forward: [Option<[[f32; 4]; 3]>; 2],
    pub color: [Option<[[f32; 4]; 3]>; 2],
    pub illuminants: [Option<f32>; 2],
    pub hue_sat: [Option<DcpHsvTable>; 2],
    pub look: Arc<DcpLook>,
    pub baseline_exposure_offset: f32,
    pub(crate) resolved_temperature: Option<u32>,
}

impl DcpProfile {
    /// Weight of calibration 1, linear in reciprocal colour temperature. Tag
    /// numbering need not follow temperature order; endpoints clamp naturally.
    pub fn weight(&self, temperature: f32) -> f32 {
        match self.illuminants {
            [Some(a), Some(b)] if a != b && temperature.is_finite() && temperature > 0.0 => {
                ((temperature.recip() - b.recip()) / (a.recip() - b.recip())).clamp(0.0, 1.0)
            }
            _ => 1.0,
        }
    }

    pub fn cam_to_xyz(&self, temperature: f32, wb: &[f32; 4]) -> Option<[[f32; 4]; 3]> {
        if wb[..3].iter().any(|v| !v.is_finite() || *v <= 0.0) {
            return None;
        }
        let weight = self.weight(temperature);
        let mut matrix = match self.forward {
            [Some(a), Some(b)] => std::array::from_fn(|r| {
                std::array::from_fn(|c| a[r][c] * weight + b[r][c] * (1.0 - weight))
            }),
            [Some(a), None] | [None, Some(a)] => a,
            [None, None] => {
                let color = match self.color {
                    [Some(a), Some(b)] => std::array::from_fn(|r| {
                        std::array::from_fn(|c| a[r][c] * weight + b[r][c] * (1.0 - weight))
                    }),
                    [Some(a), None] | [None, Some(a)] => a,
                    [None, None] => return None,
                };
                let xyz_to_cam = std::array::from_fn(|r| {
                    std::array::from_fn(|c| if r < 3 { color[r][c] } else { 0.0 })
                });
                let matrix = super::wb_color::invert_xyz_to_cam_3x3(&xyz_to_cam);
                return matrix
                    .iter()
                    .flatten()
                    .all(|v| v.is_finite())
                    .then(|| super::wb_color::adapt_cam_to_xyz_to_d50(matrix, wb));
            }
        };
        for row in &mut matrix {
            for c in 0..3 {
                row[c] *= wb[c];
            }
        }
        Some(matrix)
    }

    pub fn hue_sat_at(&self, temperature: f32) -> Option<DcpHsvTable> {
        match &self.hue_sat {
            [Some(a), Some(b)] => {
                let w = self.weight(temperature);
                Some(DcpHsvTable {
                    dims: a.dims,
                    srgb_encoding: a.srgb_encoding,
                    entries: a
                        .entries
                        .iter()
                        .zip(b.entries.iter())
                        .map(|(a, b)| std::array::from_fn(|i| a[i] * w + b[i] * (1.0 - w)))
                        .collect(),
                })
            }
            [Some(a), None] | [None, Some(a)] => Some(a.clone()),
            [None, None] => None,
        }
    }
}

struct Entry<'a> {
    kind: u16,
    count: usize,
    bytes: &'a [u8],
}
struct Ifd<'a> {
    big: bool,
    entries: BTreeMap<u16, Entry<'a>>,
}
impl Ifd<'_> {
    fn values(&self, tag: u16, kind: u16) -> Result<Option<Vec<f32>>, String> {
        let Some(e) = self.entries.get(&tag) else {
            return Ok(None);
        };
        if e.kind != kind {
            return Err(format!(
                "DCP tag {tag}: expected TIFF type {kind}, got {}",
                e.kind
            ));
        }
        let size = match kind {
            3 => 2,
            4 | 11 => 4,
            5 | 10 => 8,
            _ => return Err("unsupported numeric type".into()),
        };
        let mut values = Vec::with_capacity(e.count);
        for bytes in e.bytes.chunks_exact(size) {
            let value = match kind {
                3 => u16_at(bytes, 0, self.big)? as f32,
                4 => u32_at(bytes, 0, self.big)? as f32,
                11 => f32::from_bits(u32_at(bytes, 0, self.big)?),
                5 => {
                    let den = u32_at(bytes, 4, self.big)?;
                    if den == 0 {
                        return Err(format!("DCP tag {tag}: zero denominator"));
                    }
                    u32_at(bytes, 0, self.big)? as f32 / den as f32
                }
                10 => {
                    let den = u32_at(bytes, 4, self.big)? as i32;
                    if den == 0 {
                        return Err(format!("DCP tag {tag}: zero denominator"));
                    }
                    (u32_at(bytes, 0, self.big)? as i32) as f32 / den as f32
                }
                _ => unreachable!(),
            };
            if !value.is_finite() {
                return Err(format!("DCP tag {tag}: non-finite value"));
            }
            values.push(value);
        }
        Ok(Some(values))
    }
    fn scalar(&self, tag: u16, kind: u16) -> Result<Option<f32>, String> {
        self.values(tag, kind)?
            .map(|v| {
                if v.len() == 1 {
                    Ok(v[0])
                } else {
                    Err(format!("DCP tag {tag}: expected one value"))
                }
            })
            .transpose()
    }
    fn matrix(&self, tag: u16) -> Result<Option<[[f32; 4]; 3]>, String> {
        self.values(tag, 10)?
            .map(|v| {
                if v.len() != 9 {
                    return Err(format!("DCP tag {tag}: invalid RGB matrix"));
                }
                let det = v[0] * (v[4] * v[8] - v[5] * v[7]) - v[1] * (v[3] * v[8] - v[5] * v[6])
                    + v[2] * (v[3] * v[7] - v[4] * v[6]);
                if !det.is_finite() || det.abs() < 1e-9 {
                    return Err(format!("DCP tag {tag}: singular RGB matrix"));
                }
                Ok(std::array::from_fn(|r| {
                    std::array::from_fn(|c| if c < 3 { v[r * 3 + c] } else { 0.0 })
                }))
            })
            .transpose()
    }
    fn table(
        &self,
        dims_tag: u16,
        data_tag: u16,
        encoding_tag: u16,
    ) -> Result<Option<DcpHsvTable>, String> {
        let Some(data) = self.values(data_tag, 11)? else {
            return Ok(None);
        };
        let dims = self
            .values(dims_tag, 4)?
            .ok_or_else(|| format!("DCP tag {data_tag}: missing dimensions"))?;
        if dims.len() != 3 || dims[0] < 1.0 || dims[1] < 2.0 || dims[2] < 1.0 {
            return Err(format!("DCP tag {dims_tag}: invalid dimensions"));
        }
        let dims = [dims[0] as u32, dims[1] as u32, dims[2] as u32];
        let n = dims
            .iter()
            .try_fold(3usize, |n, d| n.checked_mul(*d as usize));
        if n != Some(data.len()) {
            return Err(format!("DCP tag {data_tag}: inconsistent table size"));
        }
        let encoding = self.scalar(encoding_tag, 4)?.unwrap_or(0.0);
        if encoding != 0.0 && encoding != 1.0 {
            return Err(format!("DCP tag {encoding_tag}: unsupported encoding"));
        }
        if data
            .as_chunks::<3>()
            .0
            .iter()
            .any(|v| v[1] < 0.0 || v[2] < 0.0)
        {
            return Err(format!("DCP tag {data_tag}: negative scale"));
        }
        Ok(Some(DcpHsvTable {
            dims,
            entries: data
                .as_chunks::<3>()
                .0
                .iter()
                .map(|v| [v[0], v[1], v[2]])
                .collect(),
            srgb_encoding: encoding == 1.0,
        }))
    }
}

fn u16_at(b: &[u8], o: usize, big: bool) -> Result<u16, String> {
    let a: [u8; 2] = b
        .get(o..o.checked_add(2).ok_or("DCP offset overflow")?)
        .ok_or("truncated DCP")?
        .try_into()
        .unwrap();
    Ok(if big {
        u16::from_be_bytes(a)
    } else {
        u16::from_le_bytes(a)
    })
}
fn u32_at(b: &[u8], o: usize, big: bool) -> Result<u32, String> {
    let a: [u8; 4] = b
        .get(o..o.checked_add(4).ok_or("DCP offset overflow")?)
        .ok_or("truncated DCP")?
        .try_into()
        .unwrap();
    Ok(if big {
        u32::from_be_bytes(a)
    } else {
        u32::from_le_bytes(a)
    })
}
fn read_ifd(buf: &[u8]) -> Result<Ifd<'_>, String> {
    let big = match buf.get(..2) {
        Some(b"II") => false,
        Some(b"MM") => true,
        _ => return Err("invalid DCP byte order".into()),
    };
    if !matches!(u16_at(buf, 2, big)?, 42 | 0x4352) {
        return Err("invalid DCP signature".into());
    }
    let start = u32_at(buf, 4, big)? as usize;
    let count = u16_at(buf, start, big)? as usize;
    let Some(entries_end) = start.checked_add(2 + count * 12) else {
        return Err("DCP IFD offset overflow".into());
    };
    if entries_end.checked_add(4).is_none_or(|end| end > buf.len()) {
        return Err("truncated DCP IFD".into());
    }
    // The 4 bytes after the entry table are the next-IFD offset. A DCP keeps
    // every tag in IFD0, so a nonzero link is a structure this reader does not
    // model: reject it rather than drop whatever lives in the chained IFD.
    let next_ifd = u32_at(buf, entries_end, big)?;
    if next_ifd != 0 {
        return Err(format!(
            "DCP chains a secondary IFD ({next_ifd}); only IFD0 is supported"
        ));
    }
    let mut entries = BTreeMap::new();
    for i in 0..count {
        let off = start + 2 + i * 12;
        let tag = u16_at(buf, off, big)?;
        let kind = u16_at(buf, off + 2, big)?;
        let count = u32_at(buf, off + 4, big)? as usize;
        let size = match kind {
            1 | 2 | 6 | 7 => 1,
            3 | 8 => 2,
            4 | 9 | 11 => 4,
            5 | 10 | 12 => 8,
            _ => return Err(format!("DCP tag {tag}: unsupported TIFF type {kind}")),
        };
        let len = count.checked_mul(size).ok_or("DCP size overflow")?;
        let data = if len <= 4 {
            off + 8
        } else {
            u32_at(buf, off + 8, big)? as usize
        };
        let bytes = buf
            .get(data..data.checked_add(len).ok_or("DCP offset overflow")?)
            .ok_or_else(|| format!("DCP tag {tag}: truncated data"))?;
        if entries.insert(tag, Entry { kind, count, bytes }).is_some() {
            return Err(format!("duplicate DCP tag {tag}"));
        }
    }
    // TIFF's SubIFDs (tag 330) is where a deeply nested table would hide. No DCP
    // in the corpus uses it and this reader does not descend into it, so reject
    // it explicitly rather than parse an IFD0 that is only part of the profile.
    if entries.contains_key(&330) {
        return Err("DCP nests data in a SubIFD; only IFD0 is supported".into());
    }
    Ok(Ifd { big, entries })
}

/// Read only a user-selected profile. A size cap rejects corrupt files before
/// allocation; ordinary DCP tables are orders of magnitude smaller.
pub fn load_dcp_profile(path: &Path) -> Result<DcpProfile, String> {
    if std::fs::metadata(path).map_err(|e| e.to_string())?.len() > 64 * 1024 * 1024 {
        return Err("DCP exceeds 64 MiB".into());
    }
    parse_dcp_profile(&std::fs::read(path).map_err(|e| e.to_string())?)
}

/// DNG BaselineExposure is capture metadata; BaselineExposureOffset belongs
/// to the selected profile. Keep the two values separate through decoding.
pub(crate) fn read_dng_baseline_exposure(path: &Path) -> Option<f32> {
    if !path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("dng"))
    {
        return None;
    }
    let source = rawler::rawsource::RawSource::new(path).ok()?;
    let decoder = rawler::get_decoder(&source).ok()?;
    let ifd = decoder.ifd(rawler::decoders::WellKnownIFD::Root).ok()??;
    let value = &ifd.get_entry(rawler::tags::DngTag::BaselineExposure)?.value;
    let rawler::formats::tiff::Value::SRational(values) = value else {
        return None;
    };
    let value = values.first()?;
    if values.len() != 1 || value.d == 0 {
        return None;
    }
    let ev = value.n as f32 / value.d as f32;
    ev.is_finite().then_some(ev)
}

pub fn parse_dcp_profile(bytes: &[u8]) -> Result<DcpProfile, String> {
    let ifd = read_ifd(bytes)?;
    // Extended HDR and triple-illuminant profiles need a different interpolation
    // model. Reject them explicitly rather than silently apply only one part.
    if ifd.entries.contains_key(&52529) {
        return Err("triple-illuminant DCP is not supported".into());
    }
    if let Some(e) = ifd.entries.get(&52551)
        && (e.kind != 7
            || e.count != 8
            || u16_at(e.bytes, 0, ifd.big)? != 1
            || u16_at(e.bytes, 2, ifd.big)? != 0)
    {
        return Err("unsupported DCP dynamic range".into());
    }
    let forward = [ifd.matrix(50964)?, ifd.matrix(50965)?];
    let color = [ifd.matrix(50721)?, ifd.matrix(50722)?];
    let illuminants = [ifd.scalar(50778, 3)?, ifd.scalar(50779, 3)?].map(|v| {
        v.and_then(|v| {
            rawler::imgop::xyz::Illuminant::try_from(v as u16)
                .ok()
                .and_then(super::dng_color::calibration_illuminant_cct)
        })
    });
    let hue_sat = [
        ifd.table(50937, 50938, 51107)?,
        ifd.table(50937, 50939, 51107)?,
    ];
    if (forward.iter().all(Option::is_some)
        || color.iter().all(Option::is_some)
        || hue_sat.iter().all(Option::is_some))
        && (illuminants.iter().any(Option::is_none) || illuminants[0] == illuminants[1])
    {
        return Err("dual-illuminant DCP requires two distinct known illuminants".into());
    }
    let tone_curve = ifd.values(50940, 11)?.unwrap_or_default();
    let tone_curve: Vec<[f32; 2]> = if tone_curve.is_empty() {
        Vec::new()
    } else {
        if tone_curve.len() < 4 || tone_curve.len() % 2 != 0 {
            return Err("invalid DCP tone curve size".into());
        }
        let points: Vec<[f32; 2]> = tone_curve
            .as_chunks::<2>()
            .0
            .iter()
            .map(|v| [v[0], v[1]])
            .collect();
        if points.first() != Some(&[0.0, 0.0])
            || points.last() != Some(&[1.0, 1.0])
            || points.iter().flatten().any(|v| !(0.0..=1.0).contains(v))
            || points.windows(2).any(|p| p[0][0] >= p[1][0])
        {
            return Err("invalid SDR DCP tone curve knots".into());
        }
        points
    };
    let look = Arc::new(DcpLook {
        table: ifd.table(50981, 50982, 51108)?,
        tone_curve: tone_curve.into(),
    });
    let offset_type = ifd.entries.get(&51109).map_or(5, |e| e.kind);
    if !matches!(offset_type, 5 | 10) {
        return Err("invalid DCP exposure offset type".into());
    }
    let baseline_exposure_offset = ifd.scalar(51109, offset_type)?.unwrap_or(0.0);
    if !(2.0f32.powf(baseline_exposure_offset)).is_finite() {
        return Err("DCP exposure offset overflow".into());
    }
    Ok(DcpProfile {
        forward,
        color,
        illuminants,
        hue_sat,
        look,
        baseline_exposure_offset,
        resolved_temperature: None,
    })
}
