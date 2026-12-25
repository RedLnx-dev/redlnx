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

//! Stages what the installer lays down beside the executable
//! (`bundle.resources` in `tauri.conf.json`): the bundled models
//! (`ensure_bundled_models_present`), the ONNX Runtime CPU core in
//! `gen/runtime` on Windows and macOS (`stage_windows_runtime`,
//! `stage_macos_runtime`; Linux ships none), PostgreSQL 16 with pgvector in
//! `gen/postgresql` (`stage_postgresql`), on Windows the Visual C++ runtime
//! beside the executable and the PostgreSQL programs (`stage_vc_runtime`), and
//! the frontend. Every download is pinned by SHA-256 and cached in
//! `gen/downloads`, so a build with a filled cache runs offline. Everything else the app needs is fetched on the user's
//! machine from the System Check and Settings, or at first use.

use reqwest::blocking::Client;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs::{self, OpenOptions};
use std::io::{self, copy};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use zip::ZipArchive;

#[path = "build_support/frontend.rs"]
mod frontend_stage;

#[path = "../app-support/src/runtime_defaults.rs"]
mod runtime_defaults;
use runtime_defaults::{
    DEFAULT_ORT_VERSION, MACOS_ORT, MACOS_ORT_DYLIB, MACOS_X64_ORT, MACOS_X64_ORT_DYLIB,
    WINDOWS_CUDA_ORT,
};
const WINDOWS_ORT_CORE: &str = "onnxruntime.dll";
const REQUIRED_WINDOWS_WEBGPU_FILES: [&str; 3] =
    ["onnxruntime.dll", "webgpu_dawn.dll", "dxcompiler.dll"];
const REQUIRED_WINDOWS_CUDA_ORT_DLLS: [&str; 3] = [
    "onnxruntime.dll",
    "onnxruntime_providers_shared.dll",
    "onnxruntime_providers_cuda.dll",
];
const REQUIRED_MODEL_FILES: [&str; 4] = [
    "scene_classifier.onnx",
    "face_detection_yunet_n_2024.onnx",
    "face_detection_yolov8n_1024x4.onnx",
    "face_recognition_sface_2021dec_dyn.onnx",
];
const CUDA_DLL_PREFIXES: [&str; 8] = [
    "cublas", "cudart", "cudnn", "cufft", "curand", "cusparse", "nvrtc", "zlibwapi",
];
const MOLTENVK_VERSION: &str = "1.4.2";
const MOLTENVK_ARCHIVE_SHA256: &str =
    "f95765a6229cb7b915990a2890ce12ebe36a730b021545d3d52ae69ce4c4024e";
const MSVC_DLL_NAMES: [&str; 4] = [
    "msvcp140.dll",
    "vcruntime140.dll",
    "vcruntime140_1.dll",
    "concrt140.dll",
];
/// The Visual C++ runtime the app, ONNX Runtime and the PostgreSQL programs
/// import, closed over the DLLs' own imports (a PE import scan of the shipped
/// binaries), each with the redistributable folder (`Microsoft.VC<n>.<folder>`)
/// that holds it.
const VC_RUNTIME_DLLS: [(&str, &str); 5] = [
    ("CRT", "vcruntime140.dll"),
    ("CRT", "vcruntime140_1.dll"),
    ("CRT", "msvcp140.dll"),
    ("CRT", "msvcp140_1.dll"),
    ("OpenMP", "vcomp140.dll"),
];
/// The catalog's PostgreSQL 16 server and pgvector, shipped in the bundle's
/// `postgresql/` resource so a catalog starts offline from the app's own files.
const POSTGRESQL_VERSION: &str = "16.16.0";
const PGVECTOR_RELEASE: &str = "0.16.105";
/// (target, PostgreSQL package SHA-256, pgvector package SHA-256)
const POSTGRESQL_PACKAGES: [(&str, &str, &str); 5] = [
    (
        "x86_64-pc-windows-msvc",
        "4557b8251bb967c1c09eab57439fb2f1179d35c70debfc692fe637bb08d2f20c",
        "a9c63a3e51c09c18f192277a28be3fb021f3872a7cc2d23e4ca06e10f2c99571",
    ),
    (
        "aarch64-apple-darwin",
        "b7f002d554cd8a916d189e24b8f885d088b7909bb6d2de092f82c10274cb8251",
        "66b8af9e38510007a7041f5e25e7975685cd219c9fd1459d779a0762abc5600b",
    ),
    (
        "x86_64-unknown-linux-gnu",
        "f668fbc685cdcb71d6a82f57035bed7d97b059e2d8a1d3adf317ec36c5e861d2",
        "ffa189a117ad2e3a3b2f5d73ef3f8130db3e062d2e82063350dee5201798e922",
    ),
    (
        "x86_64-apple-darwin",
        "6bcc3f98c76fdb4b52bf4e59781308ea996058941566579a0961b3a25626b6bb",
        "4b1d54d1098a13c9d98803bcc04cc3d2c1079f92c5f4580bfa1ec1eccadc3d8d",
    ),
    (
        "aarch64-unknown-linux-gnu",
        "05f13472e1da9df11e801fc7b1ad92408ba02fb6af7f7cbaffd346934a5e5b0a",
        "3f7619b1c8bca8c0b1851a8420ef25e10ea027f9089d58586063f1cd0b9fc002",
    ),
];
/// Shared libraries outside the load graph of `postgres`, `pg_ctl`, `initdb`
/// and the server modules, measured on the pinned packages: PL/Python and its
/// runtime, the LLVM JIT, psql's line editing and the ECPG client. On Linux,
/// keyutils, libstdc++ and libgcc_s (LGPL and GPL) are loaded from the system
/// instead: the deb and rpm in `tauri.conf.json` depend on them.
const UNSHIPPED_POSTGRESQL_LIBRARIES: [&str; 34] = [
    "python",
    "libpython",
    "plpython",
    "hstore_plpython",
    "jsonb_plpython",
    "ltree_plpython",
    "libmpdec",
    "libsqlite3",
    "libffi",
    "libexpat",
    "libbz2",
    "libdb-",
    "libnsl",
    "libtirpc",
    "libcrypt.so",
    "libuuid.so",
    "libLLVM",
    "llvmjit",
    "libunwind",
    "libreadline",
    "libncursesw",
    "libtinfo",
    "libpanelw",
    "libecpg",
    "libpgtypes",
    "pkgconf",
    "libexslt",
    "icuio",
    "icutu",
    "legacy",
    "charset",
    "libkeyutils",
    "libstdc++",
    "libgcc_s",
];

