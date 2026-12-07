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

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PluginAsset {
    pub file: String,
    pub blake3: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PluginEntry {
    #[serde(flatten)]
    pub executable: PluginAsset,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub files: Vec<PluginAsset>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adapter: Option<PluginAdapter>,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginAdapter {
    RealesrganNcnn,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PluginImageFormat {
    Png8,
    #[default]
    Png16,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PluginParameter {
    Number {
        label: String,
        default: f64,
        min: f64,
        max: f64,
        step: f64,
    },
    Boolean {
        label: String,
        default: bool,
    },
    Choice {
        label: String,
        default: String,
        choices: Vec<String>,
    },
}

impl PluginParameter {
    pub fn default_value(&self) -> Value {
        match self {
            Self::Number { default, .. } => Value::from(*default),
            Self::Boolean { default, .. } => Value::from(*default),
            Self::Choice { default, .. } => Value::from(default.clone()),
        }
    }

    pub fn accepts(&self, value: &Value) -> bool {
        match self {
            Self::Number { min, max, step, .. } => value.as_f64().is_some_and(|number| {
                number.is_finite()
                    && min.is_finite()
                    && max.is_finite()
                    && step.is_finite()
                    && *step > 0.0
                    && number >= *min
                    && number <= *max
                    && (((number - min) / step) - ((number - min) / step).round()).abs() < 1e-6
            }),
            Self::Boolean { .. } => value.is_boolean(),
            Self::Choice { choices, .. } => value
                .as_str()
                .is_some_and(|value| choices.iter().any(|choice| choice == value)),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub license: String,
    pub source_url: String,
    pub entries: BTreeMap<String, PluginEntry>,
    pub capabilities: Vec<PluginSlot>,
    #[serde(default)]
    pub image_format: PluginImageFormat,
    #[serde(default)]
    pub models: Vec<PluginAsset>,
    #[serde(default)]
    pub parameters: BTreeMap<String, PluginParameter>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginSlot {
    Upscale,
    Smart,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct PluginSelection {
    pub plugin_id: String,
    pub slot: PluginSlot,
    #[serde(default)]
    pub parameters: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PluginProvenance {
    pub id: String,
    pub version: String,
    pub manifest_hash: String,
    pub binary_hash: String,
    pub model_hashes: BTreeMap<String, String>,
    pub parameters: BTreeMap<String, Value>,
}

impl PluginManifest {
    pub fn validate(&self) -> Result<(), String> {
        if !safe_id(&self.id) || self.name.trim().is_empty() || self.version.trim().is_empty() {
            return Err("invalid plugin identity".into());
        }
        if self.license.trim().is_empty() {
            return Err("plugin license is required".into());
        }
        if self.entries.is_empty() || self.capabilities.is_empty() {
            return Err("plugin entry and capability are required".into());
        }
        for asset in self
            .entries
            .values()
            .flat_map(|entry| std::iter::once(&entry.executable).chain(&entry.files))
            .chain(&self.models)
        {
            if !safe_relative_file(&asset.file)
                || asset.blake3.len() != 64
                || !asset.blake3.bytes().all(|byte| byte.is_ascii_hexdigit())
            {
                return Err(format!("invalid pinned plugin asset: {}", asset.file));
            }
        }
        for (key, parameter) in &self.parameters {
            if !safe_id(key) || !parameter.accepts(&parameter.default_value()) {
                return Err(format!("invalid plugin parameter: {key}"));
            }
        }
        Ok(())
    }

    pub fn resolve_parameters(
        &self,
        supplied: &BTreeMap<String, Value>,
    ) -> Result<BTreeMap<String, Value>, String> {
        if let Some(key) = supplied
            .keys()
            .find(|key| !self.parameters.contains_key(*key))
        {
            return Err(format!("unknown plugin parameter: {key}"));
        }
        self.parameters
            .iter()
            .map(|(key, parameter)| {
                let value = supplied
                    .get(key)
                    .cloned()
                    .unwrap_or_else(|| parameter.default_value());
                if !parameter.accepts(&value) {
                    return Err(format!("invalid plugin parameter: {key}"));
                }
                Ok((key.clone(), value))
            })
            .collect()
    }
}

pub fn safe_id(value: &str) -> bool {
    value
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
}

pub fn safe_relative_file(value: &str) -> bool {
    !value.is_empty()
        && !value.contains(['\\', ':'])
        && !value.starts_with('/')
        && value
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}
