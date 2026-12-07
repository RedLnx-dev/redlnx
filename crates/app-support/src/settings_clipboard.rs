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

//! Local, versioned develop snapshots. Settings are immutable after Copy;
//! editing a name, pin or paste selection never alters the captured source.

use std::path::Path;
use std::sync::Mutex;

use redlnx_common::DevelopSettings;
use redlnx_engine::settings_paste::{is_paste_key, selected_paths};
use serde::{Deserialize, Serialize};

const SCHEMA_VERSION: u32 = 1;
const RECENT_LIMIT: usize = 10;
const PIN_LIMIT: u8 = 5;
static ACCESS: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardEntry {
    pub id: String,
    pub source_path: String,
    pub created_at: String,
    pub name: String,
    pub slot: Option<u8>,
    pub adjustments: DevelopSettings,
    pub selection: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardHistory {
    pub schema_version: u32,
    pub active_id: Option<String>,
    pub entries: Vec<ClipboardEntry>,
}

impl Default for ClipboardHistory {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            active_id: None,
            entries: Vec::new(),
        }
    }
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ClipboardAction {
    Copy {
        adjustments: Box<DevelopSettings>,
        source_path: String,
        selection: Vec<String>,
    },
    Select {
        id: String,
    },
    Cycle {
        direction: i8,
    },
    Update {
        id: String,
        name: Option<String>,
        pinned: Option<bool>,
        selection: Option<Vec<String>>,
    },
    Delete {
        id: String,
    },
}

impl ClipboardHistory {
    fn validate(&self) -> Result<(), String> {
        if self.schema_version != SCHEMA_VERSION {
            return Err("unsupported clipboard history version".into());
        }
        let mut ids = std::collections::HashSet::new();
        let mut slots = std::collections::HashSet::new();
        for entry in &self.entries {
            if !ids.insert(&entry.id) {
                return Err("duplicate clipboard entry".into());
            }
            if let Some(slot) = entry.slot
                && (!(1..=PIN_LIMIT).contains(&slot) || !slots.insert(slot))
            {
                return Err("invalid clipboard slot".into());
            }
            selected_paths(&entry.selection)?;
        }
        if self.active_id.as_ref().is_some_and(|id| !ids.contains(id)) {
            return Err("active clipboard entry is missing".into());
        }
        Ok(())
    }

    fn trim(&mut self) {
        let mut recent = 0;
        self.entries.retain(|entry| {
            if entry.slot.is_some() {
                return true;
            }
            recent += 1;
            recent <= RECENT_LIMIT
        });
        if !self
            .entries
            .iter()
            .any(|entry| Some(&entry.id) == self.active_id.as_ref())
        {
            self.active_id = self.entries.first().map(|entry| entry.id.clone());
        }
    }

    fn apply(&mut self, action: ClipboardAction) -> Result<(), String> {
        match action {
            ClipboardAction::Copy {
                adjustments,
                source_path,
                selection,
            } => {
                selected_paths(&selection)?;
                let id = uuid::Uuid::new_v4().to_string();
                let name = source_path
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or("")
                    .to_owned();
                self.entries.insert(
                    0,
                    ClipboardEntry {
                        id: id.clone(),
                        source_path,
                        created_at: chrono::Utc::now().to_rfc3339(),
                        name,
                        slot: None,
                        adjustments: *adjustments,
                        selection,
                    },
                );
                self.active_id = Some(id);
            }
            ClipboardAction::Select { id } => {
                if !self.entries.iter().any(|entry| entry.id == id) {
                    return Err("clipboard entry not found".into());
                }
                self.active_id = Some(id);
            }
            ClipboardAction::Cycle { direction } => {
                let mut entries: Vec<_> = self.entries.iter().collect();
                entries.sort_by_key(|entry| entry.slot.unwrap_or(PIN_LIMIT + 1));
                if !entries.is_empty() {
                    let index = entries
                        .iter()
                        .position(|entry| Some(&entry.id) == self.active_id.as_ref())
                        .unwrap_or(0);
                    let next = (index as isize + direction.signum() as isize)
                        .rem_euclid(entries.len() as isize) as usize;
                    self.active_id = Some(entries[next].id.clone());
                }
            }
            ClipboardAction::Update {
                id,
                name,
                pinned,
                selection,
            } => {
                if let Some(keys) = &selection {
                    selected_paths(keys)?;
                }
                let free_slot = (1..=PIN_LIMIT)
                    .find(|slot| !self.entries.iter().any(|entry| entry.slot == Some(*slot)));
                let entry = self
                    .entries
                    .iter_mut()
                    .find(|entry| entry.id == id)
                    .ok_or("clipboard entry not found")?;
                if let Some(pin) = pinned {
                    entry.slot = if pin {
                        Some(
                            entry
                                .slot
                                .or(free_slot)
                                .ok_or("all five clipboard slots are occupied")?,
                        )
                    } else {
                        None
                    };
                }
                if let Some(name) = name {
                    entry.name = name.trim().chars().take(80).collect();
                }
                if let Some(selection) = selection {
                    entry.selection = selection;
                }
            }
            ClipboardAction::Delete { id } => {
                self.entries.retain(|entry| entry.id != id);
            }
        }
        self.trim();
        self.validate()
    }
}

/// Drop the keys of retired paste controls from a stored entry: one saved by
/// an older build must not make the whole history unreadable. A request naming
/// an unknown key is still refused.
fn retain_known_keys(selection: &mut Vec<String>) {
    selection.retain(|key| {
        let known = is_paste_key(key);
        if !known {
            tracing::warn!(
                key,
                "dropping a retired paste control from a clipboard selection"
            );
        }
        known
    });
}

pub fn transact(path: &Path, action: Option<ClipboardAction>) -> Result<ClipboardHistory, String> {
    let _guard = ACCESS.lock().map_err(|error| error.to_string())?;
    let mut history = match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice::<ClipboardHistory>(&bytes)
            .map_err(|error| format!("cannot read clipboard history: {error}"))?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => ClipboardHistory::default(),
        Err(error) => return Err(error.to_string()),
    };
    for entry in &mut history.entries {
        retain_known_keys(&mut entry.selection);
    }
    history.validate()?;
    if let Some(action) = action {
        history.apply(action)?;
        let bytes = serde_json::to_vec_pretty(&history).map_err(|error| error.to_string())?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        redlnx_common::canonical_io::atomic_write_canonical(path, &bytes)
            .map_err(|error| error.to_string())?;
    }
    Ok(history)
}
