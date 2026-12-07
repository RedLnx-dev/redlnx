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
//
// "Match colour" in the reference view: the photo open in the develop takes
// the colour of the reference beside it. Both are rendered as the develop
// shows them, at the segmenter's input size; the open photo without its own
// look table, which the match replaces. Their landscape regions are compared
// like with like (`style_extract::reference_match`). The move is baked into a
// cube the imported-LUT pack owns, so the photo keeps its look when the
// reference is gone, and the develop applies it as a film: undo, Intensity,
// preview and export as for any imported LUT.

use std::path::{Path, PathBuf};

use redlnx_common::{DevelopSettings, LandscapeRegion};
use redlnx_engine::style_extract::reference_match::{MatchImage, MatchRefusal, fit};
use redlnx_render::{LinearImage, PostLut, RenderContext};
use serde::Serialize;
use tauri::State;

use super::library::library_pool;
use super::settings_paste::photo_settings;
use crate::state::AppState;

/// UperNet's input side: the regions come back on the analysed pixels.
const ANALYSIS_MAX_DIM: u32 = 768;
/// The label of a pixel no landscape plane claims (people, objects, rooms).
const OTHER_REGION: u8 = LandscapeRegion::ALL.len() as u8;
const LUT_SIZE: usize = 33;

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ReferenceMatch {
    /// The look key the photo takes, and its name in the film list.
    #[serde(rename_all = "camelCase")]
    Matched { key: String, label: String },
    /// The photos share too little content: nothing was made.
    #[serde(rename_all = "camelCase")]
    TooDifferent {
        source_share: f32,
        reference_share: f32,
    },
}

/// Fit the open photo (`path`, in its unsaved state `adjustments`) onto the
/// reference photo and store the cube. The photo is not changed here: the
/// develop applies the returned key as its film.
#[tauri::command]
pub async fn reference_colour_match(
    state: State<'_, AppState>,
    path: String,
    adjustments: DevelopSettings,
    reference: String,
) -> Result<ReferenceMatch, String> {
    let store = redlnx_catalog::Store::new(library_pool().await?);
    let imported = store
        .imported_master_develop_for_paths(std::slice::from_ref(&reference))
        .await
        .map_err(|error| error.to_string())?
        .remove(&reference);
    let reference_path = PathBuf::from(&reference);
    let reference_adjustments = photo_settings(&reference_path, imported)?;
    // The reference is matched as it looks, its own film included.
    let reference_look =
        super::look_packs::resolve_photo_pack(&state.pack_looks(), &reference_adjustments)
            .map(|look| look.post_lut());
    let mut source_adjustments = adjustments;
    source_adjustments.look_pack = None;
    source_adjustments.look_pack_amount = None;
    let source_path = PathBuf::from(&path);

    let quota = redlnx_app::governor::governor()
        .acquire(redlnx_app::governor::JobKind::MaskProducer)
        .await;
    let fitted = quota
        .spawn_blocking("reference-colour-match", move |_| {
            let source = render_as_developed(&source_path, source_adjustments, None)?;
            let reference =
                render_as_developed(&reference_path, reference_adjustments, reference_look)?;
            let (source_labels, reference_labels) =
                match (region_labels(&source), region_labels(&reference)) {
                    (Ok(source), Ok(reference)) => (Some(source), Some(reference)),
                    (Err(error), _) | (_, Err(error)) => {
                        tracing::warn!(
                            target: "redlnx_app::reference_match",
                            %error,
                            "no regions: the whole photos are compared"
                        );
                        (None, None)
                    }
                };
            let fitted = fit(
                &MatchImage {
                    pixels: &source.pixels,
                    labels: source_labels.as_deref(),
                },
                &MatchImage {
                    pixels: &reference.pixels,
                    labels: reference_labels.as_deref(),
                },
            );
            Ok::<_, String>(fitted.inspect(|fitted| {
                tracing::info!(
                    target: "redlnx_app::reference_match",
                    summary = %fitted.summary(),
                    "colour matched"
                );
            }))
        })
        .await
        .map_err(|error| format!("colour match task panicked: {error}"))??;
    let fitted = match fitted {
        Ok(fitted) => fitted,
        Err(MatchRefusal::LittleSharedContent {
            source_share,
            reference_share,
        }) => {
            return Ok(ReferenceMatch::TooDifferent {
                source_share,
                reference_share,
            });
        }
        Err(MatchRefusal::Empty) => return Err("the photos rendered no pixels".to_string()),
    };
    let stem = format!(
        "Match {}",
        Path::new(&reference)
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("reference")
    );
    let cube = fitted.bake(LUT_SIZE, Some(stem.clone()));
    let text = redlnx_render::operators::lut3d::to_cube_string(&cube);
    let stored = super::lut_import::store_own_cube(text.as_bytes(), &stem, &state)?;
    Ok(ReferenceMatch::Matched {
        key: stored.key,
        label: stored.label,
    })
}

/// The photo as the develop shows it before its film, display-linear sRGB at
/// the analysis size.
fn render_as_developed(
    path: &Path,
    mut adjustments: DevelopSettings,
    look: Option<PostLut>,
) -> Result<LinearImage, String> {
    let mut post_luts: Vec<PostLut> =
        redlnx_app::camera_looks::prepare_camera_look(&mut adjustments)
            .into_iter()
            .collect();
    post_luts.extend(look);
    let frame = redlnx_render::nonraw::decode_photo_frame(path, None, Default::default())
        .map_err(|error| format!("decode {}: {error}", path.display()))?;
    let ctx = RenderContext {
        exif_orientation: redlnx_core::RawProcessor::new()
            .extract_exif_metadata(path)
            .orientation,
        max_dimension: Some(ANALYSIS_MAX_DIM),
        ..Default::default()
    };
    redlnx_render::render_with_profile_luts(
        &frame,
        &adjustments,
        &ctx,
        redlnx_render::color::OutputProfile::Srgb,
        &post_luts,
    )
    .map_err(|error| format!("render {}: {error}", path.display()))
}

/// One landscape region per pixel (the most probable plane, or
/// [`OTHER_REGION`] when what no plane claims weighs more).
fn region_labels(image: &LinearImage) -> Result<Vec<u8>, String> {
    let rgb: Vec<u8> = image
        .pixels
        .iter()
        .flat_map(|px| {
            px.map(|v| (redlnx_render::color::srgb_encode(v).clamp(0.0, 1.0) * 255.0).round() as u8)
        })
        .collect();
    let planes = super::mask_producer::landscape_planes(&rgb, image.width, image.height)?;
    let (plane_w, plane_h) = (planes[0].1.width as usize, planes[0].1.height as usize);
    let (width, height) = (image.width as usize, image.height as usize);
    Ok((0..width * height)
        .map(|index| {
            let x = (index % width * plane_w / width).min(plane_w - 1);
            let y = (index / width * plane_h / height).min(plane_h - 1);
            let mut best = (OTHER_REGION, 0.0f32);
            let mut unclaimed = 1.0;
            for (label, (_, plane)) in planes.iter().enumerate() {
                let weight = plane.weights[y * plane_w + x];
                unclaimed -= weight;
                if weight > best.1 {
                    best = (label as u8, weight);
                }
            }
            if unclaimed > best.1 {
                OTHER_REGION
            } else {
                best.0
            }
        })
        .collect())
}
