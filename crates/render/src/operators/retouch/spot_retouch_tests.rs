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
#[test]
fn source_suggestion_does_not_silently_sample_its_target_at_edges_or_large_radii() {
    let image = LinearImage {
        width: 80,
        height: 80,
        pixels: vec![[0.25; 3]; 6400],
    };
    for (center, radius) in [
        (RetouchPoint { x: 0.01, y: 0.5 }, 0.08),
        (RetouchPoint { x: 0.99, y: 0.99 }, 0.08),
        (RetouchPoint { x: 0.5, y: 0.5 }, 0.5),
    ] {
        let source = suggest_source_scaled_oriented(
            &image,
            center,
            radius,
            &TransformSettings::default(),
            DetailScale::NATIVE,
            None,
        );
        assert!((0.0..=1.0).contains(&source.x) && (0.0..=1.0).contains(&source.y));
        assert!(
            (source.x - center.x).hypot(source.y - center.y) > 0.05,
            "{center:?} -> {source:?}"
        );
    }
}
#[test]
fn heal_solves_the_feather_domain_instead_of_cancelling_its_blend() {
    let mut image = LinearImage {
        width: 33,
        height: 33,
        pixels: vec![[0.2; 3]; 33 * 33],
    };
    for y in 8..25 {
        for x in 20..33 {
            let value = if (x + y) % 2 == 0 { 0.9 } else { 0.5 };
            image.pixels[y * 33 + x] = [value; 3];
        }
    }
    let before = image.clone();
    let spot = RetouchSpot {
        center: RetouchPoint { x: 0.25, y: 0.5 },
        source_point: RetouchPoint { x: 0.75, y: 0.5 },
        radius: 0.2,
        feather: 0.8,
        mode: RetouchMode::Heal,
        ..Default::default()
    };
    apply(&mut image, &[spot], &TransformSettings::default());
    let feather_pixel = 16 * 33 + 12;
    assert_ne!(
        image.pixels[feather_pixel], before.pixels[feather_pixel],
        "a partial-mask pixel must receive healed texture"
    );
}
