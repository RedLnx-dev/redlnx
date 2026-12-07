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

use super::super::admission::MaskJob;
use super::super::input::SubjectInput;
use super::super::models::sky_loads_on_cpu;
use super::super::sky;
use redlnx_engine::raster_store::RasterStore;
use redlnx_render::operators::masks_semantic::SemanticMaskKind;

/// A landscape's Subject, bound by [`bind_landscape_subject`].
pub(super) struct LandscapeSubject {
    pub(super) size: (u32, u32),
    pub(super) coverage: f32,
    /// The sky was drawn for it, into the same staging store.
    pub(super) sky_drawn: bool,
}

/// The Subject of a photo the subject model finds nobody in, a landscape:
/// everything but the sky (a mountain or the trees alone are
/// their own regions in the masks menu), bound into `staging` with the sky as
/// its Background. The session's sky serves when it has this geometry;
/// otherwise the sky producer draws it here, when it runs on the CPU or this
/// job holds the device. `None` = no sky to invert: the empty subject stays.
pub(super) fn bind_landscape_subject(
    session: &RasterStore,
    staging: &RasterStore,
    geometry: &str,
    base_image: &SubjectInput,
    orientation: u16,
    job: &MaskJob<'_>,
    is_cancelled: impl Fn() -> bool,
) -> Result<Option<LandscapeSubject>, String> {
    let sessions_sky = session
        .kind_binding(SemanticMaskKind::Sky)
        .filter(|_| session.kind_geometry_key(SemanticMaskKind::Sky).as_deref() == Some(geometry));
    let sky_drawn = sessions_sky.is_none();
    let sky = match sessions_sky {
        Some((_, sky)) => sky,
        None if job.quota.holds_gpu() || sky_loads_on_cpu() => {
            sky::run_sky_producer(
                base_image,
                orientation,
                staging,
                job,
                &[SemanticMaskKind::Sky],
                is_cancelled,
            )?;
            match staging.kind_binding(SemanticMaskKind::Sky) {
                Some((_, sky)) => sky,
                None => return Ok(None),
            }
        }
        None => return Ok(None),
    };
    let subject: Vec<f32> = sky.weights.iter().map(|weight| 1.0 - weight).collect();
    let coverage =
        subject.iter().filter(|weight| **weight > 0.5).count() as f32 / subject.len().max(1) as f32;
    // The sky is on the collateral's 16-bit grid already; its complement is
    // put back on it.
    let subject = staging.upload(
        sky.width,
        sky.height,
        redlnx_engine::mask_asset::quantize_u16(subject),
    );
    let background = staging.upload(sky.width, sky.height, sky.weights.clone());
    staging.bind_kind(SemanticMaskKind::Subject, subject);
    staging.bind_kind(SemanticMaskKind::Background, background);
    Ok(Some(LandscapeSubject {
        size: (sky.width, sky.height),
        coverage,
        sky_drawn,
    }))
}
