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

//! RAW preview decoders shared by thumbnail generation and the ML image
//! loader; each returns a `DynamicImage`, so one fallback chain feeds both UI
//! previews and classifier inputs.
//!
//! Order of preference, when used as a chain:
//! 1. `decode_largest_embedded_jpeg` — rawler format-aware preview, then an
//!    in-file FFD8/FFD9 marker scan as fallback
//! 2. `decode_via_rawloader_luma`    — last-resort luma decode of the Bayer
//! 3. `decode_sibling_image`         — sibling .jpg/.png/.webp next to the RAW

use image::DynamicImage;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const MIN_FILE_BYTES: usize = 32 * 1024;
const MAX_FILE_BYTES: u64 = 250 * 1024 * 1024;
const MIN_EMBEDDED_JPEG_BYTES: usize = 48 * 1024;
const MAX_SIBLING_BYTES: u64 = 24 * 1024 * 1024;

/// Extract the embedded preview of a RAW file, returning the largest usable one.
///
/// rawler first (reads the JPEG offset/length from the container: RAF header
/// bytes 84/88, TIFF `JPEGInterchangeFormat`), then an FFD8/FFD9 marker scan.
/// The scan fails on Fuji RAF: X-Trans data holds hundreds of spurious marker
/// pairs (202 spans in one file, the largest a 495 KB non-JPEG). The scan tries
/// candidates largest-first and skips spans that do not decode.
pub fn decode_largest_embedded_jpeg(raw_path: &Path) -> Option<DynamicImage> {
    if let Some(image) = rawler_embedded_preview(raw_path) {
        return Some(image);
    }
    if let Some(bytes) = tiff_sub_ifd_preview_bytes(raw_path)
        .or_else(|| tiff_root_preview_bytes(raw_path))
        .or_else(|| cr3_preview_bytes(raw_path))
        && let Ok(image) = image::load_from_memory(&bytes)
    {
        return Some(image);
    }
    if is_dng(raw_path) {
        return None;
    }
    let bytes = read_capped_file(raw_path, MIN_FILE_BYTES, MAX_FILE_BYTES)?;
    for jpeg in embedded_jpeg_candidates(&bytes, MIN_EMBEDDED_JPEG_BYTES) {
        if let Ok(image) = image::load_from_memory(jpeg) {
            return Some(image);
        }
    }
    None
}

/// Like [`decode_largest_embedded_jpeg`] but decodes the embedded JPEG already
/// scaled near `target` via jpeg-decoder's DCT scaling (idct_size 1/8..8/8),
/// instead of a full ~6000px decode followed by a resize. Needs the raw JPEG
/// bytes, which rawler does not expose: RAF reads the offset/length pair at
/// header bytes 84/88; other containers go through the FFD8/FFD9 byte-scan.
/// Falls back to the full-decode path when neither yields a decodable JPEG.
///
/// Also returns the EXIF orientation read from the same JPEG bytes, sparing a
/// second APP1 scan (`embedded_jpeg_exif`) that costs as much as the decode.
/// `None` orientation: the caller resolves it separately.
pub fn decode_largest_embedded_jpeg_scaled(
    raw_path: &Path,
    target: u32,
) -> Option<(DynamicImage, Option<u16>)> {
    decode_largest_embedded_jpeg_scaled_diagnostics(raw_path, target)
        .map(|decoded| (decoded.image, decoded.orientation))
}

