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

//! User-defined tonal zones: EV intervals with soft transitions and a per-zone
//! chroma amount, evaluated on the EV plane the chroma map reads. An empty set
//! adds no zone term.

use serde::{Deserialize, Serialize};

/// Hard cap shared by the CPU/GPU payloads and the UI. Bounded so the kernels
/// can carry the resolved table by value.
pub const MAX_TONAL_ZONES: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TonalZone {
    /// Stable identity for selection and history.
    pub id: u32,
    pub enabled: bool,
    /// Zone centre in EV, on the chroma map's EV plane.
    pub center_ev: f32,
    /// Plateau half-width in EV (full amount inside `center ± half_width`).
    pub half_width_ev: f32,
    /// Transition half-width in EV: the smooth ramp spans
    /// `[half_width, half_width + transition]` on both sides.
    pub transition_ev: f32,
    /// Chroma scale amount (-1..1) inside the zone.
    pub chroma: f32,
}

impl Default for TonalZone {
    fn default() -> Self {
        Self {
            id: 0,
            enabled: true,
            center_ev: -3.0,
            half_width_ev: 0.8,
            transition_ev: 0.8,
            chroma: 0.0,
        }
    }
}

impl TonalZone {
    /// Explicit behaviour for invalid data: NaN/Inf fall back, widths are
    /// non-negative, chroma is clamped to its domain. Out-of-domain EV is
    /// clamped by the render against the EV window it actually evaluates on.
    pub fn sanitized(&self) -> Self {
        let finite = |value: f32, fallback: f32| {
            if value.is_finite() { value } else { fallback }
        };
        Self {
            id: self.id,
            enabled: self.enabled,
            center_ev: finite(self.center_ev, 0.0),
            half_width_ev: finite(self.half_width_ev, 0.0).max(0.0),
            transition_ev: finite(self.transition_ev, 0.0).max(0.0),
            chroma: finite(self.chroma, 0.0).clamp(-1.0, 1.0),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct TonalZoneSet {
    pub version: u32,
    pub zones: Vec<TonalZone>,
}

impl TonalZoneSet {
    /// Old files (no field) and a set whose zones are all disabled/neutral are
    /// the legacy mode: no zone term, no extra guide.
    pub fn is_active(&self) -> bool {
        self.zones
            .iter()
            .take(MAX_TONAL_ZONES)
            .any(|zone| zone.enabled && zone.chroma.abs() > 1e-4)
    }

    pub fn sanitized(&self) -> Self {
        Self {
            version: self.version,
            zones: self
                .zones
                .iter()
                .take(MAX_TONAL_ZONES)
                .map(TonalZone::sanitized)
                .collect(),
        }
    }
}
