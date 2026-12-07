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

//! The XMP packet a DNG, TIFF or JPEG carries inside the file. Editors that
//! keep these formats' develop, grading and keywords there write them no
//! sidecar, so a photo without one is read from its packet. Read only:
//! nothing here writes into a photo.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use redlnx_core::files::resolve_sidecar_path;

/// TIFF tag 700 (`XMLPacket`), in IFD0 of a TIFF or DNG.
const TAG_XMP: u16 = 700;
/// The header of the JPEG APP1 segment that holds the main packet.
const JPEG_XMP_HEADER: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
/// A tag claiming more is corrupt; the sidecar reader's own ceiling.
const MAX_PACKET: u32 = 32 * 1024 * 1024;
/// The extensions whose files carry a packet this module reads.
const PACKET_EXTENSIONS: [&str; 5] = ["dng", "tif", "tiff", "jpg", "jpeg"];

/// The packet embedded in `photo`, as its `x:xmpmeta` document: `None` for
/// another format, no packet, or one that cannot be read. Only the main JPEG
/// packet is read, not the extended one a writer splits a large packet into
/// (`xmpNote:HasExtendedXMP`).
pub fn embedded_packet(photo: &Path) -> Option<String> {
    let extension = photo.extension()?.to_str()?.to_ascii_lowercase();
    let bytes = match extension.as_str() {
        "dng" | "tif" | "tiff" => tiff_packet(photo)?,
        "jpg" | "jpeg" => jpeg_packet(photo)?,
        _ => return None,
    };
    packet_document(&bytes)
}

/// The photo the sidecar at `xmp_path` belongs to and the packet inside it:
/// the photo the sidecar names whole (`IMG.dng.xmp`), else the DNG, TIFF or
/// JPEG whose plain sidecar it is.
pub(crate) fn packet_for_sidecar(xmp_path: &Path) -> Option<(PathBuf, String)> {
    let photo = packet_photo(xmp_path)?;
    let packet = embedded_packet(&photo)?;
    Some((photo, packet))
}

fn packet_photo(xmp_path: &Path) -> Option<PathBuf> {
    let named = xmp_path.with_extension("");
    let names_photo = named
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            PACKET_EXTENSIONS
                .iter()
                .any(|known| known.eq_ignore_ascii_case(extension))
        });
    if names_photo && named.is_file() {
        return Some(named);
    }
    let sidecar_name = xmp_path.file_name()?;
    PACKET_EXTENSIONS
        .iter()
        .flat_map(|extension| {
            // Windows and macOS match any case on the lowercase probe.
            let uppercase = cfg!(target_os = "linux").then(|| extension.to_ascii_uppercase());
            std::iter::once(extension.to_string()).chain(uppercase)
        })
        .map(|extension| xmp_path.with_extension(extension))
        .find(|photo| {
            photo.is_file()
                && resolve_sidecar_path(photo)
                    .file_name()
                    .is_some_and(|name| name.eq_ignore_ascii_case(sidecar_name))
        })
}

/// The bytes of tag 700 in IFD0.
fn tiff_packet(photo: &Path) -> Option<Vec<u8>> {
    let mut file = File::open(photo).ok()?;
    let mut header = [0u8; 8];
    file.read_exact(&mut header).ok()?;
    let little_endian = match header[..4] {
        [0x49, 0x49, 0x2A, 0x00] => true,
        [0x4D, 0x4D, 0x00, 0x2A] => false,
        _ => return None,
    };
    let read_u16 = |bytes: &[u8]| {
        let bytes = [bytes[0], bytes[1]];
        if little_endian {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        }
    };
    let read_u32 = |bytes: &[u8]| {
        let bytes = [bytes[0], bytes[1], bytes[2], bytes[3]];
        if little_endian {
            u32::from_le_bytes(bytes)
        } else {
            u32::from_be_bytes(bytes)
        }
    };
    file.seek(SeekFrom::Start(u64::from(read_u32(&header[4..8]))))
        .ok()?;
    let mut count = [0u8; 2];
    file.read_exact(&mut count).ok()?;
    let mut table = vec![0u8; usize::from(read_u16(&count)) * 12];
    file.read_exact(&mut table).ok()?;
    let entry = table
        .as_chunks::<12>()
        .0
        .iter()
        .find(|entry| read_u16(&entry[0..2]) == TAG_XMP)?;
    // BYTE or UNDEFINED: one byte per count.
    if !matches!(read_u16(&entry[2..4]), 1 | 7) {
        return None;
    }
    let length = read_u32(&entry[4..8]);
    if length <= 4 || length > MAX_PACKET {
        return None;
    }
    file.seek(SeekFrom::Start(u64::from(read_u32(&entry[8..12]))))
        .ok()?;
    let mut packet = vec![0u8; length as usize];
    file.read_exact(&mut packet).ok()?;
    Some(packet)
}

/// The payload of the APP1 segment that holds the main packet. Segments end
/// at the start of the image data, so the scan never reads the pixels.
fn jpeg_packet(photo: &Path) -> Option<Vec<u8>> {
    let mut reader = BufReader::new(File::open(photo).ok()?);
    let mut marker = [0u8; 2];
    reader.read_exact(&mut marker).ok()?;
    if marker != [0xFF, 0xD8] {
        return None;
    }
    loop {
        reader.read_exact(&mut marker).ok()?;
        // Fill bytes may precede a marker code.
        while marker[0] == 0xFF && marker[1] == 0xFF {
            reader.read_exact(&mut marker[1..]).ok()?;
        }
        match marker {
            [0xFF, 0x01 | 0xD0..=0xD7] => continue,
            [0xFF, 0xD8..=0xDA] => return None,
            [0xFF, _] => {}
            _ => return None,
        }
        let mut length = [0u8; 2];
        reader.read_exact(&mut length).ok()?;
        let length = usize::from(u16::from_be_bytes(length)).checked_sub(2)?;
        if marker[1] == 0xE1 && length > JPEG_XMP_HEADER.len() {
            let mut segment = vec![0u8; length];
            reader.read_exact(&mut segment).ok()?;
            if let Some(packet) = segment.strip_prefix(JPEG_XMP_HEADER) {
                return Some(packet.to_vec());
            }
        } else {
            reader.seek_relative(i64::try_from(length).ok()?).ok()?;
        }
    }
}

/// The `x:xmpmeta` element of a packet (else its `rdf:RDF`), without the
/// `<?xpacket?>` wrapper and the padding an embedded packet carries.
fn packet_document(bytes: &[u8]) -> Option<String> {
    let find = |needle: &[u8]| {
        bytes
            .windows(needle.len())
            .position(|window| window == needle)
    };
    let rfind = |needle: &[u8]| {
        bytes
            .windows(needle.len())
            .rposition(|window| window == needle)
    };
    let (start, end) = [
        (b"<x:xmpmeta".as_slice(), b"</x:xmpmeta>".as_slice()),
        (b"<rdf:RDF".as_slice(), b"</rdf:RDF>".as_slice()),
    ]
    .into_iter()
    .find_map(|(open, close)| {
        let start = find(open)?;
        let end = rfind(close)? + close.len();
        (start < end).then_some((start, end))
    })?;
    String::from_utf8(bytes[start..end].to_vec()).ok()
}
