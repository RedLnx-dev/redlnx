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

use super::*;

fn photo<'a>(
    index: usize,
    id: &'a str,
    folder: &'a str,
    ts: Option<i64>,
    embedding: Option<&'a [f32]>,
) -> GroupingPhoto<'a> {
    GroupingPhoto {
        index,
        id,
        folder,
        capture_ts: ts,
        embedding,
    }
}

const HOUR: i64 = 3600;

/// Scope keys: pooled folders share one key, distinct events get
/// distinct keys, and photos outside the grouping input keep scope None.
#[test]
fn event_scope_keys_pool_folders_and_split_events() {
    let em_a: &[f32] = &[1.0, 0.05, 0.0];
    let em_b: &[f32] = &[0.98, 0.02, 0.05];
    // Indices 0-2: one event across two content-close folders. Index 3:
    // hours later, its own event. Index 4: not in the grouping input.
    let photos = vec![
        photo(0, "a1", "cam_a", Some(10 * HOUR), Some(em_a)),
        photo(1, "a2", "cam_a", Some(10 * HOUR + 600), Some(em_a)),
        photo(2, "b1", "cam_b", Some(10 * HOUR + 300), Some(em_b)),
        photo(3, "c1", "cam_a", Some(20 * HOUR), Some(em_a)),
    ];
    let scopes = event_scope_keys(&photos, 5);

    assert_eq!(scopes[0], scopes[2], "pooled folders share the event key");
    assert_eq!(scopes[0], scopes[1]);
    assert!(
        scopes[0]
            .as_deref()
            .is_some_and(|k| k.contains("cam_a+cam_b"))
    );
    assert_ne!(scopes[0], scopes[3], "a later event gets its own key");
    assert_eq!(scopes[4], None, "photos outside the grouping keep None");
}