pub struct ScaledEmbeddedJpeg {
    pub image: DynamicImage,
    pub orientation: Option<u16>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbeddedPreviewFormat {
    Raf,
    Tiff,
    Cr3,
}

pub struct EmbeddedPreviewBundle {
    pub jpeg_bytes: Arc<[u8]>,
    pub image: DynamicImage,
    pub metadata: redlnx_common::ExifMetadata,
    pub format: EmbeddedPreviewFormat,
}

pub struct EmbeddedPreviewPacket {
    pub jpeg_bytes: Arc<[u8]>,
    pub format: EmbeddedPreviewFormat,
    pub(crate) raf_wb: Option<[f32; 4]>,
}

pub struct EmbeddedPreviewDecode {
    pub bundle: Option<EmbeddedPreviewBundle>,
    pub jpeg_decode_ms: u128,
    pub embedded_exif_ms: u128,
}

/// The EXIF orientation carried in the embedded preview's own bytes, read
/// without decoding pixels: whether the bytes can be passed through as-is. A
/// RAF's embedded JPEG carries the tag, an ARW's does not; `None` means the
/// caller must rotate the pixels itself.
pub fn embedded_preview_orientation(packet: &EmbeddedPreviewPacket) -> Option<u16> {
    crate::exif_normalizer::extract_normalized_from_jpeg_bytes(&packet.jpeg_bytes)
        .ok()
        .and_then(|metadata| metadata.orientation)
}

pub fn read_embedded_preview_packet(raw_path: &Path) -> Option<EmbeddedPreviewPacket> {
    if let Some(packet) = raf_embedded_preview_packet(raw_path) {
        return Some(packet);
    }
    let (bytes, format) = if let Some(bytes) =
        tiff_sub_ifd_preview_bytes(raw_path).or_else(|| tiff_root_preview_bytes(raw_path))
    {
        (bytes, EmbeddedPreviewFormat::Tiff)
    } else {
        (cr3_preview_bytes(raw_path)?, EmbeddedPreviewFormat::Cr3)
    };
    Some(EmbeddedPreviewPacket {
        jpeg_bytes: Arc::from(bytes),
        format,
        raf_wb: None,
    })
}

pub fn decode_embedded_preview_packet(
    packet: EmbeddedPreviewPacket,
    decode_target: u32,
) -> EmbeddedPreviewDecode {
    let exif_started = std::time::Instant::now();
    let metadata = crate::exif_normalizer::extract_normalized_from_jpeg_bytes(&packet.jpeg_bytes);
    let mut metadata = metadata.unwrap_or_default();
    if metadata.make.as_deref() == Some("FUJIFILM") {
        metadata.make = Some("Fujifilm".to_string());
    }
    if metadata.metering_mode.as_deref() == Some("Pattern") {
        metadata.metering_mode = Some("5".to_string());
    }
    metadata.gps = None;
    metadata.gps_altitude_meters = None;
    metadata.raw_tags.clear();
    let embedded_exif_ms = exif_started.elapsed().as_millis();
    let jpeg_started = std::time::Instant::now();
    let decoded = decode_jpeg_scaled_diagnostics(&packet.jpeg_bytes, decode_target);
    let jpeg_decode_ms = jpeg_started.elapsed().as_millis();
    EmbeddedPreviewDecode {
        bundle: decoded.map(|decoded| EmbeddedPreviewBundle {
            jpeg_bytes: packet.jpeg_bytes,
            image: decoded.image,
            metadata,
            format: packet.format,
        }),
        jpeg_decode_ms,
        embedded_exif_ms,
    }
}

pub fn decode_largest_embedded_jpeg_scaled_diagnostics(
    raw_path: &Path,
    target: u32,
) -> Option<ScaledEmbeddedJpeg> {
    if let Some(bytes) = raf_embedded_jpeg_bytes(raw_path)
        .or_else(|| tiff_sub_ifd_preview_bytes(raw_path))
        .or_else(|| tiff_root_preview_bytes(raw_path))
        .or_else(|| cr3_preview_bytes(raw_path))
        && let Some(decoded) = decode_jpeg_scaled_diagnostics(&bytes, target)
    {
        return Some(ScaledEmbeddedJpeg {
            image: decoded.image,
            orientation: jpeg_bytes_orientation(&bytes),
        });
    }
    if is_dng(raw_path) {
        return None;
    }
    // TIFF-based containers keep the big preview near the head: scan a bounded
    // window first so a 120 MB file doesn't get fully read for a 360px thumb.
    // A span truncated by the window has no FFD9 and never becomes a candidate,
    // so the full-file pass below stays a correct fallback.
    for window in [SCAN_HEAD_BYTES, MAX_FILE_BYTES] {
        let Some(bytes) = read_file_head(raw_path, MIN_FILE_BYTES, window) else {
            break;
        };
        let full_read = (bytes.len() as u64) < window;
        for jpeg in embedded_jpeg_candidates(&bytes, MIN_EMBEDDED_JPEG_BYTES) {
            if let Some(decoded) = decode_jpeg_scaled_diagnostics(jpeg, target) {
                return Some(ScaledEmbeddedJpeg {
                    image: decoded.image,
                    orientation: jpeg_bytes_orientation(jpeg),
                });
            }
        }
        if full_read {
            break;
        }
    }
    decode_largest_embedded_jpeg(raw_path).map(|image| ScaledEmbeddedJpeg {
        image,
        orientation: None,
    })
}

const SCAN_HEAD_BYTES: u64 = 12 * 1024 * 1024;

fn is_dng(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("dng"))
}

