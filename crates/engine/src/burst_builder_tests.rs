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

fn input(id: u128, path: &str, timestamp: f64) -> CullFrameInput {
    CullFrameInput {
        asset_id: Uuid::from_u128(id),
        path: PathBuf::from(path),
        kind: if path.to_ascii_lowercase().ends_with(".raf") {
            "raw".to_string()
        } else {
            "dng".to_string()
        },
        timestamp: Some(timestamp),
        picked: false,
        rejected: false,
        embedding: None,
    }
}

#[test]
fn version_pair_collapses_to_raw_and_records_version_of() {
    let raw = input(1, "/event/DSF001.raf", 100.0);
    let derived = input(2, "/event/DSF001-Migliorato-NR.dng", 100.0);
    let build = build_cull_bursts(&[derived, raw.clone()], 2.0);

    assert_eq!(build.versions_collapsed, 1);
    assert_eq!(build.distinct_frames.len(), 1);
    assert_eq!(build.distinct_frames[0].asset_id, raw.asset_id);
    assert_eq!(
        build.distinct_frames[0].versions[0].version_of,
        raw.asset_id
    );
}

#[test]
fn temporal_burst_of_five_distinct_frames_stays_five() {
    let inputs: Vec<_> = (0..5)
        .map(|index| {
            input(
                index + 1,
                &format!("/event/DSF{index:03}.raf"),
                100.0 + index as f64 * 0.3,
            )
        })
        .collect();
    let build = build_cull_bursts(&inputs, 2.0);

    assert_eq!(build.bursts.len(), 1);
    assert_eq!(build.bursts[0].members.len(), 5);
    assert_eq!(build.versions_collapsed, 0);
}

#[test]
fn derivative_pick_is_attributed_to_its_distinct_frame() {
    let raw = input(1, "/event/DSF001.raf", 100.0);
    let mut derived = input(2, "/event/DSF001-Enhanced-NR.dng", 100.0);
    derived.picked = true;
    let other = input(3, "/event/DSF002.raf", 100.5);
    let build = build_cull_bursts(&[other, derived, raw.clone()], 2.0);

    assert_eq!(build.bursts[0].picked, vec![raw.asset_id]);
    assert_eq!(build.bursts[0].unflagged, vec![Uuid::from_u128(3)]);
}
