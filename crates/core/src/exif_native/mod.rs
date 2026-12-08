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

//! RedLnx's own EXIF reader: TIFF/Exif/GPS parse, tag naming and value
//! formatting, with no third-party parser underneath.
//!
//! Reimplemented from kamadak-exif 0.5.5 (BSD-2-Clause, © 2016-2017 KAMADA
//! Ken'ichi) rather than invented: the output feeds `ExifMetadata::raw_tags`,
//! whose string values the vendor fallbacks parse back into ISO, aperture and
//! white balance, so the strings are a contract and not a rendering choice.
//! Equivalence with that reader is proved field by field on real files by
//! `ab_tests`.
//!
//! Container reads scan metadata segments without decoding pixels; ISO-BMFF
//! item locations retain the reference reader's 65535-byte EXIF limit.

mod display;
mod io;
mod isobmff;
mod jpeg;
pub(crate) mod makernote;
mod tags;
mod tiff;
pub mod value;

use std::collections::HashMap;
use std::fmt;

pub use tags::{Context, Tag};
pub use value::Value;

pub const PRIMARY_IFD: u16 = 0;

pub mod tag {
    use super::{Context, Tag};

    pub const MAKE: Tag = Tag(Context::Tiff, 0x10f);
    pub const MODEL: Tag = Tag(Context::Tiff, 0x110);
    pub const ORIENTATION: Tag = Tag(Context::Tiff, 0x112);
    pub const ARTIST: Tag = Tag(Context::Tiff, 0x13b);
    pub const COPYRIGHT: Tag = Tag(Context::Tiff, 0x8298);
    pub const LENS_MAKE: Tag = Tag(Context::Exif, 0xa433);
    pub const SOFTWARE: Tag = Tag(Context::Tiff, 0x131);
    pub const EXPOSURE_TIME: Tag = Tag(Context::Exif, 0x829a);
    pub const F_NUMBER: Tag = Tag(Context::Exif, 0x829d);
    pub const PHOTOGRAPHIC_SENSITIVITY: Tag = Tag(Context::Exif, 0x8827);
    pub const ISO_SPEED: Tag = Tag(Context::Exif, 0x8833);
    pub const DATE_TIME_ORIGINAL: Tag = Tag(Context::Exif, 0x9003);
    pub const EXPOSURE_BIAS_VALUE: Tag = Tag(Context::Exif, 0x9204);
    pub const METERING_MODE: Tag = Tag(Context::Exif, 0x9207);
    pub const FLASH: Tag = Tag(Context::Exif, 0x9209);
    pub const FOCAL_LENGTH: Tag = Tag(Context::Exif, 0x920a);
    pub const MAKER_NOTE: Tag = Tag(Context::Exif, 0x927c);
    pub const WHITE_BALANCE: Tag = Tag(Context::Exif, 0xa403);
    pub const LENS_MODEL: Tag = Tag(Context::Exif, 0xa434);
    pub const GPS_LATITUDE_REF: Tag = Tag(Context::Gps, 0x1);
    pub const GPS_LATITUDE: Tag = Tag(Context::Gps, 0x2);
    pub const GPS_LONGITUDE_REF: Tag = Tag(Context::Gps, 0x3);
    pub const GPS_LONGITUDE: Tag = Tag(Context::Gps, 0x4);
    pub const GPS_ALTITUDE_REF: Tag = Tag(Context::Gps, 0x5);
    pub const GPS_ALTITUDE: Tag = Tag(Context::Gps, 0x6);
}

