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
fn virtual_copy_carrier_preserves_per_copy_lrcat_flags() {
    let master = LrcatImageRecord {
        external_id: "master-global".to_string(),
        image_id: 1,
        raw_path: Some("C:/photos/a.dng".to_string()),
        ..Default::default()
    };
    let copy = LrcatImageRecord {
        external_id: "copy-global".to_string(),
        image_id: 2,
        master_image: Some(1),
        copy_name: Some("Proof".to_string()),
        rating: Some(4),
        color_label: Some("Blue".to_string()),
        pick_status: Some(1),
        ..Default::default()
    };
    let mapped = map_import(
        &[master, copy],
        &[],
        &LrcatKeywordTree::default(),
        &[],
        &LrcatCollectionTree::default(),
        &HashMap::new(),
        &ExistingTrees::default(),
    );
    assert_eq!(mapped.variant_carriers.len(), 2);
    let copy = mapped
        .variant_carriers
        .iter()
        .find(|row| row.kind == "virtual_copy")
        .expect("virtual copy carrier row");
    assert_eq!(copy.label.as_deref(), Some("Proof"));
    assert_eq!(copy.rating, Some(4));
    assert_eq!(copy.color_label.as_deref(), Some("Blue"));
    assert_eq!(copy.pick_status, Some(1));
}
