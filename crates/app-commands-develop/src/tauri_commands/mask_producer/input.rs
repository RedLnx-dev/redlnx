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
// The model input of every mask job: the base it is read from, fitted on the
// device to the placement side, lens-corrected and through the neutral tail,
// its sRGB8 drawn once per base and geometry. The edge at the photo's size is
// the one reader of the base at its own size.

use redlnx_render::operators::geometry::lens::ResolvedLensCorrection;
use redlnx_render::operators::masks_edge::PLACEMENT_LONG_SIDE;
use redlnx_render::preview::PreviewBase;
use std::sync::{Arc, Weak};

use super::admission;
use crate::tauri_commands::manual_edit::EditSession;

/// The base a mask's model input is read from: the session's main base, else
/// its largest derived tier.
pub(crate) fn session_base(session: &EditSession) -> Option<&Arc<PreviewBase>> {
    session
        .preview_base
        .as_ref()
        .or(session.derived_bases.largest())
}

/// What a mask job reads its model input from, taken under the session lock
/// and held across the job.
#[derive(Clone)]
pub(crate) struct InputSource {
    pub(crate) base: Weak<PreviewBase>,
    pub(crate) lens_profile: Option<ResolvedLensCorrection>,
    pub(crate) lens_corrections: redlnx_common::LensCorrections,
    pub(crate) film_negative: redlnx_common::FilmNegativeSettings,
    /// The mask geometry of the lens correction: with the base, the key the
    /// input's sRGB8 is shared under.
    pub(crate) geometry: String,
}

impl InputSource {
    pub(crate) fn new(
        session: &EditSession,
        base: &Arc<PreviewBase>,
        lens_corrections: &redlnx_common::LensCorrections,
        film_negative: &redlnx_common::FilmNegativeSettings,
        geometry: String,
    ) -> Self {
        Self {
            base: Arc::downgrade(base),
            lens_profile: session.lens_profile,
            lens_corrections: lens_corrections.clone(),
            film_negative: *film_negative,
            geometry,
        }
    }

    /// The model input at the placement side; `gone` when the session dropped
    /// its base.
    pub(crate) fn model_input(&self, gone: &str) -> Result<SubjectInput, String> {
        let base = self.base.upgrade().ok_or_else(|| gone.to_string())?;
        let mut input = fitted_subject_input(
            &base,
            PLACEMENT_LONG_SIDE,
            self.lens_profile.as_ref(),
            &self.lens_corrections,
            &self.film_negative,
        )?;
        input.shared = Some((self.base.clone(), self.shared_key()));
        Ok(input)
    }

    /// [`Self::model_input`]'s sRGB8 alone: nothing is read where a job of
    /// this base and geometry drew it already.
    pub(crate) fn model_rgb(&self, gone: &str) -> Result<Arc<image::RgbImage>, String> {
        let base = self.base.upgrade().ok_or_else(|| gone.to_string())?;
        shared_rgb(&self.base, &self.shared_key(), || {
            fitted_subject_input(
                &base,
                PLACEMENT_LONG_SIDE,
                self.lens_profile.as_ref(),
                &self.lens_corrections,
                &self.film_negative,
            )
            .map(SubjectInput::into_model_rgb)
        })
    }

    /// The model RGB of the edge at the photo's size: the base read back at
    /// its own size, the HR-matting's 1:1 tiles need it, with its host peak
    /// reserved while it is drawn.
    pub(crate) fn native_model_rgb(
        &self,
        is_cancelled: impl Fn() -> bool,
    ) -> Result<image::RgbImage, String> {
        let cancelled = || redlnx_engine::mask_producer::SUBJECT_PRODUCER_CANCELLED.to_string();
        let base = self.base.upgrade().ok_or_else(cancelled)?;
        let _memory =
            admission::admit_input(base.image.width, base.image.height, u32::MAX, &is_cancelled)
                .ok_or_else(cancelled)?;
        fitted_input(
            &base,
            u32::MAX,
            self.lens_profile.as_ref(),
            &self.lens_corrections,
            &self.film_negative,
            is_cancelled,
        )
        .map(SubjectInput::into_model_rgb)
    }

