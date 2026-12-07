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

fn plane(width: u32, height: u32) -> LinearImage {
    let count = (width * height) as usize;
    LinearImage {
        width,
        height,
        pixels: (0..count)
            .map(|index| {
                let t = index as f32 / count as f32;
                [t * 1.7, 0.5 - t, t * t * 12.0]
            })
            .collect(),
    }
}

fn encoded(key: &str, image: &LinearImage, codec: DenoisePlaneCodec) -> EncodedDenoisePlane {
    encode_plane(key, image, codec).expect("plane encoded")
}

#[test]
fn sensor_float_collateral_preserves_negative_and_highlight_samples_exactly() {
    let image = plane(61, 37);
    let key = plane_key("sensor-model", &IDENTITY, 256, 64, &image);
    let packed = encoded(&key, &image, DenoisePlaneCodec::LosslessFloat);
    let reloaded = decode_plane(&packed, &key, None).unwrap().unwrap();
    for (got, expected) in reloaded
        .pixels
        .iter()
        .flatten()
        .zip(image.pixels.iter().flatten())
    {
        assert_eq!(got.to_bits(), expected.to_bits());
    }
    let different_model = plane_key("another-sensor-model", &IDENTITY, 256, 64, &image);
    assert!(
        decode_plane(&packed, &different_model, None)
            .unwrap()
            .is_none()
    );
}

/// Decoding the same encoded representation in memory and from disk must
/// agree. Fresh inference deliberately does not pass through this codec.
#[test]
fn through_codec_and_file_reuse_are_bit_identical() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("DSC_0001.NEF.rnrp");
    let image = plane(61, 37);
    let key = plane_key("model-sha", &IDENTITY, 1024, 96, &image);
    let encoded = encoded(&key, &image, DEFAULT_DENOISE_PLANE_CODEC);
    let producer = decode_plane(&encoded, &key, None)
        .expect("producer decode")
        .expect("matching plane");

    write_encoded_plane(&path, &encoded).expect("plane written");
    let reloaded = read_plane(&path, &key, None)
        .expect("plane read")
        .expect("hit");

    assert_eq!((reloaded.width, reloaded.height), (61, 37));
    for (index, (got, want)) in reloaded.pixels.iter().zip(&producer.pixels).enumerate() {
        for channel in 0..3 {
            assert_eq!(
                got[channel].to_bits(),
                want[channel].to_bits(),
                "pixel {index} channel {channel}"
            );
        }
    }
}

/// The staleness half: a key that moved must miss, so the render regenerates
/// instead of serving a plane made from another input or another model.
#[test]
fn a_stale_key_misses_instead_of_serving_the_old_plane() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("DSC_0001.NEF.rnrp");
    let image = plane(16, 16);
    let key = plane_key("model-sha", &IDENTITY, 1024, 96, &image);
    let mut changed_pixels = image.clone();
    changed_pixels.pixels[7][1] += 0.01;
    write_encoded_plane(&path, &encoded(&key, &image, DEFAULT_DENOISE_PLANE_CODEC))
        .expect("plane written");

    for stale in [
        plane_key("other-model", &IDENTITY, 1024, 96, &image),
        plane_key("model-sha", &IDENTITY, 512, 96, &image),
        plane_key("model-sha", &IDENTITY, 1024, 32, &image),
        plane_key("model-sha", &SHIFTED, 1024, 96, &image),
        plane_key("model-sha", &IDENTITY, 1024, 96, &plane(16, 17)),
        plane_key("model-sha", &IDENTITY, 1024, 96, &changed_pixels),
    ] {
        assert_ne!(stale, key, "the identity must separate these");
        assert!(
            read_plane(&path, &stale, None)
                .expect("plane read")
                .is_none(),
            "a stale key must not resolve"
        );
    }
}

const IDENTITY: [[f32; 4]; 3] = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
];
const SHIFTED: [[f32; 4]; 3] = [
    [1.1, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
];
