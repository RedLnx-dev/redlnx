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

fn broken(dir: &str, name: &str, state: BrokenState) -> (Uuid, String, BrokenState) {
    (Uuid::now_v7(), format!("{dir}/{name}"), state)
}

#[test]
fn a_partial_relocate_leaves_exactly_the_unmatched_remainder() {
    let kept = broken("/moved", "kept.arw", BrokenState::Missing);
    let done_a = broken("/moved", "done-a.arw", BrokenState::Missing);
    let done_b = broken("/gone", "done-b.arw", BrokenState::Missing);
    *MISSING_GROUPS.write().unwrap() =
        group_broken(&[kept.clone(), done_a.clone(), done_b.clone()]);

    forget_missing(&[done_a.0, done_b.0]);

    let groups = MISSING_GROUPS.read().unwrap().clone();
    assert_eq!(groups.len(), 1, "an emptied folder leaves the review");
    assert_eq!(groups[0].directory, "/moved");
    assert_eq!(groups[0].count, 1);
    assert_eq!(groups[0].asset_ids, vec![kept.0]);
    MISSING_GROUPS.write().unwrap().clear();
}
