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
use crate::operators::lut3d::{apply_3d_lut, to_cube_string};
use crate::pipeline::LinearImage;

// A hermetic, unique scratch dir under the OS temp root (no reliance on any
// checked-in fixture — the test writes the whole pack tree it scans).
fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("redlnx_packs_test_{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("mk scratch");
    dir
}

fn write_pack(root: &Path, name: &str, manifest: &str, files: &[(&str, &[u8])]) {
    let pack_dir = root.join(name);
    std::fs::create_dir_all(&pack_dir).unwrap();
    std::fs::write(pack_dir.join("pack.json"), manifest).unwrap();
    for (file, bytes) in files {
        std::fs::write(pack_dir.join(file), bytes).unwrap();
    }
}

fn row(pixels: Vec<[f32; 3]>) -> LinearImage {
    LinearImage {
        width: pixels.len() as u32,
        height: 1,
        pixels,
    }
}

#[test]
fn malformed_pack_is_skipped_loud_not_fatal() {
    let root = scratch("malformed");
    // Bad JSON manifest — must not abort the scan of its healthy neighbour.
    write_pack(
        &root,
        "broken",
        "{ this is not json",
        &[("x.cube", b"nope")],
    );
    write_pack(
        &root,
        "healthy",
        r#"{ "name": "healthy", "kind": "lut",
                "entries": [ { "key": "id", "file": "id.cube", "label": "Id" } ] }"#,
        &[("id.cube", to_cube_string(&Lut3D::identity(2)).as_bytes())],
    );
    let reg = PackLoader::scan(&[root]);
    assert_eq!(reg.len(), 1, "broken pack skipped, healthy one survives");
    assert!(reg.get("healthy/id").is_some());
}

#[test]
fn path_like_manifest_key_is_skipped() {
    let root = scratch("unsafe_key");
    write_pack(
        &root,
        "safe",
        r#"{ "name": "safe", "kind": "lut",
                "entries": [
                  { "key": "../evil", "file": "evil.cube", "label": "Evil" },
                  { "key": "ok",      "file": "ok.cube",   "label": "Ok" } ] }"#,
        &[
            ("evil.cube", to_cube_string(&Lut3D::identity(2)).as_bytes()),
            ("ok.cube", to_cube_string(&Lut3D::identity(2)).as_bytes()),
        ],
    );
    let reg = PackLoader::scan(&[root]);
    assert!(reg.get("safe/../evil").is_none());
    assert!(reg.get("safe/ok").is_some());
}

#[test]
fn bundled_t3mujin_pack_loads_and_applies() {
    // End-to-end on the real shipped asset dir (committed): the t3mujin
    // pack must resolve every curated entry and each cube must apply.
    let bundled = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/packs");
    let reg = PackLoader::scan(&[bundled]);
    assert_eq!(
        reg.looks().filter(|look| look.pack == "t3mujin").count(),
        24,
        "24 curated t3mujin looks bundled"
    );

    let acros = reg
        .get("t3mujin/black-and-white-fuji-neopan-acros-100")
        .expect("Acros 100 look present");
    assert_eq!(acros.attribution, "t3mujinpack © 2017 João Almeida (MIT)");
    assert_eq!(acros.lut.size, 25, "resampled to 25^3");

    // A B&W emulation desaturates a coloured input (a real look, not a no-op).
    let mut img = row(vec![[0.8, 0.2, 0.2]]);
    apply_3d_lut(&mut img, &acros.lut);
    let [r, g, b] = img.pixels[0];
    assert!(
        (r - g).abs() < 0.12 && (g - b).abs() < 0.12,
        "B&W look should pull channels together: {:?}",
        img.pixels[0]
    );
}
