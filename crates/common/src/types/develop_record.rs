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

//! What the machine's writers (the Auto, a style, a paste, a set match) left
//! on a develop's levers. A reader sets the levers against it: one still on
//! its writer's value was accepted, one moved since is the photographer's
//! correction. Nothing is recorded while a lever moves.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{ColoristSettings, HslPerceptual};

/// The Perceptual and Colorist sets, which no lever names.
pub type ColourSets = (HslPerceptual, ColoristSettings);

/// Who wrote a set of levers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Writer {
    /// The Develop's Auto: the version of its decision and the translation
    /// seam it ran on, so its levers are read only against that decision.
    Auto {
        version: u32,
        seam: String,
        /// The Personal Base's edit and learned correction landed on top of
        /// the Auto's values (engine `learned_correction::over_auto`); a write
        /// of the Auto alone carries neither.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        personal: bool,
    },
    /// A style's prediction: the pack, the hash of its content, the profile
    /// behind it, the seam of its levers and the verdict's confidence.
    Style {
        pack_id: String,
        pack_hash: String,
        model_id: String,
        seam_version: String,
        confidence: f32,
    },
    Paste,
    SetMatch,
}

/// One writer's levers: lever key to the value it left.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordWrite {
    pub by: Writer,
    /// Batch and wall-clock (RFC3339) of the commit; a plan has neither.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ts: Option<String>,
    pub levers: BTreeMap<String, f32>,
    /// The colour sets as the writer left them, when it wrote them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<ColourSets>,
    /// On a style's write: what the style's learned correction and the job's
    /// corrections added to the style's own value, on the levers they moved;
    /// on the Auto's write over the Personal Base, what that style's learned
    /// correction added on top of the Auto's value and the style's edit. The
    /// photographer's correction of a lever is read against the value written
    /// less this.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub shift: BTreeMap<String, f32>,
    /// On a style's write: the photo's light as the style's light answer read
    /// it, so a correction of the light can be learned against it without
    /// opening the photo again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light: Option<WrittenLight>,
}

/// The light columns a style's light answer reads on a photo (engine
/// `light_offset_row`), with the version of the light measures they are
/// built on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WrittenLight {
    pub version: u32,
    pub row: Vec<f32>,
}

/// The writes a develop carries, oldest first; a lever is in one at most.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct DevelopRecord {
    pub writes: Vec<RecordWrite>,
}

impl DevelopRecord {
    /// Records `levers` as `by`'s. A lever belongs to its last writer: the
    /// earlier writes lose these keys, and one left with none is dropped.
    pub fn write(&mut self, by: Writer, levers: BTreeMap<String, f32>, colour: Option<ColourSets>) {
        for write in &mut self.writes {
            write.levers.retain(|key, _| !levers.contains_key(key));
            write.shift.retain(|key, _| !levers.contains_key(key));
        }
        self.writes.retain(|write| !write.levers.is_empty());
        self.writes.push(RecordWrite {
            by,
            batch_id: None,
            ts: None,
            levers,
            colour,
            shift: BTreeMap::new(),
            light: None,
        });
    }

    /// The value its writer left on `key`.
    pub fn lever(&self, key: &str) -> Option<f32> {
        self.writes
            .iter()
            .find_map(|write| write.levers.get(key).copied())
    }

    /// The batch whose commit wrote the develop last.
    pub fn batch_id(&self) -> Option<&str> {
        self.writes.last()?.batch_id.as_deref()
    }
}
