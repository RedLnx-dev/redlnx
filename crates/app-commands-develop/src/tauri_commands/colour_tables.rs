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
// What is colouring this photo. Three sources can put a 3D colour table on a
// develop frame, composed in one order at the display-referred seam: camera
// look, then the extracted look, then the pinned pack.
//
// Published by the render that composed the stack: a later recomputation
// would read the session as it is then, not the frame on screen. Provisional
// frames publish nothing, since they render before the scene the extracted
// look is keyed on is classified.
//
// A table at zero weight moves no pixels and gets no row, the same test as
// `PostLut::is_engaged`.

use std::sync::Mutex;

use redlnx_common::DevelopSettings;
use redlnx_render::PostLut;
use serde::Serialize;
use tauri::State;

use crate::state::AppState;
use crate::tauri_commands::look_packs::ActivePackLook;
use crate::tauri_commands::mood_look::LoadedLook;

/// Where a table came from: one name ("Portra 400") can come from RedLnx, a
/// community pack or the user's own extraction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ColourTableOrigin {
    /// A look from the downloaded camera-look pack, selected by the camera
    /// profile or by the film simulation the body recorded.
    CameraLook,
    /// The photographer's own extracted look (`alter_ego.json` + its cubes).
    ExtractedStyle,
    /// A look from a pack RedLnx ships.
    BundledPack,
    /// A look from a pack the user put in their own packs directory.
    UserPack,
    /// A cube that arrived with a style the user imported.
    ImportedStyle,
}

/// One table that will grade this frame, in apply order.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ColourTable {
    pub origin: ColourTableOrigin,
    /// What the table IS: a camera-look id, a film name, the look key the
    /// photo's scene resolved to.
    pub label: String,
    /// Where the cube came from: the entry file or the document that carries it.
    pub source: String,
    /// Blend weight as applied, `(0, 1]`.
    pub weight: f32,
}

/// The tables of one rendered frame, named by the photo they belong to: a
/// readout that outlived its photo is dropped, not shown.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ColourTableReadout {
    pub photo_id: String,
    pub tables: Vec<ColourTable>,
}

/// The published readout of the last settled develop frame.
#[derive(Default)]
pub struct ColourTableState(Mutex<Option<ColourTableReadout>>);

impl ColourTableState {
    pub fn publish(&self, readout: ColourTableReadout) {
        if let Ok(mut slot) = self.0.lock() {
            *slot = Some(readout);
        }
    }

    pub fn snapshot(&self) -> Option<ColourTableReadout> {
        self.0.lock().ok().and_then(|slot| slot.clone())
    }
}

/// The colour tables of the develop frame on screen, or `None` before the
/// first settled frame of a photo.
#[tauri::command]
pub fn active_colour_tables(state: State<'_, AppState>) -> Option<ColourTableReadout> {
    state.colour_tables.snapshot()
}

/// The stack `render_session_looks::preview_post_luts` composes, described
/// instead of resolved: same four inputs, same branches, same order. Keep the
/// two in step.
pub(crate) fn describe_colour_tables(
    adjustments: &DevelopSettings,
    camera_look: Option<&PostLut>,
    look: Option<&LoadedLook>,
    scene: Option<&(String, Option<String>)>,
    active_pack: Option<&ActivePackLook>,
) -> Vec<ColourTable> {
    let mut tables = Vec::new();
    if let Some(camera_look) = camera_look {
        tables.extend(camera_look_row(adjustments, camera_look.weight));
    }
    if let (Some(look), Some((scene, phase))) = (look, scene) {
        tables.extend(extracted_look_row(look, phase.as_deref(), scene));
    }
    if let Some(active) = active_pack {
        tables.extend(engaged(ColourTable {
            origin: active.origin,
            label: active.label.clone(),
            source: active.source.clone(),
            weight: active.intensity,
        }));
    }
    tables
}

/// One line naming the stack. `"none"` rather than empty: an absent line and
/// an empty stack must not read the same.
pub(crate) fn summary_line(tables: &[ColourTable]) -> String {
    if tables.is_empty() {
        return "none".to_string();
    }
    tables
        .iter()
        .map(|table| {
            format!(
                "{}:{}@{:.2}",
                origin_token(table.origin),
                table.label,
                table.weight
            )
        })
        .collect::<Vec<_>>()
        .join(" > ")
}

pub(crate) const fn origin_token(origin: ColourTableOrigin) -> &'static str {
    match origin {
        ColourTableOrigin::CameraLook => "camera-look",
        ColourTableOrigin::ExtractedStyle => "extracted-style",
        ColourTableOrigin::BundledPack => "bundled-pack",
        ColourTableOrigin::UserPack => "user-pack",
        ColourTableOrigin::ImportedStyle => "imported-style",
    }
}

/// A table that cannot move a pixel is not a table the user is looking at.
fn engaged(table: ColourTable) -> Option<ColourTable> {
    (table.weight.clamp(0.0, 1.0) > 0.0).then_some(table)
}

/// Read off the prepared adjustments, which `prepare_camera_look` already
/// rewrote with the look's own id, so nothing is resolved twice.
fn camera_look_row(adjustments: &DevelopSettings, weight: f32) -> Option<ColourTable> {
    let descriptor = redlnx_app::camera_looks::prepared_camera_look(adjustments)?;
    engaged(ColourTable {
        origin: ColourTableOrigin::CameraLook,
        // Pack and entry, not the absolute path: just as unique, keeps the home
        // directory off screen and needs no data-dir resolution per frame.
        label: descriptor.id.to_string(),
        source: format!(
            "{}/{}",
            redlnx_app::camera_looks::CAMERA_LOOKS_PACK_DIR,
            descriptor.file
        ),
        weight,
    })
}

fn extracted_look_row(look: &LoadedLook, phase: Option<&str>, event: &str) -> Option<ColourTable> {
    let (key, layer) = look.active_layer(phase, event)?;
    engaged(ColourTable {
        origin: ColourTableOrigin::ExtractedStyle,
        label: key,
        source: look.source_path.clone(),
        weight: layer.weight,
    })
}