fn read_file_head(path: &Path, min_bytes: usize, max_bytes: u64) -> Option<Vec<u8>> {
    let metadata = std::fs::metadata(path).ok()?;
    if metadata.len() == 0 || metadata.len() > MAX_FILE_BYTES {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(max_bytes).read_to_end(&mut bytes).ok()?;
    if bytes.len() < min_bytes {
        return None;
    }
    Some(bytes)
}

fn jpeg_bytes_orientation(jpeg: &[u8]) -> Option<u16> {
    crate::exif_normalizer::extract_normalized_from_jpeg_bytes(jpeg)
        .ok()
        .and_then(|meta| meta.orientation)
}

/// RAF fixed header: magic "FUJIFILMCCD-RAW", BE u32 JPEG offset at 84 and
/// length at 88 (same fields rawler's private `read_embedded_jpeg` reads).
fn raf_embedded_jpeg_bytes(raw_path: &Path) -> Option<Vec<u8>> {
    let mut file = std::fs::File::open(raw_path).ok()?;
    let mut header = [0u8; 92];
    file.read_exact(&mut header).ok()?;
    if &header[..15] != b"FUJIFILMCCD-RAW" {
        return None;
    }
    let offset = u32::from_be_bytes(header[84..88].try_into().ok()?) as u64;
    let len = u32::from_be_bytes(header[88..92].try_into().ok()?) as usize;
    if len < MIN_EMBEDDED_JPEG_BYTES || len as u64 > MAX_FILE_BYTES {
        return None;
    }
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut bytes = vec![0u8; len];
    file.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

fn raf_embedded_preview_packet(raw_path: &Path) -> Option<EmbeddedPreviewPacket> {
    let mut file = std::fs::File::open(raw_path).ok()?;
    let mut header = [0u8; 92];
    file.read_exact(&mut header).ok()?;
    if &header[..15] != b"FUJIFILMCCD-RAW" {
        return None;
    }
    let offset = u32::from_be_bytes(header[84..88].try_into().ok()?) as u64;
    let len = u32::from_be_bytes(header[88..92].try_into().ok()?) as usize;
    if len < MIN_EMBEDDED_JPEG_BYTES || len as u64 > MAX_FILE_BYTES {
        return None;
    }
    let raf_wb = read_raf_wb_from_session(&mut file).ok();
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut bytes = vec![0u8; len];
    file.read_exact(&mut bytes).ok()?;
    Some(EmbeddedPreviewPacket {
        jpeg_bytes: Arc::from(bytes),
        format: EmbeddedPreviewFormat::Raf,
        raf_wb,
    })
}

pub(crate) fn read_raf_wb(raw_path: &Path) -> Result<[f32; 4], String> {
    let mut file = std::fs::File::open(raw_path).map_err(|error| error.to_string())?;
    read_raf_wb_from_session(&mut file)
}

fn read_raf_wb_from_session(file: &mut std::fs::File) -> Result<[f32; 4], String> {
    let raw = read_raf_fuji_ifd_wb_from_session(file).or_else(|_| {
        read_raf_tag_block_wb_from_session(file, 0x5c)
            .or_else(|_| read_raf_tag_block_wb_from_session(file, 0x78))
    })?;
    let divisor = raw[1];
    let mut normalized = raw;
    normalized.iter_mut().for_each(|value| {
        if value.is_normal() {
            *value /= divisor;
        }
    });
    Ok([
        normalized[0],
        (normalized[1] + normalized[2]) / 2.0,
        normalized[3],
        f32::NAN,
    ])
}

fn read_raf_fuji_ifd_wb_from_session(file: &mut std::fs::File) -> Result<[f32; 4], String> {
    for header_offset in [0x64, 0x80] {
        if let Ok(raw) = read_raf_fuji_ifd_at(file, header_offset) {
            return Ok(raw);
        }
    }
    Err("RAF FujiIFD as-shot WB_GRBLevels missing".to_string())
}

#[derive(Clone, Copy)]
enum RafEndian {
    Little,
    Big,
}

impl RafEndian {
    fn u16(self, bytes: [u8; 2]) -> u16 {
        match self {
            Self::Little => u16::from_le_bytes(bytes),
            Self::Big => u16::from_be_bytes(bytes),
        }
    }
    fn u32(self, bytes: [u8; 4]) -> u32 {
        match self {
            Self::Little => u32::from_le_bytes(bytes),
            Self::Big => u32::from_be_bytes(bytes),
        }
    }
}

#[derive(Clone, Copy)]
struct RafIfdEntry {
    tag: u16,
    kind: u16,
    count: u32,
    value: [u8; 4],
}

fn read_raf_fuji_ifd_at(file: &mut std::fs::File, header_offset: u64) -> Result<[f32; 4], String> {
    file.seek(SeekFrom::Start(header_offset))
        .map_err(|error| error.to_string())?;
    let mut pointer = [0u8; 4];
    file.read_exact(&mut pointer)
        .map_err(|error| error.to_string())?;
    let base = u64::from(u32::from_be_bytes(pointer));
    file.seek(SeekFrom::Start(base))
        .map_err(|error| error.to_string())?;
    let mut head = [0u8; 8];
    file.read_exact(&mut head)
        .map_err(|error| error.to_string())?;
    let endian = match &head[..2] {
        b"II" => RafEndian::Little,
        b"MM" => RafEndian::Big,
        _ => return Err("invalid RAF FujiIFD endian".to_string()),
    };
    if endian.u16([head[2], head[3]]) != 42 {
        return Err("invalid RAF FujiIFD magic".to_string());
    }
    let entries = read_raf_ifd_entries(
        file,
        base,
        u64::from(endian.u32([head[4], head[5], head[6], head[7]])),
        endian,
    )?;
    if let Some(levels) = read_raf_ifd_wb_levels(file, base, endian, &entries)? {
        return Ok(levels);
    }
    let sub = entries
        .iter()
        .find(|entry| entry.tag == 0xf000)
        .ok_or_else(|| "RAF FujiIFD SubIFD missing".to_string())?;
    let offset = raf_entry_offset(*sub, endian)?;
    let entries = read_raf_ifd_entries(file, base, offset, endian)?;
    read_raf_ifd_wb_levels(file, base, endian, &entries)?
        .ok_or_else(|| "RAF FujiIFD SubIFD as-shot WB_GRBLevels missing".to_string())
}

fn read_raf_ifd_entries(
    file: &mut std::fs::File,
    base: u64,
    offset: u64,
    endian: RafEndian,
) -> Result<Vec<RafIfdEntry>, String> {
    let start = base
        .checked_add(offset)
        .ok_or_else(|| "RAF FujiIFD offset overflow".to_string())?;
    file.seek(SeekFrom::Start(start))
        .map_err(|error| error.to_string())?;
    let mut count = [0u8; 2];
    file.read_exact(&mut count)
        .map_err(|error| error.to_string())?;
    let count = usize::from(endian.u16(count));
    if count == 0 || count > 128 {
        return Err("invalid RAF FujiIFD entry count".to_string());
    }
    let mut bytes = vec![0u8; count * 12];
    file.read_exact(&mut bytes)
        .map_err(|error| error.to_string())?;
    Ok(bytes
        .as_chunks::<12>()
        .0
        .iter()
        .filter_map(|entry| {
            let tag = endian.u16([entry[0], entry[1]]);
            matches!(tag, 0xf000 | 0xf00c | 0xf00d | 0xf00e).then_some(RafIfdEntry {
                tag,
                kind: endian.u16([entry[2], entry[3]]),
                count: endian.u32([entry[4], entry[5], entry[6], entry[7]]),
                value: [entry[8], entry[9], entry[10], entry[11]],
            })
        })
        .collect())
}

fn read_raf_ifd_wb_levels(
    file: &mut std::fs::File,
    base: u64,
    endian: RafEndian,
    entries: &[RafIfdEntry],
) -> Result<Option<[f32; 4]>, String> {
    let Some(entry) = entries.iter().find(|entry| entry.tag == 0xf00e) else {
        return Ok(None);
    };
    let component_bytes = match entry.kind {
        3 => 2,
        4 => 4,
        _ => return Err("invalid RAF as-shot WB_GRBLevels type".to_string()),
    };
    if !(3..=4).contains(&entry.count) {
        return Err("invalid RAF as-shot WB_GRBLevels type".to_string());
    }
    let len = entry.count as usize * component_bytes;
    let mut bytes = [0u8; 16];
    if len <= 4 {
        bytes[..len].copy_from_slice(&entry.value[..len]);
    } else {
        let offset = u64::from(endian.u32(entry.value));
        file.seek(SeekFrom::Start(
            base.checked_add(offset)
                .ok_or_else(|| "RAF WB offset overflow".to_string())?,
        ))
        .map_err(|error| error.to_string())?;
        file.read_exact(&mut bytes[..len])
            .map_err(|error| error.to_string())?;
    }
    let levels: Vec<f32> = if component_bytes == 2 {
        bytes[..len]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|value| endian.u16([value[0], value[1]]) as f32)
            .collect()
    } else {
        bytes[..len]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|value| endian.u32([value[0], value[1], value[2], value[3]]) as f32)
            .collect()
    };
    Ok(Some([
        levels[1],
        levels[0],
        levels[0],
        levels[if levels.len() == 4 { 3 } else { 2 }],
    ]))
}

