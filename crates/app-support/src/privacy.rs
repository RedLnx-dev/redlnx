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

//! The one place the privacy settings are interpreted.
//!
//! Same shape as `collateral`: a persisted `RuntimeSettings` field on one side,
//! a decision on the other, and a single translator in between so a privacy
//! promise is never re-decided at a call site.
//!
//! The consumers are not Tauri commands: the ingest probe is a plain
//! `fn(&Path) -> PhotoMeta` handed to `register_paths`, with no `AppState`. So
//! the value travels through the environment, set by
//! `runtime_setup::apply_runtime_settings_environment` at startup and at every
//! save: the setting wins, a pre-set environment value serves until the first
//! projection, an absent value means the default.
//!
//! GPS indexing defaults to on: the catalog never leaves the machine. Off keeps
//! the ingest probe's coordinates out of the catalog; parsers may still read
//! the tag while extracting other metadata.

pub const INDEX_GPS_ENV: &str = "REDLNX_INDEX_GPS";

// The GPS location in exported files travels the same channel as
// `redlnx_render::EXPORT_IDENTITY_ENV` and is read by the encoders. Default
// OFF, the opposite of indexing: the catalog stays on this machine, an exported
// file does not.

/// Whether GPS coordinates may be indexed from a photo at ingest.
///
/// Answered from the environment because the ingest probe has no access to the
/// settings state; unset (a fresh process that has not projected the settings
/// yet, a test, a diagnostic bin) means the default, ON.
pub fn gps_indexing_enabled() -> bool {
    std::env::var(INDEX_GPS_ENV)
        .ok()
        .is_none_or(|value| parse_flag(&value))
}

fn parse_flag(value: &str) -> bool {
    !matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "0" | "false" | "off" | "no"
    )
}
