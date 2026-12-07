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

//! Shared persistent preview settings and resolved budgets.
use crate::app_paths::JsonConfig;
use serde::{Deserialize, Serialize};

const LARGE_TARGETS: [u32; 3] = [1024, 1440, 2048];

/// Settings-backed previews config, persisted as JSON in app data: the large
/// tier size and the LRU cap are this machine's budget. The previews
/// themselves live in the catalog. The Settings "Previews" section is its only
/// writer.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewsConfig {
    pub large_target: u32,
    pub cap_gb: u32,
}

impl Default for PreviewsConfig {
    fn default() -> Self {
        Self {
            large_target: 1440,
            cap_gb: 20,
        }
    }
}

static CONFIG: JsonConfig<PreviewsConfig> =
    JsonConfig::new("previews-config.json", "previews config");

pub fn config_snapshot() -> PreviewsConfig {
    CONFIG.snapshot()
}

pub fn persist_config(config: &PreviewsConfig) -> Result<(), String> {
    CONFIG.persist(config)
}

pub fn normalize_config(config: PreviewsConfig) -> PreviewsConfig {
    PreviewsConfig {
        large_target: if LARGE_TARGETS.contains(&config.large_target) {
            config.large_target
        } else {
            1440
        },
        cap_gb: config.cap_gb.max(1),
    }
}

pub fn configured_large_target() -> u32 {
    let target = config_snapshot().large_target;
    if LARGE_TARGETS.contains(&target) {
        target
    } else {
        1440
    }
}

pub fn configured_cap_bytes() -> u64 {
    (config_snapshot().cap_gb.max(1) as u64) * 1024 * 1024 * 1024
}