fn raf_entry_offset(entry: RafIfdEntry, endian: RafEndian) -> Result<u64, String> {
    if entry.count != 1 || !matches!(entry.kind, 3 | 4 | 13) {
        return Err("invalid RAF SubIFD pointer".to_string());
    }
    Ok(u64::from(if entry.kind == 3 {
        u32::from(endian.u16([entry.value[0], entry.value[1]]))
    } else {
        endian.u32(entry.value)
    }))
}

fn read_raf_tag_block_wb_from_session(
    file: &mut std::fs::File,
    directory_pointer_offset: u64,
) -> Result<[f32; 4], String> {
    file.seek(SeekFrom::Start(0))
        .map_err(|error| error.to_string())?;
    let mut signature = [0u8; 16];
    file.read_exact(&mut signature)
        .map_err(|error| error.to_string())?;
    if &signature[..15] != b"FUJIFILMCCD-RAW" {
        return Err("invalid RAF signature".to_string());
    }
    file.seek(SeekFrom::Start(directory_pointer_offset))
        .map_err(|error| error.to_string())?;
    let mut pointer = [0u8; 4];
    file.read_exact(&mut pointer)
        .map_err(|error| error.to_string())?;
    let offset = u32::from_be_bytes(pointer) as u64;
    file.seek(SeekFrom::Start(offset))
        .map_err(|error| error.to_string())?;
    file.read_exact(&mut pointer)
        .map_err(|error| error.to_string())?;
    let entries = u32::from_be_bytes(pointer);
    if entries > 4000 {
        return Err("invalid RAF metadata entry count".to_string());
    }
    for _ in 0..entries {
        let mut header = [0u8; 4];
        file.read_exact(&mut header)
            .map_err(|error| error.to_string())?;
        let tag = u16::from_be_bytes([header[0], header[1]]);
        let len = u16::from_be_bytes([header[2], header[3]]) as usize;
        if tag == 0x2ff0 {
            if len < 8 || !len.is_multiple_of(2) {
                return Err("invalid RAF WB_GRGBLevels payload".to_string());
            }
            let mut bytes = [0u8; 8];
            file.read_exact(&mut bytes)
                .map_err(|error| error.to_string())?;
            let levels: Vec<f32> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|value| u16::from_be_bytes([value[0], value[1]]) as f32)
                .collect();
            return Ok([levels[1], levels[0], levels[0], levels[3]]);
        }
        file.seek(SeekFrom::Current(len as i64))
            .map_err(|error| error.to_string())?;
    }
    Err("RAF WB_GRGBLevels missing".to_string())
}

#[cfg(test)]
#[path = "preview_decoders_raf_packet_tests.rs"]
mod raf_packet_tests;

#[cfg(test)]
#[path = "preview_decoders_golden_tests.rs"]
mod golden_tests;

fn cr3_preview_bytes(raw_path: &Path) -> Option<Vec<u8>> {
    crate::cr3_preview::read_preview_candidates(raw_path)?
        .into_iter()
        .find(|bytes| decode_jpeg_scaled(bytes, u16::MAX as u32).is_some())
}

