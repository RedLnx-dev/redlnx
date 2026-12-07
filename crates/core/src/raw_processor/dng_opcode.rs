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
// DNG opcode-list parser. Binary layouts follow the DNG Specification 1.7.1.0,
// chapter 7; opcode lists are always big-endian regardless of TIFF byte order.

use std::path::Path;

use rawler::decoders::{FormatHint, WellKnownIFD};
use rawler::formats::tiff::Value;
use rawler::tags::DngTag;

const SUPPORTED_DNG_VERSION: u32 = 0x0107_0100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DngOpcodeStage {
    List1,
    List2,
    List3,
}

impl DngOpcodeStage {
    fn label(self) -> &'static str {
        match self {
            Self::List1 => "OpcodeList1",
            Self::List2 => "OpcodeList2",
            Self::List3 => "OpcodeList3",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DngOpcodeLists {
    pub list1: Vec<DngOpcode>,
    pub list2: Vec<DngOpcode>,
    pub list3: Vec<DngOpcode>,
}

impl DngOpcodeLists {
    pub fn stage(&self, stage: DngOpcodeStage) -> &[DngOpcode] {
        match stage {
            DngOpcodeStage::List1 => &self.list1,
            DngOpcodeStage::List2 => &self.list2,
            DngOpcodeStage::List3 => &self.list3,
        }
    }

    pub fn has_supported(&self) -> bool {
        self.list1
            .iter()
            .chain(&self.list2)
            .chain(&self.list3)
            .any(DngOpcode::is_supported)
    }

    pub fn has_lens_correction(&self) -> bool {
        self.list1
            .iter()
            .chain(&self.list2)
            .chain(&self.list3)
            .any(|opcode| {
                matches!(
                    opcode.kind,
                    DngOpcodeKind::GainMap(_)
                        | DngOpcodeKind::WarpRectilinear(_)
                        | DngOpcodeKind::FixVignetteRadial(_)
                )
            })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DngOpcode {
    pub min_version: u32,
    pub flags: u32,
    pub kind: DngOpcodeKind,
}

impl DngOpcode {
    pub fn is_supported(&self) -> bool {
        !matches!(self.kind, DngOpcodeKind::Unsupported { .. })
    }

    pub fn optional(&self) -> bool {
        self.flags & 1 != 0
    }

    pub fn skip_if_preview(&self) -> bool {
        self.flags & 2 != 0
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum DngOpcodeKind {
    GainMap(DngGainMap),
    WarpRectilinear(DngWarpRectilinear),
    FixVignetteRadial(DngFixVignetteRadial),
    Unsupported { id: u32, parameter_bytes: u32 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct DngGainMap {
    pub top: u32,
    pub left: u32,
    pub bottom: u32,
    pub right: u32,
    pub plane: u32,
    pub planes: u32,
    pub row_pitch: u32,
    pub col_pitch: u32,
    pub map_points_v: u32,
    pub map_points_h: u32,
    pub map_spacing_v: f64,
    pub map_spacing_h: f64,
    pub map_origin_v: f64,
    pub map_origin_h: f64,
    pub map_planes: u32,
    pub gains: Vec<f32>,
}

impl DngGainMap {
    pub fn applies_to(&self, x: u32, y: u32, plane: u32) -> bool {
        x >= self.left
            && x < self.right
            && y >= self.top
            && y < self.bottom
            && plane >= self.plane
            && plane < self.plane.saturating_add(self.planes)
            && (x - self.left).is_multiple_of(self.col_pitch)
            && (y - self.top).is_multiple_of(self.row_pitch)
    }

    pub fn gain_at(&self, x: u32, y: u32, width: u32, height: u32, plane: u32) -> f32 {
        let map_plane = plane
            .saturating_sub(self.plane)
            .min(self.map_planes.saturating_sub(1)) as usize;
        let map_x = (((x as f64 + 0.5) / width.max(1) as f64 - self.map_origin_h)
            / self.map_spacing_h)
            .clamp(0.0, self.map_points_h.saturating_sub(1) as f64);
        let map_y = (((y as f64 + 0.5) / height.max(1) as f64 - self.map_origin_v)
            / self.map_spacing_v)
            .clamp(0.0, self.map_points_v.saturating_sub(1) as f64);
        let x0 = map_x.floor() as usize;
        let y0 = map_y.floor() as usize;
        let x1 = (x0 + 1).min(self.map_points_h as usize - 1);
        let y1 = (y0 + 1).min(self.map_points_v as usize - 1);
        let tx = (map_x - x0 as f64) as f32;
        let ty = (map_y - y0 as f64) as f32;
        let sample = |map_y: usize, map_x: usize| {
            let index =
                (map_y * self.map_points_h as usize + map_x) * self.map_planes as usize + map_plane;
            self.gains[index]
        };
        let top = sample(y0, x0) * (1.0 - tx) + sample(y0, x1) * tx;
        let bottom = sample(y1, x0) * (1.0 - tx) + sample(y1, x1) * tx;
        top * (1.0 - ty) + bottom * ty
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DngWarpRectilinear {
    pub coefficients: Vec<[f64; 6]>,
    pub center_x: f64,
    pub center_y: f64,
}

impl DngWarpRectilinear {
    pub fn source_position(
        &self,
        x: f64,
        y: f64,
        width: u32,
        height: u32,
        plane: u32,
    ) -> (f64, f64) {
        let center_x = width as f64 * self.center_x;
        let center_y = height as f64 * self.center_y;
        let radius_x = center_x.abs().max((width as f64 - center_x).abs());
        let radius_y = center_y.abs().max((height as f64 - center_y).abs());
        let max_radius = radius_x.hypot(radius_y).max(f64::EPSILON);
        let dx = (x - center_x) / max_radius;
        let dy = (y - center_y) / max_radius;
        let dx2 = dx * dx;
        let dy2 = dy * dy;
        let radius2 = (dx2 + dy2).min(1.0);
        let coefficient_index = if self.coefficients.len() == 1 {
            0
        } else {
            (plane as usize).min(self.coefficients.len() - 1)
        };
        let coefficients = self.coefficients[coefficient_index];
        let radius4 = radius2 * radius2;
        let radial = coefficients[0]
            + coefficients[1] * radius2
            + coefficients[2] * radius4
            + coefficients[3] * radius4 * radius2;
        let tangential_x =
            2.0 * coefficients[4] * dx * dy + coefficients[5] * (radius2 + 2.0 * dx2);
        let tangential_y =
            2.0 * coefficients[5] * dx * dy + coefficients[4] * (radius2 + 2.0 * dy2);
        (
            center_x + (dx * radial + tangential_x) * max_radius,
            center_y + (dy * radial + tangential_y) * max_radius,
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DngFixVignetteRadial {
    pub coefficients: [f64; 5],
    pub center_x: f64,
    pub center_y: f64,
}

impl DngFixVignetteRadial {
    pub fn gain_at(&self, x: u32, y: u32, width: u32, height: u32) -> f32 {
        let center_x = width as f64 * self.center_x;
        let center_y = height as f64 * self.center_y;
        let radius_x = center_x.abs().max((width as f64 - center_x).abs());
        let radius_y = center_y.abs().max((height as f64 - center_y).abs());
        let max_radius2 = (radius_x * radius_x + radius_y * radius_y).max(f64::EPSILON);
        let dx = x as f64 + 0.5 - center_x;
        let dy = y as f64 + 0.5 - center_y;
        let radius2 = ((dx * dx + dy * dy) / max_radius2).min(1.0);
        let mut power = radius2;
        let mut gain = 1.0;
        for coefficient in self.coefficients {
            gain += coefficient * power;
            power *= radius2;
        }
        gain as f32
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParseError(String);

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

struct BeReader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> BeReader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.offset)
    }

    fn take<const N: usize>(&mut self) -> Result<[u8; N], ParseError> {
        let end = self
            .offset
            .checked_add(N)
            .ok_or_else(|| ParseError("opcode offset overflow".into()))?;
        let slice = self
            .bytes
            .get(self.offset..end)
            .ok_or_else(|| ParseError("truncated opcode data".into()))?;
        self.offset = end;
        slice
            .try_into()
            .map_err(|_| ParseError("invalid opcode field width".into()))
    }

    fn u32(&mut self) -> Result<u32, ParseError> {
        Ok(u32::from_be_bytes(self.take()?))
    }

    fn f32(&mut self) -> Result<f32, ParseError> {
        Ok(f32::from_bits(self.u32()?))
    }

    fn f64(&mut self) -> Result<f64, ParseError> {
        Ok(f64::from_bits(u64::from_be_bytes(self.take()?)))
    }

    fn bytes(&mut self, len: usize) -> Result<&'a [u8], ParseError> {
        let end = self
            .offset
            .checked_add(len)
            .ok_or_else(|| ParseError("opcode parameter offset overflow".into()))?;
        let slice = self
            .bytes
            .get(self.offset..end)
            .ok_or_else(|| ParseError("truncated opcode parameters".into()))?;
        self.offset = end;
        Ok(slice)
    }
}

fn parse_opcode_list(bytes: &[u8]) -> Result<Vec<DngOpcode>, ParseError> {
    let mut reader = BeReader::new(bytes);
    let count = reader.u32()? as usize;
    if count > reader.remaining() / 16 {
        return Err(ParseError("opcode count exceeds list size".into()));
    }
    let mut opcodes = Vec::with_capacity(count);
    for _ in 0..count {
        let id = reader.u32()?;
        let min_version = reader.u32()?;
        let flags = reader.u32()?;
        let parameter_bytes = reader.u32()?;
        let params = reader.bytes(parameter_bytes as usize)?;
        let kind = if min_version > SUPPORTED_DNG_VERSION {
            DngOpcodeKind::Unsupported {
                id,
                parameter_bytes,
            }
        } else {
            match id {
                1 => DngOpcodeKind::WarpRectilinear(parse_warp_rectilinear(params)?),
                3 => DngOpcodeKind::FixVignetteRadial(parse_fix_vignette_radial(params)?),
                9 => DngOpcodeKind::GainMap(parse_gain_map(params)?),
                _ => DngOpcodeKind::Unsupported {
                    id,
                    parameter_bytes,
                },
            }
        };
        opcodes.push(DngOpcode {
            min_version,
            flags,
            kind,
        });
    }
    if reader.remaining() != 0 {
        return Err(ParseError("trailing bytes after opcode list".into()));
    }
    Ok(opcodes)
}

fn parse_gain_map(bytes: &[u8]) -> Result<DngGainMap, ParseError> {
    if bytes.len() < 76 {
        return Err(ParseError(
            "GainMap parameters are shorter than 76 bytes".into(),
        ));
    }
    let mut reader = BeReader::new(bytes);
    let top = reader.u32()?;
    let left = reader.u32()?;
    let bottom = reader.u32()?;
    let right = reader.u32()?;
    let plane = reader.u32()?;
    let planes = reader.u32()?;
    let row_pitch = reader.u32()?;
    let col_pitch = reader.u32()?;
    let map_points_v = reader.u32()?;
    let map_points_h = reader.u32()?;
    let map_spacing_v = reader.f64()?;
    let map_spacing_h = reader.f64()?;
    let map_origin_v = reader.f64()?;
    let map_origin_h = reader.f64()?;
    let map_planes = reader.u32()?;
    if top >= bottom || left >= right {
        return Err(ParseError("GainMap area is empty".into()));
    }
    if planes == 0 || row_pitch == 0 || col_pitch == 0 {
        return Err(ParseError(
            "GainMap plane count and pitches must be non-zero".into(),
        ));
    }
    if map_points_v == 0 || map_points_h == 0 || map_planes == 0 {
        return Err(ParseError("GainMap dimensions must be non-zero".into()));
    }
    if !map_spacing_v.is_finite()
        || !map_spacing_h.is_finite()
        || map_spacing_v <= 0.0
        || map_spacing_h <= 0.0
        || !map_origin_v.is_finite()
        || !map_origin_h.is_finite()
    {
        return Err(ParseError("GainMap spacing or origin is invalid".into()));
    }
    let gain_count = (map_points_v as usize)
        .checked_mul(map_points_h as usize)
        .and_then(|count| count.checked_mul(map_planes as usize))
        .ok_or_else(|| ParseError("GainMap dimensions overflow".into()))?;
    let expected = 76usize
        .checked_add(
            gain_count
                .checked_mul(4)
                .ok_or_else(|| ParseError("GainMap byte size overflow".into()))?,
        )
        .ok_or_else(|| ParseError("GainMap byte size overflow".into()))?;
    if bytes.len() != expected {
        return Err(ParseError(format!(
            "GainMap size mismatch: expected {expected}, got {}",
            bytes.len()
        )));
    }
    let mut gains = Vec::with_capacity(gain_count);
    for _ in 0..gain_count {
        let gain = reader.f32()?;
        if !gain.is_finite() || gain < 0.0 {
            return Err(ParseError("GainMap contains an invalid gain".into()));
        }
        gains.push(gain);
    }
    Ok(DngGainMap {
        top,
        left,
        bottom,
        right,
        plane,
        planes,
        row_pitch,
        col_pitch,
        map_points_v,
        map_points_h,
        map_spacing_v,
        map_spacing_h,
        map_origin_v,
        map_origin_h,
        map_planes,
        gains,
    })
}

fn parse_warp_rectilinear(bytes: &[u8]) -> Result<DngWarpRectilinear, ParseError> {
    let mut reader = BeReader::new(bytes);
    let planes = reader.u32()? as usize;
    if planes != 1 && planes != 3 {
        return Err(ParseError(format!(
            "WarpRectilinear has unsupported plane count {planes}"
        )));
    }
    let expected = 4 + planes * 6 * 8 + 2 * 8;
    if bytes.len() != expected {
        return Err(ParseError(format!(
            "WarpRectilinear size mismatch: expected {expected}, got {}",
            bytes.len()
        )));
    }
    let mut coefficients = Vec::with_capacity(planes);
    for _ in 0..planes {
        let mut plane = [0.0; 6];
        for coefficient in &mut plane {
            *coefficient = reader.f64()?;
            if !coefficient.is_finite() {
                return Err(ParseError(
                    "WarpRectilinear contains a non-finite coefficient".into(),
                ));
            }
        }
        coefficients.push(plane);
    }
    let center_x = reader.f64()?;
    let center_y = reader.f64()?;
    if !center_x.is_finite() || !center_y.is_finite() {
        return Err(ParseError(
            "WarpRectilinear optical center is invalid".into(),
        ));
    }
    Ok(DngWarpRectilinear {
        coefficients,
        center_x,
        center_y,
    })
}

fn parse_fix_vignette_radial(bytes: &[u8]) -> Result<DngFixVignetteRadial, ParseError> {
    if bytes.len() != 56 {
        return Err(ParseError(format!(
            "FixVignetteRadial size mismatch: expected 56, got {}",
            bytes.len()
        )));
    }
    let mut reader = BeReader::new(bytes);
    let mut coefficients = [0.0; 5];
    for coefficient in &mut coefficients {
        *coefficient = reader.f64()?;
        if !coefficient.is_finite() {
            return Err(ParseError(
                "FixVignetteRadial contains a non-finite coefficient".into(),
            ));
        }
    }
    let center_x = reader.f64()?;
    let center_y = reader.f64()?;
    if !center_x.is_finite() || !center_y.is_finite() {
        return Err(ParseError(
            "FixVignetteRadial optical center is invalid".into(),
        ));
    }
    Ok(DngFixVignetteRadial {
        coefficients,
        center_x,
        center_y,
    })
}

pub(super) fn read_dng_opcode_lists(path: &Path) -> DngOpcodeLists {
    let source = match rawler::rawsource::RawSource::new(path) {
        Ok(source) => source,
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "unable to open DNG opcode metadata");
            return DngOpcodeLists::default();
        }
    };
    let decoder = match rawler::get_decoder(&source) {
        Ok(decoder) => decoder,
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "unable to resolve DNG opcode decoder");
            return DngOpcodeLists::default();
        }
    };
    if decoder.format_hint() != FormatHint::DNG {
        return DngOpcodeLists::default();
    }
    let ifd = match decoder.ifd(WellKnownIFD::Raw) {
        Ok(Some(ifd)) => ifd,
        Ok(None) => return DngOpcodeLists::default(),
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "unable to read DNG raw IFD for opcodes");
            return DngOpcodeLists::default();
        }
    };
    let read = |stage: DngOpcodeStage, tag: DngTag| -> Vec<DngOpcode> {
        let Some(entry) = ifd.get_entry(tag) else {
            return Vec::new();
        };
        let bytes = match &entry.value {
            Value::Byte(bytes) | Value::Undefined(bytes) | Value::Unknown(_, bytes) => bytes,
            other => {
                tracing::warn!(
                    path = %path.display(),
                    list = stage.label(),
                    value_type = other.value_type_name(),
                    "DNG opcode list has a non-byte TIFF type; ignoring it"
                );
                return Vec::new();
            }
        };
        match parse_opcode_list(bytes) {
            Ok(opcodes) => {
                for opcode in &opcodes {
                    if let DngOpcodeKind::Unsupported {
                        id,
                        parameter_bytes,
                    } = opcode.kind
                    {
                        tracing::warn!(
                            path = %path.display(),
                            list = stage.label(),
                            opcode_id = id,
                            min_version = format_args!("{:#010x}", opcode.min_version),
                            flags = opcode.flags,
                            optional = opcode.optional(),
                            parameter_bytes,
                            "unsupported DNG opcode skipped"
                        );
                    }
                }
                opcodes
            }
            Err(error) => {
                tracing::warn!(
                    path = %path.display(),
                    list = stage.label(),
                    %error,
                    "malformed DNG opcode list ignored"
                );
                Vec::new()
            }
        }
    };
    let lists = DngOpcodeLists {
        list1: read(DngOpcodeStage::List1, DngTag::OpcodeList1),
        list2: read(DngOpcodeStage::List2, DngTag::OpcodeList2),
        list3: read(DngOpcodeStage::List3, DngTag::OpcodeList3),
    };
    if lists.has_supported() {
        tracing::info!(
            path = %path.display(),
            list1 = lists.list1.len(),
            list2 = lists.list2.len(),
            list3 = lists.list3.len(),
            "DNG opcode lists parsed"
        );
        for (stage, opcodes) in [
            (DngOpcodeStage::List1, lists.list1.as_slice()),
            (DngOpcodeStage::List2, lists.list2.as_slice()),
            (DngOpcodeStage::List3, lists.list3.as_slice()),
        ] {
            for opcode in opcodes {
                match &opcode.kind {
                    DngOpcodeKind::GainMap(map) => tracing::debug!(
                        path = %path.display(),
                        list = stage.label(),
                        area = ?(map.top, map.left, map.bottom, map.right),
                        pitches = ?(map.row_pitch, map.col_pitch),
                        points = ?(map.map_points_v, map.map_points_h, map.map_planes),
                        spacing = ?(map.map_spacing_v, map.map_spacing_h),
                        origin = ?(map.map_origin_v, map.map_origin_h),
                        "DNG GainMap parsed"
                    ),
                    DngOpcodeKind::WarpRectilinear(warp) => tracing::debug!(
                        path = %path.display(),
                        list = stage.label(),
                        coefficients = ?warp.coefficients,
                        center = ?(warp.center_x, warp.center_y),
                        "DNG WarpRectilinear parsed"
                    ),
                    DngOpcodeKind::FixVignetteRadial(vignette) => tracing::debug!(
                        path = %path.display(),
                        list = stage.label(),
                        coefficients = ?vignette.coefficients,
                        center = ?(vignette.center_x, vignette.center_y),
                        "DNG FixVignetteRadial parsed"
                    ),
                    DngOpcodeKind::Unsupported { .. } => {}
                }
            }
        }
    }
    lists
}

#[cfg(test)]
#[path = "dng_opcode_tests.rs"]
mod tests;
