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

//! Media-format constants shared across crates (single source of truth —
//! `redlnx_core::files` re-exports for its historical callers).

/// Common RAW file extensions (lowercase).
pub const RAW_EXTENSIONS: &[&str] = &[
    "cr2", "cr3", "crw", // Canon (crw = old PowerShot format)
    "nef", "nrw", // Nikon
    "arw", "sr2", "srf", // Sony
    "dng", // Digital Negative
    "raf", // Fujifilm
    "orf", "ori", // Olympus (ori = newer variant)
    "rw2", "raw", // Panasonic / Leica
    "pef", // Pentax
    "x3f", // Sigma
    "erf", // Epson
    "mos", // Leaf
    "iiq", // Phase One
    "3fr", "fff", // Hasselblad (fff = H-system)
    "rwl", // Leica
    "kdc", "dcr", // Kodak
    "srw", // Samsung
    "mrw", // Minolta / Konica-Minolta
    "mef", // Mamiya
];

/// Rendered photo extensions the develop chain decodes (lowercase).
pub const RENDERED_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "png", "tif", "tiff", "webp", "heic", "heif", "avif", "jxl",
];
