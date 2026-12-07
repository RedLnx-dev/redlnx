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

use std::{
    env, fs,
    path::{Path, PathBuf},
};

const ARCHIVE: &str = "native/ncnn-1dd03556.tar.gz";
const DEFINES: &[(&str, &str)] = &[
    ("NCNN_VULKAN", "ON"),
    ("NCNN_C_API", "ON"),
    ("NCNN_BUILD_TOOLS", "OFF"),
    ("NCNN_BUILD_EXAMPLES", "OFF"),
    ("NCNN_BUILD_BENCHMARK", "OFF"),
    ("NCNN_BUILD_TESTS", "OFF"),
    ("NCNN_INT8", "OFF"),
    ("NCNN_VERSION", "20261010"),
];

fn main() {
    // Every cargo configuration (profile, package set, clippy) has its own
    // OUT_DIR, and ncnn with glslang is minutes of C++. The library does not
    // depend on the cargo profile (Release build type, cmake-rs pins its own C
    // flags), so all of them share one build beside the profiles.
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let root = shared_dir(&out_dir).join("ncnn");
    fs::create_dir_all(&root).expect("create ncnn build directory");
    // A concurrent build of the same key waits here instead of repeating it;
    // the OS releases the lock if its holder dies.
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join(".lock"))
        .expect("open ncnn build lock");
    lock.lock().expect("lock ncnn build");
    let stamp = format!("{ARCHIVE} {DEFINES:?}");
    if fs::read_to_string(root.join(".ready")).ok().as_deref() != Some(stamp.as_str()) {
        build_ncnn(&root);
        fs::write(root.join(".ready"), stamp).expect("mark complete ncnn build");
    }
    let include = root.join("include/ncnn");
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .include(&include)
        .file("native/gpu_shim.cpp")
        .compile("redlnx_ncnn_gpu_shim");
    for dir in [root.join("lib"), root.join("lib64")] {
        if dir.exists() {
            println!("cargo:rustc-link-search=native={}", dir.display());
        }
    }
    for library in [
        "ncnn",
        "SPIRV",
        "glslang",
        "MachineIndependent",
        "GenericCodeGen",
        "OSDependent",
        "glslang-default-resource-limits",
    ] {
        println!("cargo:rustc-link-lib=static={library}");
    }
    if cfg!(target_os = "linux") {
        println!("cargo:rustc-link-lib=gomp");
        println!("cargo:rustc-link-lib=dl");
    }
    println!("cargo:rerun-if-changed={ARCHIVE}");
    println!("cargo:rerun-if-changed=native/gpu_shim.cpp");
}

fn build_ncnn(root: &Path) {
    let source = root.join("source");
    if fs::read_to_string(source.join(".ready")).ok().as_deref() != Some(ARCHIVE) {
        if source.exists() {
            fs::remove_dir_all(&source).expect("remove stale ncnn source");
        }
        fs::create_dir_all(&source).expect("create ncnn source directory");
        let archive = fs::File::open(ARCHIVE).expect("open pinned ncnn source");
        tar::Archive::new(flate2::read::GzDecoder::new(archive))
            .unpack(&source)
            .expect("unpack pinned ncnn source");
        fs::write(source.join(".ready"), ARCHIVE).expect("mark complete ncnn source");
    }
    let mut config = cmake::Config::new(&source);
    config.profile("Release").out_dir(root);
    for (name, value) in DEFINES {
        config.define(name, value);
    }
    // MSBuild compiles one file at a time per project without /MP, and ncnn
    // and glslang are a few large projects. The objects are the same.
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        config.cflag("/MP").cxxflag("/MP");
    }
    config.build();
}

/// The directory holding the profile directories: OUT_DIR is
/// `<target>/<profile>/build/<package>-<hash>/out`.
fn shared_dir(out_dir: &Path) -> PathBuf {
    out_dir
        .ancestors()
        .find(|dir| dir.file_name().is_some_and(|name| name == "build"))
        .and_then(|build| build.parent()?.parent())
        .unwrap_or(out_dir)
        .to_path_buf()
}
