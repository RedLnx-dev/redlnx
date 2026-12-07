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

//! The one spelling `file.path` is stored and queried in.
//!
//! `file.path` is an identity key, not a display string: the ingress dedups on
//! it (`ingress::existing_rows`), the folder tree groups by its parent segment,
//! and the folder facet matches it by prefix. Windows names the same file with
//! either separator, so a photo the app registered as `D:\Photos\a.raf` and the
//! same photo the lrcat import spelled `D:/Photos/a.raf` are one file the
//! catalog would hold as two rows — and one folder the tree would draw as two
//! sibling nodes with the same label.
//!
//! Canonical is `/`: lrcat catalogs store it, and the collateral key already hashes
//! it (`collateral_path::folder_key`), so a sidecar keeps pointing at its photo
//! whichever way the path was spelled.
//!
//! **Case is preserved.** The tree labels a folder with the text stored here,
//! and `d:/photos` is not what the photographer named the shoot. Helpers that
//! must match case-insensitively lowercase a copy of their own
//! (`import::map::media_path_key`); this is storage, not matching.
//!
//! **Windows only.** On Unix `\` is an ordinary character in a file name, so
//! rewriting it would rename `we\ird.raf` into a file that does not exist. There
//! is no fork to repair there either: `/` is already the only separator.

/// `path` in the catalog's canonical spelling.
#[cfg(windows)]
pub fn canonical_path_text(path: &str) -> String {
    path.replace('\\', "/")
}

/// `path` in the catalog's canonical spelling.
#[cfg(not(windows))]
pub fn canonical_path_text(path: &str) -> String {
    path.to_string()
}

/// Canonical spelling of a filesystem path on its way into the catalog.
pub fn canonical_path_of(path: &std::path::Path) -> String {
    canonical_path_text(&path.to_string_lossy())
}
