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

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

const RUNTIME_FILES: [&str; 10] = [
    "a11y-boot.js",
    "app.js",
    "favicon.svg",
    "icons.js",
    "index.html",
    "launcher.html",
    "launcher.js",
    "print.html",
    "second.html",
    "styles.css",
];

const RUNTIME_DIRS: [&str; 8] = [
    "assets",
    "core",
    "features",
    "i18n",
    "shared",
    "styles",
    "svelte/dist",
    "vendor",
];

pub fn stage(manifest_dir: &Path, emit_rerun: bool) -> Result<(), String> {
    let source_root = manifest_dir.join("ui");
    let target_root = manifest_dir.join("gen").join("frontend");
    let mut expected = BTreeSet::new();
    let mut changed = 0usize;

    for relative in RUNTIME_FILES {
        let source = source_root.join(relative);
        if !source.is_file() {
            return Err(format!(
                "required frontend runtime file is missing: {}",
                source.display()
            ));
        }
        if emit_rerun {
            println!("cargo:rerun-if-changed={}", source.display());
        }
        copy_file_if_changed(
            &source,
            &target_root.join(relative),
            Path::new(relative),
            &mut expected,
            &mut changed,
        )?;
    }

    for relative in RUNTIME_DIRS {
        let source = source_root.join(relative);
        if !source.exists() {
            continue;
        }
        if emit_rerun {
            println!("cargo:rerun-if-changed={}", source.display());
        }
        copy_tree_if_changed(
            &source,
            &target_root.join(relative),
            Path::new(relative),
            &mut expected,
            &mut changed,
        )?;
    }

    let removed = remove_stale_files(&target_root, &target_root, &expected)?;
    if changed > 0 || removed > 0 {
        println!(
            "cargo:warning=Staged production frontend in {} ({changed} updated, {removed} removed)",
            target_root.display()
        );
    }
    Ok(())
}

fn copy_tree_if_changed(
    source_root: &Path,
    target_root: &Path,
    relative_root: &Path,
    expected: &mut BTreeSet<PathBuf>,
    changed: &mut usize,
) -> Result<(), String> {
    let entries = fs::read_dir(source_root)
        .map_err(|error| format!("read frontend directory {}: {error}", source_root.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| {
            format!(
                "read frontend directory entry under {}: {error}",
                source_root.display()
            )
        })?;
        let file_type = entry
            .file_type()
            .map_err(|error| format!("inspect {}: {error}", entry.path().display()))?;
        let relative = relative_root.join(entry.file_name());
        let target = target_root.join(entry.file_name());
        if file_type.is_dir() {
            copy_tree_if_changed(&entry.path(), &target, &relative, expected, changed)?;
        } else if file_type.is_file() {
            copy_file_if_changed(&entry.path(), &target, &relative, expected, changed)?;
        } else {
            return Err(format!(
                "frontend runtime source contains unsupported symlink/special file: {}",
                entry.path().display()
            ));
        }
    }
    Ok(())
}

fn copy_file_if_changed(
    source: &Path,
    target: &Path,
    relative: &Path,
    expected: &mut BTreeSet<PathBuf>,
    changed: &mut usize,
) -> Result<(), String> {
    expected.insert(relative.to_path_buf());
    if files_equal(source, target)? {
        return Ok(());
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("create frontend directory {}: {error}", parent.display()))?;
    }
    fs::copy(source, target).map_err(|error| {
        format!(
            "stage frontend file {} as {}: {error}",
            source.display(),
            target.display()
        )
    })?;
    *changed += 1;
    Ok(())
}

fn files_equal(left: &Path, right: &Path) -> Result<bool, String> {
    let left_metadata = fs::metadata(left)
        .map_err(|error| format!("inspect frontend file {}: {error}", left.display()))?;
    let right_metadata = match fs::metadata(right) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => {
            return Err(format!(
                "inspect staged frontend file {}: {error}",
                right.display()
            ));
        }
    };
    if left_metadata.len() != right_metadata.len() {
        return Ok(false);
    }
    let left_bytes = fs::read(left)
        .map_err(|error| format!("read frontend file {}: {error}", left.display()))?;
    let right_bytes = fs::read(right)
        .map_err(|error| format!("read staged frontend file {}: {error}", right.display()))?;
    Ok(left_bytes == right_bytes)
}

fn remove_stale_files(
    root: &Path,
    directory: &Path,
    expected: &BTreeSet<PathBuf>,
) -> Result<usize, String> {
    if !directory.exists() {
        return Ok(0);
    }
    let mut removed = 0usize;
    let entries = fs::read_dir(directory)
        .map_err(|error| format!("read staged frontend {}: {error}", directory.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| {
            format!(
                "read staged frontend entry under {}: {error}",
                directory.display()
            )
        })?;
        let path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|error| format!("inspect staged frontend {}: {error}", path.display()))?;
        if file_type.is_dir() {
            removed += remove_stale_files(root, &path, expected)?;
            if fs::read_dir(&path)
                .map_err(|error| format!("read staged frontend {}: {error}", path.display()))?
                .next()
                .is_none()
            {
                fs::remove_dir(&path).map_err(|error| {
                    format!("remove empty directory {}: {error}", path.display())
                })?;
            }
            continue;
        }

        let relative = path.strip_prefix(root).map_err(|error| {
            format!(
                "staged frontend path {} escaped root {}: {error}",
                path.display(),
                root.display()
            )
        })?;
        if !file_type.is_file() || !expected.contains(relative) {
            fs::remove_file(&path).map_err(|error| {
                format!("remove stale frontend file {}: {error}", path.display())
            })?;
            removed += 1;
        }
    }
    Ok(removed)
}
