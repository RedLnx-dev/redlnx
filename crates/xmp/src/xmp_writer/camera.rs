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

//! Camera/profile/upright/film-sim string encoders and RAW-companion lookup.

use redlnx_common::{CameraProfile, DevelopSettings, UprightMode};
use std::path::Path;

/// True when the adjustments plausibly originate from a Fujifilm workflow, so
/// Fuji-only XMP attributes (FilmSimulationStrength, HighlightTone, ShadowTone,
/// FilmColor, FilmSharpness, FilmNoiseReduction, DynamicRange, and the Fuji
/// CameraProfile values) may legitimately be emitted.
///
/// False only with no Fuji evidence at all or positive evidence of a non-Fuji
/// body: Fuji bodies shot without a film simulation keep their attributes,
/// while auto-detect cannot leak them onto Canon/Sony/Nikon sidecars.
pub(crate) fn fuji_intent(adj: &DevelopSettings) -> bool {
    if adj.film_simulation.is_some() {
        return true;
    }
    let make = adj.camera_make.as_deref().map(str::to_lowercase);
    let make_is_fuji = make.as_deref().is_some_and(|m| m.contains("fuji"));
    if make_is_fuji {
        return true;
    }
    let make_is_known_non_fuji = make.is_some() && !make_is_fuji;
    redlnx_common::profile_brand(&adj.camera_profile) == "Fujifilm" && !make_is_known_non_fuji
}

/// CameraProfile value for the sidecar. A Fuji profile on a non-Fuji image
/// (an auto-detect error) falls back to the neutral cross-maker default.
pub(crate) fn camera_profile_value(adj: &DevelopSettings) -> String {
    if let Some((profile, name)) = &adj.camera_profile_source
        && profile == &adj.camera_profile
    {
        return name.clone();
    }
    if redlnx_common::profile_brand(&adj.camera_profile) == "Fujifilm" && !fuji_intent(adj) {
        return "Adobe Standard".to_string();
    }
    encode_camera_profile(&adj.camera_profile)
}

