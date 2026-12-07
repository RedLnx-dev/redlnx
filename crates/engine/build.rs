// File - build.rs - lensfun full-DB packaging: concat assets/lensfun/db/*.xml -> 1 gzip blob.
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
// One gzip blob in OUT_DIR instead of one compile-time include per XML file.
// `db::full()` decompresses it once and streams it through the root-agnostic
// parser. Filename order keeps the resolver's dedup priority (subset first,
// then DB files in name order) deterministic. DB *content* stays CC-BY-SA
// (assets/lensfun/NOTICE); this build script is AGPL-3.0 RedLnx.

use std::env;
use std::fs::{self, File};
use std::path::PathBuf;

use flate2::Compression;
use flate2::write::GzEncoder;

fn main() {
    // Runtime lookup, not env!(): a compile-time path is baked into the binary and
    // a compiler cache (sccache) can serve a build script from another checkout.
    let manifest = env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR set by cargo");
    let db_dir = PathBuf::from(manifest).join("../../assets/lensfun/db");

    // Every db/*.xml in name order; schema files (.dtd/.xsd) and timestamp.txt
    // are skipped.
    let mut files: Vec<PathBuf> = fs::read_dir(&db_dir)
        .unwrap_or_else(|e| panic!("read lensfun db dir {db_dir:?}: {e}"))
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "xml"))
        .collect();
    files.sort();

    let mut concatenated = Vec::new();
    for path in &files {
        let bytes = fs::read(path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
        concatenated.extend_from_slice(&bytes);
        // Newline guard so the last byte of one file never fuses with the first
        // of the next: the streaming parser then sees clean back-to-back roots.
        concatenated.push(b'\n');
        println!("cargo:rerun-if-changed={}", path.display());
    }

    let out_path =
        PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR set by cargo")).join("lensfun-db.gz");
    let file = File::create(&out_path).unwrap_or_else(|e| panic!("create {out_path:?}: {e}"));
    let mut encoder = GzEncoder::new(file, Compression::default());
    use std::io::Write;
    encoder
        .write_all(&concatenated)
        .unwrap_or_else(|e| panic!("gzip lensfun blob: {e}"));
    encoder
        .finish()
        .unwrap_or_else(|e| panic!("finish lensfun blob: {e}"));

    // Re-run when files are added/removed from the directory, too.
    println!("cargo:rerun-if-changed={}", db_dir.display());
}
