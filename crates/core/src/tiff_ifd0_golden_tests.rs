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

/// Over real files of every brand available, the bounded reader answers what
/// the full extraction chain answers, and answers at all for every TIFF
/// container: a reader returning `None` everywhere would keep parity while
/// losing the speed-up.
#[test]
#[ignore = "requires REDLNX_ORIENTATION_GOLDEN_PATHS"]
fn bounded_orientation_matches_the_full_chain_per_brand() {
    let files = crate::test_support::raw_files_from_env("REDLNX_ORIENTATION_GOLDEN_PATHS");

    let mut answered = 0usize;
    for path in &files {
        let bounded = read_root_short(path, TAG_ORIENTATION);
        let full = crate::raw_processor::RawProcessor::new()
            .extract_exif_metadata(path)
            .orientation;
        let mut magic = [0u8; 4];
        let tiff = std::fs::File::open(path)
            .and_then(|mut file| std::io::Read::read_exact(&mut file, &mut magic))
            .is_ok()
            && matches!(magic, [0x49, 0x49, 0x2A, 0x00] | [0x4D, 0x4D, 0x00, 0x2A]);

        if let Some(bounded) = bounded {
            assert_eq!(
                Some(bounded),
                full,
                "orientation mismatch for {}",
                path.display()
            );
            answered += 1;
        }
        assert!(
            !(tiff && full.is_some() && bounded.is_none()),
            "TIFF container the full chain answers but the bounded reader does not — \
             the tag lives outside the root IFD and this file pays the whole-file read: {}",
            path.display()
        );
        eprintln!(
            "ORIENTATION_GOLDEN file='{}' tiff={tiff} bounded={bounded:?} full={full:?}",
            path.display()
        );
    }

    eprintln!(
        "ORIENTATION_GOLDEN summary files={} bounded_answered={answered} mismatches=0",
        files.len()
    );
}
