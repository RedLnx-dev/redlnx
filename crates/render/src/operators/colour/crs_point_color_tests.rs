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

const SKIN: &str = "0.421631, 0.734817, 0.045481, -0.010000, 0.040000, 0.000000, 0.500000, 0.000000, 0.330000, 0.670000, 1.000000, 0.000000, 0.550000, 0.910000, 1.000000, 0.000000, 0.060000, 0.420000, 0.970000";

fn with_entries(entries: &[&str]) -> DevelopSettings {
    DevelopSettings {
        point_colors: Some(PointColorPayload {
            entries: entries.iter().map(|entry| entry.to_string()).collect(),
            variances: vec![0.0; entries.len()],
            translated: false,
        }),
        ..Default::default()
    }
}

#[test]
fn a_translated_payload_no_longer_renders_twice() {
    let mut adj = with_entries(&[SKIN]);
    let before = frame_samples(&adj).into_owned();
    translate_into(&mut adj);
    assert!(adj.point_colors.as_ref().unwrap().translated);
    assert_eq!(frame_samples(&adj).as_ref(), before.as_slice());
    translate_into(&mut adj);
    assert_eq!(adj.native_point_colors.len(), 1);
}
