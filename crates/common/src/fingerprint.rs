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

//! Content-fingerprint value format (frozen contract): the algorithm tag
//! travels in the value, `"blake3:<hex64>"`, so a new algorithm cannot break
//! canonical files already written; an unknown tag fails to resolve instead
//! of resolving wrong.
//!
//! The catalog (`file.content_fingerprint`) stores the raw digest bytes;
//! canonical files (collection members) carry this tagged text form. The
//! streaming hash lives in `redlnx_core::content_identity`; this module is the
//! pure value codec both sides share.

/// The frozen v1 algorithm tag: BLAKE3, 256-bit, full file content.
pub const FINGERPRINT_ALGO_BLAKE3: &str = "blake3";

/// Encode raw digest bytes as the tagged on-file value: `blake3:<hex>`.
pub fn tag_fingerprint(digest: &[u8]) -> String {
    format!("{FINGERPRINT_ALGO_BLAKE3}:{}", hex::encode(digest))
}

/// Decode a fingerprint value back to raw digest bytes. Accepts the tagged
/// form (`blake3:<hex>`) and a bare lowercase hex value (untagged form). An
/// unknown algorithm tag returns `None`: the caller falls back to the path
/// hint rather than matching bytes of another scheme.
pub fn parse_fingerprint(value: &str) -> Option<Vec<u8>> {
    let hex = match value.split_once(':') {
        Some((algo, hex)) if algo == FINGERPRINT_ALGO_BLAKE3 => hex,
        Some(_) => return None,
        None => value,
    };
    hex::decode(hex).ok()
}
