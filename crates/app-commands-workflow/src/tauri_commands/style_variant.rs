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

// Deriving a style variant: the source's learned content under a new identity.
//
// What names the source inside its pack is never inherited: a second
// `is_pack_default` makes pack export refuse the family, an inherited
// `pack_source_id` makes the next retrain replace the copy instead of the
// original. Membership (`pack_id`) and the learned payload are copied: a
// variant is a substyle of the same pack, sharing the trained model file.
//
// A built-in source has no pack: its first variant founds a pack named after
// it (otherwise it lands in the catch-all "My personal pack") and carries
// `is_pack_default`, since pack export refuses a family without one; later
// variants of that source join the founded pack.

use std::path::{Path, PathBuf};

use redlnx_common::{StyleLibrary, StyleProfile};

/// The photographer's nudge, as deltas over the source's baked levers.
#[derive(Debug, Clone, Default)]
pub(super) struct VariantSpec {
    pub name: String,
    pub preview_image: Option<PathBuf>,
    pub exposure: f32,
    pub contrast: i32,
    pub highlights: i32,
    pub shadows: i32,
    pub saturation: i32,
    pub vibrance: i32,
    pub clarity: i32,
    pub texture: i32,
}

/// The XMP `crs:` domain a lever clamps to: integer sliders, exposure in stops.
const LEVER_RANGE: (i32, i32) = (-100, 100);
const EXPOSURE_RANGE: (f32, f32) = (-5.0, 5.0);

fn nudge(current: i32, delta: i32) -> i32 {
    (current + delta).clamp(LEVER_RANGE.0, LEVER_RANGE.1)
}

/// The pack a variant of `source` belongs to when the source has none of its
/// own, and whether this variant is the one founding it.
fn founded_pack(source: &StyleProfile, library: &StyleLibrary) -> (String, String, bool) {
    let pack_id = format!("variants-of-{}", source.id);
    let has_default = library
        .all_profiles()
        .iter()
        .any(|profile| profile.pack_id.as_deref() == Some(&pack_id) && profile.is_pack_default);
    (pack_id, source.name.clone(), !has_default)
}

pub(super) fn derive_variant(
    source: &StyleProfile,
    spec: &VariantSpec,
    library: &StyleLibrary,
) -> StyleProfile {
    let mut variant = source.clone();

    variant.id = uuid::Uuid::new_v4();
    variant.name = spec.name.clone();
    variant.is_builtin = false;
    variant.created_at = chrono::Utc::now().to_rfc3339();
    variant.last_used = None;
    variant.is_pack_default = false;
    variant.pack_source_id = None;
    if variant.pack_id.is_none() {
        let (pack_id, pack_name, founder) = founded_pack(source, library);
        variant.pack_id = Some(pack_id);
        variant.pack_name = Some(pack_name);
        variant.is_pack_default = founder;
    }
    variant.preview_image = spec
        .preview_image
        .clone()
        .or_else(|| source.preview_image.clone());
    variant.description = Some(match source.description.as_deref() {
        Some(desc) if !desc.trim().is_empty() => format!("{} (variant from {})", desc, source.name),
        _ => format!("Variant derived from {}", source.name),
    });

    let adj = &mut variant.sample_adjustments;
    adj.exposure = (adj.exposure + spec.exposure).clamp(EXPOSURE_RANGE.0, EXPOSURE_RANGE.1);
    adj.contrast = nudge(adj.contrast, spec.contrast);
    adj.highlights = nudge(adj.highlights, spec.highlights);
    adj.shadows = nudge(adj.shadows, spec.shadows);
    adj.saturation = nudge(adj.saturation, spec.saturation);
    adj.vibrance = nudge(adj.vibrance, spec.vibrance);
    adj.clarity = nudge(adj.clarity, spec.clarity);
    adj.texture = nudge(adj.texture, spec.texture);

    if !variant.tags.iter().any(|tag| tag == "Variant") {
        variant.tags.push("Variant".to_string());
    }

    variant
}

/// Whether any profile still in the library resolves to `model_path`.
///
/// A variant reuses its source's trained model file, so removing a profile must
/// not disarm the asset another one still points at.
pub(super) fn model_asset_is_shared(
    library: &StyleLibrary,
    model_path: &Path,
    style_library_path: &Path,
) -> bool {
    library.all_profiles().iter().any(|profile| {
        redlnx_app::app_paths::resolve_style_model_path(&profile.model_path, style_library_path)
            .is_some_and(|resolved| resolved == model_path)
    })
}
