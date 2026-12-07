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

//! Coordinates same-ID style-pack replacement across the managed directory and style library.
//!
//! The installed pack is the baseline for detecting local edits; an incoming pack is never
//! allowed to overwrite a family that no longer matches that baseline.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use redlnx_catalog::{Store, StyleManifest};
use redlnx_common::{StyleLibrary, StyleProfile};
use uuid::Uuid;

#[path = "style_pack_update/directory.rs"]
mod directory;
#[path = "style_pack_update/library.rs"]
mod library;

use directory::StyleDirectoryUpdate;
use library::StyleLibraryUpdate;

pub(super) struct InstalledBaseline {
    pub(super) profiles: Vec<StyleProfile>,
    pub(super) target: PathBuf,
    pub(super) installed_slug: String,
}

pub(super) trait StyleCatalogUpdater {
    async fn update(&self, style: &StyleManifest) -> Result<bool, String>;
}

impl StyleCatalogUpdater for Store {
    async fn update(&self, style: &StyleManifest) -> Result<bool, String> {
        self.update_style_by_id(style)
            .await
            .map_err(|error| error.to_string())
    }
}

pub(super) struct UpdateContext<'a> {
    pub(super) styles_root: &'a Path,
    pub(super) library: &'a Mutex<StyleLibrary>,
    pub(super) library_path: &'a Path,
    pub(super) existing_id: Uuid,
    pub(super) existing_path: &'a str,
    pub(super) staging_target: &'a Path,
}

pub(super) async fn replace<C: StyleCatalogUpdater>(
    catalog: &C,
    context: UpdateContext<'_>,
    manifest: &mut StyleManifest,
    profiles: &mut [StyleProfile],
) -> Result<(), String> {
    let baseline = load_installed_baseline(
        context.styles_root,
        context.existing_id,
        context.existing_path,
    )?;
    super::style_pack_family::rebase_installed_model_paths(
        profiles,
        &manifest.slug,
        &baseline.installed_slug,
    );
    let mut library_update = StyleLibraryUpdate::begin(
        context.library,
        context.library_path,
        manifest.id,
        &manifest.name,
        &baseline.profiles,
        profiles,
    )?;
    let mut directory_update =
        match StyleDirectoryUpdate::begin(context.staging_target, &baseline.target) {
            Ok(update) => update,
            Err(error) => {
                return Err(match library_update.rollback() {
                    Ok(()) => error,
                    Err(rollback) => format!("{error}; library rollback: {rollback}"),
                });
            }
        };
    manifest.path = baseline.target;

    let catalog_error = match catalog.update(manifest).await {
        Ok(true) => None,
        Ok(false) => Some("style catalog row disappeared during update".to_string()),
        Err(error) => Some(error),
    };
    if let Some(error) = catalog_error {
        let directory_rollback = directory_update.rollback().err();
        let library_rollback = library_update.rollback().err();
        let mut message = format!("store updated style pack: {error}");
        if let Some(rollback) = directory_rollback {
            message.push_str(&format!("; directory rollback: {rollback}"));
        }
        if let Some(rollback) = library_rollback {
            message.push_str(&format!("; library rollback: {rollback}"));
        }
        return Err(message);
    }

    directory_update.commit();
    library_update.commit();
    Ok(())
}

pub(super) fn load_installed_baseline(
    styles_root: &Path,
    style_id: Uuid,
    installed_path: &str,
) -> Result<InstalledBaseline, String> {
    let target = PathBuf::from(installed_path);
    if target.parent() != Some(styles_root) {
        return Err(format!(
            "installed style '{}' is outside the managed styles directory",
            style_id
        ));
    }
    let installed_slug = target
        .file_name()
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("installed style '{}' has an invalid path", style_id))?
        .to_string();
    let scan_root = styles_root.to_path_buf();
    let manifest = redlnx_catalog::scan_styles_dirs(std::slice::from_ref(&scan_root))
        .into_iter()
        .find(|manifest| manifest.path == target)
        .ok_or_else(|| {
            format!(
                "installed baseline for style '{}' is missing or invalid",
                style_id
            )
        })?;
    if manifest.id != style_id {
        return Err(format!(
            "installed baseline for style '{}' has manifest id '{}'",
            style_id, manifest.id
        ));
    }
    let mut profiles = super::style_pack_family::load_profiles(&manifest)?;
    super::style_pack_family::rebase_installed_model_paths(
        &mut profiles,
        &manifest.slug,
        &installed_slug,
    );
    Ok(InstalledBaseline {
        profiles,
        target,
        installed_slug,
    })
}