/// TIFF-based containers (ARW/NEF/CR2/DNG): the big preview's offset/length
/// live in root-IFD tags JPEGInterchangeFormat (0x0201) / -Length (0x0202) —
/// the same fields rawler's `full_image` reads, but rawler full-decodes and
/// its `ifd()` accessor is unimplemented for these formats, so walk the 12-byte
/// IFD0 entries directly. Sony ARW needs this: its preview embeds a spurious
/// early FFD9 that truncates the byte-scan span into garbage.
fn tiff_root_preview_bytes(raw_path: &Path) -> Option<Vec<u8>> {
    use std::io::{Seek, SeekFrom};

    let mut file = std::fs::File::open(raw_path).ok()?;
    let mut head = [0u8; 8];
    file.read_exact(&mut head).ok()?;
    // Olympus E-20/E-600 use MMOR/IIRO; Panasonic lumix_gh7.rw2 and
    // Leica D-LUX (Typ 109).RWL use IIU\0. Their root IFD byte order is
    // still declared by MM/II even though the TIFF magic is not 42.
    let le = match head[..2] {
        [0x49, 0x49] => true,
        [0x4D, 0x4D] => false,
        _ => return None,
    };
    let read_u16 = |b: &[u8]| {
        let v = [b[0], b[1]];
        if le {
            u16::from_le_bytes(v)
        } else {
            u16::from_be_bytes(v)
        }
    };
    let read_u32 = |b: &[u8]| {
        let v = [b[0], b[1], b[2], b[3]];
        if le {
            u32::from_le_bytes(v)
        } else {
            u32::from_be_bytes(v)
        }
    };

    file.seek(SeekFrom::Start(read_u32(&head[4..8]) as u64))
        .ok()?;
    let mut count = [0u8; 2];
    file.read_exact(&mut count).ok()?;
    let entries = read_u16(&count) as usize;
    if entries == 0 || entries > 512 {
        return None;
    }
    let mut buf = vec![0u8; entries * 12];
    file.read_exact(&mut buf).ok()?;

    let (mut offset, mut len) = (None, None);
    for entry in buf.as_chunks::<12>().0 {
        match read_u16(&entry[0..2]) {
            0x0201 => offset = Some(read_u32(&entry[8..12]) as u64),
            0x0202 => len = Some(read_u32(&entry[8..12]) as usize),
            _ => {}
        }
    }
    let (offset, len) = (offset?, len?);
    if len as u64 > MAX_FILE_BYTES {
        return None;
    }
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut bytes = vec![0u8; len];
    file.read_exact(&mut bytes).ok()?;
    if bytes.starts_with(&[0xFF, 0xD8]) {
        Some(bytes)
    } else {
        None
    }
}

fn tiff_sub_ifd_preview_bytes(raw_path: &Path) -> Option<Vec<u8>> {
    use rawler::formats::tiff::IFD;
    use std::io::{Seek, SeekFrom};

    fn preview_span(ifd: &IFD, is_cr2: bool) -> Option<(u64, usize, u64)> {
        let value = |tag| ifd.get_entry(tag).map(|entry| entry.value.force_u32(0));
        let width = value(0x0100u16)?;
        let height = value(0x0101u16)?;
        let new_subfile_type = value(0x00feu16);
        let compression = value(0x0103u16)?;
        let photometric = value(0x0106u16);
        // All 72 TIFF CR2 fixtures declare OldJPEG (6), without NewSubfileType
        // or PhotometricInterpretation. Their sensor IFD also uses 6; only a
        // JPEG that actually decodes to RGB24/L8 may become a preview below.
        let old_jpeg = is_cr2 && compression == 6;
        if new_subfile_type == Some(0)
            || (compression != 7 && !old_jpeg)
            || (!matches!(photometric, Some(1 | 2 | 6)) && !(old_jpeg && photometric.is_none()))
        {
            return None;
        }
        let offset = value(0x0111u16)? as u64 + ifd.base as u64;
        let len = value(0x0117u16)? as usize;
        if len as u64 > MAX_FILE_BYTES {
            return None;
        }
        Some((offset, len, u64::from(width) * u64::from(height)))
    }

    fn collect_spans(ifd: &IFD, is_cr2: bool, spans: &mut Vec<(u64, usize, u64)>) {
        if let Some(span) = preview_span(ifd, is_cr2) {
            spans.push(span);
        }
        for child in &ifd.chain {
            collect_spans(child, is_cr2, spans);
        }
        for children in ifd.sub_ifds().values() {
            for child in children {
                collect_spans(child, is_cr2, spans);
            }
        }
    }

    let mut file = std::fs::File::open(raw_path).ok()?;
    let mut header = [0; 12];
    file.read_exact(&mut header).ok()?;
    let is_cr2 = &header[8..12] == b"CR\x02\0";
    let root = IFD::new_root(&mut file, 0).ok()?;
    let mut spans = Vec::new();
    collect_spans(&root, is_cr2, &mut spans);
    spans.sort_by_key(|(_, _, area)| std::cmp::Reverse(*area));
    let is_nikon = root
        .get_entry(0x010fu16)
        .and_then(|entry| entry.value.as_string())
        .and_then(|make| make.get(..5))
        .is_some_and(|make| make.eq_ignore_ascii_case("NIKON"));
    let nikon = if is_nikon {
        nikon_makernote_preview_bytes(&mut file)
    } else {
        None
    };
    let mut selected = None;
    for (offset, len, _) in spans {
        if file.seek(SeekFrom::Start(offset)).is_err() {
            continue;
        }
        let mut bytes = vec![0u8; len];
        if file.read_exact(&mut bytes).is_err() {
            continue;
        }
        if bytes.starts_with(&[0xFF, 0xD8])
            && let Some(image) = decode_jpeg_scaled(&bytes, u16::MAX as u32)
        {
            if nikon.is_none() {
                return Some(bytes);
            }
            selected = Some((bytes, u64::from(image.width()) * u64::from(image.height())));
            break;
        }
    }
    let (mut bytes, mut area) = nikon?;
    // Nikon's declared MakerNote JPEG is modest (570x375 / 640x424 in the
    // corpus), but larger than its root thumbnail. Compare actual JPEG areas
    // without changing the first-decodable TIFF selection for other vendors.
    if let Some((candidate, candidate_area)) = selected
        && candidate_area > area
    {
        bytes = candidate;
        area = candidate_area;
    }
    if let Some(candidate) = tiff_root_preview_bytes(raw_path)
        && let Some(image) = decode_jpeg_scaled(&candidate, u16::MAX as u32)
        && u64::from(image.width()) * u64::from(image.height()) > area
    {
        bytes = candidate;
    }
    Some(bytes)
}

