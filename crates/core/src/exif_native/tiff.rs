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

//! The IFD walk: TIFF header, root IFD chain, and the Exif/GPS/Interop
//! sub-IFDs, with every offset bounds-checked against the buffer.
//!
//! Ported from kamadak-exif 0.5.5 `tiff.rs` (BSD-2-Clause, © 2016-2017 KAMADA
//! Ken'ichi). Two properties must not be relaxed.
//! **Fail-fast**: the first reference past the end of the buffer aborts the
//! whole parse, so a head-bounded read either errs or holds every field the
//! whole file holds — `exif_head` rests on exactly this. **Eight IFDs**: the
//! chain is capped to bound a malicious or corrupt file.

use super::tags::{Context, Tag};
use super::value;
use super::{Error, Field};

const TIFF_LITTLE_ENDIAN: [u8; 2] = [0x49, 0x49];
const TIFF_BIG_ENDIAN: [u8; 2] = [0x4D, 0x4D];
const TIFF_FORTY_TWO: u16 = 42;
const MAX_IFDS: u16 = 8;

pub struct Parsed {
    pub fields: Vec<Field>,
    pub little_endian: bool,
}

pub fn parse(data: &[u8]) -> Result<Parsed, Error> {
    if data.len() < 8 {
        return Err(Error::InvalidFormat("Truncated TIFF header"));
    }
    let little_endian = match [data[0], data[1]] {
        TIFF_LITTLE_ENDIAN => true,
        TIFF_BIG_ENDIAN => false,
        _ => return Err(Error::InvalidFormat("Invalid TIFF byte order")),
    };
    if value::load_u16(data, 2, little_endian) != TIFF_FORTY_TWO {
        return Err(Error::InvalidFormat("Invalid forty two"));
    }

    let mut walk = Walk {
        data,
        little_endian,
        fields: Vec::new(),
    };
    let mut offset = value::load_u32(data, 4, little_endian) as usize;
    let mut ifd_num: u16 = 0;
    while offset != 0 {
        if ifd_num >= MAX_IFDS {
            return Err(Error::InvalidFormat("Limit the IFD count to 8"));
        }
        offset = walk.ifd(offset, Context::Tiff, ifd_num)?;
        ifd_num = ifd_num
            .checked_add(1)
            .ok_or(Error::InvalidFormat("Too many IFDs"))?;
    }
    Ok(Parsed {
        fields: walk.fields,
        little_endian,
    })
}

struct Walk<'a> {
    data: &'a [u8],
    little_endian: bool,
    fields: Vec<Field>,
}

impl Walk<'_> {
    /// Reads one IFD and returns the offset of the next one in the chain, or 0.
    fn ifd(&mut self, offset: usize, context: Context, ifd_num: u16) -> Result<usize, Error> {
        let data = self.data;
        if data.len() < offset || data.len() - offset < 2 {
            return Err(Error::InvalidFormat("Truncated IFD count"));
        }
        let count = value::load_u16(data, offset, self.little_endian) as usize;
        if data.len() - offset - 2 < count * 12 {
            return Err(Error::InvalidFormat("Truncated IFD"));
        }

        for index in 0..count {
            let entry = offset + 2 + index * 12;
            let type_code = value::load_u16(data, entry + 2, self.little_endian);
            let value_count = value::load_u32(data, entry + 4, self.little_endian) as usize;
            let value_length = value::unit_length(type_code)
                .checked_mul(value_count)
                .ok_or(Error::InvalidFormat("Invalid entry count"))?;
            let value_at = match value_length <= 4 {
                true => entry + 8,
                false => {
                    let at = value::load_u32(data, entry + 8, self.little_endian) as usize;
                    if data.len() < at || data.len() - at < value_length {
                        return Err(Error::InvalidFormat("Truncated field value"));
                    }
                    at
                }
            };
            let parsed = value::parse(type_code, data, value_at, value_count, self.little_endian);

            let tag = Tag(context, value::load_u16(data, entry, self.little_endian));
            match sub_ifd_context(tag) {
                Some(child) => {
                    let at = parsed
                        .get_uint(0)
                        .ok_or(Error::InvalidFormat("Invalid pointer"))?
                        as usize;
                    match self.ifd(at, child, ifd_num)? {
                        0 => {}
                        _ => return Err(Error::InvalidFormat("Unexpected next IFD")),
                    }
                }
                None => self.fields.push(Field {
                    tag,
                    ifd_num,
                    value: parsed,
                }),
            }
        }

        if data.len() - offset - 2 - count * 12 < 4 {
            return Err(Error::InvalidFormat("Truncated next IFD offset"));
        }
        Ok(value::load_u32(data, offset + 2 + count * 12, self.little_endian) as usize)
    }
}

/// The three pointers that open a sub-IFD. They are consumed by the walk and
/// never surface as fields, which is why the tag table has no entry for them.
fn sub_ifd_context(tag: Tag) -> Option<Context> {
    match tag {
        Tag(Context::Tiff, 0x8769) => Some(Context::Exif),
        Tag(Context::Tiff, 0x8825) => Some(Context::Gps),
        Tag(Context::Exif, 0xa005) => Some(Context::Interop),
        _ => None,
    }
}
