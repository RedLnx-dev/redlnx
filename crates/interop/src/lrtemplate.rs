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

//! `.lrtemplate` develop-preset reader (the marketplace preset format).
//!
//! Same Lua-table grammar as the `.lrcat` develop blobs:
//! `s = { … title = "Name", value = { settings = { Blacks2012 = -16, … } } }`
//! with identical parameter names. A thin wrapper over the direct Lua parser:
//! the `value.settings` table becomes an attribute map fed to
//! `xmp_parser::parse_develop_attrs` — the same pipeline as `.xmp` presets —
//! and the result enters the styles library as an [`LrPreset`].

use std::path::Path;

use redlnx_xmp::xmp_parser::{self, LrPreset};

use crate::lrcat::{extract_named_table_block, extract_setting_value, lua_table_entries_to_attrs};

pub fn parse_lrtemplate(content: &str) -> Result<LrPreset, String> {
    parse_lrtemplate_with_name(content, None)
}

pub fn parse_lrtemplate_file(path: &Path) -> Result<LrPreset, String> {
    let content = std::fs::read_to_string(path)
        .map_err(|error| format!("read {}: {error}", path.display()))?;
    let fallback = path
        .file_stem()
        .and_then(|name| name.to_str())
        .map(str::to_string);
    parse_lrtemplate_with_name(&content, fallback)
}

fn parse_lrtemplate_with_name(
    content: &str,
    fallback_name: Option<String>,
) -> Result<LrPreset, String> {
    let settings = extract_named_table_block(content, "settings")
        .ok_or_else(|| "no `settings` table found in .lrtemplate".to_string())?;
    let attrs = lua_table_entries_to_attrs(&settings);
    if attrs.is_empty() {
        return Err("no develop settings found in .lrtemplate `settings` table".to_string());
    }
    let mut fields: Vec<String> = attrs
        .keys()
        .map(|key| key.trim_start_matches("crs:").to_owned())
        .collect();
    fields.sort();
    let neutral = attrs
        .iter()
        .filter(|(_, value)| {
            let value = value.trim();
            value.eq_ignore_ascii_case("false")
                || value.parse::<f64>().is_ok_and(|number| number == 0.0)
        })
        .map(|(key, _)| key.trim_start_matches("crs:").to_owned())
        .collect();
    let adjustments = xmp_parser::parse_develop_attrs(attrs)
        .map_err(|error| format!("parsing .lrtemplate settings: {error}"))?;

    let name = extract_setting_value(content, "title")
        .or(fallback_name)
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "Imported Lightroom Preset".to_string());

    Ok(LrPreset {
        name,
        group: None,
        adjustments,
        skipped: Vec::new(),
        fields,
        neutral,
    })
}
