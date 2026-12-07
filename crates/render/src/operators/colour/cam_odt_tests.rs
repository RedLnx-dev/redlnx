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

/// End-to-end golden (f64 oracle): linear Rec.2020 in →
/// display sRGB **encoded** out. (name, RGB_in, sRGB_enc).
const GOLDEN: &[(&str, [f32; 3], [f32; 3])] = &[
    ("black", [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]),
    (
        "deep05",
        [0.05, 0.05, 0.05],
        [0.13358945, 0.13358945, 0.13358945],
    ),
    (
        "midgrey018",
        [0.18, 0.18, 0.18],
        [0.34918908, 0.34918908, 0.34918908],
    ),
    (
        "neutral05",
        [0.5, 0.5, 0.5],
        [0.56554632, 0.56554632, 0.56554632],
    ),
    (
        "scene10",
        [1.0, 1.0, 1.0],
        [0.70668389, 0.70668389, 0.70668389],
    ),
    (
        "hdr40",
        [4.0, 4.0, 4.0],
        [0.89986830, 0.89986830, 0.89986830],
    ),
    ("primR", [1.0, 0.0, 0.0], [0.86132120, 0.0, 0.09322082]),
    ("primG", [0.0, 1.0, 0.0], [0.0, 0.71439553, 0.29504493]),
    ("primB", [0.0, 0.0, 1.0], [0.0, 0.20958934, 0.67311441]),
    (
        "yellow",
        [1.0, 1.0, 0.0],
        [0.73654697, 0.72875621, 0.00845186],
    ),
    ("cyan", [0.0, 1.0, 1.0], [0.0, 0.72336637, 0.70104198]),
    ("magenta", [1.0, 0.0, 1.0], [0.87565225, 0.0, 0.74406185]),
    (
        "skin",
        [0.45, 0.28, 0.20],
        [0.59675316, 0.43080821, 0.37664105],
    ),
    (
        "sky",
        [0.15, 0.30, 0.65],
        [0.17650854, 0.46719260, 0.65532265],
    ),
    (
        "foliage",
        [0.12, 0.35, 0.10],
        [0.10985782, 0.49982854, 0.25814027],
    ),
    (
        "ngR",
        [0.8, 0.05, 0.05],
        [0.82446238, 0.04457631, 0.20317952],
    ),
    (
        "ngB",
        [0.05, 0.05, 0.8],
        [0.04303440, 0.19254075, 0.70710710],
    ),
    (
        "orange",
        [0.6, 0.3, 0.05],
        [0.70814663, 0.43368185, 0.12703440],
    ),
    (
        "ptwR",
        [4.0, 0.5, 0.5],
        [1.00000000, 0.57558263, 0.59742669],
    ),
    (
        "ptwB",
        [0.5, 0.5, 4.0],
        [0.55451364, 0.62005295, 0.99968798],
    ),
    (
        "ptwG",
        [0.5, 4.0, 0.5],
        [0.33062634, 0.99546179, 0.56649281],
    ),
    (
        "ptwRedx8",
        [8.0, 0.2, 0.2],
        [1.00000000, 0.52865988, 0.51749680],
    ),
];

fn enc(rgb: [f32; 3]) -> [f32; 3] {
    let lin = output_transform_fwd(rgb[0], rgb[1], rgb[2]);
    [
        srgb_encode(lin[0]),
        srgb_encode(lin[1]),
        srgb_encode(lin[2]),
    ]
}

// The goldens below lock the faithful ACES 2.0 port (`output_transform_fwd`).
// The shipped look (`TUNING_REDLNX`) deliberately departs from them.
#[test]
fn output_transform_matches_golden() {
    let mut worst = 0.0_f32;
    let mut worst_name = "";
    for (name, rgb, want) in GOLDEN {
        let got = enc(*rgb);
        for c in 0..3 {
            let e = (got[c] - want[c]).abs();
            if e > worst {
                worst = e;
                worst_name = name;
            }
            // f64 golden vs f32 port through 3 stages; measured worst ≈7.5e-7
            // on sRGB-encoded. 5e-4 is ~600× over that — catches a mistyped
            // constant/table entry, tolerates cross-platform libm.
            assert!(
                e <= 5e-4,
                "{name} ch{c}: got {} want {} (Δ {e:.2e})",
                got[c],
                want[c]
            );
        }
    }
    println!("golden 22/22: worst |Δ sRGB enc| = {worst:.2e} ({worst_name})");
}
