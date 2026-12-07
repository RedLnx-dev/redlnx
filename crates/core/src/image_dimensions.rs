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

//! Pixel dimensions of a photo, read from structure and never from pixels.
//!
//! The library grid lays cards out from `metadata.width/height`, so the ingest
//! scan fills them, and the scan reads metadata, never contents: a decode per
//! file would make registering a shoot take hours.
//!
//! JPEG stops at the SOF marker. RAW goes through rawler's `dummy` decode,
//! which walks the container to the frame geometry and allocates nothing
//! (`pixarray.rs`); the file is memory-mapped, so only the IFD pages are read.
//!
//! The size reported is the camera's default crop, not the sensor: the lrcat
//! `fileWidth` holds the same, so both ingresses agree on a photo.

use std::path::Path;

/// Width and height of `path` in pixels, or `None` when the file cannot be read
/// as a photo. Never decodes.
pub fn probe_dimensions(path: &Path) -> Option<(i32, i32)> {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())?
        .to_ascii_lowercase();
    if crate::files::is_raw_extension(&extension) {
        return raw_dimensions(path);
    }
    encoded_dimensions(path)
}

/// Dimensions from an encoded container (JPEG and friends): the `image` reader
/// stops at the header.
fn encoded_dimensions(path: &Path) -> Option<(i32, i32)> {
    let (width, height) = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()?;
    clamp(width, height)
}

fn raw_dimensions(path: &Path) -> Option<(i32, i32)> {
    let source = rawler::rawsource::RawSource::new_for_metadata(path).ok()?;
    let decoder = rawler::get_decoder(&source).ok()?;
    let frame = decoder
        .raw_image(&source, &rawler::decoders::RawDecodeParams::default(), true)
        .ok()?;
    let (width, height) = match frame.crop_area {
        Some(crop) => (crop.width(), crop.height()),
        None => (frame.width, frame.height),
    };
    clamp(width as u32, height as u32)
}

fn clamp(width: u32, height: u32) -> Option<(i32, i32)> {
    (width > 0 && height > 0 && width <= i32::MAX as u32 && height <= i32::MAX as u32)
        .then_some((width as i32, height as i32))
}