/// The canonical name of a camera profile: both the sidecar's
/// `crs:CameraProfile` value and the `ProfileName` tag inside the matching
/// `.dcp`. Public because pairing an imported camera-matched profile with a
/// photo's simulation reads that tag; a second copy of these names would let
/// the dropdown and the sidecar drift apart.
pub fn encode_camera_profile(profile: &CameraProfile) -> String {
    match profile {
        CameraProfile::AdobeStandard => "Adobe Standard".to_string(),
        CameraProfile::AdobeColor => "Adobe Color".to_string(),
        CameraProfile::AdobeMonochrome => "Adobe Monochrome".to_string(),
        CameraProfile::AdobeClear => "Adobe Clear".to_string(),
        CameraProfile::AdobeDeep => "Adobe Deep".to_string(),
        CameraProfile::AdobePortrait => "Adobe Portrait".to_string(),
        CameraProfile::AdobeLandscape => "Adobe Landscape".to_string(),
        CameraProfile::AdobeNeutral => "Adobe Neutral".to_string(),
        CameraProfile::AdobeVivid => "Adobe Vivid".to_string(),
        CameraProfile::CanonStandard => "Camera Standard".to_string(),
        CameraProfile::CanonPortrait => "Camera Portrait".to_string(),
        CameraProfile::CanonLandscape => "Camera Landscape".to_string(),
        CameraProfile::CanonNeutral => "Camera Neutral".to_string(),
        CameraProfile::CanonFaithful => "Camera Faithful".to_string(),
        CameraProfile::CanonMonochrome => "Camera Monochrome".to_string(),
        CameraProfile::CanonUserDefined => "Camera User Defined".to_string(),
        CameraProfile::NikonStandard => "Camera Standard".to_string(),
        CameraProfile::NikonPortrait => "Camera Portrait".to_string(),
        CameraProfile::NikonLandscape => "Camera Landscape".to_string(),
        CameraProfile::NikonNeutral => "Camera Neutral".to_string(),
        CameraProfile::NikonVivid => "Camera Vivid".to_string(),
        CameraProfile::NikonMonochrome => "Camera Monochrome".to_string(),
        CameraProfile::NikonFlat => "Camera Flat".to_string(),
        CameraProfile::NikonDeepTone => "Camera Deep Tone".to_string(),
        CameraProfile::SonyStandard => "Camera Standard".to_string(),
        CameraProfile::SonyPortrait => "Camera Portrait".to_string(),
        CameraProfile::SonyLandscape => "Camera Landscape".to_string(),
        CameraProfile::SonyVivid => "Camera Vivid".to_string(),
        CameraProfile::SonyNeutral => "Camera Neutral".to_string(),
        CameraProfile::SonyClear => "Camera Clear".to_string(),
        CameraProfile::SonyDeep => "Camera Deep".to_string(),
        CameraProfile::SonyLight => "Camera Light".to_string(),
        CameraProfile::SonyMonochrome => "Camera Monochrome".to_string(),
        CameraProfile::SonyNightScene => "Camera Night Scene".to_string(),
        CameraProfile::SonyAutumnLeaves => "Camera Autumn Leaves".to_string(),
        CameraProfile::SonyBlackWhite => "Camera B&W".to_string(),
        CameraProfile::SonySepia => "Camera Sepia".to_string(),
        CameraProfile::LeicaStandard
        | CameraProfile::PanasonicStandard
        | CameraProfile::OlympusStandard => "Camera Standard".to_string(),
        CameraProfile::LeicaVivid | CameraProfile::PanasonicVivid | CameraProfile::OlympusVivid => {
            "Camera Vivid".to_string()
        }
        CameraProfile::LeicaNatural
        | CameraProfile::PanasonicNatural
        | CameraProfile::OlympusNatural => "Camera Natural".to_string(),
        CameraProfile::LeicaMonochrome | CameraProfile::PanasonicMonochrome => {
            "Camera Monochrome".to_string()
        }
        CameraProfile::LeicaMonochromeHC => "Camera Monochrome HC".to_string(),
        CameraProfile::PanasonicLMonochrome => "Camera L.Monochrome".to_string(),
        CameraProfile::PanasonicLMonochromeD => "Camera L.Monochrome D".to_string(),
        CameraProfile::PanasonicCinelikeD => "Camera Cinelike D".to_string(),
        CameraProfile::PanasonicCinelikeV => "Camera Cinelike V".to_string(),
        CameraProfile::OlympusPortrait => "Camera Portrait".to_string(),
        CameraProfile::OlympusMonotone => "Camera Monotone".to_string(),
        CameraProfile::OlympusColorCreator => "Camera Color Creator".to_string(),
        CameraProfile::OlympusEPortrait => "Camera e-Portrait".to_string(),
        CameraProfile::OlympusMovie => "Camera Movie".to_string(),
        CameraProfile::FujifilmProvia => "Camera PROVIA/Standard".to_string(),
        CameraProfile::FujifilmVelvia => "Camera Velvia/Vivid".to_string(),
        CameraProfile::FujifilmAstia => "Camera ASTIA/Soft".to_string(),
        CameraProfile::FujifilmClassicChrome => "Camera CLASSIC CHROME".to_string(),
        CameraProfile::FujifilmClassicNeg => "Camera CLASSIC Neg".to_string(),
        CameraProfile::FujifilmProNegHi => "Camera PRO Neg. Hi".to_string(),
        CameraProfile::FujifilmProNegStd => "Camera PRO Neg. Std".to_string(),
        CameraProfile::FujifilmMonochrome => "Camera Monochrome".to_string(),
        CameraProfile::FujifilmMonochromeYe => "Camera Monochrome + Ye Filter".to_string(),
        CameraProfile::FujifilmMonochromeR => "Camera Monochrome + R Filter".to_string(),
        CameraProfile::FujifilmMonochromeG => "Camera Monochrome + G Filter".to_string(),
        CameraProfile::FujifilmSepia => "Sepia".to_string(),
        CameraProfile::FujifilmAcros => "Camera ACROS".to_string(),
        CameraProfile::FujifilmAcrosYe => "Camera ACROS + Ye Filter".to_string(),
        CameraProfile::FujifilmAcrosR => "Camera ACROS + R Filter".to_string(),
        CameraProfile::FujifilmAcrosG => "Camera ACROS + G Filter".to_string(),
        CameraProfile::FujifilmEterna => "Camera ETERNA/Cinema".to_string(),
        CameraProfile::FujifilmEternaBleachBypass => "Camera ETERNA Bleach Bypass".to_string(),
        CameraProfile::FujifilmNostalgicNeg => "Camera NOSTALGIC Neg".to_string(),
        CameraProfile::FujifilmRealaAce => "Camera REALA ACE v2".to_string(),
        // RedLnx-native B&W writes its own name so the sidecar round-trips;
        // maker monochrome strings ("Camera Monochrome") stay with their makers.
        CameraProfile::ColorlessLnx => "ColorlessLnx".to_string(),
        CameraProfile::Embedded => "Embedded".to_string(),
        CameraProfile::Custom(s) => s.clone(),
    }
}