    /// The geometry ignores the lateral CA controls and how a film negative is
    /// printed, which the input still applies: the key carries every setting.
    fn shared_key(&self) -> String {
        format!(
            "{}|{:?}|{:?}",
            self.geometry, self.lens_corrections, self.film_negative
        )
    }
}

/// An sRGB8 drawn from `base` under `key`. The weak handle keeps the base's
/// allocation, so no later base takes its address while the entry lives.
struct SharedRgb {
    base: Weak<PreviewBase>,
    key: String,
    rgb: Arc<image::RgbImage>,
}

/// The sRGB8 of the model inputs drawn last, most recent first: a hover asks
/// for it at every pointer move, and every mask job after the first skips the
/// conversion. Two entries: a job still reading a base the session replaced
/// does not evict the one the hover reads.
static SHARED_RGB: std::sync::Mutex<Vec<SharedRgb>> = std::sync::Mutex::new(Vec::new());
const SHARED_RGB_ENTRIES: usize = 2;

fn shared_rgb<E>(
    base: &Weak<PreviewBase>,
    key: &str,
    draw: impl FnOnce() -> Result<image::RgbImage, E>,
) -> Result<Arc<image::RgbImage>, E> {
    let entries = || {
        let mut entries = SHARED_RGB
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        entries.retain(|entry| entry.base.strong_count() > 0);
        entries
    };
    let same = |entry: &SharedRgb| Weak::ptr_eq(&entry.base, base) && entry.key == key;
    {
        let mut entries = entries();
        if let Some(at) = entries.iter().position(same) {
            let entry = entries.remove(at);
            let rgb = entry.rgb.clone();
            entries.insert(0, entry);
            return Ok(rgb);
        }
    }
    // Drawn outside the lock: no job waits for another one's conversion, and
    // two that miss together both draw.
    let rgb = Arc::new(draw()?);
    if base.strong_count() > 0 {
        let mut entries = entries();
        entries.retain(|entry| !same(entry));
        entries.insert(
            0,
            SharedRgb {
                base: base.clone(),
                key: key.to_string(),
                rgb: rgb.clone(),
            },
        );
        entries.truncate(SHARED_RGB_ENTRIES);
    }
    Ok(rgb)
}

/// A model's input frame: the lens-corrected base, with whether its source was
/// already rendered (JPEG, TIFF, HEIF), which picks the tail the models see.
#[derive(Clone)]
pub(crate) struct SubjectInput {
    pub(crate) image: redlnx_render::LinearImage,
    pub(crate) rendered_source: bool,
    /// The inversion that turns `image` into the picture the models see.
    film_negative: redlnx_common::FilmNegativeSettings,
    rgb: std::sync::OnceLock<Arc<image::RgbImage>>,
    /// The base and key its sRGB8 is shared under ([`InputSource::model_input`]).
    shared: Option<(Weak<PreviewBase>, String)>,
}

impl SubjectInput {
    /// The sRGB8 the models see (`preview::neutral_model_input_srgb8`), drawn
    /// once: every model of a job reads the same.
    pub(crate) fn model_rgb(&self) -> &image::RgbImage {
        self.rgb
            .get_or_init(|| {
                let draw = || {
                    redlnx_render::preview::neutral_model_input_srgb8(
                        &self.image,
                        self.rendered_source,
                        &self.film_negative,
                    )
                };
                match &self.shared {
                    Some((base, key)) => shared_rgb(base, key, || Ok(draw()))
                        .unwrap_or_else(|never: std::convert::Infallible| match never {}),
                    None => Arc::new(draw()),
                }
            })
            .as_ref()
    }

    /// [`Self::model_rgb`], dropping the scene-linear frame.
    pub(crate) fn into_model_rgb(self) -> image::RgbImage {
        let Self {
            image,
            rendered_source,
            film_negative,
            rgb,
            ..
        } = self;
        rgb.into_inner().map_or_else(
            || {
                redlnx_render::preview::neutral_model_input_srgb8(
                    &image,
                    rendered_source,
                    &film_negative,
                )
            },
            Arc::unwrap_or_clone,
        )
    }
}

