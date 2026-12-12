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

use super::*;

fn gradient(width: u32, height: u32) -> Vec<u8> {
    (0..height)
        .flat_map(|y| {
            (0..width).flat_map(move |x| {
                let v = ((x * 7 + y * 13) % 251) as u8;
                [v, v.wrapping_add(80), 255 - v]
            })
        })
        .collect()
}

/// Restart markers change the bits, never the pixels. A wrong band boundary,
/// stale table or wrong restart interval still opens but decodes to garbage
/// from the second band on.
#[test]
fn bands_decode_to_the_same_pixels_as_one_shot() {
    let (w, h) = (192_u32, 256_u32);
    let rgb = gradient(w, h);
    let options = JpegOptions {
        quality: 92,
        subsamp: turbojpeg::Subsamp::None,
        optimize: false,
        icc: &[],
        exif: None,
        resolution_dpi: PhysicalResolutionDpi::new(300).unwrap(),
    };
    let one = encode_cuts(&rgb, w, h, &options, &[(0, h)]).unwrap();
    let cuts = [(0, 64), (64, 128), (128, 192), (192, h)];
    let many = encode_cuts(&rgb, w, h, &options, &cuts).unwrap();

    assert_ne!(one, many, "the banded stream must carry restart markers");
    assert!(
        many.windows(2).any(|w| w == [0xFF, 0xDD]),
        "no DRI marker: the bands were not stitched"
    );
    let a = image::load_from_memory(&one).unwrap().to_rgb8();
    let b = image::load_from_memory(&many).unwrap().to_rgb8();
    assert_eq!(a.dimensions(), b.dimensions());
    assert_eq!(a.as_raw(), b.as_raw(), "banded encode changed the pixels");
    for encoded in [&one, &many] {
        assert!(encoded.windows(14).any(|segment| {
            segment.starts_with(b"JFIF\0")
                && segment[7] == 1
                && u16::from_be_bytes([segment[8], segment[9]]) == 300
                && u16::from_be_bytes([segment[10], segment[11]]) == 300
        }));
    }
}

/// Bands disagreeing on tables make a corrupt file, so the stitch must refuse
/// them; two qualities in one frame produce the disagreement.
#[test]
fn a_table_mismatch_between_bands_is_refused() {
    let (w, h) = (64_u32, 64_u32);
    let rgb = gradient(w, h);
    let stride = w as usize * 3;
    let first = encode_raw(
        &rgb[..stride * 32],
        w,
        32,
        92,
        turbojpeg::Subsamp::None,
        false,
    )
    .unwrap();
    let second = encode_raw(
        &rgb[stride * 32..],
        w,
        32,
        60,
        turbojpeg::Subsamp::None,
        false,
    )
    .unwrap();
    assert!(!tables_agree(&[first, second]));
}
