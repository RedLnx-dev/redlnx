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

//! Low-level extractors for the catalog's Lua-table / XMP-setting blobs.
//!
//! Pure string scanners: locate a named `{ ... }` table, split its top-level
//! entries, read scalar lists, and pull a single `crs:`/Lua setting value out
//! of the develop-settings blob. No SQLite, no domain types.

use redlnx_common::utils::parse_bool_str;
use std::collections::HashMap;

/// Parse the top-level `Key = value` assignments of the outermost Lua table
/// of a develop-settings blob into the `crs:`-prefixed attribute map the XMP
/// pipeline consumes directly (`xmp_parser::parse_develop_attrs`).
///
/// Scalars (numbers, booleans, quoted strings, `[[long strings]]`) map 1:1;
/// an all-scalar table (tone curves: `{ 0, 0, 255, 255, }`) joins to the
/// `"x, y, …"` attribute form the curve parser reads; nested tables (masks,
/// point colours, retouch areas) are skipped — the dedicated lrcat parsers
/// read those from the raw blob. Only top-level settings enter the map, so
/// mask-internal values cannot leak into global fields.
pub(crate) fn lua_settings_to_attrs(blob: &str) -> HashMap<String, String> {
    let Some(open) = blob.find('{') else {
        return HashMap::new();
    };
    let Some(inner) = extract_braced_block(blob, open) else {
        return HashMap::new();
    };
    lua_table_entries_to_attrs(&inner)
}

/// The assignment scanner over one table's inner text (no outer braces).
pub(crate) fn lua_table_entries_to_attrs(inner: &str) -> HashMap<String, String> {
    let mut attrs = HashMap::new();
    let bytes = inner.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        // skip separators/whitespace up to the next identifier
        while i < bytes.len() && !(bytes[i] as char).is_ascii_alphabetic() && bytes[i] != b'_' {
            match bytes[i] {
                // stray sub-table or string at top level: skip it wholesale
                b'{' => match extract_braced_block(inner, i) {
                    Some(block) => i += block.len() + 1,
                    None => return attrs,
                },
                b'"' => {
                    i += 1;
                    while i < bytes.len() && bytes[i] != b'"' {
                        i += if bytes[i] == b'\\' { 2 } else { 1 };
                    }
                }
                _ => {}
            }
            i += 1;
        }
        let ident_start = i;
        while i < bytes.len() && ((bytes[i] as char).is_ascii_alphanumeric() || bytes[i] == b'_') {
            i += 1;
        }
        if ident_start == i {
            break;
        }
        let key = &inner[ident_start..i];

        while i < bytes.len() && (bytes[i] as char).is_ascii_whitespace() {
            i += 1;
        }
        // `=` is the Lua form; `:` appears in historic colon-style blobs.
        if i >= bytes.len() || !matches!(bytes[i], b'=' | b':') {
            continue; // not an assignment (e.g. bare `true` in a list)
        }
        i += 1;
        while i < bytes.len() && (bytes[i] as char).is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }

        let value = match bytes[i] {
            b'"' | b'\'' => {
                let quote = bytes[i];
                let start = i + 1;
                let mut j = start;
                while j < bytes.len() && bytes[j] != quote {
                    j += if bytes[j] == b'\\' { 2 } else { 1 };
                }
                let raw = &inner[start..j.min(inner.len())];
                i = (j + 1).min(bytes.len());
                Some(raw.replace("\\\"", "\"").replace("\\'", "'"))
            }
            b'[' if inner[i..].starts_with("[[") => {
                let start = i + 2;
                let end = inner[start..].find("]]").map(|rel| start + rel);
                match end {
                    Some(end) => {
                        i = end + 2;
                        Some(inner[start..end].to_string())
                    }
                    None => break,
                }
            }
            b'{' => {
                let Some(block) = extract_braced_block(inner, i) else {
                    break;
                };
                i += block.len() + 2;
                // all-scalar table → curve/list attribute form; nested → skip
                if block.contains('{') || block.contains('=') {
                    None
                } else {
                    Some(extract_scalar_table_entries(&block).join(", "))
                }
            }
            _ => {
                let start = i;
                while i < bytes.len()
                    && !(bytes[i] as char).is_ascii_whitespace()
                    && !matches!(bytes[i], b',' | b';' | b'}' | b']')
                {
                    i += 1;
                }
                let token = inner[start..i].trim();
                (!token.is_empty()).then(|| token.to_string())
            }
        };

        if let Some(value) = value
            && !value.is_empty()
        {
            attrs.entry(format!("crs:{key}")).or_insert(value);
        }
    }

    attrs
}