fn main() {
    emit_build_metadata();
    // Tauri builds every async command's future on the main thread, whose stack
    // the MSVC linker sizes at 1 MB (8 MB on Linux and macOS). Develop and
    // catalog commands hold futures of 100-360 KB, copied a few times down the
    // spawn chain, and the deepest overflowed it.
    if env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|target_env| target_env == "msvc") {
        println!("cargo:rustc-link-arg-bins=/STACK:8388608");
    }
    println!("cargo:rerun-if-changed=../app-support/src/runtime_defaults.rs");
    println!("cargo:rerun-if-env-changed=REDLNX_ORT_RUNTIME_DIR");
    println!("cargo:rerun-if-env-changed=REDLNX_CUDA_BIN_DIR");
    println!("cargo:rerun-if-env-changed=REDLNX_CUDNN_BIN_DIR");
    println!("cargo:rerun-if-env-changed=CUDA_PATH");
    println!("cargo:rerun-if-env-changed=CUDNN_PATH");
    println!("cargo:rerun-if-changed=tauri.conf.json");

    if let Err(error) = assemble_index_html() {
        panic!("failed to assemble ui/index.html: {error}");
    }
    // Dev serves the UI live from `./ui`: `gen/frontend` is staged only because
    // tauri-build requires it, without rerun-if-changed, so UI edits don't
    // relink.
    let live_frontend = env::var("REDLNX_FRONTEND_LIVE").is_ok_and(|value| value == "1");
    println!("cargo:rerun-if-env-changed=REDLNX_FRONTEND_LIVE");
    if let Err(error) = frontend_stage::stage(
        &PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is set")),
        !live_frontend,
    ) {
        panic!("failed to stage production frontend: {error}");
    }

    if let Err(error) = ensure_bundled_models_present() {
        panic!("missing bundled model assets: {error}");
    }

    if let Err(error) = ensure_resource_stage_dirs() {
        panic!("failed to create resource stage directories: {error}");
    }

    if env::var("CARGO_CFG_TARGET_OS").ok().as_deref() == Some("windows")
        && let Err(error) = stage_windows_runtime()
    {
        panic!("failed to stage Windows ONNX runtime: {error}");
    }

    if env::var("CARGO_CFG_TARGET_OS").ok().as_deref() == Some("macos")
        && let Err(error) = stage_macos_runtime()
    {
        panic!("failed to stage macOS runtime: {error}");
    }

    if let Err(error) = stage_postgresql() {
        panic!("failed to stage PostgreSQL: {error}");
    }

    if target_is_windows()
        && let Err(error) = stage_vc_runtime()
    {
        panic!("failed to stage the Visual C++ runtime: {error}");
    }

    tauri_build::build()
}

/// Assemble `ui/index.html` (generated, git-ignored) from `ui/index.shell.html`
/// and `ui/partials/**`. Tauri's asset server falls unknown paths back to
/// `index.html`, so the partials cannot be fetched at runtime.
///
/// `<div data-partial="NAME"[ data-internal]></div>` mounts are replaced with
/// the contents of `ui/partials/NAME.html` (or `ui/partials/_internal/…`).
/// With `REDLNX_PUBLIC_BUILD=1`, `data-internal` mounts and any line carrying
/// `data-internal-nav` are dropped, fully excluding internal-only features.
fn assemble_index_html() -> Result<(), String> {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").map_err(|e| e.to_string())?);
    let ui_dir = manifest_dir.join("ui");
    let shell_path = ui_dir.join("index.shell.html");
    let out_path = ui_dir.join("index.html");
    let public_build = env::var("REDLNX_PUBLIC_BUILD").is_ok_and(|v| v == "1");

    println!("cargo:rerun-if-env-changed=REDLNX_PUBLIC_BUILD");
    println!("cargo:rerun-if-changed={}", shell_path.display());
    // Cargo scans a watched directory recursively, so `partials` covers
    // `partials/_internal`. That one is not watched by name: git keeps no empty
    // directory, and a watched path that does not exist reruns this script on
    // every build.
    let partials_dir = ui_dir.join("partials");
    println!("cargo:rerun-if-changed={}", partials_dir.display());
    if let Ok(entries) = fs::read_dir(&partials_dir) {
        for entry in entries.filter_map(|e| e.ok()) {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) == Some("html") {
                println!("cargo:rerun-if-changed={}", path.display());
            }
        }
    }

    let shell = fs::read_to_string(&shell_path)
        .map_err(|e| format!("read {}: {e}", shell_path.display()))?;

    let mount_prefix = "<div data-partial=\"";
    let mut out = String::with_capacity(shell.len() * 4);
    for line in shell.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix(mount_prefix) {
            let name = rest
                .split('"')
                .next()
                .filter(|n| !n.is_empty())
                .ok_or_else(|| format!("malformed data-partial mount: {}", trimmed.trim_end()))?;
            let internal = trimmed.contains("data-internal");
            if internal && public_build {
                continue;
            }
            let sub = if internal {
                "partials/_internal"
            } else {
                "partials"
            };
            let part_path = ui_dir.join(sub).join(format!("{name}.html"));
            let body = fs::read_to_string(&part_path)
                .map_err(|e| format!("read partial {}: {e}", part_path.display()))?;
            out.push_str(&body);
            if !body.ends_with('\n') {
                out.push('\n');
            }
            continue;
        }
        if public_build && line.contains("data-internal-nav") {
            continue;
        }
        out.push_str(line);
    }

    // Idempotent: only rewrite when the result changed, so editing unrelated
    // files does not retrigger the Tauri dev watcher in a loop.
    if fs::read_to_string(&out_path).ok().as_deref() != Some(out.as_str()) {
        fs::write(&out_path, &out).map_err(|e| format!("write {}: {e}", out_path.display()))?;
        println!(
            "cargo:warning=Assembled ui/index.html from index.shell.html + partials/ ({} bytes{})",
            out.len(),
            if public_build { ", public build" } else { "" }
        );
    }

    // Presence check only (never runs bun).
    ensure_referenced_svelte_entries(&out, &ui_dir)
}

/// Fail the build if `index.html` references a compiled Svelte island entry
/// (`…/svelte/dist/<name>.js`) that does not exist on disk.
///
/// Islands are compiled by Bun (`bun run build` in `ui/svelte`), never by
/// cargo; without this a missing build shows a blank island. Only `.js`
/// entries are checked (a style-less island emits no CSS).
fn ensure_referenced_svelte_entries(assembled_html: &str, ui_dir: &Path) -> Result<(), String> {
    let mut missing = Vec::new();
    let mut seen = BTreeSet::new();
    for src in extract_attr_values(assembled_html, "src") {
        let path = src.trim();
        if !(path.contains("svelte/dist/") && path.ends_with(".js")) {
            continue;
        }
        if !seen.insert(path.to_string()) {
            continue;
        }
        let rel = path.trim_start_matches("./");
        if !ui_dir.join(rel).is_file() {
            missing.push(path.to_string());
        }
    }
    if missing.is_empty() {
        return Ok(());
    }
    Err(format!(
        "ui/index.html references Svelte island entr{} that {} not been built: {}.\n\
         These are AOT-compiled by Bun, not by cargo. Run `bun install && bun run build` in \
         crates/app/ui/svelte to produce crates/app/ui/svelte/dist/, then re-run the build. A public build \
         (REDLNX_PUBLIC_BUILD=1) excludes the internal probe and does not need this.",
        if missing.len() == 1 { "y" } else { "ies" },
        if missing.len() == 1 { "has" } else { "have" },
        missing.join(", ")
    ))
}