fn nikon_makernote_preview_bytes(file: &mut std::fs::File) -> Option<(Vec<u8>, u64)> {
    use crate::exif_native::makernote::find_entry;
    use std::io::{Seek, SeekFrom};

    fn read_at<const N: usize>(file: &mut std::fs::File, offset: u64, end: u64) -> Option<[u8; N]> {
        if offset.checked_add(N as u64)? > end {
            return None;
        }
        file.seek(SeekFrom::Start(offset)).ok()?;
        let mut bytes = [0; N];
        file.read_exact(&mut bytes).ok()?;
        Some(bytes)
    }
    let end = file.metadata().ok()?.len();
    let header = read_at::<8>(file, 0, end)?;
    let le = match &header[..4] {
        b"II\x2a\0" => true,
        b"MM\0\x2a" => false,
        _ => return None,
    };
    let u16_at = |bytes: [u8; 2]| {
        if le {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        }
    };
    let u32_at = |bytes: [u8; 4]| {
        if le {
            u32::from_le_bytes(bytes)
        } else {
            u32::from_be_bytes(bytes)
        }
    };
    let root = u64::from(u32_at(header[4..8].try_into().ok()?));
    let exif = u64::from(u32_at(find_entry(file, 0..end, root, le, 0x8769, 4, 1)?));
    let count = u64::from(u16_at(read_at::<2>(file, exif, end)?));
    if count > 4096 || exif.checked_add(2 + count * 12 + 4)? > end {
        return None;
    }
    let mut note = None;
    for index in 0..count {
        let entry = read_at::<12>(file, exif + 2 + index * 12, end)?;
        if u16_at(entry[..2].try_into().ok()?) == 0x927c {
            if u16_at(entry[2..4].try_into().ok()?) != 7 {
                return None;
            }
            let length = u64::from(u32_at(entry[4..8].try_into().ok()?));
            let offset = u64::from(u32_at(entry[8..12].try_into().ok()?));
            let note_end = offset.checked_add(length)?;
            if length < 18 || note_end > end {
                return None;
            }
            note = Some((offset, note_end));
            break;
        }
    }
    let (offset, note_end) = note?;
    let header = read_at::<18>(file, offset, note_end)?;
    // All 217 measured NEFs use Nikon v2 (minor 0x10/0x11), a TIFF base
    // ten bytes into the declared MakerNote and PreviewIFD tag 0x0011.
    // Every lookup and JPEG span stays inside that MakerNote's byte count.
    if &header[..7] != b"Nikon\0\x02" {
        return None;
    }
    let little_endian = match &header[10..14] {
        b"II\x2a\0" => true,
        b"MM\0\x2a" => false,
        _ => return None,
    };
    let value = |bytes: [u8; 4]| {
        if little_endian {
            u32::from_le_bytes(bytes)
        } else {
            u32::from_be_bytes(bytes)
        }
    };
    let base = offset.checked_add(10)?;
    let region = base..note_end;
    let ifd = base.checked_add(u64::from(value(header[14..18].try_into().ok()?)))?;
    let preview = base.checked_add(u64::from(value(find_entry(
        file,
        region.clone(),
        ifd,
        little_endian,
        0x0011,
        4,
        1,
    )?)))?;
    let jpeg_offset = base.checked_add(u64::from(value(find_entry(
        file,
        region.clone(),
        preview,
        little_endian,
        0x0201,
        4,
        1,
    )?)))?;
    let length = u64::from(value(find_entry(
        file,
        region,
        preview,
        little_endian,
        0x0202,
        4,
        1,
    )?));
    if length > MAX_FILE_BYTES || jpeg_offset.checked_add(length)? > note_end {
        return None;
    }
    file.seek(SeekFrom::Start(jpeg_offset)).ok()?;
    let mut bytes = vec![0; usize::try_from(length).ok()?];
    file.read_exact(&mut bytes).ok()?;
    if !bytes.starts_with(&[0xff, 0xd8]) {
        return None;
    }
    let image = decode_jpeg_scaled(&bytes, u16::MAX as u32)?;
    Some((bytes, u64::from(image.width()) * u64::from(image.height())))
}

