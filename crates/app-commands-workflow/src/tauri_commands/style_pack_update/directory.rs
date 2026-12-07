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

//! Swaps an evolved pack over its installed directory while retaining a rollback copy.
//!
//! Both directories share the managed styles parent, keeping every rename on one filesystem and
//! preventing update imports from accumulating numbered sibling directories.

use std::path::{Path, PathBuf};

use uuid::Uuid;

pub(super) struct StyleDirectoryUpdate {
    target: PathBuf,
    backup: PathBuf,
    active: bool,
}

impl StyleDirectoryUpdate {
    pub(super) fn begin(staged: &Path, target: &Path) -> Result<Self, String> {
        if !staged.is_dir() {
            return Err(format!(
                "staged style directory is missing: {}",
                staged.display()
            ));
        }
        if !target.is_dir() {
            return Err(format!(
                "installed style directory is missing: {}",
                target.display()
            ));
        }
        let parent = target
            .parent()
            .ok_or_else(|| format!("installed style has no parent: {}", target.display()))?;
        let backup = parent.join(format!(".style-update-{}", Uuid::now_v7()));
        std::fs::rename(target, &backup).map_err(|error| {
            format!(
                "stage installed style {} for update: {error}",
                target.display()
            )
        })?;
        if let Err(error) = std::fs::rename(staged, target) {
            let restore = std::fs::rename(&backup, target);
            return match restore {
                Ok(()) => Err(format!(
                    "install updated style at {}: {error}",
                    target.display()
                )),
                Err(rollback) => Err(format!(
                    "install updated style at {}: {error}; directory rollback: {rollback}",
                    target.display()
                )),
            };
        }
        Ok(Self {
            target: target.to_path_buf(),
            backup,
            active: true,
        })
    }

    pub(super) fn rollback(&mut self) -> Result<(), String> {
        if !self.active {
            return Ok(());
        }
        if self.target.exists() {
            std::fs::remove_dir_all(&self.target).map_err(|error| {
                format!(
                    "remove failed style update {}: {error}",
                    self.target.display()
                )
            })?;
        }
        std::fs::rename(&self.backup, &self.target).map_err(|error| {
            format!("restore installed style {}: {error}", self.target.display())
        })?;
        self.active = false;
        Ok(())
    }

    pub(super) fn commit(mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.backup) {
            tracing::warn!(
                "Failed to remove style update backup {}: {}",
                self.backup.display(),
                error
            );
        }
        self.active = false;
    }
}

impl Drop for StyleDirectoryUpdate {
    fn drop(&mut self) {
        let _ = self.rollback();
    }
}