/// Every `<attr>="value"` value for `attr` in `html`. No HTML parse: the
/// assembled file is our own markup.
fn extract_attr_values(html: &str, attr: &str) -> Vec<String> {
    let needle = format!("{attr}=\"");
    let mut values = Vec::new();
    let mut rest = html;
    while let Some(pos) = rest.find(&needle) {
        let after = &rest[pos + needle.len()..];
        match after.find('"') {
            Some(end) => {
                values.push(after[..end].to_string());
                rest = &after[end + 1..];
            }
            None => break,
        }
    }
    values
}

fn ensure_bundled_models_present() -> Result<(), String> {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").map_err(|e| e.to_string())?);
    let models_dir = manifest_dir.join("..").join("..").join("models");
    let mut missing = Vec::new();

    for file_name in REQUIRED_MODEL_FILES {
        let model_path = models_dir.join(file_name);
        println!("cargo:rerun-if-changed={}", model_path.display());
        if !model_path.is_file() {
            missing.push(file_name);
        }
    }

    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "missing required model files in {}: {}",
            models_dir.display(),
            missing.join(", ")
        ))
    }
}

fn emit_build_metadata() {
    let manifest_dir =
        PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".to_string()));
    let repo_root = manifest_dir
        .parent()
        .and_then(|path| path.parent())
        .unwrap_or(manifest_dir.as_path());

    // Only an installable build (`release`, `release-fast`) names its commit;
    // tracking HEAD elsewhere would recompile the app after every commit.
    if env::var("PROFILE").as_deref() == Ok("release") {
        emit_git_rerun_paths(repo_root);
    }

    let git_sha = git_output(repo_root, &["rev-parse", "--short=8", "HEAD"])
        .unwrap_or_else(|| "nogit".to_string());
    let git_branch = git_output(repo_root, &["rev-parse", "--abbrev-ref", "HEAD"])
        .unwrap_or_else(|| "detached".to_string());
    let build_timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs().to_string())
        .unwrap_or_else(|_| "0".to_string());
    let app_version = load_tauri_app_version(&manifest_dir)
        .unwrap_or_else(|| env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".to_string()));
    let version_label = format!("v{}+{}", app_version, git_sha);

    println!("cargo:rustc-env=REDLNX_APP_VERSION={app_version}");
    println!("cargo:rustc-env=REDLNX_BUILD_GIT_SHA={git_sha}");
    println!("cargo:rustc-env=REDLNX_BUILD_GIT_BRANCH={git_branch}");
    println!("cargo:rustc-env=REDLNX_BUILD_TIMESTAMP={build_timestamp}");
    println!("cargo:rustc-env=REDLNX_BUILD_VERSION_LABEL={version_label}");
}

fn load_tauri_app_version(manifest_dir: &Path) -> Option<String> {
    let config_path = manifest_dir.join("tauri.conf.json");
    let config = fs::read_to_string(config_path).ok()?;
    let parsed: Value = serde_json::from_str(&config).ok()?;
    parsed.get("version")?.as_str().map(str::to_string)
}

fn git_output(repo_root: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(repo_root)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let value = String::from_utf8(output.stdout).ok()?;
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn emit_git_rerun_paths(repo_root: &Path) {
    let git_path = repo_root.join(".git");
    if !git_path.exists() {
        return;
    }

    let git_dir = if git_path.is_dir() {
        git_path
    } else {
        resolve_gitdir_from_file(repo_root, &git_path).unwrap_or(git_path)
    };

    let head_path = git_dir.join("HEAD");
    println!("cargo:rerun-if-changed={}", head_path.display());

    if let Ok(head_contents) = fs::read_to_string(&head_path)
        && let Some(reference) = head_contents.trim().strip_prefix("ref: ")
    {
        let ref_path = git_dir.join(reference);
        println!("cargo:rerun-if-changed={}", ref_path.display());
    }
}

fn resolve_gitdir_from_file(repo_root: &Path, git_file: &Path) -> Option<PathBuf> {
    let contents = fs::read_to_string(git_file).ok()?;
    let raw = contents.trim().strip_prefix("gitdir: ")?;
    let path = PathBuf::from(raw);
    if path.is_absolute() {
        Some(path)
    } else {
        Some(repo_root.join(path))
    }
}

struct RuntimeStageLock(fs::File);

impl RuntimeStageLock {
    fn acquire(manifest_dir: &Path) -> Result<Self, String> {
        let workspace_root = manifest_dir
            .parent()
            .and_then(Path::parent)
            .ok_or_else(|| {
                format!(
                    "cannot resolve workspace root from {}",
                    manifest_dir.display()
                )
            })?;
        let lock_dir = workspace_root.join("target");
        fs::create_dir_all(&lock_dir).map_err(|e| {
            format!(
                "failed to create runtime lock dir {}: {e}",
                lock_dir.display()
            )
        })?;
        let lock_path = lock_dir.join(".redlnx-runtime-stage.lock");
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&lock_path)
            .map_err(|e| {
                format!(
                    "failed to open runtime stage lock {}: {e}",
                    lock_path.display()
                )
            })?;
        fs4::FileExt::lock(&file)
            .map_err(|e| format!("failed to lock runtime stage {}: {e}", lock_path.display()))?;
        Ok(Self(file))
    }
}

impl Drop for RuntimeStageLock {
    fn drop(&mut self) {
        let _ = fs4::FileExt::unlock(&self.0);
    }
}

type RuntimeStageManifest = BTreeMap<String, u64>;

fn expected_runtime_stage(ort_dir: &Path, bundle_cuda: bool) -> io::Result<RuntimeStageManifest> {
    let mut expected = RuntimeStageManifest::new();
    collect_expected_files(&mut expected, ort_dir, staged_ort_asset(bundle_cuda))?;
    if bundle_cuda {
        for source_dir in cuda_search_dirs() {
            collect_expected_files(&mut expected, &source_dir, is_cuda_runtime_asset)?;
        }
    }
    Ok(expected)
}

fn collect_expected_files(
    expected: &mut RuntimeStageManifest,
    source_dir: &Path,
    predicate: fn(&str) -> bool,
) -> io::Result<()> {
    if !source_dir.is_dir() {
        return Ok(());
    }
    for entry in fs::read_dir(source_dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let file_name = entry.file_name().to_string_lossy().to_string();
        if file_name.eq_ignore_ascii_case("runtime-manifest.txt") || !predicate(&file_name) {
            continue;
        }
        expected.insert(file_name, entry.metadata()?.len());
    }
    Ok(())
}

fn runtime_stage_matches(stage_dir: &Path, expected: &RuntimeStageManifest) -> io::Result<bool> {
    if !stage_dir.join(WINDOWS_ORT_CORE).is_file() {
        return Ok(false);
    }
    let mut actual = RuntimeStageManifest::new();
    for entry in fs::read_dir(stage_dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            return Ok(false);
        }
        let file_name = entry.file_name().to_string_lossy().to_string();
        if file_name.eq_ignore_ascii_case("runtime-manifest.txt") {
            continue;
        }
        actual.insert(file_name, entry.metadata()?.len());
    }
    if actual != *expected {
        return Ok(false);
    }
    let manifest = fs::read_to_string(stage_dir.join("runtime-manifest.txt"))?;
    Ok(manifest == runtime_manifest_contents(expected))
}

