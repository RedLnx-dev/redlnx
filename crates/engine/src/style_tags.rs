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

//! Auto-generate human-readable tags for a trained style profile.
//!
//! Tags are derived from adjustment values, shooting signature, mask behavior,
//! and camera profile/film simulation — they give photographers an at-a-glance
//! understanding of what a style does.

use redlnx_common::MaskPattern;
use redlnx_common::{
    CameraProfile, DevelopSettings, FilmSimulation, MaskEditingBehavior, MaskType,
    ShootingPreferenceSignature,
};

/// Generate 3-8 descriptive tags for a style profile.
pub fn generate_style_tags(
    adj: &DevelopSettings,
    signature: &ShootingPreferenceSignature,
    mask_behavior: MaskEditingBehavior,
    mask_reliance: f32,
    mask_patterns: &[MaskPattern],
) -> Vec<String> {
    let mut tags = Vec::with_capacity(8);

    // ── Tone character ──────────────────────────────────────────────────────
    if adj.highlights < -25 {
        tags.push("Recovered highlights".to_string());
    } else if adj.highlights > 25 {
        tags.push("Bright highlights".to_string());
    }

    if adj.shadows > 20 {
        tags.push("Lifted shadows".to_string());
    } else if adj.shadows < -20 {
        tags.push("Deep shadows".to_string());
    }

    if adj.contrast > 18 {
        tags.push("Punchy".to_string());
    } else if adj.contrast < -10 {
        tags.push("Flat".to_string());
    }

    if adj.clarity < -5 {
        tags.push("Soft".to_string());
    } else if adj.clarity > 15 {
        tags.push("Crisp".to_string());
    }

    // ── Color character ─────────────────────────────────────────────────────
    if adj.vibrance > 12 {
        tags.push("Vibrant".to_string());
    }
    if adj.saturation < -5 {
        tags.push("Desaturated".to_string());
    } else if adj.saturation > 15 {
        tags.push("Saturated".to_string());
    }
    if adj.dehaze > 8 {
        tags.push("Dehazed".to_string());
    }

    // ── Temperature hint ────────────────────────────────────────────────────
    if adj.temperature > 6500 {
        tags.push("Warm tones".to_string());
    } else if adj.temperature > 0 && adj.temperature < 4500 {
        tags.push("Cool tones".to_string());
    }

    // ── Shooting profile ────────────────────────────────────────────────────
    if signature.sample_count > 0 {
        if signature.tele_focal_pct > 40.0 {
            tags.push("Telephoto".to_string());
        } else if signature.wide_focal_pct > 40.0 {
            tags.push("Wide angle".to_string());
        }
        if signature.high_iso_pct > 40.0 {
            tags.push("High ISO".to_string());
        } else if signature.low_iso_pct > 70.0 {
            tags.push("Low noise".to_string());
        }
        if signature.wide_aperture_pct > 50.0 {
            tags.push("Shallow DOF".to_string());
        }
    }

    // ── Mask behavior ───────────────────────────────────────────────────────
    if mask_reliance > 50.0 {
        tags.push("Mask-heavy".to_string());
    }
    if matches!(mask_behavior, MaskEditingBehavior::MaskFirst) {
        tags.push("Local adjustments".to_string());
    }
    for pattern in mask_patterns {
        if pattern.usage_pct > 20.0 {
            match pattern.mask_type {
                MaskType::Sky => tags.push("Sky work".to_string()),
                MaskType::Subject => tags.push("Subject isolation".to_string()),
                _ => {}
            }
        }
    }

    // ── Camera profile / film simulation ────────────────────────────────────
    if let Some(ref sim) = adj.film_simulation {
        tags.push(format_film_simulation(sim));
    }
    match &adj.camera_profile {
        CameraProfile::AdobeStandard => {} // default, skip
        CameraProfile::Custom(name) if name.to_lowercase().contains("adaptive") => {
            tags.push("Adobe Adaptive".to_string());
        }
        profile => {
            let label = format!("{:?}", profile);
            if !label.starts_with("Adobe") {
                tags.push(label);
            }
        }
    }

    // Deduplicate and cap at 8
    tags.dedup();
    tags.truncate(8);
    tags
}

fn format_film_simulation(sim: &FilmSimulation) -> String {
    match sim {
        FilmSimulation::Provia => "Provia".to_string(),
        FilmSimulation::Velvia => "Velvia".to_string(),
        FilmSimulation::Astia => "Astia".to_string(),
        FilmSimulation::ClassicChrome => "Classic Chrome".to_string(),
        FilmSimulation::ClassicNeg => "Classic Neg".to_string(),
        FilmSimulation::Eterna => "Eterna".to_string(),
        FilmSimulation::EternaBleachBypass => "Eterna Bleach".to_string(),
        FilmSimulation::NostalgicNeg => "Nostalgic Neg".to_string(),
        FilmSimulation::RealaAce => "Reala Ace".to_string(),
        FilmSimulation::Acros => "Acros".to_string(),
        _ => format!("{:?}", sim),
    }
}
