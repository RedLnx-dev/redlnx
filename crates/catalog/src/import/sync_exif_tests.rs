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

fn state(lens: Option<&str>, iso: Option<i32>) -> ExifState {
    ExifState {
        lens: lens.map(str::to_string),
        iso,
        ..ExifState::default()
    }
}
#[test]
fn an_empty_lrcat_field_never_erases_the_local_one() {
    let local = state(Some("XF 35mm"), Some(400));

    let resolution = ExifState::resolve(&local, None, &ExifState::default());

    assert!(resolution.write.is_empty());
    assert!(resolution.fields.is_empty());
}
#[test]
fn keywords_add_always_and_remove_only_against_a_baseline() {
    let local = vec!["Places|Milan".to_string(), "Native".to_string()];
    let incoming = vec!["Places|Milan".to_string(), "Portrait".to_string()];

    let (add, remove) = keyword_delta(&local, None, &incoming);
    assert_eq!(add, vec!["Portrait".to_string()]);
    assert!(remove.is_empty(), "no baseline, no removal");

    let base = vec!["Places|Milan".to_string(), "Native".to_string()];
    let (add, remove) = keyword_delta(&local, Some(&base), &incoming);
    assert_eq!(add, vec!["Portrait".to_string()]);
    assert_eq!(remove, vec!["Native".to_string()]);
}