fn runtime_manifest_contents(files: &RuntimeStageManifest) -> String {
    let mut rows: BTreeSet<&str> = files.keys().map(String::as_str).collect();
    rows.insert("runtime-manifest.txt");
    rows.into_iter().map(|row| format!("{row}\n")).collect()
}

fn stage_windows_runtime() -> Result<(), String> {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").map_err(|e| e.to_string())?);
    let stage_dir = manifest_dir.join("gen").join("runtime");
    let downloads_dir = manifest_dir.join("gen").join("downloads");

    // Windows cannot rename over a directory while a DLL in it is open, so
    // writers serialize on a process-scoped lock (released on crash, shared
    // across CARGO_TARGET_DIR values).
    let _stage_lock = RuntimeStageLock::acquire(&manifest_dir)?;
    fs::create_dir_all(&downloads_dir)
        .map_err(|e| format!("failed to create download cache: {e}"))?;

    let ort_dir = prepare_ort_runtime(&downloads_dir)?;
    let bundle_cuda = env::var("REDLNX_BUNDLE_CUDA").is_ok_and(|v| v == "1");
    let expected = expected_runtime_stage(&ort_dir, bundle_cuda)
        .map_err(|e| format!("failed to inspect expected runtime assets: {e}"))?;
    if expected.is_empty() {
        return Err(format!(
            "no ORT runtime assets found in {}",
            ort_dir.display()
        ));
    }
    if runtime_stage_matches(&stage_dir, &expected)
        .map_err(|e| format!("failed to inspect staged runtime assets: {e}"))?
    {
        println!(
            "cargo:warning=Windows runtime stage unchanged; skipping reset/copy in {}",
            stage_dir.display()
        );
        return Ok(());
    }

    reset_stage_dir(&stage_dir).map_err(|e| format!("failed to reset stage dir: {e}"))?;
    copy_matching_from_dir(&ort_dir, &stage_dir, staged_ort_asset(bundle_cuda))
        .map_err(|e| format!("failed to copy ORT runtime assets: {e}"))?;
    if !stage_dir.join(WINDOWS_ORT_CORE).is_file() {
        return Err(format!(
            "no ONNX Runtime core {WINDOWS_ORT_CORE} found in {}",
            ort_dir.display()
        ));
    }

    // The installer carries the core alone, so inference runs on the CPU out
    // of the box. Every accelerated flavour (CUDA providers and CUDA/cuDNN,
    // WebGPU, DirectML) is a Settings download into the managed runtime, with
    // its own core beside it. An all-in-one installer sets REDLNX_BUNDLE_CUDA=1
    // to stage the providers and the build machine's CUDA/cuDNN DLLs.
    if bundle_cuda {
        let staged_cuda = stage_cuda_dependencies(&stage_dir)
            .map_err(|e| format!("failed to copy CUDA dependencies: {e}"))?;
        if staged_cuda.is_empty() {
            println!("cargo:warning=REDLNX_BUNDLE_CUDA=1 but no CUDA/cuDNN DLLs found to stage");
        }
    }

    write_runtime_manifest(&stage_dir).map_err(|e| format!("failed to write manifest: {e}"))?;
    println!(
        "cargo:warning=Staged Windows runtime assets in {}",
        stage_dir.display()
    );
    Ok(())
}

/// macOS ships neither the ONNX Runtime core (CoreML is compiled into it, on
/// Apple silicon and on Intel) nor the Vulkan driver ncnn runs on, so the bundle
/// carries both: the core in `Resources/gen/runtime`, where the app looks for
/// it, and MoltenVK in `Contents/Frameworks` (`bundle.macOS.frameworks`).
fn stage_macos_runtime() -> Result<(), String> {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").map_err(|e| e.to_string())?);
    let downloads_dir = manifest_dir.join("gen").join("downloads");
    fs::create_dir_all(&downloads_dir)
        .map_err(|e| format!("failed to create download cache: {e}"))?;

    let (ort, ort_dylib) = if env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64") {
        (MACOS_X64_ORT, MACOS_X64_ORT_DYLIB)
    } else {
        (MACOS_ORT, MACOS_ORT_DYLIB)
    };
    let ort_archive = fetch_pinned(ort.url, &downloads_dir.join(ort.archive), ort.sha256)?;
    let moltenvk_archive = fetch_pinned(
        &format!(
            "https://github.com/KhronosGroup/MoltenVK/releases/download/v{MOLTENVK_VERSION}/MoltenVK-macos.tar"
        ),
        &downloads_dir.join(format!("MoltenVK-macos-{MOLTENVK_VERSION}.tar")),
        MOLTENVK_ARCHIVE_SHA256,
    )?;

    let runtime_dir = manifest_dir.join("gen").join("runtime");
    let frameworks_dir = manifest_dir.join("gen").join("frameworks");
    for dir in [&runtime_dir, &frameworks_dir] {
        reset_stage_dir(dir).map_err(|e| format!("failed to reset {}: {e}", dir.display()))?;
    }
    extract_zip_entries(
        &ort_archive,
        &[
            (ort_dylib, runtime_dir.join("libonnxruntime.dylib")),
            ("LICENSE", runtime_dir.join("LICENSE")),
            (
                "ThirdPartyNotices.txt",
                runtime_dir.join("ThirdPartyNotices.txt"),
            ),
        ],
    )?;
    let moltenvk_file = fs::File::open(&moltenvk_archive)
        .map_err(|e| format!("failed to open {}: {e}", moltenvk_archive.display()))?;
    extract_tar_entries(
        moltenvk_file,
        &[
            (
                "MoltenVK/MoltenVK/dynamic/dylib/macOS/libMoltenVK.dylib".to_string(),
                frameworks_dir.join("libMoltenVK.dylib"),
            ),
            (
                "MoltenVK/LICENSE".to_string(),
                runtime_dir.join("LICENSE-MoltenVK"),
            ),
        ],
    )?;
    Ok(())
}

/// A pinned download into the build cache. A cached copy is reused only when
/// it matches `sha256`; a download that does not is removed, never staged.
fn fetch_pinned(url: &str, archive_path: &Path, sha256: &str) -> Result<PathBuf, String> {
    if archive_path.exists() && sha256_hex_build(archive_path)? == sha256 {
        return Ok(archive_path.to_path_buf());
    }
    println!("cargo:warning=Downloading {url}");
    if let Err(error) = download_archive(url, archive_path) {
        let _ = fs::remove_file(archive_path);
        return Err(format!(
            "{error}. To build offline, download {url} and place it at {}.",
            archive_path.display()
        ));
    }
    let actual = sha256_hex_build(archive_path)?;
    if actual != sha256 {
        let _ = fs::remove_file(archive_path);
        return Err(format!(
            "checksum mismatch for {url}: expected {sha256}, got {actual}; the file was removed"
        ));
    }
    Ok(archive_path.to_path_buf())
}