#[derive(Debug)]
pub enum Error {
    InvalidFormat(&'static str),
    Io(std::io::Error),
    NotSupported(&'static str),
    NotFound(&'static str),
    /// A container this reader does not demux. Distinct from `NotFound` so the
    /// chain's diagnostics say "unread" rather than "no EXIF here".
    UnsupportedContainer(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::InvalidFormat(message) | Error::NotSupported(message) => f.write_str(message),
            Error::Io(error) => write!(f, "{error}"),
            Error::NotFound(container) => write!(f, "No Exif data found in {container}"),
            Error::UnsupportedContainer(container) => {
                write!(
                    f,
                    "Container not demuxed by the native EXIF reader: {container}"
                )
            }
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

#[derive(Debug, Clone)]
pub struct Field {
    pub tag: Tag,
    pub ifd_num: u16,
    pub value: Value,
}

pub struct Exif {
    fields: Vec<Field>,
    /// Last writer wins for a duplicated (IFD, tag), matching the lookup a
    /// hash-map build gives: a later entry shadows an earlier one.
    index: HashMap<(u16, Tag), usize>,
    little_endian: bool,
}

impl Exif {
    pub fn get_field(&self, tag: Tag, ifd_num: u16) -> Option<&Field> {
        self.index.get(&(ifd_num, tag)).map(|&at| &self.fields[at])
    }

    pub fn get(&self, tag: Tag) -> Option<&Field> {
        self.get_field(tag, PRIMARY_IFD)
    }

    pub fn fields(&self) -> impl ExactSizeIterator<Item = &Field> {
        self.fields.iter()
    }

    pub fn little_endian(&self) -> bool {
        self.little_endian
    }

    /// The field's value as text, with its unit resolved against this container.
    pub fn display_with_unit(&self, field: &Field) -> String {
        let mut out = String::new();
        display::write_value_with_unit(
            &mut out,
            field.tag,
            &field.value,
            display::unit_fallback,
            |referenced| {
                self.get_field(referenced, field.ifd_num).map(|source| {
                    let mut rendered = String::new();
                    display::write_value(&mut rendered, referenced, &source.value);
                    rendered
                })
            },
        );
        out
    }
}

impl Field {
    /// The value as text, without the unit.
    pub fn display_value(&self) -> String {
        let mut out = String::new();
        display::write_value(&mut out, self.tag, &self.value);
        out
    }
}

/// Parse raw TIFF/Exif bytes.
///
/// Fail-fast: a buffer that does not hold everything the IFD chain references
/// errs rather than yielding a short field list. `exif_head` reads a bounded
/// file head on the strength of exactly this.
pub fn parse_tiff(data: &[u8]) -> Result<Exif, Error> {
    let parsed = tiff::parse(data)?;
    let index = parsed
        .fields
        .iter()
        .enumerate()
        .map(|(at, field)| ((field.ifd_num, field.tag), at))
        .collect();
    Ok(Exif {
        fields: parsed.fields,
        index,
        little_endian: parsed.little_endian,
    })
}

/// Parse TIFF, JPEG, PNG, WebP or HEIF bytes without decoding pixels.
pub fn parse_container(data: &[u8]) -> Result<Exif, Error> {
    read_container(&mut std::io::Cursor::new(data))
}

/// Read the EXIF payload of a seekable container. TIFF uses the complete buffer;
/// chunked containers stop at the first EXIF segment, matching the primary reader.
pub fn read_container<R: std::io::BufRead + std::io::Seek>(reader: &mut R) -> Result<Exif, Error> {
    use std::io::{Read, SeekFrom};
    let mut head = Vec::new();
    reader.by_ref().take(4096).read_to_end(&mut head)?;
    if is_tiff(&head) {
        reader.read_to_end(&mut head)?;
        return parse_tiff(&head);
    }
    let payload = if jpeg::is_jpeg(&head) {
        jpeg::read_jpeg(&mut head.as_slice().chain(reader))?
    } else if jpeg::is_png(&head) {
        jpeg::read_png(&mut head.as_slice().chain(reader))?
    } else if isobmff::is_heif(&head) {
        reader.seek(SeekFrom::Start(0))?;
        isobmff::get_exif_attr(reader)?
    } else if jpeg::is_webp(&head) {
        jpeg::read_webp(&mut head.as_slice().chain(reader))?
    } else if head.starts_with(JXL_CONTAINER) {
        reader.seek(SeekFrom::Start(0))?;
        read_jxl_exif(reader)?
    } else {
        return Err(Error::InvalidFormat("Unknown image format"));
    };
    parse_tiff(&payload)
}

/// The signature box that opens a JPEG XL container; a bare codestream has no
/// box to hold EXIF.
const JXL_CONTAINER: &[u8] = &[
    0, 0, 0, 0x0C, b'J', b'X', b'L', b' ', 0x0D, 0x0A, 0x87, 0x0A,
];

/// The payload of a JPEG XL container's `Exif` box: a 4-byte offset to the TIFF
/// header, then the TIFF data.
fn read_jxl_exif<R: std::io::Read + std::io::Seek>(reader: &mut R) -> Result<Vec<u8>, Error> {
    use std::io::SeekFrom;
    loop {
        let mut header = [0_u8; 8];
        reader.read_exact(&mut header)?;
        let (size, header_len) =
            match u32::from_be_bytes([header[0], header[1], header[2], header[3]]) {
                1 => {
                    let mut large = [0_u8; 8];
                    reader.read_exact(&mut large)?;
                    (u64::from_be_bytes(large), 16)
                }
                0 => return Err(Error::NotFound("Exif")),
                size => (u64::from(size), 8),
            };
        let body = size
            .checked_sub(header_len)
            .ok_or(Error::InvalidFormat("Truncated JPEG XL box"))?;
        if &header[4..] != b"Exif" {
            let skip =
                i64::try_from(body).map_err(|_| Error::InvalidFormat("Oversized JPEG XL box"))?;
            reader.seek(SeekFrom::Current(skip))?;
            continue;
        }
        let length = usize::try_from(body)
            .ok()
            .filter(|length| (4..=4 + isobmff::MAX_EXIF_SIZE).contains(length))
            .ok_or(Error::InvalidFormat("Invalid JPEG XL Exif box"))?;
        let mut payload = vec![0_u8; length];
        reader.read_exact(&mut payload)?;
        let offset =
            4 + u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]) as usize;
        if offset >= payload.len() {
            return Err(Error::InvalidFormat("Invalid JPEG XL Exif offset"));
        }
        return Ok(payload.split_off(offset));
    }
}

pub fn is_tiff(data: &[u8]) -> bool {
    data.starts_with(&[0x49, 0x49, 0x2A, 0x00]) || data.starts_with(&[0x4D, 0x4D, 0x00, 0x2A])
}

#[cfg(test)]
#[path = "hermetic_tests.rs"]
mod hermetic_tests;

#[cfg(test)]
#[path = "ab_tests.rs"]
mod ab_tests;