/// Convert upright mode to string.
pub(crate) fn encode_upright_mode(mode: &UprightMode) -> String {
    match mode {
        UprightMode::Off => "Off".to_string(),
        UprightMode::Auto => "Auto".to_string(),
        UprightMode::Level => "Level".to_string(),
        UprightMode::Vertical => "Vertical".to_string(),
        UprightMode::Full => "Full".to_string(),
        UprightMode::Guided => "Guided".to_string(),
        UprightMode::Manual => "Manual".to_string(),
    }
}

/// Convert film simulation to string.
pub(crate) fn film_simulation_to_string(sim: &redlnx_common::FilmSimulation) -> String {
    use redlnx_common::FilmSimulation;
    match sim {
        FilmSimulation::Provia => "Provia / Standard".to_string(),
        FilmSimulation::Velvia => "Velvia / Vivid".to_string(),
        FilmSimulation::Astia => "Astia / Soft".to_string(),
        FilmSimulation::ClassicChrome => "Classic Chrome".to_string(),
        FilmSimulation::ClassicNeg => "Classic Neg".to_string(),
        FilmSimulation::ProNegHi => "PRO Neg. Hi".to_string(),
        FilmSimulation::ProNegStd => "PRO Neg. Std".to_string(),
        FilmSimulation::Acros => "Acros".to_string(),
        FilmSimulation::AcrosYe | FilmSimulation::AcrosYellow => "Acros + Ye Filter".to_string(),
        FilmSimulation::AcrosR | FilmSimulation::AcrosRed => "Acros + R Filter".to_string(),
        FilmSimulation::AcrosG | FilmSimulation::AcrosGreen => "Acros + G Filter".to_string(),
        FilmSimulation::Eterna => "Eterna / Cinema".to_string(),
        FilmSimulation::EternaBleachBypass => "Eterna Bleach Bypass".to_string(),
        FilmSimulation::NostalgicNeg => "Nostalgic Neg".to_string(),
        FilmSimulation::RealaAce => "REALA ACE".to_string(),
        FilmSimulation::Sepia => "Sepia".to_string(),
        FilmSimulation::Monochrome => "Monochrome".to_string(),
        FilmSimulation::MonochromeYellow => "Monochrome + Ye Filter".to_string(),
        FilmSimulation::MonochromeRed => "Monochrome + R Filter".to_string(),
        FilmSimulation::MonochromeGreen => "Monochrome + G Filter".to_string(),
    }
}