/// Unpack the listed tar entries (archive path, destination). A missing entry
/// fails the build, so a changed upstream layout never ships an empty bundle.
fn extract_tar_entries(reader: impl io::Read, entries: &[(String, PathBuf)]) -> Result<(), String> {
    let mut pending: BTreeMap<&str, &Path> = entries
        .iter()
        .map(|(from, to)| (from.as_str(), to.as_path()))
        .collect();
    let mut archive = tar::Archive::new(reader);
    for entry in archive
        .entries()
        .map_err(|e| format!("failed to read archive: {e}"))?
    {
        let mut entry = entry.map_err(|e| format!("failed to read archive entry: {e}"))?;
        let path = entry
            .path()
            .map_err(|e| format!("failed to read archive entry path: {e}"))?
            .to_string_lossy()
            .into_owned();
        if let Some(destination) = pending.remove(path.as_str()) {
            entry
                .unpack(destination)
                .map_err(|e| format!("failed to extract {path}: {e}"))?;
        }
    }
    match pending.keys().next() {
        Some(missing) => Err(format!("archive has no {missing}")),
        None => Ok(()),
    }
}

/// Unpack the listed zip entries (entry name, destination). A missing entry
/// fails the build, as in `extract_tar_entries`.
fn extract_zip_entries(archive_path: &Path, entries: &[(&str, PathBuf)]) -> Result<(), String> {
    let file = fs::File::open(archive_path)
        .map_err(|e| format!("failed to open {}: {e}", archive_path.display()))?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| format!("failed to read {}: {e}", archive_path.display()))?;
    for (name, destination) in entries {
        let mut entry = archive
            .by_name(name)
            .map_err(|e| format!("{} has no {name}: {e}", archive_path.display()))?;
        let mut output = fs::File::create(destination)
            .map_err(|e| format!("failed to create {}: {e}", destination.display()))?;
        copy(&mut entry, &mut output).map_err(|e| format!("failed to extract {name}: {e}"))?;
    }
    Ok(())
}

/// Where the pgvector package of `target` is published: upstream's compiled
/// release, or RedLnx's own build for the targets that release leaves out.
fn pgvector_url(target: &str) -> String {
    let name = format!("pgvector-{target}-pg16.zip");
    match target {
        "x86_64-apple-darwin" => format!(
            "https://github.com/RedLnx-deps/redlnx-runtime-deps/releases/download/v2-macos-intel-runtime/{name}"
        ),
        "aarch64-unknown-linux-gnu" => format!(
            "https://github.com/RedLnx-deps/redlnx-runtime-deps/releases/download/v2-linux-arm64-runtime/{name}"
        ),
        _ => format!(
            "https://github.com/portalcorp/pgvector_compiled/releases/download/v{PGVECTOR_RELEASE}/{name}"
        ),
    }
}

/// Stage the pinned PostgreSQL package and pgvector into `gen/postgresql`.
/// `package.txt` records what was staged; a tree that matches it is kept.
fn stage_postgresql() -> Result<(), String> {
    let target = env::var("TARGET").map_err(|e| e.to_string())?;
    let (_, postgresql_sha256, pgvector_sha256) = POSTGRESQL_PACKAGES
        .iter()
        .find(|(packaged, _, _)| *packaged == target)
        .ok_or_else(|| format!("no PostgreSQL package is pinned for {target}"))?;
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").map_err(|e| e.to_string())?);
    let downloads_dir = manifest_dir.join("gen").join("downloads");
    let stage_dir = manifest_dir.join("gen").join("postgresql");
    let package = format!(
        "postgresql {POSTGRESQL_VERSION} {target} {postgresql_sha256}\npgvector {PGVECTOR_RELEASE} {target} {pgvector_sha256}\n"
    );
    let package_path = stage_dir.join("package.txt");

    let _stage_lock = RuntimeStageLock::acquire(&manifest_dir)?;
    if fs::read_to_string(&package_path).ok().as_deref() == Some(package.as_str()) {
        return Ok(());
    }
    fs::create_dir_all(&downloads_dir)
        .map_err(|e| format!("failed to create download cache: {e}"))?;
    let postgresql_root = format!("postgresql-{POSTGRESQL_VERSION}-{target}");
    let postgresql_archive = fetch_pinned(
        &format!(
            "https://github.com/theseus-rs/postgresql-binaries/releases/download/{POSTGRESQL_VERSION}/{postgresql_root}.tar.gz"
        ),
        &downloads_dir.join(format!("{postgresql_root}.tar.gz")),
        postgresql_sha256,
    )?;
    let pgvector_archive = fetch_pinned(
        &pgvector_url(&target),
        &downloads_dir.join(format!("pgvector-{PGVECTOR_RELEASE}-{target}-pg16.zip")),
        pgvector_sha256,
    )?;

    reset_stage_dir(&stage_dir)
        .map_err(|e| format!("failed to reset {}: {e}", stage_dir.display()))?;
    unpack_postgresql(&postgresql_archive, &postgresql_root, &stage_dir)?;
    unpack_pgvector(&pgvector_archive, &stage_dir)?;
    fs::write(&package_path, package)
        .map_err(|e| format!("failed to write {}: {e}", package_path.display()))?;
    println!(
        "cargo:warning=Staged PostgreSQL {POSTGRESQL_VERSION} and pgvector in {}",
        stage_dir.display()
    );
    Ok(())
}