pub(crate) fn collapse_internal_whitespace(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The key must start at an identifier boundary: the catalog sorts keys, so
/// `CircularGradientBasedCorrections` precedes `GradientBasedCorrections` and a
/// mask's `LocalPointColors` precedes the global `PointColors`.
pub(crate) fn extract_named_table_block(blob: &str, key: &str) -> Option<String> {
    let marker = format!("{key} = {{");
    let start = find_setting_pattern(blob, &marker)? + marker.len() - 1;
    extract_braced_block(blob, start)
}

fn extract_braced_block(blob: &str, open_brace_idx: usize) -> Option<String> {
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;
    let mut end = None;

    for (offset, ch) in blob[open_brace_idx..].char_indices() {
        if in_string {
            if escaped {
                escaped = false;
                continue;
            }
            match ch {
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }

        match ch {
            '"' => in_string = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    end = Some(open_brace_idx + offset);
                    break;
                }
            }
            _ => {}
        }
    }

    let end = end?;
    Some(blob[open_brace_idx + 1..end].to_string())
}

pub(crate) fn split_top_level_table_entries(table_inner: &str) -> Vec<String> {
    let mut entries = Vec::new();
    let mut start = None;
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;

    for (idx, ch) in table_inner.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
                continue;
            }
            match ch {
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }

        match ch {
            '"' => in_string = true,
            '{' => {
                if depth == 0 {
                    start = Some(idx);
                }
                depth += 1;
            }
            '}' => {
                depth -= 1;
                if depth == 0
                    && let Some(start_idx) = start.take()
                {
                    entries.push(table_inner[start_idx + 1..idx].trim().to_string());
                }
            }
            _ => {}
        }
    }

    entries
}

pub(crate) fn extract_scalar_table_entries(table_inner: &str) -> Vec<String> {
    let mut entries = Vec::new();
    let mut current = String::new();
    let mut in_string = false;
    let mut escaped = false;

    for ch in table_inner.chars() {
        if in_string {
            if escaped {
                current.push(ch);
                escaped = false;
                continue;
            }
            match ch {
                '\\' => escaped = true,
                '"' => {
                    in_string = false;
                    let value = current.trim();
                    if !value.is_empty() {
                        entries.push(value.to_string());
                    }
                    current.clear();
                }
                _ => current.push(ch),
            }
            continue;
        }

        match ch {
            '"' => {
                in_string = true;
                current.clear();
            }
            ',' => {
                let value = current.trim();
                if !value.is_empty() {
                    entries.push(value.to_string());
                }
                current.clear();
            }
            _ => current.push(ch),
        }
    }

    let value = current.trim();
    if !value.is_empty() {
        entries.push(value.to_string());
    }

    entries
}

pub(crate) fn extract_float_setting_value(blob: &str, key: &str) -> Option<f32> {
    extract_setting_value(blob, key)?.parse::<f32>().ok()
}

pub(crate) fn extract_int_setting_value(blob: &str, key: &str) -> Option<i32> {
    extract_float_setting_value(blob, key).map(|value| value.round() as i32)
}

pub(crate) fn extract_bool_setting_value(blob: &str, key: &str) -> Option<bool> {
    let raw = extract_setting_value(blob, key)?;
    parse_bool_str(&raw)
}

