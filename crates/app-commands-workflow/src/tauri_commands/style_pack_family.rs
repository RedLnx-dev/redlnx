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

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use redlnx_catalog::StyleManifest;
use redlnx_common::StyleProfile;
use uuid::Uuid;

/// Portable projection of a complete applicative profile. Machine-local
/// paths do not define rendering and must not leak through an explicit share
/// gesture; every numeric model value remains intact.
pub(super) fn portable_profile(
    profile: &StyleProfile,
    installed_model_path: PathBuf,
) -> StyleProfile {
    let mut portable = profile.clone();
    portable.model_path = installed_model_path;
    portable.preview_image = None;
    portable.last_used = None;
    portable.source_catalog_path = None;
    portable
}

pub(super) fn validate_profiles(
    profiles: &[StyleProfile],
    manifest_id: Uuid,
) -> Result<(), String> {
    if profiles.is_empty() {
        return Ok(());
    }
    let mut ids = HashSet::new();
    for profile in profiles {
        if !ids.insert(profile.id) {
            return Err(format!("style pack repeats profile '{}'", profile.id));
        }
    }

    if profiles.len() == 1 {
        if profiles[0].id != manifest_id {
            return Err("single-profile manifest id does not match its profile".to_string());
        }
        return Ok(());
    }

    let pack_id = profiles[0]
        .pack_id
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| "multi-profile style pack has no pack_id".to_string())?;
    if profiles
        .iter()
        .any(|profile| profile.pack_id.as_deref() != Some(pack_id))
    {
        return Err("style pack profiles do not share one pack_id".to_string());
    }
    let defaults: Vec<&StyleProfile> = profiles
        .iter()
        .filter(|profile| profile.is_pack_default)
        .collect();
    if defaults.len() != 1 {
        return Err(format!(
            "style pack must contain exactly one default profile, found {}",
            defaults.len()
        ));
    }
    if defaults[0].id != manifest_id {
        return Err("style pack manifest id is not the default profile id".to_string());
    }
    Ok(())
}

pub(super) fn load_profiles(manifest: &StyleManifest) -> Result<Vec<StyleProfile>, String> {
    let Some(entries) = manifest.layers.get("profiles") else {
        return Ok(Vec::new());
    };
    let entries = entries
        .as_array()
        .ok_or_else(|| "style pack profiles layer is not an array".to_string())?;
    let mut profiles = Vec::with_capacity(entries.len());
    for entry in entries {
        let declared_id = entry
            .get("id")
            .and_then(|value| value.as_str())
            .ok_or_else(|| "style pack profile entry has no id".to_string())?;
        let relative = entry
            .get("file")
            .and_then(|value| value.as_str())
            .ok_or_else(|| "style pack profile entry has no file".to_string())?;
        let path = safe_profile_path(&manifest.path, relative)?;
        let bytes = std::fs::read(&path)
            .map_err(|error| format!("read style profile {}: {error}", path.display()))?;
        let profile: StyleProfile = serde_json::from_slice(&bytes)
            .map_err(|error| format!("decode style profile {}: {error}", path.display()))?;
        if profile.id.to_string() != declared_id {
            return Err(format!(
                "style profile {} does not match declared id {declared_id}",
                path.display()
            ));
        }
        validate_installed_model_path(&profile, &manifest.slug)?;
        validate_model_payload(&profile, manifest)?;
        profiles.push(profile);
    }
    validate_profiles(&profiles, manifest.id)?;
    Ok(profiles)
}

fn validate_model_payload(profile: &StyleProfile, manifest: &StyleManifest) -> Result<(), String> {
    let file_name = profile
        .model_path
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| format!("style profile '{}' has no model file name", profile.id))?;
    let embedded = format!("{}.onnx", profile.id);
    let unavailable = format!("unavailable-{}.onnx", profile.id);
    if file_name == unavailable {
        return Ok(());
    }
    if file_name != embedded || !manifest.path.join("models").join(&embedded).is_file() {
        return Err(format!(
            "style profile '{}' is missing its declared model payload",
            profile.id
        ));
    }
    Ok(())
}

pub(super) fn rebase_installed_model_paths(
    profiles: &mut [StyleProfile],
    manifest_slug: &str,
    installed_slug: &str,
) {
    if manifest_slug == installed_slug {
        return;
    }
    let source_prefix = format!("styles/{manifest_slug}/models/");
    for profile in profiles {
        let value = profile.model_path.to_string_lossy().replace('\\', "/");
        if let Some(file_name) = value.strip_prefix(&source_prefix) {
            profile.model_path =
                PathBuf::from(format!("styles/{installed_slug}/models/{file_name}"));
        }
    }
}

fn validate_installed_model_path(profile: &StyleProfile, pack_slug: &str) -> Result<(), String> {
    let value = profile.model_path.to_string_lossy().replace('\\', "/");
    let path = Path::new(&value);
    let expected_prefix = format!("styles/{pack_slug}/models");
    if path.is_absolute()
        || path.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
        || !path.starts_with(Path::new(&expected_prefix))
    {
        return Err(format!(
            "style profile '{}' has a non-portable model path",
            profile.id
        ));
    }
    Ok(())
}

fn safe_profile_path(root: &Path, relative: &str) -> Result<std::path::PathBuf, String> {
    let path = Path::new(relative);
    if path.is_absolute()
        || path.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(format!("unsafe style profile path '{relative}'"));
    }
    Ok(root.join(path))
}
