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

use super::frame::FrameRequest;
use super::snapshot::CheckpointSnapshot;
use super::{DevelopedTerminal, PreviewRegion};
use redlnx_engine::render_session::BackendTimings;

#[cfg(feature = "gpu")]
pub(super) fn preview_post_luts(
    camera_look: Option<&redlnx_render::PostLut>,
    look: Option<&crate::tauri_commands::mood_look::LoadedLook>,
    cached_scene: Option<&(String, Option<String>)>,
    active_pack: Option<&crate::tauri_commands::look_packs::ActivePackLook>,
) -> Option<Vec<redlnx_render::PostLut>> {
    let mut post_luts = Vec::new();
    post_luts.extend(camera_look.cloned());
    if let Some(look) = look {
        let (scene, phase) = cached_scene?;
        post_luts.extend(look.post_lut_for_scene(phase.as_deref(), scene));
    }
    if let Some(active) = active_pack {
        post_luts.push(active.post_lut());
    }
    Some(post_luts)
}

/// The photo's frame on the crop tool's canvas: the margin around it repeats the
/// photo's edge and says nothing about the scene.
fn frame_on_canvas(canvas: image::RgbImage, window: Option<[f32; 4]>) -> image::RgbImage {
    let Some([left, top, right, bottom]) = window.filter(|w| *w != [0.0, 0.0, 1.0, 1.0]) else {
        return canvas;
    };
    let (width, height) = (canvas.width() as f32, canvas.height() as f32);
    let (across, down) = (width / (right - left), height / (bottom - top));
    image::imageops::crop_imm(
        &canvas,
        (-left * across).round() as u32,
        (-top * down).round() as u32,
        across.round() as u32,
        down.round() as u32,
    )
    .to_image()
}

pub(super) struct FrameLooks {
    pub(super) camera_look: Option<redlnx_render::PostLut>,
    pub(super) look: Option<crate::tauri_commands::mood_look::LoadedLook>,
    pub(super) active_pack: Option<crate::tauri_commands::look_packs::ActivePackLook>,
}

impl FrameLooks {
    pub(super) fn apply(
        &self,
        request: &FrameRequest<'_>,
        snapshot: &CheckpointSnapshot,
        terminal: &mut DevelopedTerminal,
        timings: &mut BackendTimings,
    ) -> Option<(String, Option<String>)> {
        let FrameRequest { state, .. } = *request;
        let provisional = request.provisional();
        let cached_scene = &snapshot.cached_scene;
        let checkpoint_context = snapshot.checkpoint_context;
        let photo_path = &snapshot.photo_path;
        let camera_look = &self.camera_look;
        let look = &self.look;
        let active_pack = &self.active_pack;
        let look_started_at = std::time::Instant::now();
        let mut newly_classified: Option<(String, Option<String>)> = None;
        if let DevelopedTerminal::Host(image) = terminal {
            if let Some(camera_look) = &camera_look {
                redlnx_render::apply_3d_lut_weighted(image, &camera_look.lut, camera_look.weight);
            }

            // 3. Look: resolve the photo's scene and apply its extracted LUT
            //    after the adjustments, at the LookLayer weight. A scene with no
            //    LookLayer is a no-op.
            if let Some(look) = &look {
                let classified = match &cached_scene {
                    Some(cached) => Some(cached.clone()),
                    None if provisional => None,
                    None => {
                        // Classify once from the pre-LUT rendered preview: it is
                        // tone-mapped like the finished JPGs the extractor
                        // labelled. Cached below so edits rerun neither the scene
                        // model nor the CLIP tower.
                        let rgb = frame_on_canvas(
                            redlnx_render::pipeline::to_srgb_u8(image),
                            request.edit.crop_canvas(),
                        );
                        let dynimg = image::DynamicImage::ImageRgb8(rgb);
                        let scene = crate::tauri_commands::mood_look::classify_scene_label(
                            &dynimg,
                            &snapshot.job_scores,
                        )
                        .unwrap_or_default();
                        let phase = crate::tauri_commands::mood_look::resolve_phase_key(
                            &dynimg, look, photo_path,
                        );
                        newly_classified = Some((scene.clone(), phase.clone()));
                        Some((scene, phase))
                    }
                };
                if let Some((scene, phase)) = classified {
                    look.apply_for_scene(image, phase.as_deref(), &scene);
                }
            }

            // 4. Look pack: apply the pinned film-emulation LUT after the
            //    adjustments and the extracted look, via `apply_3d_lut`.
            if let Some(active) = &active_pack {
                crate::tauri_commands::look_packs::apply_active_look(image, active);
            }
        }

        // The scene this frame used: the classification above when it just ran, the
        // session's cached key otherwise. Taken before the commit below consumes it.
        let frame_scene = newly_classified.as_ref().or(cached_scene.as_ref()).cloned();

        // Scene classification is photo-scoped rather than generation-scoped.
        // Checkpoints were already committed at their completion seams above so a
        // downstream cooperative abort cannot throw away reusable work.
        if !provisional
            && let Some((scene, phase)) = newly_classified
            && let Ok(mut guard) = state.manual_edit.0.lock()
            && let Some(session) = guard.as_mut()
            && session.session_id == checkpoint_context.session_id
        {
            session.scene_key = Some(scene);
            session.phase_key = phase;
        }
        timings.look_classify_us = look_started_at.elapsed().as_micros();

        frame_scene
    }

    pub(super) fn publish(
        &self,
        request: &FrameRequest<'_>,
        snapshot: &CheckpointSnapshot,
        frame_region: Option<PreviewRegion>,
        frame_scene: Option<&(String, Option<String>)>,
        tonescale_hash: u64,
    ) {
        let FrameRequest {
            state,
            edit,
            adjustments,
            ..
        } = *request;
        let provisional = request.provisional();
        let checkpoint_context = snapshot.checkpoint_context;
        let photo_path = &snapshot.photo_path;
        let camera_look = &self.camera_look;
        let look = &self.look;
        let active_pack = &self.active_pack;
        // What coloured this frame, for the develop chrome: metadata only, the
        // four sources are already resolved. After the abort check, so only a
        // frame that goes out publishes. A provisional frame renders before the
        // classification and a baseline is not the edit: neither publishes.
        if !provisional && !edit.baseline_hold {
            state
                .colour_tables
                .publish(crate::tauri_commands::colour_tables::ColourTableReadout {
                    photo_id: photo_path.to_string_lossy().into_owned(),
                    tables: crate::tauri_commands::colour_tables::describe_colour_tables(
                        adjustments,
                        camera_look.as_ref(),
                        look.as_ref(),
                        frame_scene,
                        active_pack.as_ref(),
                    ),
                });
        }
        // The film sample and the library preview rerun this frame's display tail,
        // so it keeps the tail's inputs minus the pack; a region or a baseline is
        // not the whole edit, a drag frame is superseded before anyone reads it, and
        // the crop tool's canvas is widened past the crop.
        #[cfg(feature = "gpu")]
        if !provisional
            && !edit.baseline_hold
            && edit.drag.is_none()
            && !edit.crop_tool
            && frame_region.is_none()
            && let Some(post_luts) =
                preview_post_luts(camera_look.as_ref(), look.as_ref(), frame_scene, None)
            && let Ok(mut guard) = state.manual_edit.0.lock()
            && let Some(session) = guard.as_mut()
            && session.session_id == checkpoint_context.session_id
        {
            session.settled_display = Some(crate::tauri_commands::look_thumbs::SettledDisplay {
                params_hash: tonescale_hash,
                adjustments: (*adjustments).clone(),
                post_luts,
            });
            session.preview_settled = true;
        }
    }
}