struct ScaledJpegDecode {
    image: DynamicImage,
}

fn decode_jpeg_scaled(bytes: &[u8], target: u32) -> Option<DynamicImage> {
    decode_jpeg_scaled_diagnostics(bytes, target).map(|decoded| decoded.image)
}

/// The DCT-scaled decode plus whether a reduced IDCT actually ran.
///
/// `Decoder::scale` takes the smallest of 1/8, 2/8, 4/8 whose output covers the
/// request on either axis, else 8/8 (a full decode, routine for a small preview
/// at a large target). The flag is therefore read back from the committed size.
/// Outside a 1px frame that equals `idct_size != 8`, since
/// `ceil(len * s / 8) < len` for every `s < 8` and `len >= 2`.
fn decode_jpeg_scaled_diagnostics(bytes: &[u8], target: u32) -> Option<ScaledJpegDecode> {
    let mut decoder = jpeg_decoder::Decoder::new(std::io::Cursor::new(bytes));
    // Header-only read so `scale` has a frame to size the reduced IDCT against.
    decoder.read_info().ok()?;
    let requested = target.min(u16::MAX as u32) as u16;
    // Sets the IDCT scale jpeg-decoder commits to on `decode`.
    decoder.scale(requested, requested).ok()?;
    let pixels = decoder.decode().ok()?;
    let info = decoder.info()?;
    let (width, height) = (info.width as u32, info.height as u32);
    let image = match info.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => {
            image::RgbImage::from_raw(width, height, pixels).map(DynamicImage::ImageRgb8)
        }
        jpeg_decoder::PixelFormat::L8 => {
            let luma = image::GrayImage::from_raw(width, height, pixels)?;
            Some(DynamicImage::ImageRgb8(
                DynamicImage::ImageLuma8(luma).to_rgb8(),
            ))
        }
        _ => None,
    }?;
    Some(ScaledJpegDecode { image })
}

/// Extract the embedded preview via rawler's container parsing (RAF header
/// bytes 84/88, TIFF `JPEGInterchangeFormat`). Measured ~130 ms RAF, ~60 ms
/// ARW, ~136 ms CR2 in release.
///
/// `catch_unwind`: rawler can panic on unusual makernotes; a panic or error
/// returns `None` and the caller falls through to the byte-scan.
pub fn rawler_embedded_preview(raw_path: &Path) -> Option<DynamicImage> {
    let params = rawler::decoders::RawDecodeParams::default();
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        rawler::analyze::extract_preview_pixels(raw_path, &params).ok()
    }))
    .ok()
    .flatten()
}

fn dng_has_jpeg_compressed_sensor_ifd(raw_path: &Path) -> bool {
    use rawler::formats::tiff::IFD;

    if !is_dng(raw_path) {
        return false;
    }
    fn contains_jpeg_sensor(ifd: &IFD) -> bool {
        let value = |tag| ifd.get_entry(tag).map(|entry| entry.value.force_u32(0));
        let is_sensor = value(0x00feu16).unwrap_or(0) == 0;
        let is_jpeg = value(0x0103u16) == Some(7);
        if is_sensor && is_jpeg {
            return true;
        }
        if ifd.chain.iter().any(contains_jpeg_sensor) {
            return true;
        }
        ifd.sub_ifds().values().flatten().any(contains_jpeg_sensor)
    }

    std::fs::File::open(raw_path)
        .ok()
        .and_then(|mut file| IFD::new_root(&mut file, 0).ok())
        .is_some_and(|root| contains_jpeg_sensor(&root))
}

/// Decode the Bayer matrix via `rawloader` and produce a luma-only image. Slow
/// (full demosaic skipped — luma proxy from the green channel) and guarded so
/// unsupported DNG compression falls through to the remaining preview sources.
pub fn decode_via_rawloader_luma(raw_path: &Path) -> Option<DynamicImage> {
    if dng_has_jpeg_compressed_sensor_ifd(raw_path) {
        return None;
    }
    let raw = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        rawloader::decode_file(raw_path).ok()
    }))
    .ok()
    .flatten()?;
    let width = raw.width as u32;
    let height = raw.height as u32;
    if width == 0 || height == 0 {
        return None;
    }

    let pixel_count = (width as usize).saturating_mul(height as usize);
    let luma_bytes: Vec<u8> = match raw.data {
        rawloader::RawImageData::Integer(data) => {
            if data.len() < pixel_count {
                return None;
            }
            let max_value = data.iter().copied().max().unwrap_or(1).max(1) as f32;
            data.into_iter()
                .take(pixel_count)
                .map(|value| ((value as f32 / max_value) * 255.0).clamp(0.0, 255.0) as u8)
                .collect()
        }
        rawloader::RawImageData::Float(data) => {
            if data.len() < pixel_count {
                return None;
            }
            let max_value = data.iter().copied().fold(0.0f32, f32::max).max(0.0001);
            data.into_iter()
                .take(pixel_count)
                .map(|value| ((value / max_value) * 255.0).clamp(0.0, 255.0) as u8)
                .collect()
        }
    };

    let luma = image::GrayImage::from_raw(width, height, luma_bytes)?;
    Some(DynamicImage::ImageLuma8(luma))
}

