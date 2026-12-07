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

//! Retention for the optimized-graph cache: which stored graphs no session can
//! reach any more.
//!
//! A name spells the model stem and the key digest, never the provider or level
//! folded into it, so the rule runs backwards: the caller enumerates the keys
//! this machine still produces for a stem; every other entry under it is dead.

use std::path::Path;

use crate::optimized_graph_cache::KEY_DIGITS;

/// One published entry, as its file name spells it.
struct StoredGraph {
    file_name: String,
    stem: String,
    key: String,
}

/// What one sweep took.
pub(crate) struct Reclaimed {
    pub(crate) files: usize,
    pub(crate) bytes: u64,
}

impl Reclaimed {
    pub(crate) const NOTHING: Self = Self { files: 0, bytes: 0 };
}

/// `<stem>-<key>.onnx` (a graph) or `<stem>-<key>` (a compiled-model
/// directory), or nothing. The staging name a build writes to keeps its own
/// extension and never parses: an entry being written is not an entry.
fn parse_stored_graph(file_name: &str) -> Option<StoredGraph> {
    let name = file_name.strip_suffix(".onnx").unwrap_or(file_name);
    let (stem, key) = name.rsplit_once('-')?;
    let keyed = key.len() == KEY_DIGITS
        && key
            .bytes()
            .all(|digit| matches!(digit, b'0'..=b'9' | b'a'..=b'f'));
    (keyed && !stem.is_empty()).then(|| StoredGraph {
        file_name: file_name.to_string(),
        stem: stem.to_string(),
        key: key.to_string(),
    })
}

/// Entries of `stem` that none of `producible` reaches. One producible key per
/// provider and level pair is what keeps a sibling built for another device:
/// only a changed model, runtime or machine falls out here.
fn unreachable_entries<'a>(
    stored: &'a [StoredGraph],
    stem: &str,
    producible: &[String],
) -> Vec<&'a StoredGraph> {
    stored
        .iter()
        .filter(|entry| entry.stem == stem && !producible.contains(&entry.key))
        .collect()
}

/// Remove the unreachable entries of `stem`. Best effort by contract: an
/// unreadable directory or a file held elsewhere leaves the cache as it was,
/// and never fails the session build that called in.
pub(crate) fn sweep(directory: &Path, stem: &str, producible: &[String]) -> Reclaimed {
    let Ok(listing) = std::fs::read_dir(directory) else {
        return Reclaimed::NOTHING;
    };
    let stored: Vec<StoredGraph> = listing
        .flatten()
        .filter_map(|entry| {
            let file_name = entry.file_name();
            parse_stored_graph(file_name.to_str()?)
        })
        .collect();

    let mut reclaimed = Reclaimed::NOTHING;
    for entry in unreachable_entries(&stored, stem, producible) {
        let path = directory.join(&entry.file_name);
        let size = entry_size(&path);
        match crate::optimized_graph_cache::remove_entry(&path) {
            Ok(()) => {
                reclaimed.files += 1;
                reclaimed.bytes += size;
            }
            Err(error) => tracing::warn!(
                graph = %path.display(),
                %error,
                "superseded optimized ONNX graph could not be reclaimed"
            ),
        }
    }
    reclaimed
}

fn entry_size(path: &Path) -> u64 {
    let Ok(metadata) = std::fs::metadata(path) else {
        return 0;
    };
    if !metadata.is_dir() {
        return metadata.len();
    }
    std::fs::read_dir(path)
        .map(|listing| {
            listing
                .flatten()
                .map(|child| entry_size(&child.path()))
                .sum()
        })
        .unwrap_or(0)
}