pub(crate) fn extract_setting_value(blob: &str, key: &str) -> Option<String> {
    let quoted_patterns = [
        (format!("crs:{key}=\""), "\"", false),
        (format!("{key}=\""), "\"", false),
        (format!("crs:{key} = \""), "\"", false),
        (format!("{key} = \""), "\"", false),
        (format!("crs:{key}='"), "'", false),
        (format!("{key}='"), "'", false),
        (format!("crs:{key} = '"), "'", false),
        (format!("{key} = '"), "'", false),
        (format!("crs:{key}=\\\""), "\\\"", true),
        (format!("{key}=\\\""), "\\\"", true),
        (format!("crs:{key} = \\\""), "\\\"", true),
        (format!("{key} = \\\""), "\\\"", true),
        (format!("crs:{key}=[["), "]]", false),
        (format!("{key}=[["), "]]", false),
        (format!("crs:{key} = [["), "]]", false),
        (format!("{key} = [["), "]]", false),
    ];

    for (pattern, terminator, unescape_quoted) in quoted_patterns {
        if let Some(start) = find_setting_pattern(blob, &pattern) {
            let offset = start + pattern.len();
            if let Some(end_rel) = blob[offset..].find(terminator) {
                let mut value = blob[offset..offset + end_rel].trim().to_string();
                if unescape_quoted {
                    value = value.replace("\\\"", "\"").replace("\\'", "'");
                }
                if !value.is_empty() {
                    return Some(value);
                }
            }
        }
    }

    let patterns = [
        format!("crs:{key}="),
        format!("crs:{key} ="),
        format!("{key}="),
        format!("{key} ="),
        format!("crs:{key}:"),
        format!("{key}:"),
    ];

    for pattern in patterns {
        if let Some(start) = find_setting_pattern(blob, &pattern) {
            let offset = start + pattern.len();
            let remainder = blob[offset..].trim_start();

            if let Some(value) = extract_quoted_prefix_value(remainder) {
                return Some(value);
            }

            let mut value = String::new();
            for ch in remainder.chars() {
                if ch.is_ascii_whitespace()
                    || matches!(ch, ';' | ',' | '"' | '\'' | '>' | '}' | ']')
                {
                    break;
                }
                value.push(ch);
            }

            let value = value.trim_matches('"').trim_matches('\'').trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }

    None
}

fn find_setting_pattern(blob: &str, pattern: &str) -> Option<usize> {
    let mut offset = 0usize;

    while let Some(found_rel) = blob[offset..].find(pattern) {
        let found = offset + found_rel;
        if has_setting_boundary(blob, found) {
            return Some(found);
        }
        offset = found + 1;
    }

    None
}

fn has_setting_boundary(blob: &str, start: usize) -> bool {
    blob[..start]
        .chars()
        .next_back()
        .map(|ch| !(ch.is_ascii_alphanumeric() || ch == '_'))
        .unwrap_or(true)
}

fn extract_quoted_prefix_value(input: &str) -> Option<String> {
    let trimmed = input.trim_start();

    if let Some(rest) = trimmed.strip_prefix("\\\"")
        && let Some(end_rel) = rest.find("\\\"")
    {
        let value = rest[..end_rel].trim();
        if !value.is_empty() {
            return Some(value.to_string());
        }
    }

    if let Some(rest) = trimmed.strip_prefix("\\'")
        && let Some(end_rel) = rest.find("\\'")
    {
        let value = rest[..end_rel].trim();
        if !value.is_empty() {
            return Some(value.to_string());
        }
    }

    if let Some(rest) = trimmed.strip_prefix('"')
        && let Some(end_rel) = rest.find('"')
    {
        let value = rest[..end_rel].trim();
        if !value.is_empty() {
            return Some(value.to_string());
        }
    }

    if let Some(rest) = trimmed.strip_prefix('\'')
        && let Some(end_rel) = rest.find('\'')
    {
        let value = rest[..end_rel].trim();
        if !value.is_empty() {
            return Some(value.to_string());
        }
    }

    if let Some(rest) = trimmed.strip_prefix("[[")
        && let Some(end_rel) = rest.find("]]")
    {
        let value = rest[..end_rel].trim();
        if !value.is_empty() {
            return Some(value.to_string());
        }
    }

    None
}
