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
// Font discovery for a watermark's text layers: family names for the panel,
// face bytes for the rasterizer. A definition stores the name, never the
// bytes, and falls back with a warning where the face is missing.
//
// The index is the OS font directories parsed with `ttf-parser` (already a
// dependency via `ab_glyph`), mapping family to file. Built once per process,
// lazily: a cold build reads every font file.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

/// The face compiled into the render crate, offered as a choice so a definition
/// can pin determinism instead of inheriting whatever the box has.
pub const EMBEDDED_FAMILY: &str = "RedLnx (embedded)";

/// A file this large is not a UI font; reading it would only cost the scan.
const MAX_FONT_BYTES: u64 = 32 << 20;

const FONT_EXTENSIONS: [&str; 3] = ["ttf", "otf", "ttc"];

/// Faces that arrived inside a watermark package. Indexed like a system folder,
/// so an imported mark finds its face by family name with nothing installed.
pub const LIBRARY_FONTS_DIR: &str = "fonts";

fn font_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = vec![super::watermark::watermarks_dir().join(LIBRARY_FONTS_DIR)];
    if cfg!(windows) {
        if let Ok(root) = std::env::var("SystemRoot") {
            dirs.push(PathBuf::from(root).join("Fonts"));
        }
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            dirs.push(PathBuf::from(local).join("Microsoft/Windows/Fonts"));
        }
    } else {
        dirs.push(PathBuf::from("/usr/share/fonts"));
        dirs.push(PathBuf::from("/usr/local/share/fonts"));
        dirs.push(PathBuf::from("/System/Library/Fonts"));
        dirs.push(PathBuf::from("/Library/Fonts"));
        if let Ok(home) = std::env::var("HOME") {
            let home = PathBuf::from(home);
            dirs.push(home.join(".fonts"));
            dirs.push(home.join(".local/share/fonts"));
            dirs.push(home.join("Library/Fonts"));
        }
    }
    dirs.retain(|dir| dir.is_dir());
    dirs
}

fn index() -> &'static HashMap<String, PathBuf> {
    static INDEX: OnceLock<HashMap<String, PathBuf>> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut found: HashMap<String, PathBuf> = HashMap::new();
        for dir in font_dirs() {
            collect(&dir, 0, &mut found);
        }
        tracing::info!(
            target: "redlnx_app::watermark",
            families = found.len(),
            "watermark font index built"
        );
        found
    })
}

fn collect(dir: &PathBuf, depth: usize, found: &mut HashMap<String, PathBuf>) {
    // Distribution font trees nest by foundry and style; deeper than this is a
    // symlink loop or something that is not a font tree.
    if depth > 4 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, depth + 1, found);
            continue;
        }
        let is_font = path
            .extension()
            .and_then(|value| value.to_str())
            .is_some_and(|value| {
                FONT_EXTENSIONS
                    .iter()
                    .any(|allowed| value.eq_ignore_ascii_case(allowed))
            });
        if !is_font {
            continue;
        }
        if entry
            .metadata()
            .is_ok_and(|meta| meta.len() > MAX_FONT_BYTES)
        {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        if let Some(family) = family_of(&bytes) {
            // First file wins: the scan order is the directory order, and a
            // second file for the same family is another style of it.
            found.entry(family).or_insert(path);
        }
    }
}

fn family_of(bytes: &[u8]) -> Option<String> {
    let face = ttf_parser::Face::parse(bytes, 0).ok()?;
    face.names()
        .into_iter()
        .filter(|name| name.name_id == ttf_parser::name_id::FAMILY)
        .find_map(|name| name.to_string())
        .map(|family| family.trim().to_string())
        .filter(|family| !family.is_empty())
}

/// Families the panel offers, embedded face first.
pub fn families() -> Vec<String> {
    let mut names: Vec<String> = index().keys().cloned().collect();
    names.sort_by_key(|name| name.to_lowercase());
    let mut all = vec![EMBEDDED_FAMILY.to_string()];
    all.extend(names);
    all
}

/// The file a family lives in, for a package that has to carry it.
pub fn path_of(family: &str) -> Option<PathBuf> {
    index().get(family).cloned()
}

/// The face's bytes, or `None` when this machine does not have the family — the
/// caller turns that into the embedded fallback and says so.
pub fn load(family: &str) -> Option<Arc<Vec<u8>>> {
    if family == EMBEDDED_FAMILY {
        return None;
    }
    static CACHE: OnceLock<Mutex<HashMap<String, Arc<Vec<u8>>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(hit) = cache
        .lock()
        .ok()
        .and_then(|guard| guard.get(family).cloned())
    {
        return Some(hit);
    }
    let path = index().get(family)?;
    let bytes = Arc::new(std::fs::read(path).ok()?);
    if let Ok(mut guard) = cache.lock() {
        guard.insert(family.to_string(), Arc::clone(&bytes));
    }
    Some(bytes)
}

#[tauri::command]
pub fn watermark_fonts_list() -> Vec<String> {
    families()
}
