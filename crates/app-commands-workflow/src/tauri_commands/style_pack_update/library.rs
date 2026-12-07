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

//! Applies a profile-family replacement while retaining the exact pre-update library snapshot.
//!
//! Equality is measured against the installed pack, so local edits fail closed before any profile
//! is removed or overwritten.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Mutex;

use redlnx_common::{StyleLibrary, StyleProfile};
use uuid::Uuid;

pub(super) struct StyleLibraryUpdate<'a> {
    library: &'a Mutex<StyleLibrary>,
    library_path: &'a Path,
    snapshot: Option<StyleLibrary>,
}

impl<'a> StyleLibraryUpdate<'a> {
    pub(super) fn begin(
        library: &'a Mutex<StyleLibrary>,
        library_path: &'a Path,
        style_id: Uuid,
        style_name: &str,
        baseline: &[StyleProfile],
        incoming: &[StyleProfile],
    ) -> Result<Self, String> {
        let mut library_guard = library.lock().map_err(|error| error.to_string())?;
        if !family_matches_baseline(&library_guard, style_id, baseline) {
            return Err(format!(
                "style '{}' was modified locally since import",
                style_name
            ));
        }

        let baseline_ids: HashSet<Uuid> = baseline.iter().map(|profile| profile.id).collect();
        if incoming.iter().any(|profile| {
            !baseline_ids.contains(&profile.id) && library_guard.get_profile(profile.id).is_some()
        }) {
            return Err("style update profile ids collide with other local profiles".to_string());
        }

        if baseline.is_empty() && incoming.is_empty() {
            drop(library_guard);
            return Ok(Self {
                library,
                library_path,
                snapshot: None,
            });
        }

        let snapshot = library_guard.clone();
        for profile in baseline {
            library_guard.remove_profile(profile.id);
        }
        for profile in incoming {
            library_guard.add_profile(profile.clone());
        }
        if let Err(error) = library_guard.save(library_path) {
            *library_guard = snapshot;
            return Err(format!("save updated style profiles: {error}"));
        }
        drop(library_guard);

        Ok(Self {
            library,
            library_path,
            snapshot: Some(snapshot),
        })
    }

    pub(super) fn rollback(&mut self) -> Result<(), String> {
        let Some(snapshot) = self.snapshot.as_ref() else {
            return Ok(());
        };
        let mut library = self.library.lock().map_err(|error| error.to_string())?;
        *library = snapshot.clone();
        library
            .save(self.library_path)
            .map_err(|error| format!("restore style library: {error}"))?;
        self.snapshot = None;
        Ok(())
    }

    pub(super) fn commit(mut self) {
        self.snapshot = None;
    }
}

impl Drop for StyleLibraryUpdate<'_> {
    fn drop(&mut self) {
        let _ = self.rollback();
    }
}

fn family_matches_baseline(
    library: &StyleLibrary,
    style_id: Uuid,
    baseline: &[StyleProfile],
) -> bool {
    if baseline.is_empty() {
        return library.get_profile(style_id).is_none();
    }
    let local_family = library.profile_family(style_id);
    local_family.len() == baseline.len()
        && baseline.iter().all(|expected| {
            library
                .get_profile(expected.id)
                .is_some_and(|local| super::super::profiles_are_import_equivalent(local, expected))
        })
}