/// Encode camera make/model info.
pub(crate) fn encode_camera_info(adj: &DevelopSettings) -> String {
    let mut info = String::new();

    if let Some(ref make) = adj.camera_make {
        info.push_str(&format!(r#"<tiff:Make>{}</tiff:Make>"#, make));
    }
    if let Some(ref model) = adj.camera_model {
        info.push_str(&format!(r#"<tiff:Model>{}</tiff:Model>"#, model));
    }

    info
}

pub(crate) fn is_monochrome_adjustments(adj: &DevelopSettings) -> bool {
    adj.convert_to_grayscale
        || matches!(
            adj.camera_profile,
            CameraProfile::CanonMonochrome
                | CameraProfile::NikonMonochrome
                | CameraProfile::SonyMonochrome
                | CameraProfile::FujifilmMonochrome
                | CameraProfile::FujifilmMonochromeYe
                | CameraProfile::FujifilmMonochromeR
                | CameraProfile::FujifilmMonochromeG
                | CameraProfile::FujifilmAcros
                | CameraProfile::FujifilmAcrosYe
                | CameraProfile::FujifilmAcrosR
                | CameraProfile::FujifilmAcrosG
        )
        || matches!(
            adj.film_simulation,
            Some(
                redlnx_common::FilmSimulation::Acros
                    | redlnx_common::FilmSimulation::AcrosYe
                    | redlnx_common::FilmSimulation::AcrosR
                    | redlnx_common::FilmSimulation::AcrosG
                    | redlnx_common::FilmSimulation::Monochrome
                    | redlnx_common::FilmSimulation::MonochromeYellow
                    | redlnx_common::FilmSimulation::MonochromeRed
                    | redlnx_common::FilmSimulation::MonochromeGreen
            )
        )
}

/// Known RAW container extensions, in priority order. Both cases are listed so
/// uppercase wins when both casings coexist on a case-sensitive filesystem.
/// DNG comes last: a camera RAW of the same name owns the plain sidecar
/// (`redlnx_core::files`).
const RAW_EXTENSIONS: &[&str] = &[
    "ARW", "arw", "RAF", "raf", "NEF", "nef", "CR2", "cr2", "CR3", "cr3", "RW2", "rw2", "PEF",
    "pef", "ORF", "orf", "SRW", "srw", "X3F", "x3f", "RAW", "raw", "3FR", "3fr", "IIQ", "iiq",
    "NRW", "nrw", "ERF", "erf", "MEF", "mef", "MOS", "mos", "MRW", "mrw", "DNG", "dng",
];

/// Priority rank of an extension within `RAW_EXTENSIONS`, or `None` when it is
/// not a known RAW container. Membership is case-insensitive (`.RAF`, `.raf`,
/// `.Raf` are all Fuji RAWs); the rank prefers an exact-case hit, else the
/// first case-insensitive match.
fn ext_priority(ext: &str) -> Option<usize> {
    RAW_EXTENSIONS.iter().position(|e| *e == ext).or_else(|| {
        RAW_EXTENSIONS
            .iter()
            .position(|e| e.eq_ignore_ascii_case(ext))
    })
}

/// Choose the RAW companion from real directory entry names given the XMP stem.
/// Pure (no filesystem access), so it does not depend on the host's case
/// behaviour. Exact stem match, or the whole name for a sidecar named after
/// its photo (`IMG.dng.xmp`); the lowest `RAW_EXTENSIONS` priority wins,
/// then the name. Returns the entry's real name, never a reconstructed one.
fn pick_raw_companion(stem: &str, entries: impl Iterator<Item = String>) -> Option<String> {
    entries
        .filter_map(|name| {
            let path = Path::new(&name);
            if path.file_stem()?.to_str()? != stem && !name.eq_ignore_ascii_case(stem) {
                return None;
            }
            let prio = ext_priority(path.extension()?.to_str()?)?;
            Some((prio, name))
        })
        .min_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)))
        .map(|(_, name)| name)
}

/// Find the RAW companion file for an XMP path, returning its real on-disk file
/// name. Looks in the same directory for a file with the same stem and a known
/// RAW extension. The directory is enumerated because on case-insensitive
/// filesystems (NTFS) `exists()` on a guessed `stem.EXT` echoes the guessed
/// casing, not the one on disk.
pub(crate) fn find_raw_filename_for_xmp(xmp_path: &Path) -> Option<String> {
    let parent = xmp_path.parent()?;
    let stem = xmp_path.file_stem()?.to_str()?;

    let entries = std::fs::read_dir(parent)
        .ok()?
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| entry.file_name().into_string().ok());

    pick_raw_companion(stem, entries)
}
