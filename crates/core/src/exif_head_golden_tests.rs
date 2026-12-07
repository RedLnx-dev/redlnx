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
use redlnx_common::ExifMetadata;
use std::path::PathBuf;

/// Equivalence is what makes the head-bounded read legitimate, and counting
/// fields is not equivalence: the door must return the same `ExifMetadata`,
/// value by value including `raw_tags`, as the whole-file read it replaces. The
/// file that declines the head must come back from the full read intact — silent
/// degradation to rawler is the failure this chain would otherwise hide.
/// Env-gated: the RAW assets are per-box and gitignored.
#[test]
#[ignore = "requires REDLNX_EXIF_GOLDEN_PATHS"]
fn head_bounded_exif_matches_the_full_read_field_by_field() {
    let files = golden_files();
    let processor = crate::raw_processor::RawProcessor::new();

    let mut tiff_containers = 0usize;
    let mut head_resolved = 0usize;
    let mut mismatches: Vec<String> = Vec::new();

    for path in &files {
        let full = processor.extract_exif_metadata_full_head(path);
        let door = processor.extract_exif_metadata(path);
        let head = crate::exif_normalizer::extract_normalized_head(path).is_some();
        let tiff = is_tiff_head(path);
        tiff_containers += usize::from(tiff);
        head_resolved += usize::from(head);

        mismatches.extend(
            differences(&door, &full)
                .into_iter()
                .map(|difference| format!("{}: {difference}", path.display())),
        );
        assert!(
            !tiff || head || full.make.is_some() || !full.raw_tags.is_empty(),
            "TIFF container the head declines came back empty from the full read: {}",
            path.display()
        );
        eprintln!(
            "EXIF_HEAD_GOLDEN file='{}' tiff={tiff} head={head}",
            path.display()
        );
    }

    eprintln!(
        "EXIF_HEAD_GOLDEN summary files={} tiff={tiff_containers} head_resolved={head_resolved} \
         mismatches={}",
        files.len(),
        mismatches.len()
    );
    assert!(
        mismatches.is_empty(),
        "field-by-field mismatches between the bounded door and the full read:\n{}",
        mismatches.join("\n")
    );
    // A head reader that always declined would keep equivalence perfectly and
    // hand the whole speed-up back. 25 of the 26 TIFF containers in `tests/wb`
    // resolve from the head, so a floor of three quarters still has teeth.
    assert!(
        head_resolved * 4 >= tiff_containers * 3,
        "only {head_resolved} of {tiff_containers} TIFF containers resolved from the head"
    );
}

/// The batch paths take their `features.exif` from the oriented decode, which
/// extracts once and hands the value over. A variant that narrowed to the
/// orientation tag, or skipped the embedded-recovery link, would degrade cull,
/// semantic and genre features with nothing red anywhere.
/// Env-gated on the same per-box RAW assets as the golden above.
#[test]
#[ignore = "requires REDLNX_EXIF_GOLDEN_PATHS"]
fn the_oriented_decode_hands_back_the_canonical_exif() {
    let processor = crate::raw_processor::RawProcessor::new();
    let mut mismatches: Vec<String> = Vec::new();
    let mut compared = 0usize;

    for path in &golden_files() {
        let Ok((_, handed)) = processor.load_raw_oriented_with_exif(path) else {
            continue;
        };
        compared += 1;
        mismatches.extend(
            differences(&handed, &processor.extract_exif_metadata(path))
                .into_iter()
                .map(|difference| format!("{}: {difference}", path.display())),
        );
    }

    eprintln!(
        "EXIF_HANDOVER_GOLDEN compared={compared} mismatches={}",
        mismatches.len()
    );
    assert!(compared > 0, "no golden file decoded");
    assert!(
        mismatches.is_empty(),
        "field-by-field mismatches between the oriented decode and a separate extraction:\n{}",
        mismatches.join("\n")
    );
}

/// Every field of `ExifMetadata`, named, so a red gate says which value moved.
/// The last check catches a field added to the struct after this list.
fn differences(left: &ExifMetadata, right: &ExifMetadata) -> Vec<String> {
    let mut out = Vec::new();
    let scalars = [
        ("make", debug(&left.make), debug(&right.make)),
        ("model", debug(&left.model), debug(&right.model)),
        ("lens", debug(&left.lens), debug(&right.lens)),
        ("lens_make", debug(&left.lens_make), debug(&right.lens_make)),
        ("artist", debug(&left.artist), debug(&right.artist)),
        ("copyright", debug(&left.copyright), debug(&right.copyright)),
        (
            "focal_length",
            debug(&left.focal_length),
            debug(&right.focal_length),
        ),
        ("aperture", debug(&left.aperture), debug(&right.aperture)),
        (
            "shutter_speed",
            debug(&left.shutter_speed),
            debug(&right.shutter_speed),
        ),
        ("iso", debug(&left.iso), debug(&right.iso)),
        (
            "date_taken",
            debug(&left.date_taken),
            debug(&right.date_taken),
        ),
        (
            "exposure_compensation",
            debug(&left.exposure_compensation),
            debug(&right.exposure_compensation),
        ),
        ("flash", debug(&left.flash), debug(&right.flash)),
        (
            "metering_mode",
            debug(&left.metering_mode),
            debug(&right.metering_mode),
        ),
        (
            "white_balance",
            debug(&left.white_balance),
            debug(&right.white_balance),
        ),
        ("gps", debug(&left.gps), debug(&right.gps)),
        (
            "gps_altitude_meters",
            debug(&left.gps_altitude_meters),
            debug(&right.gps_altitude_meters),
        ),
        (
            "orientation",
            debug(&left.orientation),
            debug(&right.orientation),
        ),
        ("software", debug(&left.software), debug(&right.software)),
        (
            "raw_format",
            debug(&left.raw_format),
            debug(&right.raw_format),
        ),
    ];
    for (field, left_value, right_value) in scalars {
        if left_value != right_value {
            out.push(format!("{field}: {left_value} vs {right_value}"));
        }
    }

    for (key, right_value) in &right.raw_tags {
        match left.raw_tags.get(key) {
            Some(left_value) if left_value == right_value => {}
            Some(left_value) => out.push(format!(
                "raw_tags[{key}]: {left_value:?} vs {right_value:?}"
            )),
            None => out.push(format!(
                "raw_tags[{key}]: absent on the left, right has {right_value:?}"
            )),
        }
    }
    for key in left.raw_tags.keys() {
        if !right.raw_tags.contains_key(key) {
            out.push(format!("raw_tags[{key}]: present on the left only"));
        }
    }

    if out.is_empty() && left != right {
        out.push("differs in a field this comparison does not name".to_string());
    }
    out
}

fn debug(value: &impl std::fmt::Debug) -> String {
    format!("{value:?}")
}

fn is_tiff_head(path: &Path) -> bool {
    let mut signature = [0u8; 4];
    std::fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut signature))
        .is_ok()
        && is_tiff_container(&signature)
}

fn golden_files() -> Vec<PathBuf> {
    crate::test_support::raw_files_from_env("REDLNX_EXIF_GOLDEN_PATHS")
}