/// Unpack what the catalog's server needs from the PostgreSQL package. Links
/// become copies of their targets, so every installer format carries plain files.
fn unpack_postgresql(archive_path: &Path, root: &str, stage_dir: &Path) -> Result<(), String> {
    let file = fs::File::open(archive_path)
        .map_err(|e| format!("failed to open {}: {e}", archive_path.display()))?;
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(file));
    let mut links = Vec::new();
    for entry in archive
        .entries()
        .map_err(|e| format!("failed to read PostgreSQL package: {e}"))?
    {
        let mut entry =
            entry.map_err(|e| format!("failed to read PostgreSQL package entry: {e}"))?;
        let path = entry
            .path()
            .map_err(|e| format!("failed to read PostgreSQL package entry path: {e}"))?
            .into_owned();
        let relative = path.strip_prefix(root).map_err(|_| {
            format!(
                "PostgreSQL package entry outside {root}: {}",
                path.display()
            )
        })?;
        if !ships_postgresql_file(relative) {
            continue;
        }
        let destination = stage_dir.join(relative);
        let entry_type = entry.header().entry_type();
        if entry_type.is_symlink() || entry_type.is_hard_link() {
            let target = entry
                .link_name()
                .map_err(|e| format!("failed to read link {}: {e}", path.display()))?
                .ok_or_else(|| format!("link {} has no target", path.display()))?
                .into_owned();
            let target = if entry_type.is_hard_link() {
                let target = target
                    .strip_prefix(root)
                    .map_err(|_| format!("link {} leaves {root}", path.display()))?;
                stage_dir.join(target)
            } else {
                destination.with_file_name(target)
            };
            links.push((destination, target));
        } else if entry_type.is_file() {
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
            }
            entry
                .unpack(&destination)
                .map_err(|e| format!("failed to extract {}: {e}", path.display()))?;
            // `unpack` keeps the archive's mode, and the package ships read-only
            // notices: a bundle file its owner cannot write cannot be re-signed
            // or have its extended attributes cleared.
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mut permissions = fs::metadata(&destination)
                    .map_err(|e| format!("failed to read {}: {e}", destination.display()))?
                    .permissions();
                permissions.set_mode(permissions.mode() | 0o200);
                fs::set_permissions(&destination, permissions).map_err(|e| {
                    format!("failed to make {} writable: {e}", destination.display())
                })?;
            }
        }
    }
    // A link can name another link: copy in passes until every target exists.
    while !links.is_empty() {
        let (ready, pending): (Vec<_>, Vec<_>) =
            links.into_iter().partition(|(_, target)| target.is_file());
        if ready.is_empty() {
            return Err(format!(
                "PostgreSQL package links to missing {}",
                pending[0].1.display()
            ));
        }
        for (link, target) in ready {
            if let Some(parent) = link.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
            }
            fs::copy(&target, &link).map_err(|e| {
                format!(
                    "failed to copy {} to {}: {e}",
                    target.display(),
                    link.display()
                )
            })?;
        }
        links = pending;
    }
    let initdb = stage_dir.join("bin").join(if target_is_windows() {
        "initdb.exe"
    } else {
        "initdb"
    });
    if !initdb.is_file() {
        return Err(format!("PostgreSQL package has no {}", initdb.display()));
    }
    Ok(())
}

/// The three programs the catalog runs, the shared libraries the server loads,
/// `share/` and the package's licence notices.
fn ships_postgresql_file(relative: &Path) -> bool {
    let parts: Vec<&str> = relative.iter().filter_map(|part| part.to_str()).collect();
    let shipped_library = |name: &str| {
        is_shared_library(name)
            && !UNSHIPPED_POSTGRESQL_LIBRARIES
                .iter()
                .any(|unshipped| name.starts_with(unshipped))
    };
    match parts.as_slice() {
        ["LICENSE"] => true,
        ["share", ..] | ["dependency-notices", ..] => true,
        ["bin", name] => {
            matches!(
                name.trim_end_matches(".exe"),
                "postgres" | "pg_ctl" | "initdb"
            ) || shipped_library(name)
        }
        ["lib", name] => shipped_library(name),
        _ => false,
    }
}

fn is_shared_library(name: &str) -> bool {
    name.ends_with(".dll")
        || name.ends_with(".dylib")
        || name.ends_with(".so")
        || name.contains(".so.")
}

fn target_is_windows() -> bool {
    env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows")
}

/// pgvector's module goes to `lib/` and its control file and SQL scripts to
/// `share/extension/`, where the server looks for an extension.
fn unpack_pgvector(archive_path: &Path, stage_dir: &Path) -> Result<(), String> {
    let file = fs::File::open(archive_path)
        .map_err(|e| format!("failed to open {}: {e}", archive_path.display()))?;
    let mut archive =
        ZipArchive::new(file).map_err(|e| format!("failed to read pgvector package: {e}"))?;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|e| format!("failed to read pgvector package entry: {e}"))?;
        if entry.is_dir() {
            continue;
        }
        let entry_name = entry
            .name()
            .map_err(|e| format!("failed to read pgvector package entry name: {e}"))?;
        let Some(file_name) = Path::new(&*entry_name)
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_string)
        else {
            continue;
        };
        let directory = if is_shared_library(&file_name) {
            stage_dir.join("lib")
        } else if file_name.ends_with(".control") || file_name.ends_with(".sql") {
            stage_dir.join("share").join("extension")
        } else {
            continue;
        };
        let destination = directory.join(&file_name);
        let mut output = fs::File::create(&destination)
            .map_err(|e| format!("failed to create {}: {e}", destination.display()))?;
        copy(&mut entry, &mut output)
            .map_err(|e| format!("failed to extract {}: {e}", destination.display()))?;
    }
    let control = stage_dir
        .join("share")
        .join("extension")
        .join("vector.control");
    if !control.is_file() {
        return Err(format!("pgvector package has no {}", control.display()));
    }
    Ok(())
}

/// `bundle.resources` names these directories on every platform; a platform
/// that stages nothing in one ships it empty.
fn ensure_resource_stage_dirs() -> io::Result<()> {
    let gen_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".to_string()))
        .join("gen");
    fs::create_dir_all(gen_dir.join("runtime"))?;
    fs::create_dir_all(gen_dir.join("vcredist"))
}

/// Stage the Visual C++ runtime in `gen/vcredist` (shipped beside the
/// executable) and beside the PostgreSQL programs, which load DLLs from their
/// own folder: a machine without the VC++ redistributable has none of these,
/// and a per-user install cannot add it system-wide.
fn stage_vc_runtime() -> Result<(), String> {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").map_err(|e| e.to_string())?);
    let redist_dir = vc_redist_dir()?;
    let _stage_lock = RuntimeStageLock::acquire(&manifest_dir)?;
    let gen_dir = manifest_dir.join("gen");
    for stage_dir in [
        gen_dir.join("vcredist"),
        gen_dir.join("postgresql").join("bin"),
    ] {
        for (folder, dll) in VC_RUNTIME_DLLS {
            stage_file(&redist_dll(&redist_dir, folder, dll)?, &stage_dir.join(dll))?;
        }
    }
    Ok(())
}

/// The newest Visual C++ redistributable folder for the target architecture:
/// `VCToolsRedistDir` in a Visual Studio developer prompt, else the highest
/// `VC\Redist\MSVC\<version>` of an installed Visual Studio or Build Tools. The
/// runtime must be at least as new as the toolset that compiled the C++ code.
fn vc_redist_dir() -> Result<PathBuf, String> {
    println!("cargo:rerun-if-env-changed=VCToolsRedistDir");
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86_64") => "x64",
        Ok("aarch64") => "arm64",
        other => return Err(format!("no Visual C++ redistributable for {other:?}")),
    };
    if let Some(dir) = env::var_os("VCToolsRedistDir") {
        return Ok(PathBuf::from(dir).join(arch));
    }
    let mut newest: Option<(Vec<u32>, PathBuf)> = None;
    for root in ["ProgramFiles", "ProgramFiles(x86)"]
        .into_iter()
        .filter_map(env::var_os)
    {
        for release in subdirs(&PathBuf::from(root).join("Microsoft Visual Studio")) {
            for edition in subdirs(&release) {
                for redist in subdirs(&edition.join("VC").join("Redist").join("MSVC")) {
                    let Some(version) = redist
                        .file_name()
                        .and_then(|name| name.to_str())
                        .and_then(|name| name.split('.').map(|part| part.parse().ok()).collect())
                    else {
                        continue;
                    };
                    if redist.join(arch).is_dir()
                        && newest.as_ref().is_none_or(|(best, _)| version > *best)
                    {
                        newest = Some((version, redist.join(arch)));
                    }
                }
            }
        }
    }
    newest.map(|(_, dir)| dir).ok_or_else(|| {
        format!(
            "no Visual C++ redistributable folder (VC\\Redist\\MSVC\\<version>\\{arch}) in an installed \
             Visual Studio or Build Tools; install the MSVC build tools or set VCToolsRedistDir"
        )
    })
}

