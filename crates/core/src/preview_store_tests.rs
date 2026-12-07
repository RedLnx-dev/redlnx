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
use std::time::Duration;

fn tmp_root(tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("redlnx-preview-store-{tag}"));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

fn solid(size: u32) -> DynamicImage {
    DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
        size,
        size,
        image::Rgb([90, 140, 200]),
    ))
}

#[test]
fn write_then_read_round_trips() {
    let root = tmp_root("roundtrip");
    let id = "abcd1234-0000-0000-0000-000000000001";
    assert!(!has(&root, id, Tier::Thumb));
    write_webp(&root, id, Tier::Thumb, &solid(360), 80.0).unwrap();
    assert!(has(&root, id, Tier::Thumb));

    let bytes = read_bytes(&root, id, Tier::Thumb, false).expect("bytes");
    let decoded = image::load_from_memory(&bytes).expect("decode webp");
    assert_eq!((decoded.width(), decoded.height()), (360, 360));
}

#[test]
fn lru_evicts_oldest_and_touch_on_serve_saves_recent() {
    let root = tmp_root("lru");
    let ids = [
        "aaaa0000-0000-0000-0000-000000000001",
        "bbbb0000-0000-0000-0000-000000000002",
        "cccc0000-0000-0000-0000-000000000003",
        "dddd0000-0000-0000-0000-000000000004",
    ];
    for id in ids {
        write_webp(&root, id, Tier::Large, &solid(96), 80.0).unwrap();
    }
    // Fixed, increasing mtimes A<B<C<D so eviction order is deterministic.
    let base = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    for (offset, id) in ids.iter().enumerate() {
        let path = tier_path(&root, id, Tier::Large);
        let file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
        file.set_modified(base + Duration::from_secs(offset as u64 * 100))
            .unwrap();
    }
    let one = std::fs::metadata(tier_path(&root, ids[0], Tier::Large))
        .unwrap()
        .len();

    // Serve A (oldest): touch-on-serve bumps it to now → newest.
    assert!(read_bytes(&root, ids[0], Tier::Large, true).is_some());

    enforce_lru_amortized(&root, one * 3, one * 4);

    assert!(has(&root, ids[0], Tier::Large), "touched A must survive");
    assert!(!has(&root, ids[1], Tier::Large), "oldest B must be evicted");
    assert!(has(&root, ids[2], Tier::Large));
    assert!(has(&root, ids[3], Tier::Large));

    let _ = std::fs::remove_dir_all(&root);
}
