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
use crate::raster_store::RasterStore;

fn ramp(width: u32, height: u32) -> Vec<f32> {
    let count = (width * height) as usize;
    (0..count)
        .map(|i| i as f32 / (count - 1).max(1) as f32)
        .collect()
}

/// A selection written to disk and read back keeps its content address, so
/// the sidecar's reference still resolves and the reopened mask covers the
/// same pixels instead of a slightly different region.
#[test]
fn a_written_selection_reloads_to_the_same_content_address() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = RasterStore::new();
    let key = store.upload(37, 11, quantize(ramp(37, 11)));
    let entry = store.get(&key).expect("uploaded");

    let path = write_asset(dir.path(), key.as_str(), &entry).expect("asset written");
    let reloaded = read_asset(&path).expect("asset read");

    assert_eq!((reloaded.width, reloaded.height), (37, 11));
    assert_eq!(reloaded.weights, entry.weights, "weights must survive");
    let reloaded_key = store.upload(reloaded.width, reloaded.height, reloaded.weights);
    assert_eq!(
        reloaded_key, key,
        "the content address must be a fixed point"
    );

    let depth_weights = ramp(37, 11);
    let depth_key = store.upload(37, 11, depth_weights.clone());
    let depth_path = write_f32_asset(
        dir.path(),
        depth_key.as_str(),
        &store.get(&depth_key).expect("depth uploaded"),
    )
    .expect("f32 asset written");
    let depth_reloaded = read_f32_asset(&depth_path).expect("f32 asset read");
    assert_eq!(
        depth_reloaded
            .weights
            .iter()
            .map(|v| v.to_bits())
            .collect::<Vec<_>>(),
        depth_weights
            .iter()
            .map(|v| v.to_bits())
            .collect::<Vec<_>>()
    );
    let depth_reloaded_key = store.upload(
        depth_reloaded.width,
        depth_reloaded.height,
        depth_reloaded.weights,
    );
    assert_eq!(
        depth_reloaded_key, depth_key,
        "unquantized depth must keep its content address"
    );

    let mut invalid = std::fs::read(&depth_path).expect("f32 bytes");
    invalid[F32_HEADER_BYTES..F32_HEADER_BYTES + 4]
        .copy_from_slice(&f32::NAN.to_bits().to_le_bytes());
    std::fs::write(&depth_path, invalid).expect("nonfinite f32 asset");
    assert!(
        read_f32_asset(&depth_path).is_err(),
        "nonfinite weights must fail"
    );

    std::fs::write(&depth_path, b"RLXF32\0\x01\x01").expect("corrupt f32 asset");
    assert!(
        read_f32_asset(&depth_path).is_err(),
        "truncated f32 asset must fail"
    );
}