/// `dll` in the `Microsoft.VC<n>.<folder>` folder of a redistributable.
fn redist_dll(redist_dir: &Path, folder: &str, dll: &str) -> Result<PathBuf, String> {
    let suffix = format!(".{folder}");
    subdirs(redist_dir)
        .into_iter()
        .filter(|dir| {
            dir.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("Microsoft.VC") && name.ends_with(&suffix))
        })
        .map(|dir| dir.join(dll))
        .find(|path| path.is_file())
        .ok_or_else(|| {
            format!(
                "{} has no Microsoft.VC*{suffix}\\{dll}",
                redist_dir.display()
            )
        })
}

/// The directories in `dir`; none when it does not exist.
fn subdirs(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect()
}

/// Copy `source` to `target` unless it already holds the same bytes: a
/// rewritten resource would rerun this script through Tauri's resource watch.
fn stage_file(source: &Path, target: &Path) -> Result<(), String> {
    let bytes =
        fs::read(source).map_err(|e| format!("failed to read {}: {e}", source.display()))?;
    if fs::read(target).is_ok_and(|staged| staged == bytes) {
        return Ok(());
    }
    fs::write(target, bytes).map_err(|e| format!("failed to write {}: {e}", target.display()))
}

fn prepare_ort_runtime(downloads_dir: &Path) -> Result<PathBuf, String> {
    if let Some(explicit_dir) = env::var_os("REDLNX_ORT_RUNTIME_DIR") {
        let explicit = PathBuf::from(explicit_dir);
        if explicit.exists() {
            return Ok(resolve_ort_explicit_dir(&explicit));
        }
        return Err(format!(
            "REDLNX_ORT_RUNTIME_DIR does not exist: {}",
            explicit.display()
        ));
    }

    let extracted_dir = downloads_dir.join(format!("onnxruntime-{DEFAULT_ORT_VERSION}"));
    if has_supported_runtime_layout(&extracted_dir) {
        return Ok(extracted_dir);
    }

    fs::create_dir_all(&extracted_dir)
        .map_err(|e| format!("failed to create runtime cache dir: {e}"))?;
    download_and_extract_ort(downloads_dir, &extracted_dir)?;
    ensure_supported_runtime_layout(&extracted_dir)?;
    Ok(extracted_dir)
}

fn resolve_ort_explicit_dir(dir: &Path) -> PathBuf {
    if has_supported_runtime_layout(dir) {
        return dir.to_path_buf();
    }

    let lib_dir = dir.join("lib");
    if has_supported_runtime_layout(&lib_dir) {
        return lib_dir;
    }

    dir.to_path_buf()
}

fn download_and_extract_ort(downloads_dir: &Path, extracted_dir: &Path) -> Result<(), String> {
    let url = WINDOWS_CUDA_ORT.url;
    let archive_path = downloads_dir.join(WINDOWS_CUDA_ORT.archive);
    let expected = WINDOWS_CUDA_ORT.sha256;

    // A previous build may have left a truncated zip: validate the cache and
    // drop it on mismatch so it is re-downloaded.
    if archive_path.exists() {
        let actual = sha256_hex_build(&archive_path)?;
        if actual != expected {
            println!(
                "cargo:warning=Cached ONNX Runtime archive failed checksum (expected {expected}, got {actual}); re-downloading"
            );
            fs::remove_file(&archive_path).map_err(|e| {
                format!(
                    "failed to remove invalid cached runtime archive {}: {e}",
                    archive_path.display()
                )
            })?;
        }
    }

    if !archive_path.exists() {
        println!("cargo:warning=Downloading ONNX Runtime GPU package from {url}");
        if let Err(error) = download_archive(url, &archive_path) {
            // Never leave a partial file for the next build to reuse.
            let _ = fs::remove_file(&archive_path);
            return Err(ort_download_help(url, &archive_path, &error));
        }
    }

    let actual = sha256_hex_build(&archive_path)?;
    if actual != expected {
        let _ = fs::remove_file(&archive_path);
        return Err(format!(
            "ONNX Runtime archive checksum mismatch for {}: expected {expected}, got {actual}. \
             The download is corrupt or the upstream asset changed; the bad file was removed, so \
             re-run the build to fetch it again. If it persists, download {url} by hand, verify \
             its SHA256, and drop it at {} (or point REDLNX_ORT_RUNTIME_DIR at a pre-extracted runtime).",
            archive_path.display(),
            archive_path.display()
        ));
    }

    reset_stage_dir(extracted_dir)
        .map_err(|e| format!("failed to reset runtime cache dir: {e}"))?;
    let archive_file = fs::File::open(&archive_path)
        .map_err(|e| format!("failed to open runtime archive: {e}"))?;
    let mut archive = ZipArchive::new(archive_file)
        .map_err(|e| format!("failed to read runtime archive: {e}"))?;

    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|e| format!("failed to read archive entry: {e}"))?;
        if entry.is_dir() {
            continue;
        }

        let entry_name = entry
            .name()
            .map_err(|e| format!("failed to read archive entry name: {e}"))?;
        let Some(file_name) = Path::new(&*entry_name)
            .file_name()
            .and_then(|name| name.to_str())
        else {
            continue;
        };
        if !is_ort_runtime_asset(file_name) {
            continue;
        }

        let destination = extracted_dir.join(file_name);
        let mut output = fs::File::create(&destination).map_err(|e| {
            format!(
                "failed to create extracted file {}: {e}",
                destination.display()
            )
        })?;
        copy(&mut entry, &mut output)
            .map_err(|e| format!("failed to extract {}: {e}", destination.display()))?;
    }

    Ok(())
}

/// Download `url` to `archive_path`. Caller is responsible for cleaning up a
/// partial file on error (the stream can drop mid-copy and leave a truncated zip).
fn download_archive(url: &str, archive_path: &Path) -> Result<(), String> {
    let client = Client::builder()
        .build()
        .map_err(|e| format!("failed to build HTTP client: {e}"))?;
    let mut response = client
        .get(url)
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("failed to download {url}: {e}"))?;
    let mut output = fs::File::create(archive_path)
        .map_err(|e| format!("failed to create runtime archive file: {e}"))?;
    copy(&mut response, &mut output)
        .map_err(|e| format!("failed to write runtime archive: {e}"))?;
    Ok(())
}

