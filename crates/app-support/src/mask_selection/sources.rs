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

// SPDX-License-Identifier: AGPL-3.0-only

use redlnx_catalog::mask_selection_file::SemanticRasterKind;
use redlnx_common::{DevelopSettings, Mask};
use redlnx_render::operators::masks_semantic::SemanticMaskKind;
use std::collections::HashSet;

pub(super) fn clear_stale_depth_refs(masks: &mut [Mask], stale: &HashSet<String>) {
    for mask in masks {
        match mask {
            Mask::DepthRange(depth) if stale.contains(&depth.depth_ref) => depth.depth_ref.clear(),
            Mask::Combined(combined) => clear_stale_depth_refs(&mut combined.components, stale),
            _ => {}
        }
    }
}

pub(super) fn render_kind(kind: SemanticRasterKind) -> SemanticMaskKind {
    match kind {
        SemanticRasterKind::Subject => SemanticMaskKind::Subject,
        SemanticRasterKind::Background => SemanticMaskKind::Background,
        SemanticRasterKind::Sky => SemanticMaskKind::Sky,
        SemanticRasterKind::Depth => SemanticMaskKind::Depth,
        SemanticRasterKind::Mountains => SemanticMaskKind::Mountains,
        SemanticRasterKind::Water => SemanticMaskKind::Water,
        SemanticRasterKind::Vegetation => SemanticMaskKind::Vegetation,
        SemanticRasterKind::NaturalGround => SemanticMaskKind::NaturalGround,
        SemanticRasterKind::ArtificialGround => SemanticMaskKind::ArtificialGround,
        SemanticRasterKind::Architecture => SemanticMaskKind::Architecture,
        SemanticRasterKind::People => SemanticMaskKind::People,
        SemanticRasterKind::SkyEdge => SemanticMaskKind::SkyEdge,
    }
}

/// The persisted family of a landscape region's plane.
fn landscape_kind(region: redlnx_common::LandscapeRegion) -> SemanticRasterKind {
    use redlnx_common::LandscapeRegion as Region;
    match region {
        Region::Sky => SemanticRasterKind::Sky,
        Region::Mountains => SemanticRasterKind::Mountains,
        Region::Water => SemanticRasterKind::Water,
        Region::Vegetation => SemanticRasterKind::Vegetation,
        Region::NaturalGround => SemanticRasterKind::NaturalGround,
        Region::ArtificialGround => SemanticRasterKind::ArtificialGround,
        Region::Architecture => SemanticRasterKind::Architecture,
    }
}

/// The kinds kept beside the ones the masks read, when they were drawn: the
/// sky's edge against the people and the matted sky. Never required: a Sky
/// without them reopens as it was.
pub(super) fn optional_kinds(kinds: &HashSet<SemanticRasterKind>) -> Vec<SemanticRasterKind> {
    if kinds.contains(&SemanticRasterKind::Sky) {
        vec![SemanticRasterKind::People, SemanticRasterKind::SkyEdge]
    } else {
        Vec::new()
    }
}

pub(super) fn semantic_sources(
    adjustments: &DevelopSettings,
) -> (HashSet<SemanticRasterKind>, HashSet<String>) {
    fn collect(
        masks: &[Mask],
        kinds: &mut HashSet<SemanticRasterKind>,
        refs: &mut HashSet<String>,
    ) {
        for mask in masks {
            match mask {
                Mask::Subject(subject) if subject.enabled && !subject.owns_raster() => {
                    kinds.insert(SemanticRasterKind::Subject);
                    kinds.insert(SemanticRasterKind::Background);
                }
                Mask::Background(background) if background.enabled => {
                    kinds.insert(SemanticRasterKind::Subject);
                    kinds.insert(SemanticRasterKind::Background);
                }
                Mask::Sky(sky) if sky.enabled => {
                    kinds.insert(landscape_kind(sky.region));
                    // The sky's colour edge reads the sky, the vegetation and
                    // the mountains; the vegetation's edge against the sky is
                    // the sky's.
                    if matches!(
                        sky.region,
                        redlnx_common::LandscapeRegion::Sky
                            | redlnx_common::LandscapeRegion::Vegetation
                    ) {
                        kinds.insert(SemanticRasterKind::Sky);
                        kinds.insert(SemanticRasterKind::Vegetation);
                        kinds.insert(SemanticRasterKind::Mountains);
                    }
                }
                Mask::DepthRange(depth) if depth.enabled => {
                    kinds.insert(SemanticRasterKind::Depth);
                    if !depth.depth_ref.is_empty() {
                        refs.insert(depth.depth_ref.clone());
                    }
                }
                Mask::Combined(combined) if combined.enabled => {
                    collect(&combined.components, kinds, refs)
                }
                _ => {}
            }
        }
    }
    let mut kinds = HashSet::new();
    let mut refs = HashSet::new();
    collect(&adjustments.masks, &mut kinds, &mut refs);
    if adjustments
        .lens_blur
        .as_ref()
        .is_some_and(|blur| blur.enabled && blur.depth_focus.is_some() && blur.blur_amount >= 0.5)
    {
        kinds.insert(SemanticRasterKind::Depth);
    }
    (kinds, refs)
}
