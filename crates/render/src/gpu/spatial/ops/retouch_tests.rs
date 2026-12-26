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
use redlnx_common::RetouchPoint;

/// Blots of three sizes over the whole photo, the same whatever its size in
/// pixels and nowhere twice.
fn photo(width: u32) -> LinearImage {
    let height = width * 3 / 4;
    let blot = |column: i32, row: i32, seed: u32| {
        let mixed = (column as u32).wrapping_mul(0x9E37_79B1)
            ^ (row as u32).wrapping_mul(0x85EB_CA77)
            ^ seed;
        let mixed = (mixed ^ (mixed >> 15)).wrapping_mul(0x2C1B_3C6D);
        ((mixed ^ (mixed >> 13)) & 0xFFFF) as f32 / 65535.0
    };
    let blots = |x: f32, y: f32, across: f32, seed: u32| {
        let (x, y) = (x * across, y * across);
        let ease = |at: f32| at * at * (3.0 - 2.0 * at);
        let (column, row) = (x.floor() as i32, y.floor() as i32);
        let (right, down) = (ease(x.fract()), ease(y.fract()));
        let line = |row: i32| {
            let left = blot(column, row, seed);
            left + (blot(column + 1, row, seed) - left) * right
        };
        line(row) + (line(row + 1) - line(row)) * down
    };
    LinearImage {
        width,
        height,
        pixels: (0..width * height)
            .map(|at| {
                let x = ((at % width) as f32 + 0.5) / width as f32;
                let y = ((at / width) as f32 + 0.5) / width as f32;
                [1u32, 2, 3].map(|channel| {
                    0.5 * blots(x, y, 8.0, channel)
                        + 0.3 * blots(x, y, 30.0, 7)
                        + 0.2 * blots(x, y, 90.0, 9)
                })
            })
            .collect(),
    }
}

fn without_the_middle(width: u32, fills: &RetouchFills) -> LinearImage {
    let ctx = crate::gpu::context::try_init().expect("a GPU");
    let spot = RetouchSpot {
        id: "middle".into(),
        center: RetouchPoint { x: 0.5, y: 0.5 },
        radius: 0.12,
        mode: RetouchMode::Remove,
        ..Default::default()
    };
    let mut payload = resolve(
        &[spot],
        &TransformSettings::default(),
        DetailScale::NATIVE,
        None,
    )
    .expect("a removal");
    payload.fills = Some(fills.clone());
    let mut image = photo(width);
    let frame = GpuImage::upload(ctx, &image).expect("upload");
    apply_resident(ctx, &frame, &payload).expect("removal");
    frame.download_into(ctx, &mut image).expect("download");
    image
}

/// The mean difference over the removal between two sizes of one photo, or
/// between the photo and itself without it.
fn apart(one: &LinearImage, other: &LinearImage) -> f32 {
    let at = |image: &LinearImage, x: f32, y: f32| {
        let (column, row) = (
            (x * image.width as f32) as u32,
            (y * image.height as f32) as u32,
        );
        image.pixels[(row * image.width + column) as usize]
    };
    let steps = 24;
    let mut sum = 0.0;
    for row in 0..steps {
        for column in 0..steps {
            let place = |step: u32| 0.45 + 0.1 * (step as f32 + 0.5) / steps as f32;
            let (a, b) = (
                at(one, place(column), place(row)),
                at(other, place(column), place(row)),
            );
            sum += (0..3).map(|c| (a[c] - b[c]).abs()).sum::<f32>() / 3.0;
        }
    }
    sum / (steps * steps) as f32
}

#[test]
fn a_removal_copies_from_the_same_place_in_the_preview_and_in_the_export_gpu() {
    let dir = tempfile::tempdir().unwrap();
    let fills = RetouchFills::at(dir.path().join("photo.rlxfill"));

    let preview = without_the_middle(2048, &fills);

    let changed = apart(&preview, &photo(2048));
    let export = apart(&preview, &without_the_middle(5120, &fills));
    assert!(changed > 0.05, "the removal changed nothing: {changed}");
    assert!(export < changed / 10.0, "{export} apart of {changed}");
}