/// Actionable failure message for a dead download path (host down or asset
/// renamed) instead of a bare network error.
fn ort_download_help(url: &str, archive_path: &Path, error: &str) -> String {
    format!(
        "{error}.\nThe ONNX Runtime download failed — GitHub/Microsoft may be unreachable or the \
         asset was renamed/removed. No partial file was left behind. To build offline, download\n  \
         {url}\nand place it at\n  {}\n(or set REDLNX_ORT_RUNTIME_DIR to a pre-extracted runtime \
         directory), then re-run the build.",
        archive_path.display()
    )
}

fn sha256_hex_build(path: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};

    let mut file = fs::File::open(path)
        .map_err(|e| format!("failed to open {} for checksum: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = io::Read::read(&mut file, &mut buffer)
            .map_err(|e| format!("failed to read {} for checksum: {e}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }

    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

fn is_cuda_runtime_asset(file_name: &str) -> bool {
    let lower_name = file_name.to_ascii_lowercase();
    lower_name.ends_with(".dll")
        && (CUDA_DLL_PREFIXES
            .iter()
            .any(|prefix| lower_name.starts_with(prefix))
            || MSVC_DLL_NAMES.iter().any(|name| lower_name == *name))
}

fn stage_cuda_dependencies(stage_dir: &Path) -> io::Result<Vec<String>> {
    let mut staged = BTreeSet::new();
    for candidate in cuda_search_dirs() {
        if !candidate.exists() || !candidate.is_dir() {
            continue;
        }
        for entry in fs::read_dir(&candidate)? {
            let entry = entry?;
            if !entry.file_type()?.is_file() {
                continue;
            }

            let file_name = entry.file_name();
            let file_name = file_name.to_string_lossy().to_string();
            let lower_name = file_name.to_ascii_lowercase();
            if !lower_name.ends_with(".dll") {
                continue;
            }

            if !is_cuda_runtime_asset(&file_name) {
                continue;
            }

            fs::copy(entry.path(), stage_dir.join(&file_name))?;
            staged.insert(file_name);
        }
    }

    Ok(staged.into_iter().collect())
}

fn cuda_search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    push_env_dir(&mut dirs, "REDLNX_CUDA_BIN_DIR");
    push_env_dir(&mut dirs, "REDLNX_CUDNN_BIN_DIR");

    if let Some(cuda_root) = env::var_os("CUDA_PATH") {
        let cuda_bin = PathBuf::from(cuda_root).join("bin");
        dirs.push(cuda_bin.clone());
        // CUDA 13.x moved DLLs to bin\x64\
        dirs.push(cuda_bin.join("x64"));
    }
    if let Some(cudnn_root) = env::var_os("CUDNN_PATH") {
        let cudnn_bin = PathBuf::from(cudnn_root).join("bin");
        dirs.push(cudnn_bin.clone());
        // cuDNN 9.x nests under bin\<cuda_version>\x64\
        push_subdirs_recursive_build(&mut dirs, &cudnn_bin, 2);
    }
    // cuDNN 9.x default install path (CUDNN_PATH often not set)
    let cudnn_default = PathBuf::from(r"C:\Program Files\NVIDIA\CUDNN");
    if cudnn_default.is_dir() {
        push_subdirs_recursive_build(&mut dirs, &cudnn_default, 3);
    }

    dirs
}

fn push_subdirs_recursive_build(dirs: &mut Vec<PathBuf>, root: &Path, max_depth: u8) {
    if max_depth == 0 || !root.is_dir() {
        return;
    }
    if let Ok(entries) = fs::read_dir(root) {
        for entry in entries.filter_map(|e| e.ok()) {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path.clone());
                push_subdirs_recursive_build(dirs, &path, max_depth - 1);
            }
        }
    }
}

fn push_env_dir(dirs: &mut Vec<PathBuf>, key: &str) {
    if let Some(value) = env::var_os(key) {
        dirs.push(PathBuf::from(value));
    }
}

fn copy_matching_from_dir(
    source_dir: &Path,
    target_dir: &Path,
    predicate: fn(&str) -> bool,
) -> io::Result<Vec<String>> {
    let mut copied = Vec::new();
    if !source_dir.exists() {
        return Ok(copied);
    }

    for entry in fs::read_dir(source_dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let file_name = entry.file_name().to_string_lossy().to_string();
        if !predicate(&file_name) {
            continue;
        }
        fs::copy(entry.path(), target_dir.join(&file_name))?;
        copied.push(file_name);
    }
    copied.sort();
    Ok(copied)
}

fn write_runtime_manifest(stage_dir: &Path) -> io::Result<()> {
    let manifest_path = stage_dir.join("runtime-manifest.txt");
    let mut files = RuntimeStageManifest::new();
    for entry in fs::read_dir(stage_dir)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            let file_name = entry.file_name().to_string_lossy().to_string();
            if !file_name.eq_ignore_ascii_case("runtime-manifest.txt") {
                files.insert(file_name, entry.metadata()?.len());
            }
        }
    }
    fs::write(manifest_path, runtime_manifest_contents(&files))
}

fn reset_stage_dir(path: &Path) -> io::Result<()> {
    if path.exists() {
        fs::remove_dir_all(path)?;
    }
    fs::create_dir_all(path)
}

fn ensure_supported_runtime_layout(dir: &Path) -> Result<(), String> {
    if has_supported_runtime_layout(dir) {
        return Ok(());
    }

    Err(format!(
        "missing supported Windows runtime layout in {}: expected WebGPU files ({}) or CUDA ORT files ({})",
        dir.display(),
        REQUIRED_WINDOWS_WEBGPU_FILES.join(", "),
        REQUIRED_WINDOWS_CUDA_ORT_DLLS.join(", ")
    ))
}

fn has_required_files(dir: &Path, required: &[&str]) -> bool {
    required
        .iter()
        .all(|file_name| dir.join(file_name).exists())
}

fn has_supported_runtime_layout(dir: &Path) -> bool {
    has_required_files(dir, &REQUIRED_WINDOWS_WEBGPU_FILES)
        || has_required_files(dir, &REQUIRED_WINDOWS_CUDA_ORT_DLLS)
}

/// What the bundle stages from the ORT package: the provider plugins only when
/// CUDA is bundled beside them; without its libraries a provider cannot load.
fn staged_ort_asset(bundle_cuda: bool) -> fn(&str) -> bool {
    if bundle_cuda {
        is_ort_runtime_asset
    } else {
        |file_name| {
            is_ort_runtime_asset(file_name)
                && !file_name
                    .to_ascii_lowercase()
                    .starts_with("onnxruntime_providers_")
        }
    }
}

fn is_ort_runtime_asset(file_name: &str) -> bool {
    let lower_name = file_name.to_ascii_lowercase();
    (lower_name.ends_with(".dll") && lower_name.starts_with("onnxruntime"))
        || lower_name == "webgpu_dawn.dll"
        || lower_name == "dxcompiler.dll"
        || lower_name == "tint.dll"
        || lower_name == "license"
        || lower_name == "notice.txt"
        || lower_name == "thirdpartynotices.txt"
        || lower_name == "version_number"
        || lower_name == "runtime-manifest.txt"
        || lower_name == "redlnx-runtime-package.json"
}
