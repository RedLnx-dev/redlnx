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

fn map(width: u32, height: u32, weights: Vec<f32>) -> ForegroundMap {
    ForegroundMap {
        width,
        height,
        weights,
    }
}

#[test]
fn compose_keeps_a_thin_matted_strand_soft() {
    let mut matting_weights = vec![0.0; 31 * 31];
    for y in 3..28 {
        matting_weights[y * 31 + 15] = 0.4;
    }
    let coarse = map(31, 31, vec![0.0; 31 * 31]);
    let matting = map(31, 31, matting_weights);

    let composed = compose_refined_subject(&coarse, &matting).expect("same dims");

    assert_eq!(composed.weights[15 * 31 + 15], 0.4);
    assert_eq!(composed.weights[15 * 31 + 14], 0.0);
}

/// Selects the top row of the image it is given, as a sky model would.
struct TopRowSegmenter;

impl ForegroundSegmenter for TopRowSegmenter {
    fn predict_prepared(
        &self,
        _: &redlnx_ml::PreparedBirefnetInput,
    ) -> redlnx_common::Result<ForegroundMap> {
        unreachable!("the producer hands the segmenter its RGB")
    }

    fn predict_foreground(
        &self,
        _: &[u8],
        width: u32,
        height: u32,
    ) -> redlnx_common::Result<ForegroundMap> {
        let weights = (0..width * height)
            .map(|i| if i < width { 1.0 } else { 0.0 })
            .collect();
        Ok(map(width, height, weights))
    }

    fn execution_provider(&self) -> String {
        "test".into()
    }
}

#[test]
fn an_oriented_photo_binds_its_upright_top_in_the_sensor_frame() {
    let (width, height) = (3, 2);
    let rgb = vec![0; 3 * 6];
    // The displayed top is the sensor's left column for EXIF 6 and its
    // bottom row for EXIF 3.
    for (orientation, expected) in [
        (6, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
        (3, [0.0, 0.0, 0.0, 1.0, 1.0, 1.0]),
    ] {
        let store = RasterStore::new();
        let produced =
            produce_subject_background(&TopRowSegmenter, &rgb, width, height, orientation, &store)
                .expect("produce");
        let raster = store.get(&produced.subject).expect("bound subject");
        assert_eq!((raster.width, raster.height), (width, height));
        assert_eq!(raster.weights, expected, "EXIF {orientation}");
    }
}
