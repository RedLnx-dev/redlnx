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

//! Canonical pack hash.
//!
//! `StyleProfile` contains `HashMap`s, so its direct serialization is
//! byte-unstable across runs. The canonical form goes through
//! `serde_json::Value`: without the `preserve_order` feature `Value::Object`
//! is a `BTreeMap`, so every map serializes with sorted keys. Do not enable
//! `preserve_order`.
//!
//! Excluded, since they do not define what the pack applies: machine-local
//! paths (`model_path`, `preview_image`, `source_catalog_path`) and
//! session-volatile state (`last_used`).
//! Every other field, including new ones, is hashed.

use redlnx_common::StyleProfile;

/// Top-level `StyleProfile` fields excluded from the canonical form.
const VOLATILE_FIELDS: [&str; 4] = [
    "model_path",
    "preview_image",
    "source_catalog_path",
    "last_used",
];

/// Tagged BLAKE3 of the pack's canonical serialization; same content, same
/// hash.
pub fn canonical_pack_hash(pack: &StyleProfile) -> String {
    redlnx_core::content_identity::fingerprint_bytes_tagged(&canonical_pack_bytes(pack))
}

fn canonical_pack_bytes(pack: &StyleProfile) -> Vec<u8> {
    let mut value = serde_json::to_value(pack).expect("StyleProfile serialization is infallible");
    if let Some(object) = value.as_object_mut() {
        for field in VOLATILE_FIELDS {
            object.remove(field);
        }
    }
    serde_json::to_vec(&value).expect("canonical JSON serialization is infallible")
}

#[cfg(test)]
#[path = "pack_hash_tests.rs"]
mod tests;
