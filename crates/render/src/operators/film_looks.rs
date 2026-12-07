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

//! Fuji film simulations measured from the camera's own renderings of the same
//! RAWs (`assets/film-looks/*.dcp`): a LookTable and
//! a tone curve per simulation, bound above the common base exactly like a
//! selected DCP's look, so they run on the existing display-seam operator on CPU
//! and GPU. A measured look carries its whole tone, so it replaces the native
//! preset and never stacks on Standard. Sepia, whose toning a HSV table cannot
//! put on neutrals, and rendered sources keep the native preset.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use redlnx_common::{CameraProfile, DcpHsvTable, DcpLook, DevelopSettings, FilmSimulation};

use super::film_simulation::effective_simulation;

const LOOKS: [(&str, &[u8]); 19] = [
    (
        "provia",
        include_bytes!("../../assets/film-looks/provia.dcp"),
    ),
    (
        "velvia",
        include_bytes!("../../assets/film-looks/velvia.dcp"),
    ),
    ("astia", include_bytes!("../../assets/film-looks/astia.dcp")),
    (
        "classic-chrome",
        include_bytes!("../../assets/film-looks/classic-chrome.dcp"),
    ),
    (
        "pro-neg-hi",
        include_bytes!("../../assets/film-looks/pro-neg-hi.dcp"),
    ),
    (
        "pro-neg-std",
        include_bytes!("../../assets/film-looks/pro-neg-std.dcp"),
    ),
    (
        "classic-neg",
        include_bytes!("../../assets/film-looks/classic-neg.dcp"),
    ),
    (
        "eterna",
        include_bytes!("../../assets/film-looks/eterna.dcp"),
    ),
    (
        "eterna-bleach-bypass",
        include_bytes!("../../assets/film-looks/eterna-bleach-bypass.dcp"),
    ),
    (
        "nostalgic-neg",
        include_bytes!("../../assets/film-looks/nostalgic-neg.dcp"),
    ),
    (
        "reala-ace",
        include_bytes!("../../assets/film-looks/reala-ace.dcp"),
    ),
    ("acros", include_bytes!("../../assets/film-looks/acros.dcp")),
    (
        "acros-ye",
        include_bytes!("../../assets/film-looks/acros-ye.dcp"),
    ),
    (
        "acros-r",
        include_bytes!("../../assets/film-looks/acros-r.dcp"),
    ),
    (
        "acros-g",
        include_bytes!("../../assets/film-looks/acros-g.dcp"),
    ),
    (
        "monochrome",
        include_bytes!("../../assets/film-looks/monochrome.dcp"),
    ),
    (
        "monochrome-ye",
        include_bytes!("../../assets/film-looks/monochrome-ye.dcp"),
    ),
    (
        "monochrome-r",
        include_bytes!("../../assets/film-looks/monochrome-r.dcp"),
    ),
    (
        "monochrome-g",
        include_bytes!("../../assets/film-looks/monochrome-g.dcp"),
    ),
];

fn index(sim: FilmSimulation) -> Option<usize> {
    use FilmSimulation::*;
    let name = match sim {
        Provia => "provia",
        Velvia => "velvia",
        Astia => "astia",
        ClassicChrome => "classic-chrome",
        ProNegHi => "pro-neg-hi",
        ProNegStd => "pro-neg-std",
        ClassicNeg => "classic-neg",
        Eterna => "eterna",
        EternaBleachBypass => "eterna-bleach-bypass",
        NostalgicNeg => "nostalgic-neg",
        RealaAce => "reala-ace",
        Acros => "acros",
        AcrosYellow | AcrosYe => "acros-ye",
        AcrosRed | AcrosR => "acros-r",
        AcrosGreen | AcrosG => "acros-g",
        Monochrome => "monochrome",
        MonochromeYellow => "monochrome-ye",
        MonochromeRed => "monochrome-r",
        MonochromeGreen => "monochrome-g",
        Sepia => return None,
    };
    LOOKS.iter().position(|(n, _)| *n == name)
}

/// The measured look a develop's film simulation resolves to, at its strength.
/// A `Custom` profile already names its rendering (an imported DCP, a camera
/// look, or a look this binding resolved), so it never takes one.
pub fn for_adjustments(adj: &DevelopSettings) -> Option<Arc<DcpLook>> {
    if adj.rendered_source || matches!(adj.camera_profile, CameraProfile::Custom(_)) {
        return None;
    }
    look(
        index(effective_simulation(adj)?)?,
        adj.film_simulation_strength,
    )
}

/// Parsed and strength-scaled looks, by look index and strength.
type LookCache = Mutex<HashMap<(usize, i32), Arc<DcpLook>>>;

fn look(index: usize, strength: i32) -> Option<Arc<DcpLook>> {
    static CACHE: OnceLock<LookCache> = OnceLock::new();
    let strength = strength.clamp(-100, 100);
    let cache = CACHE.get_or_init(Default::default);
    if let Some(found) = cache.lock().ok()?.get(&(index, strength)) {
        return Some(found.clone());
    }
    let full = match redlnx_core::raw_processor::parse_dcp_profile(LOOKS[index].1) {
        Ok(profile) => profile.look,
        Err(error) => {
            tracing::warn!(%error, look = LOOKS[index].0, "measured film look rejected");
            return None;
        }
    };
    // The native preset's strength law: 0 is the full look, -100 half, +100 1.5x.
    let intensity = 1.0 + strength as f32 / 200.0;
    let scaled = if strength == 0 {
        full
    } else {
        Arc::new(scale(&full, intensity))
    };
    cache.lock().ok()?.insert((index, strength), scaled.clone());
    Some(scaled)
}

/// The look moved `intensity` of the way from identity: table entries and curve
/// knots interpolate (or extrapolate) toward their identity values.
fn scale(look: &DcpLook, intensity: f32) -> DcpLook {
    let table = look.table.as_ref().map(|table| DcpHsvTable {
        entries: table
            .entries
            .iter()
            .map(|[hue, sat, val]| {
                [
                    hue * intensity,
                    (1.0 + (sat - 1.0) * intensity).max(0.0),
                    (1.0 + (val - 1.0) * intensity).max(0.0),
                ]
            })
            .collect(),
        ..table.clone()
    });
    let mut floor = 0.0f32;
    let tone_curve = look
        .tone_curve
        .iter()
        .map(|[x, y]| {
            floor = (x + (y - x) * intensity).clamp(floor, 1.0);
            [*x, floor]
        })
        .collect();
    DcpLook { table, tone_curve }
}