impl std::ops::Deref for SubjectInput {
    type Target = redlnx_render::LinearImage;

    fn deref(&self) -> &Self::Target {
        &self.image
    }
}

impl std::ops::DerefMut for SubjectInput {
    fn deref_mut(&mut self) -> &mut Self::Target {
        // A frame changed in place draws its model RGB again, and alone.
        self.rgb.take();
        self.shared = None;
        &mut self.image
    }
}

/// The model input of `base` fitted inside `long_side`: where the device holds
/// the frame, fitted and lens-corrected there and read back at that size;
/// otherwise read back (fitted on the host for a host frame) and corrected on
/// the host.
pub(crate) fn fitted_subject_input(
    base: &PreviewBase,
    long_side: u32,
    lens_profile: Option<&ResolvedLensCorrection>,
    lens_corrections: &redlnx_common::LensCorrections,
    film_negative: &redlnx_common::FilmNegativeSettings,
) -> Result<SubjectInput, String> {
    fitted_input(
        base,
        long_side,
        lens_profile,
        lens_corrections,
        film_negative,
        || false,
    )
}

/// [`fitted_subject_input`], its wait for device room ended by `should_abort`.
fn fitted_input(
    base: &PreviewBase,
    long_side: u32,
    lens_profile: Option<&ResolvedLensCorrection>,
    lens_corrections: &redlnx_common::LensCorrections,
    film_negative: &redlnx_common::FilmNegativeSettings,
    should_abort: impl Fn() -> bool,
) -> Result<SubjectInput, String> {
    let profile = input_lens_profile(base, lens_profile, lens_corrections);
    let corrected = base
        .image
        .read_fitted_lens_corrected(long_side, profile.as_ref(), lens_corrections, should_abort)
        .map_err(|error| error.to_string())?;
    if let Some(image) = corrected {
        return Ok(SubjectInput {
            image,
            rendered_source: base.rendered_source,
            film_negative: *film_negative,
            rgb: std::sync::OnceLock::new(),
            shared: None,
        });
    }
    let image = base
        .image
        .read_host_fitted(long_side)
        .map_err(|error| error.to_string())?;
    Ok(prepare_subject_input(
        image,
        base,
        lens_profile,
        lens_corrections,
        film_negative,
    ))
}

/// The lens profile a model input of `base` applies. A DNG whose opcodes
/// already corrected the lens skips the profile unless the user forces one,
/// and the lateral CA the base already serves (raw Bayer pass, X-Trans
/// demosaic) keeps the profile's off, as the render does
/// (`PreviewBase::resolved_lens_profile`): the masks see its edges.
fn input_lens_profile(
    base: &PreviewBase,
    lens_profile: Option<&ResolvedLensCorrection>,
    lens_corrections: &redlnx_common::LensCorrections,
) -> Option<ResolvedLensCorrection> {
    lens_profile
        .filter(|_| !base.dng_lens_correction || lens_corrections.profile_override.is_some())
        .map(|profile| ResolvedLensCorrection {
            measured_ca: base.measured_ca(lens_corrections),
            ..*profile
        })
}

/// The model input from a host frame of `base`, lens-corrected on the host.
pub(crate) fn prepare_subject_input(
    mut image: redlnx_render::LinearImage,
    base: &PreviewBase,
    lens_profile: Option<&ResolvedLensCorrection>,
    lens_corrections: &redlnx_common::LensCorrections,
    film_negative: &redlnx_common::FilmNegativeSettings,
) -> SubjectInput {
    let lens_profile = input_lens_profile(base, lens_profile, lens_corrections);
    if let Some(profile) = &lens_profile {
        redlnx_render::operators::geometry::lens::apply_profile(
            &mut image,
            profile,
            lens_corrections,
        );
    }
    redlnx_render::operators::geometry::lens::apply(
        &mut image,
        &lens_corrections.manual,
        &lens_corrections.chromatic_aberration,
    );
    SubjectInput {
        image,
        rendered_source: base.rendered_source,
        film_negative: *film_negative,
        rgb: std::sync::OnceLock::new(),
        shared: None,
    }
}
