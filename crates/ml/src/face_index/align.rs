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

//! A face warped onto the ArcFace template from its five points, as OpenCV's
//! `warpAffine` does it in the reference pipeline: the least-squares
//! similarity (no reflection), source coordinates in 1/32 pixel, bilinear,
//! black outside the image.

use image::RgbImage;

/// Side of the aligned crop both recognizers read.
pub const ALIGNED_SIDE: u32 = 112;

/// The five points of the ArcFace template in the 112x112 crop, in the order
/// of [`super::IndexedFace::landmarks`].
const TEMPLATE: [[f64; 2]; 5] = [
    [38.2946, 51.6963],
    [73.5318, 51.5014],
    [56.0252, 71.7366],
    [41.5493, 92.3655],
    [70.7299, 92.2041],
];

/// The face whose five points, in `image`'s pixels, are `points`.
pub fn align_face(image: &RgbImage, points: &[[f32; 2]; 5]) -> RgbImage {
    let [a, b, tx, ty] = similarity(points);
    // The inverse of x' = a x - b y + tx, y' = b x + a y + ty.
    let det = a * a + b * b;
    let (ia, ib) = (a / det, b / det);
    let (itx, ity) = (-(ia * tx + ib * ty), ib * tx - ia * ty);
    let (width, height) = (image.width() as i64, image.height() as i64);
    let src = image.as_raw();
    let sample = |x: i64, y: i64, channel: usize| -> f32 {
        if x < 0 || y < 0 || x >= width || y >= height {
            0.0
        } else {
            f32::from(src[((y * width + x) * 3) as usize + channel])
        }
    };
    let mut out = RgbImage::new(ALIGNED_SIDE, ALIGNED_SIDE);
    for (x, y, pixel) in out.enumerate_pixels_mut() {
        let (x, y) = (f64::from(x), f64::from(y));
        let sx = ((ia * x + ib * y + itx) * 32.0).round() as i64;
        let sy = ((-ib * x + ia * y + ity) * 32.0).round() as i64;
        let (x0, y0) = (sx.div_euclid(32), sy.div_euclid(32));
        let (fx, fy) = (
            sx.rem_euclid(32) as f32 / 32.0,
            sy.rem_euclid(32) as f32 / 32.0,
        );
        for (channel, value) in pixel.0.iter_mut().enumerate() {
            let top = sample(x0, y0, channel) * (1.0 - fx) + sample(x0 + 1, y0, channel) * fx;
            let bottom =
                sample(x0, y0 + 1, channel) * (1.0 - fx) + sample(x0 + 1, y0 + 1, channel) * fx;
            *value = (top * (1.0 - fy) + bottom * fy).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

/// The similarity `[a, b, tx, ty]` (x' = a x - b y + tx, y' = b x + a y +
/// ty) that maps `points` onto the template with the least squared error.
fn similarity(points: &[[f32; 2]; 5]) -> [f64; 4] {
    let mean = |set: &dyn Fn(usize) -> [f64; 2]| {
        let sum = (0..5).fold([0.0; 2], |acc, i| [acc[0] + set(i)[0], acc[1] + set(i)[1]]);
        [sum[0] / 5.0, sum[1] / 5.0]
    };
    let source = |i: usize| [f64::from(points[i][0]), f64::from(points[i][1])];
    let target = |i: usize| TEMPLATE[i];
    let (ms, mt) = (mean(&source), mean(&target));
    let (mut dot, mut cross, mut spread) = (0.0, 0.0, 0.0);
    for i in 0..5 {
        let (s, t) = (source(i), target(i));
        let (sx, sy, tx, ty) = (s[0] - ms[0], s[1] - ms[1], t[0] - mt[0], t[1] - mt[1]);
        dot += sx * tx + sy * ty;
        cross += sx * ty - sy * tx;
        spread += sx * sx + sy * sy;
    }
    let spread = spread.max(f64::EPSILON);
    let (a, b) = (dot / spread, cross / spread);
    [
        a,
        b,
        mt[0] - (a * ms[0] - b * ms[1]),
        mt[1] - (b * ms[0] + a * ms[1]),
    ]
}

/// The distance between the eyes, in the pixels of `points`.
pub fn eye_distance(points: &[[f32; 2]; 5]) -> f32 {
    (points[1][0] - points[0][0]).hypot(points[1][1] - points[0][1])
}

/// The head's turn in degrees from the five points, in pixels: the nose's
/// offset from the eyes' midpoint along the line through the eyes, over the
/// eye distance, read as the tangent of the angle over 0.4, the mapping the
/// grouping's yaw thresholds were measured with. 0 faces the camera; the sign
/// is the side the nose moved to.
pub fn yaw_degrees(points: &[[f32; 2]; 5]) -> f32 {
    let (left, right, nose) = (points[0], points[1], points[2]);
    let eye = [right[0] - left[0], right[1] - left[1]];
    let span = eye[0].hypot(eye[1]) + 1e-6;
    let offset = [
        nose[0] - (left[0] + right[0]) / 2.0,
        nose[1] - (left[1] + right[1]) / 2.0,
    ];
    let ratio = (offset[0] * eye[0] + offset[1] * eye[1]) / (span * span);
    (ratio / 0.4).atan().to_degrees()
}
