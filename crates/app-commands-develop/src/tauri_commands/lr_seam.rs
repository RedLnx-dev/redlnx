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

// SPDX-License-Identifier: AGPL-3.0-only
//
// Seam translation readout: the per-lever report behind the v1 toggle. The
// translation and its classes live in `redlnx_engine::lr_seam`; this command
// serializes the report for the develop UI's labels: (a) translated,
// (b) approximate, (c) passthrough. Read-only.

use redlnx_common::DevelopSettings;
use redlnx_engine::lr_seam::{SeamClass, SeamVersion, translate_for_render};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct SeamLeverPayload {
    pub lever: &'static str,
    /// "translated" (a) | "approximate" (b) | "passthrough" (c).
    pub class: &'static str,
    pub input: f32,
    pub output: f32,
    pub applied: bool,
    pub clamped: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SeamReportPayload {
    /// The seam version applied ("lr-native-v0" | "lr-native-v1").
    pub version: String,
    /// PV < 2012 guard fired: the seam abstained (identity).
    pub abstained: bool,
    pub levers: Vec<SeamLeverPayload>,
}

fn class_token(class: SeamClass) -> &'static str {
    match class {
        SeamClass::Translated => "translated",
        SeamClass::DeclaredApproximate => "approximate",
        SeamClass::Passthrough => "passthrough",
    }
}

/// Dry-run the v1 seam over the current adjustments and return the per-lever
/// class/flag/clamp report for the toggle UI.
#[tauri::command]
pub fn lr_seam_report(adjustments: DevelopSettings) -> SeamReportPayload {
    let (_, report) = translate_for_render(&adjustments, SeamVersion::V1Calibrated);
    SeamReportPayload {
        version: report.version.provenance_tag().to_string(),
        abstained: report.abstained,
        levers: report
            .levers
            .iter()
            .map(|lever| SeamLeverPayload {
                lever: lever.lever,
                class: class_token(lever.class),
                input: lever.input,
                output: lever.output,
                applied: lever.applied,
                clamped: lever.clamped,
            })
            .collect(),
    }
}
