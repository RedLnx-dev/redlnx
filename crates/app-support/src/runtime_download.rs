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

//! Pinned downloads for the app: runtime flavours, feature models, camera
//! looks and plugins. The client and the resumable, pin-checked transfer are
//! `redlnx_ml::download`, shared with the search model weights; this module
//! hands its errors to callers that only show them.

pub use redlnx_ml::download::{
    ArchiveSpec, FetchedArchive, InstallPhase, InstallProgress, ProgressSink, no_progress,
};
use std::path::Path;

use crate::command_support::security_block::{self, Feature};

/// Fetch `spec` into `cache_dir`, resuming and verifying. The supply-chain
/// gate runs before any network I/O. A local file security software or a
/// policy refused is listed under `feature`, scoped to the archive; a new
/// attempt drops what an earlier one listed.
pub fn fetch_pinned_archive(
    spec: &ArchiveSpec<'_>,
    cache_dir: &Path,
    progress: ProgressSink<'_>,
    feature: Feature,
) -> Result<FetchedArchive, String> {
    security_block::take(feature, Some(spec.archive_name));
    redlnx_ml::download::fetch_pinned(spec, cache_dir, progress, None).map_err(|error| {
        if let Some(path) = error.path() {
            security_block::record(feature, Some(spec.archive_name), path, &error);
        }
        error.to_string()
    })
}

pub fn sha256_hex(path: &Path) -> Result<String, String> {
    redlnx_ml::runtime::file_sha256(path, None)
        .map_err(|error| format!("Failed to read {} for checksum: {error}", path.display()))
}
