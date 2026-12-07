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

//! SIMD JPEG encoding for display previews. Export encoding lives in render.

pub fn encode_rgb8(pixels: &[u8], width: u32, height: u32, quality: u8) -> anyhow::Result<Vec<u8>> {
    let width = usize::try_from(width)?;
    let height = usize::try_from(height)?;
    let pitch = width
        .checked_mul(3)
        .ok_or_else(|| anyhow::anyhow!("JPEG row overflow"))?;
    anyhow::ensure!(
        width > 0 && height > 0 && pitch.checked_mul(height) == Some(pixels.len()),
        "invalid RGB preview dimensions"
    );
    let mut compressor = turbojpeg::Compressor::new()?;
    compressor.set_quality(i32::from(quality.clamp(1, 100)))?;
    // Preserve the previous image encoder's full chroma resolution.
    compressor.set_subsamp(turbojpeg::Subsamp::None)?;
    Ok(compressor.compress_to_vec(turbojpeg::Image {
        pixels,
        width,
        pitch,
        height,
        format: turbojpeg::PixelFormat::RGB,
    })?)
}
