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

//! The twelve TIFF value types, their byte parsers and their typed accessors.
//!
//! Ported from kamadak-exif 0.5.5 `value.rs` (BSD-2-Clause, © 2016-2017 KAMADA
//! Ken'ichi). The details that must not drift: an ASCII field splits on NUL and
//! drops a trailing empty run, a rational prints as `num/denom` with the sign
//! carried by the numerator, and an unrecognised type code yields `Unknown`
//! rather than an error.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rational {
    pub num: u32,
    pub denom: u32,
}

impl Rational {
    pub fn to_f64(self) -> f64 {
        self.num as f64 / self.denom as f64
    }
}

impl fmt::Display for Rational {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.num, self.denom)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SRational {
    pub num: i32,
    pub denom: i32,
}

impl SRational {
    pub fn to_f64(self) -> f64 {
        self.num as f64 / self.denom as f64
    }
}

impl fmt::Display for SRational {
    /// The sign is written once, ahead of the magnitude: `-1/3`, never `-1/-3`
    /// for a negative denominator.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let magnitude = self.num.wrapping_abs() as u32;
        match self.num < 0 {
            true => write!(f, "-{}/{}", magnitude, self.denom),
            false => write!(f, "{}/{}", magnitude, self.denom),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Byte(Vec<u8>),
    Ascii(Vec<Vec<u8>>),
    Short(Vec<u16>),
    Long(Vec<u32>),
    Rational(Vec<Rational>),
    SByte(Vec<i8>),
    Undefined(Vec<u8>, u32),
    SShort(Vec<i16>),
    SLong(Vec<i32>),
    SRational(Vec<SRational>),
    Float(Vec<f32>),
    Double(Vec<f64>),
    /// A type code outside 1..=12: nothing can be read, but the entry still
    /// exists and prints its raw descriptor.
    Unknown(u16, u32, u32),
}

impl Value {
    /// The unsigned integer at `index`, whatever its storage width. `None` for
    /// every signed or fractional type — the callers treat that as "absent".
    pub fn get_uint(&self, index: usize) -> Option<u32> {
        match self {
            Value::Byte(v) => v.get(index).map(|&x| u32::from(x)),
            Value::Short(v) => v.get(index).map(|&x| u32::from(x)),
            Value::Long(v) => v.get(index).copied(),
            _ => None,
        }
    }

    pub fn ascii_first(&self) -> Option<&[u8]> {
        match self {
            Value::Ascii(v) => v.first().map(|x| &x[..]),
            _ => None,
        }
    }

    pub fn rational(&self) -> Option<&[Rational]> {
        match self {
            Value::Rational(v) => Some(v),
            _ => None,
        }
    }

    pub fn undefined(&self) -> Option<&[u8]> {
        match self {
            Value::Undefined(v, _) => Some(v),
            _ => None,
        }
    }

    pub fn byte(&self) -> Option<&[u8]> {
        match self {
            Value::Byte(v) => Some(v),
            _ => None,
        }
    }
}

/// Bytes per unit for a type code, `0` for an unrecognised one.
pub fn unit_length(type_code: u16) -> usize {
    match type_code {
        1 | 2 | 6 | 7 => 1,
        3 | 8 => 2,
        4 | 9 | 11 => 4,
        5 | 10 | 12 => 8,
        _ => 0,
    }
}

pub fn parse(
    type_code: u16,
    data: &[u8],
    offset: usize,
    count: usize,
    little_endian: bool,
) -> Value {
    let u16_at = |i: usize| load_u16(data, i, little_endian);
    let u32_at = |i: usize| load_u32(data, i, little_endian);
    let slice = &data[offset..offset + unit_length(type_code) * count];
    match type_code {
        1 => Value::Byte(slice.to_vec()),
        2 => Value::Ascii(split_ascii(slice)),
        3 => Value::Short((0..count).map(|i| u16_at(offset + i * 2)).collect()),
        4 => Value::Long((0..count).map(|i| u32_at(offset + i * 4)).collect()),
        5 => Value::Rational(
            (0..count)
                .map(|i| Rational {
                    num: u32_at(offset + i * 8),
                    denom: u32_at(offset + i * 8 + 4),
                })
                .collect(),
        ),
        6 => Value::SByte(slice.iter().map(|&x| x as i8).collect()),
        7 => Value::Undefined(slice.to_vec(), offset as u32),
        8 => Value::SShort((0..count).map(|i| u16_at(offset + i * 2) as i16).collect()),
        9 => Value::SLong((0..count).map(|i| u32_at(offset + i * 4) as i32).collect()),
        10 => Value::SRational(
            (0..count)
                .map(|i| SRational {
                    num: u32_at(offset + i * 8) as i32,
                    denom: u32_at(offset + i * 8 + 4) as i32,
                })
                .collect(),
        ),
        11 => Value::Float(
            (0..count)
                .map(|i| f32::from_bits(u32_at(offset + i * 4)))
                .collect(),
        ),
        12 => Value::Double(
            (0..count)
                .map(|i| f64::from_bits(load_u64(data, offset + i * 8, little_endian)))
                .collect(),
        ),
        _ => Value::Unknown(type_code, count as u32, offset as u32),
    }
}

/// A TIFF ASCII field may hold several NUL-terminated strings; the terminator
/// of the last one is not a string of its own.
fn split_ascii(bytes: &[u8]) -> Vec<Vec<u8>> {
    let mut parts: Vec<Vec<u8>> = bytes.split(|&b| b == 0).map(<[u8]>::to_vec).collect();
    if parts.last().is_some_and(Vec::is_empty) {
        parts.pop();
    }
    parts
}

pub fn load_u16(data: &[u8], at: usize, little_endian: bool) -> u16 {
    let bytes = [data[at], data[at + 1]];
    match little_endian {
        true => u16::from_le_bytes(bytes),
        false => u16::from_be_bytes(bytes),
    }
}

pub fn load_u32(data: &[u8], at: usize, little_endian: bool) -> u32 {
    let bytes = [data[at], data[at + 1], data[at + 2], data[at + 3]];
    match little_endian {
        true => u32::from_le_bytes(bytes),
        false => u32::from_be_bytes(bytes),
    }
}

fn load_u64(data: &[u8], at: usize, little_endian: bool) -> u64 {
    let mut bytes = [0u8; 8];
    bytes.copy_from_slice(&data[at..at + 8]);
    match little_endian {
        true => u64::from_le_bytes(bytes),
        false => u64::from_be_bytes(bytes),
    }
}
