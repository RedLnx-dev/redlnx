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

fn synth_makernote(entries: &[(u16, u16)]) -> Vec<u8> {
    let mut blob = Vec::new();
    blob.extend_from_slice(FUJI_MAKERNOTE_SIGNATURE);
    blob.extend_from_slice(&12u32.to_le_bytes());
    blob.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    for (tag, value) in entries {
        blob.extend_from_slice(&tag.to_le_bytes());
        blob.extend_from_slice(&3u16.to_le_bytes());
        blob.extend_from_slice(&1u32.to_le_bytes());
        blob.extend_from_slice(&value.to_le_bytes());
        blob.extend_from_slice(&[0u8, 0u8]);
    }
    blob.extend_from_slice(&0u32.to_le_bytes());
    blob
}

fn sim_of(entries: &[(u16, u16)]) -> Option<FilmSimulation> {
    parse_fuji_makernote(&synth_makernote(entries), Path::new("synthetic.raf"))
}

#[test]
fn film_mode_table_maps_every_color_simulation() {
    use FilmSimulation::*;
    let cases = [
        (0x000u16, Provia),
        (0x120, Astia),
        (0x200, Velvia),
        (0x400, Velvia),
        (0x500, ProNegStd),
        (0x501, ProNegHi),
        (0x600, ClassicChrome),
        (0x700, Eterna),
        (0x800, ClassicNeg),
        (0x900, EternaBleachBypass),
        (0xa00, NostalgicNeg),
        (0xb00, RealaAce),
    ];
    for (mode, expected) in cases {
        assert_eq!(
            sim_of(&[(TAG_FILM_MODE, mode)]),
            Some(expected),
            "FilmMode {mode:#05x}"
        );
    }
}

#[test]
fn saturation_table_maps_monochrome_and_acros() {
    use FilmSimulation::*;
    let cases = [
        (0x300u16, Monochrome),
        (0x301, MonochromeRed),
        (0x302, MonochromeYellow),
        (0x303, MonochromeGreen),
        (0x310, Sepia),
        (0x500, Acros),
        (0x501, AcrosRed),
        (0x502, AcrosYellow),
        (0x503, AcrosGreen),
    ];
    for (saturation, expected) in cases {
        assert_eq!(
            sim_of(&[(TAG_SATURATION, saturation)]),
            Some(expected),
            "Saturation {saturation:#05x}"
        );
    }
}

#[test]
fn saturation_bw_overrides_film_mode() {
    assert_eq!(
        sim_of(&[(TAG_FILM_MODE, 0x000), (TAG_SATURATION, 0x500)]),
        Some(FilmSimulation::Acros)
    );
}

#[test]
fn missing_signature_yields_none() {
    // Structural failure (not a readable Fuji MakerNote) stays None — the
    // fallback must NOT fabricate Provia for non-Fuji/corrupt blobs.
    let mut blob = synth_makernote(&[(TAG_FILM_MODE, 0x000)]);
    blob[0] = b'X';
    assert_eq!(parse_fuji_makernote(&blob, Path::new("bad.raf")), None);

    let mut malformed = synth_makernote(&[(TAG_FILM_MODE, 0x600)]);
    malformed.truncate(malformed.len() - 4); // missing IFD terminator
    assert_eq!(parse_fuji_makernote(&malformed, Path::new("bad.raf")), None);
    let mut wrong_type = synth_makernote(&[(TAG_FILM_MODE, 0x600)]);
    wrong_type[16..18].copy_from_slice(&4u16.to_le_bytes()); // LONG, not SHORT
    assert_eq!(
        parse_fuji_makernote(&wrong_type, Path::new("bad.raf")),
        Some(FilmSimulation::Provia)
    );
}

// Differential oracle vs exiftool, gated by presence (never green-on-empty).
// REDLNX_RAF_FILMSIM_ORACLE="<path>=<Debug variant>|<path2>=<variant>".
#[test]
fn oracle_paths_match_expected_film_simulation() {
    let Ok(spec) = std::env::var("REDLNX_RAF_FILMSIM_ORACLE") else {
        return;
    };
    for entry in spec.split('|').filter(|entry| !entry.trim().is_empty()) {
        let (path, expected) = entry
            .rsplit_once('=')
            .expect("oracle entry must be <path>=<variant>");
        let actual = read_raf_film_simulation(Path::new(path))
            .map(|sim| format!("{sim:?}"))
            .unwrap_or_else(|| "None".to_string());
        assert_eq!(actual, expected.trim(), "{path}");
    }
}
