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

//! JPEG/PNG/WebP metadata segment scans, adapted from kamadak-exif 0.6.1.
//! BSD-2-Clause, Copyright (c) 2016, 2020 KAMADA Ken'ichi; see NOTICE.

use super::Error;
use super::io::{BufReadExt as _, ReadExt as _};
use super::value::load_u32;
#[cfg(test)]
use std::io::Cursor;
use std::io::{BufRead, ErrorKind};

pub fn is_jpeg(data: &[u8]) -> bool {
    data.starts_with(b"\xff\xd8")
}
pub fn is_png(data: &[u8]) -> bool {
    data.starts_with(b"\x89PNG\x0d\x0a\x1a\x0a")
}
pub fn is_webp(data: &[u8]) -> bool {
    data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP"
}
#[cfg(test)]
pub fn exif_payload(data: &[u8]) -> Result<Vec<u8>, Error> {
    read_jpeg(&mut Cursor::new(data))
}

fn broken(error: Error, message: &'static str) -> Error {
    match error {
        Error::Io(ref io) if io.kind() == ErrorKind::UnexpectedEof => Error::InvalidFormat(message),
        other => other,
    }
}
pub fn read_jpeg(reader: &mut impl BufRead) -> Result<Vec<u8>, Error> {
    read_jpeg_inner(reader).map_err(|error| broken(error, "Broken JPEG file"))
}
fn read_jpeg_inner(reader: &mut impl BufRead) -> Result<Vec<u8>, Error> {
    let mut soi = [0; 2];
    reader.read_exact(&mut soi)?;
    if soi != [0xff, 0xd8] {
        return Err(Error::InvalidFormat("Not a JPEG file"));
    }
    loop {
        // skip_until scans SOS data without allocating a copy of the pixel stream.
        reader.skip_until(0xff)?;
        let mut code = [0xff];
        while code[0] == 0xff {
            reader.read_exact(&mut code)?;
        }
        match code[0] {
            0x00 | 0x01 | 0xd0..=0xd7 => continue,
            0xd8 => return Err(Error::InvalidFormat("Unexpected SOI")),
            0xd9 => return Err(Error::NotFound("JPEG")),
            _ => {}
        }
        let mut length = [0; 2];
        reader.read_exact(&mut length)?;
        let length = u16::from_be_bytes(length)
            .checked_sub(2)
            .ok_or(Error::InvalidFormat("Invalid segment length"))?;
        let mut segment = Vec::new();
        reader.read_exact_len(&mut segment, usize::from(length))?;
        if code[0] == 0xe1 && segment.starts_with(b"Exif\0\0") {
            segment.drain(..6);
            return Ok(segment);
        }
    }
}
pub fn read_png(reader: &mut impl BufRead) -> Result<Vec<u8>, Error> {
    read_png_inner(reader).map_err(|error| broken(error, "Broken PNG file"))
}
fn read_png_inner(reader: &mut impl BufRead) -> Result<Vec<u8>, Error> {
    let mut signature = [0; 8];
    reader.read_exact(&mut signature)?;
    if !is_png(&signature) {
        return Err(Error::InvalidFormat("Not a PNG file"));
    }
    loop {
        if reader.is_eof()? {
            return Err(Error::NotFound("PNG"));
        }
        let mut header = [0; 8];
        reader.read_exact(&mut header)?;
        let length = load_u32(&header, 0, false) as usize;
        if &header[4..] == b"eXIf" {
            let mut payload = Vec::new();
            reader.read_exact_len(&mut payload, length)?;
            return Ok(payload);
        }
        reader.discard_exact(
            length
                .checked_add(4)
                .ok_or(Error::InvalidFormat("Invalid chunk length"))?,
        )?;
    }
}
pub fn read_webp(reader: &mut impl BufRead) -> Result<Vec<u8>, Error> {
    read_webp_inner(reader).map_err(|error| broken(error, "Broken WebP file"))
}
fn read_webp_inner(reader: &mut impl BufRead) -> Result<Vec<u8>, Error> {
    let mut signature = [0; 12];
    reader.read_exact(&mut signature)?;
    if !is_webp(&signature) {
        return Err(Error::InvalidFormat("Not a WebP file"));
    }
    let mut remaining = (load_u32(&signature, 4, true) as usize)
        .checked_sub(4)
        .ok_or(Error::InvalidFormat("Invalid header file size"))?;
    while remaining > 0 {
        remaining = remaining
            .checked_sub(8)
            .ok_or(Error::InvalidFormat("Chunk overflowing parent"))?;
        let mut header = [0; 8];
        reader.read_exact(&mut header)?;
        let mut size = load_u32(&header, 4, true) as usize;
        remaining = remaining
            .checked_sub(size)
            .ok_or(Error::InvalidFormat("Chunk overflowing parent"))?;
        if &header[..4] == b"EXIF" {
            let mut payload = Vec::new();
            reader.read_exact_len(&mut payload, size)?;
            return Ok(payload);
        }
        if !size.is_multiple_of(2) && remaining > 0 {
            remaining -= 1;
            size += 1;
        }
        reader.discard_exact(size)?;
    }
    Err(Error::NotFound("WebP"))
}
