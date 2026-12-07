// File - build.rs - two compile-time jobs for redlnx-render: darktable
// noiseprofiles packaging (gzip assets/noiseprofiles/noiseprofiles.json -> 1
// blob) and the build provenance baked into the crate.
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
// The 1.8 MB darktable noiseprofiles.json is gzipped once into
// OUT_DIR/noiseprofiles.json.gz, as crates/engine/build.rs does for lensfun;
// `noise_profiles_db::bundled_profiles()` embeds and inflates it. The data is
// darktable GPL-3.0-or-later (assets/noiseprofiles/NOTICE + LICENSE.GPL-3.0),
// bundled in this AGPL-3.0 crate (GPLv3 §13 / AGPLv3 §13); this build script is
// AGPL-3.0 RedLnx.
//
// Provenance (`src/build_provenance.rs`) is baked at compile time: asking git
// at runtime would make an old binary in a fresh checkout claim the fresh SHA.
// Only `render-audit` builds bake it, since tracking HEAD would rebuild this
// crate and its dependents after every commit.

use std::env;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use flate2::Compression;
use flate2::write::GzEncoder;

fn main() {
    // Runtime lookup, not env!(): see crates/engine/build.rs (sccache can serve a
    // build script compiled in another checkout, with that checkout's path baked in).
    let manifest =
        PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR set by cargo"));
    package_noiseprofiles(&manifest);
    if env::var_os("CARGO_FEATURE_RENDER_AUDIT").is_some() {
        emit_build_provenance(&manifest);
    }
}

fn package_noiseprofiles(manifest: &Path) {
    let json_path = manifest.join("assets/noiseprofiles/noiseprofiles.json");

    let bytes = std::fs::read(&json_path)
        .unwrap_or_else(|e| panic!("read noiseprofiles asset {json_path:?}: {e}"));

    let out_path = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR set by cargo"))
        .join("noiseprofiles.json.gz");
    let file = File::create(&out_path).unwrap_or_else(|e| panic!("create {out_path:?}: {e}"));
    let mut encoder = GzEncoder::new(file, Compression::default());
    encoder
        .write_all(&bytes)
        .unwrap_or_else(|e| panic!("gzip noiseprofiles blob: {e}"));
    encoder
        .finish()
        .unwrap_or_else(|e| panic!("finish noiseprofiles blob: {e}"));

    println!("cargo:rerun-if-changed={}", json_path.display());
}

/// Bake `REDLNX_RENDER_BUILD_COMMIT` (HEAD sha or literal `unknown`) and
/// `REDLNX_RENDER_BUILD_DIRTY` (`1` for uncommitted changes or an unknown
/// state, `0` only for a provably clean tree). `unknown` is legitimate (a
/// source tarball has no `.git`) and never replaced.
fn emit_build_provenance(manifest: &Path) {
    let repo_root = manifest.parent().and_then(Path::parent);
    let git_dir = repo_root.and_then(resolve_git_dir);
    let commit = git_dir
        .as_deref()
        .and_then(head_commit)
        .unwrap_or_else(|| "unknown".to_owned());
    // Absent a repo root there is nothing to interrogate, so the state is
    // unknown, which this flag reports as dirty rather than as clean.
    let dirty_or_unknown = repo_root.is_none_or(working_tree_dirty_or_unknown);

    println!("cargo:rustc-env=REDLNX_RENDER_BUILD_COMMIT={commit}");
    println!(
        "cargo:rustc-env=REDLNX_RENDER_BUILD_DIRTY={}",
        u8::from(dirty_or_unknown)
    );

    if let Some(git_dir) = git_dir.as_deref() {
        emit_head_rerun_paths(git_dir);
    }
    // The dirty probe above is only as fresh as the last run of this script, so
    // every edit to this crate's own sources has to bring the script back.
    println!("cargo:rerun-if-changed={}", manifest.join("src").display());
    println!(
        "cargo:rerun-if-changed={}",
        manifest.join("Cargo.toml").display()
    );
}

/// The `.git` directory of `repo_root`, following the `gitdir:` indirection a
/// worktree or submodule checkout leaves in place of the directory.
fn resolve_git_dir(repo_root: &Path) -> Option<PathBuf> {
    let git_path = repo_root.join(".git");
    if git_path.is_dir() {
        return Some(git_path);
    }
    let raw = std::fs::read_to_string(&git_path).ok()?;
    let target = PathBuf::from(raw.trim().strip_prefix("gitdir: ")?);
    Some(if target.is_absolute() {
        target
    } else {
        repo_root.join(target)
    })
}

/// HEAD read from the git files rather than through `git rev-parse`, so a box
/// without the git binary still produces the sha.
fn head_commit(git_dir: &Path) -> Option<String> {
    let head = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let head = head.trim().to_owned();
    let Some(reference) = head.strip_prefix("ref: ") else {
        return is_object_id(&head).then_some(head);
    };
    let loose = std::fs::read_to_string(git_dir.join(reference))
        .ok()
        .map(|text| text.trim().to_owned())
        .filter(|text| is_object_id(text));
    loose.or_else(|| packed_ref(git_dir, reference))
}

/// A ref that has been packed away has no file of its own: it lives as a
/// `<oid> <refname>` line in `packed-refs`.
fn packed_ref(git_dir: &Path, reference: &str) -> Option<String> {
    let packed = std::fs::read_to_string(git_dir.join("packed-refs")).ok()?;
    packed.lines().find_map(|line| {
        let (oid, name) = line.split_once(' ')?;
        (name.trim() == reference && is_object_id(oid)).then(|| oid.to_owned())
    })
}

fn is_object_id(value: &str) -> bool {
    // SHA-1 is 40 hex chars, SHA-256 repositories use 64.
    matches!(value.len(), 40 | 64) && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn working_tree_dirty_or_unknown(repo_root: &Path) -> bool {
    let Ok(output) = Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(repo_root)
        .output()
    else {
        return true;
    };
    !output.status.success() || !output.stdout.is_empty()
}

/// Re-run this script when the checkout moves. A path that does not exist would
/// make cargo re-run on every build, so each one is emitted only once resolved.
fn emit_head_rerun_paths(git_dir: &Path) {
    let head_path = git_dir.join("HEAD");
    if !head_path.is_file() {
        return;
    }
    println!("cargo:rerun-if-changed={}", head_path.display());
    let Ok(head) = std::fs::read_to_string(&head_path) else {
        return;
    };
    if let Some(reference) = head.trim().strip_prefix("ref: ") {
        let ref_path = git_dir.join(reference);
        if ref_path.is_file() {
            println!("cargo:rerun-if-changed={}", ref_path.display());
        }
        let packed = git_dir.join("packed-refs");
        if packed.is_file() {
            println!("cargo:rerun-if-changed={}", packed.display());
        }
    }
}