/// Look for a sibling JPG/PNG/WebP that shares the RAW's stem (same filename,
/// different extension). Common for cameras that record JPG+RAW pairs.
pub fn decode_sibling_image(raw_path: &Path) -> Option<DynamicImage> {
    let candidate = find_sibling_image_path(raw_path)?;
    image::open(&candidate).ok()
}

fn find_sibling_image_path(raw_path: &Path) -> Option<PathBuf> {
    for ext in ["jpg", "jpeg", "png", "webp"] {
        for candidate in [
            raw_path.with_extension(ext),
            raw_path.with_extension(ext.to_ascii_uppercase()),
        ] {
            if candidate.is_file()
                && let Ok(metadata) = std::fs::metadata(&candidate)
                && metadata.len() <= MAX_SIBLING_BYTES
            {
                return Some(candidate);
            }
        }
    }
    None
}

fn read_capped_file(path: &Path, min_bytes: usize, max_bytes: u64) -> Option<Vec<u8>> {
    let metadata = std::fs::metadata(path).ok()?;
    if metadata.len() == 0 || metadata.len() > max_bytes {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(max_bytes.checked_add(1)?)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() < min_bytes || bytes.len() as u64 > max_bytes {
        return None;
    }
    Some(bytes)
}

/// Recover EXIF from an embedded JPEG's APP1 block, for raw containers the
/// primary reader cannot open (RAF, CR2, CR3, ORF, RWL, …). No pixel decode:
/// returns the first `FFD8 FFE1 …Exif` segment ([`embedded_exif_app1_segments`])
/// with usable shooting/lens/make data. The file is read once, capped at
/// `MAX_FILE_BYTES`; above the cap the result is `None`.
///
/// Many containers embed an APP1-less preview, and makernote-only fields
/// (lens) stay unrecovered here.
pub fn embedded_jpeg_exif(raw_path: &Path) -> Option<redlnx_common::ExifMetadata> {
    let bytes = read_capped_file(raw_path, MIN_FILE_BYTES, MAX_FILE_BYTES)?;
    first_embedded_exif(&bytes)
}

/// [`embedded_jpeg_exif`] over the first `head_bytes` of the file only. For
/// callers that need a field or two where the preview sits near the start of
/// the container (RAF), without reading a whole raw again.
pub fn embedded_jpeg_exif_in_head(
    raw_path: &Path,
    head_bytes: u64,
) -> Option<redlnx_common::ExifMetadata> {
    let mut bytes = Vec::new();
    std::fs::File::open(raw_path)
        .ok()?
        .take(head_bytes)
        .read_to_end(&mut bytes)
        .ok()?;
    first_embedded_exif(&bytes)
}

fn first_embedded_exif(bytes: &[u8]) -> Option<redlnx_common::ExifMetadata> {
    for app1 in embedded_exif_app1_segments(bytes) {
        if let Ok(meta) = crate::exif_normalizer::extract_normalized_from_jpeg_bytes(app1)
            && (meta.has_shooting_data() || meta.lens.is_some() || meta.make.is_some())
        {
            return Some(meta);
        }
    }
    None
}

/// Bytes handed to the native reader per APP1 candidate. An APP1 segment is at
/// most 65535 bytes (16-bit length), so 80 KB from the SOI holds it whole.
const EXIF_APP1_WINDOW: usize = 80 * 1024;

/// Locate every embedded `FFD8 FFE1 … "Exif\0\0"` start and return a bounded
/// window from each. No closing `FFD9` scan: the thumbnail inside an APP1 has
/// its own `FFD9` that would truncate the EXIF IFD.
fn embedded_exif_app1_segments(bytes: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + 12 <= bytes.len() {
        // FFD8 FFE1 <2-byte len> "Exif\0\0"
        if bytes[i] == 0xFF
            && bytes[i + 1] == 0xD8
            && bytes[i + 2] == 0xFF
            && bytes[i + 3] == 0xE1
            && &bytes[i + 6..i + 12] == b"Exif\x00\x00"
        {
            let end = (i + EXIF_APP1_WINDOW).min(bytes.len());
            out.push(&bytes[i..end]);
            i = end;
        } else {
            i += 1;
        }
    }
    out
}

/// Collect every FFD8...FFD9 segment ≥ `min_bytes`, largest-first; the caller
/// keeps the first that decodes (Fuji RAF sensor data holds spurious pairs).
pub(crate) fn embedded_jpeg_candidates(bytes: &[u8], min_bytes: usize) -> Vec<&[u8]> {
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut idx = 0usize;

    while idx + 1 < bytes.len() {
        if bytes[idx] == 0xFF && bytes[idx + 1] == 0xD8 {
            let start = idx;
            idx += 2;
            while idx + 1 < bytes.len() {
                if bytes[idx] == 0xFF && bytes[idx + 1] == 0xD9 {
                    let end = idx + 2;
                    if end - start >= min_bytes {
                        spans.push((start, end));
                    }
                    idx = end;
                    break;
                }
                idx += 1;
            }
        } else {
            idx += 1;
        }
    }

    spans.sort_by_key(|&(s, e)| std::cmp::Reverse(e - s));
    spans.into_iter().map(|(s, e)| &bytes[s..e]).collect()
}

#[cfg(test)]
#[path = "preview_decoders_tiff_preview_tests.rs"]
mod tiff_preview_tests;
