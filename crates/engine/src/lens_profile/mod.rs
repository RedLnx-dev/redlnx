// File - lens_profile/mod.rs - lensfun LensProfile resolver.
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
// Given an EXIF record, resolve lensfun lens-correction coefficients into the
// render types (RadialDistortion / LateralCa / VignettingPa from redlnx-render
// geometry::lens) in the engine's half-diagonal normalisation.
//
// Pipeline:  EXIF ──match──▶ lensfun record ──interp(focal/aperture)──▶
//            raw cal ──convert(DB→engine)──▶ render coeffs.
//
// Units: lensfun calibrates distortion/TCA in hugin half-height
// normalisation; the engine works in half-diagonal. convert.rs derives the
// conversion from both coordinate systems (focal and crop cancel; net is
// `raw · hypot(aspect,1)ⁿ / d-power`) using the calibration aspect (DB
// <aspect-ratio>, default 3:2), since the half-diagonal is aspect-invariant
// given crop. `image_aspect` only flags non-native-frame crops, where the bake
// is approximate (exact handling needs sensor geometry). Validated DB→engine
// <1e-5 against a Python oracle golden.

pub mod convert;
pub mod db;
pub mod matcher;

pub use db::{LensDatabase, LensRecord};

use redlnx_common::ExifMetadata;
use redlnx_render::operators::geometry::lens::{
    LateralCa, RadialDistortion, ResolvedLensCorrection, VignettingPa,
};

/// Lens-correction coefficients resolved for one image, in the engine's
/// half-diagonal applicative normalisation. Each correction is independent and
/// optional (a calibration may cover only some of the three).
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedLensProfile {
    /// The matched lens by the name it is listed under, for the UI.
    pub lens_model: String,
    /// Focal length (mm) the coefficients were interpolated for.
    pub focal_length: f64,
    /// Calibration aspect used for the conversion (DB `<aspect-ratio>`).
    pub calibration_aspect: f64,
    /// The actual image aspect (W/H) passed in. Equal to `calibration_aspect`
    /// for native-frame shooting; a material difference flags a non-native crop
    /// (see `native_frame`).
    pub image_aspect: f64,
    /// False when `image_aspect` differs materially from the calibration aspect:
    /// the bake is then approximate (precise handling needs sensor geometry).
    pub native_frame: bool,
    /// Radial distortion correction (lensfun poly3/poly5/ptlens).
    pub distortion: Option<RadialDistortion>,
    /// Lateral chromatic-aberration correction (lensfun TCA linear/poly3).
    pub lateral_ca: Option<LateralCa>,
    /// Corrective de-vignetting (lensfun pa).
    pub vignetting: Option<VignettingPa>,
}

impl ResolvedLensProfile {
    /// Whether any of the three corrections resolved.
    pub fn has_any(&self) -> bool {
        self.distortion.is_some() || self.lateral_ca.is_some() || self.vignetting.is_some()
    }
}

/// Aspect tolerance under which the image is treated as the lens's native frame.
const NATIVE_ASPECT_TOL: f64 = 0.02;
/// Fallback aperture for vignetting when EXIF carries none (mild stop-down).
const DEFAULT_APERTURE: f64 = 5.6;

/// The 35 mm-equivalent focal length: the EXIF tag when written, otherwise the
/// physical focal times the body's lensfun crop factor (some bodies, such as
/// the Canon EOS 6D in DNG, write no equivalent; Fuji RAF reaches here without
/// raw tags).
pub fn equivalent_focal_35mm(exif: &ExifMetadata) -> Option<f64> {
    let tagged = exif
        .raw_tags
        .get("FocalLengthIn35mmFilm")
        .and_then(|value| value.split_whitespace().next()?.parse::<f64>().ok())
        .filter(|focal| focal.is_finite() && *focal > 0.0);
    tagged.or_else(|| {
        let focal = f64::from(exif.focal_length?);
        let crop = matcher::image_crop(db::full(), exif)?;
        (focal.is_finite() && focal > 0.0).then_some(focal * crop)
    })
}

/// Resolve a lens-correction profile for `exif` against the full bundled lensfun
/// DB. `image_aspect` is the actual image W/H. Returns None when no lens
/// matches (including the long-tail makernote case — see matcher.rs) or the
/// match carries no usable calibration.
pub fn resolve_lens_profile(exif: &ExifMetadata, image_aspect: f64) -> Option<ResolvedLensProfile> {
    resolve_with_db(db::full(), exif, image_aspect)
}

/// Resolve a lens profile and pack its coeffs into the render-side carrier
/// ([`ResolvedLensCorrection`], unscaled), with the matched lens model name
/// for the UI. The app resolves once per image and hands the carrier to render
/// via `RenderContext`/`PreviewBase`, which applies it under the per-edit
/// toggle and 0..100 scales. `None` when no lens matches.
pub fn resolve_render_correction(
    exif: &ExifMetadata,
    image_aspect: f64,
) -> Option<(String, ResolvedLensCorrection)> {
    let p = resolve_lens_profile(exif, image_aspect)?;
    Some((
        p.lens_model,
        ResolvedLensCorrection {
            distortion: p.distortion,
            lateral_ca: p.lateral_ca,
            vignetting: p.vignetting,
            ..Default::default()
        },
    ))
}

/// Resolve optical metadata before the first preview base is built. An
/// explicit DB override wins; otherwise embedded components take precedence.
pub fn resolve_for_source(
    path: &std::path::Path,
    exif: &ExifMetadata,
    image_aspect: f64,
    override_key: Option<&str>,
) -> Option<(String, ResolvedLensCorrection)> {
    if redlnx_core::linear_dng::is_generated_panorama(path) {
        return None;
    }
    let lensfun = match override_key {
        Some(key) => resolve_render_correction_by_name(key, exif, image_aspect),
        None => resolve_render_correction(exif, image_aspect),
    };
    if override_key.is_some() {
        return lensfun;
    }
    let started = std::time::Instant::now();
    let embedded = redlnx_core::raw_processor::read_embedded_lens(path);
    redlnx_common::trace_event!(
        "embedded_lens_header_resolved",
        "path={} header_us={} present={}",
        redlnx_common::trace::quoted(&(path.display()).to_string()),
        started.elapsed().as_micros(),
        embedded.is_some()
    );
    match (lensfun, embedded) {
        (Some((name, mut correction)), Some(embedded)) => {
            correction.embedded = Some(embedded);
            Some((name, correction))
        }
        (None, Some(embedded)) => Some((
            // A body without a lens name writes a placeholder ("----").
            exif.lens
                .clone()
                .filter(|lens| lens.chars().any(char::is_alphanumeric))
                .unwrap_or_else(|| "Embedded optics".into()),
            ResolvedLensCorrection {
                embedded: Some(embedded),
                ..Default::default()
            },
        )),
        (lensfun, None) => lensfun,
    }
}

/// Resolve against an explicit database (testable entry point).
pub fn resolve_with_db(
    db: &LensDatabase,
    exif: &ExifMetadata,
    image_aspect: f64,
) -> Option<ResolvedLensProfile> {
    let rec = matcher::match_lens(db, exif)?;
    let profile = resolve_for_record(db, rec, exif, image_aspect, false);
    profile.has_any().then_some(profile)
}

/// Interpolate + convert one already-chosen lens record to the engine coeffs.
/// Shared by the EXIF auto-match (`resolve_with_db`) and the by-name override
/// (`resolve_render_correction_by_name`); they differ only in how `rec` is
/// picked.
fn resolve_for_record(
    db: &LensDatabase,
    rec: &LensRecord,
    exif: &ExifMetadata,
    image_aspect: f64,
    explicit_calibration: bool,
) -> ResolvedLensProfile {
    // Focal: EXIF when present, else the lens's representative (median) focal so
    // a prime still resolves and a zoom degrades gracefully.
    let focal = exif
        .focal_length
        .map(|f| f as f64)
        .unwrap_or_else(|| representative_focal(rec));
    let aperture = exif.aperture.map(|a| a as f64).unwrap_or(DEFAULT_APERTURE);

    let image_crop = matcher::image_crop(db, exif);
    let select = |usable: fn(&LensRecord) -> bool| {
        if explicit_calibration {
            usable(rec).then_some(rec)
        } else {
            matcher::calibration_for(db, rec, image_crop, usable)
        }
    };
    let distortion = select(|r| !r.distortion.is_empty()).and_then(|r| {
        convert::interp_distortion(&r.distortion, focal).map(|c| {
            convert::distortion_for_crop(&c, r.crop, r.aspect, image_crop.unwrap_or(r.crop))
        })
    });
    let lateral_ca = select(|r| !r.tca.is_empty()).and_then(|r| {
        convert::interp_tca(&r.tca, focal)
            .map(|c| convert::tca_for_crop(&c, r.crop, r.aspect, image_crop.unwrap_or(r.crop)))
    });
    let vignetting = select(|r| !r.vignetting.is_empty()).and_then(|r| {
        convert::interp_vignetting(&r.vignetting, focal, aperture)
            .map(|c| convert::vignetting_for_crop(&c, r.crop, image_crop.unwrap_or(r.crop)))
    });

    ResolvedLensProfile {
        lens_model: rec.name.clone(),
        focal_length: focal,
        calibration_aspect: rec.aspect,
        image_aspect,
        native_frame: (image_aspect - rec.aspect).abs() <= NATIVE_ASPECT_TOL,
        distortion,
        lateral_ca,
        vignetting,
    }
}

/// Resolve a FREE override: pack the named DB record's coeffs into the render
/// carrier, interpolated at the EXIF focal/aperture, bypassing the EXIF lens
/// match entirely. `key` is emitted by [`list_lens_summaries`]; sensor variants
/// include maker, model, crop and aspect; bare model keys are accepted. No
/// mount/body check: any DB lens the user names is accepted. `None` when the
/// key matches no record or the match carries no calibration.
pub fn resolve_render_correction_by_name(
    key: &str,
    exif: &ExifMetadata,
    image_aspect: f64,
) -> Option<(String, ResolvedLensCorrection)> {
    let db = db::full();
    let rec = find_record_by_key(db, key)?;
    let explicit_calibration = key.split('|').count() == 4
        || db
            .records
            .iter()
            .filter(|r| r.maker == rec.maker && r.model == rec.model)
            .count()
            == 1;
    let p = resolve_for_record(db, rec, exif, image_aspect, explicit_calibration);
    p.has_any().then(|| {
        (
            p.lens_model.clone(),
            ResolvedLensCorrection {
                distortion: p.distortion,
                lateral_ca: p.lateral_ca,
                vignetting: p.vignetting,
                ..Default::default()
            },
        )
    })
}

/// Resolve current sensor-specific keys and legacy bare/model+maker keys.
/// Legacy keys defer sensor selection to the camera metadata.
fn find_record_by_key<'a>(db: &'a LensDatabase, key: &str) -> Option<&'a LensRecord> {
    let parts: Vec<_> = key.split('|').collect();
    db.records.iter().find(|r| match parts.as_slice() {
        [model] => r.model == *model,
        [maker, model] => r.maker == *maker && r.model == *model,
        [maker, model, crop, aspect] => {
            r.maker == *maker
                && r.model == *model
                && crop.parse::<f64>().ok() == Some(r.crop)
                && aspect.parse::<f64>().ok() == Some(r.aspect)
        }
        _ => false,
    })
}

/// A lens row for the UI selector: identity only, no coefficients (~1.5k
/// lenses would bloat the IPC).
#[derive(Clone, Debug, serde::Serialize)]
pub struct LensSummary {
    /// Stable key for [`resolve_render_correction_by_name`]: a unique model, or
    /// `"maker|model|crop|aspect"` when multiple calibration records share it.
    pub key: String,
    pub maker: String,
    pub model: String,
    /// The name the lens is listed under ([`LensRecord::name`]).
    pub name: String,
    pub mounts: Vec<String>,
    pub calibration_crop: f64,
    pub calibration_aspect: f64,
    pub search_text: String,
}

/// Every lens in the full DB as a [`LensSummary`], for the free UI selector.
/// Keys are minted so they round-trip through `resolve_render_correction_by_name`:
/// a unique `model` stays bare; shared models use `"maker|model|crop|aspect"`.
pub fn list_lens_summaries() -> Vec<LensSummary> {
    let db = db::full();
    let mut model_counts: std::collections::HashMap<&str, u32> = std::collections::HashMap::new();
    for r in &db.records {
        *model_counts.entry(r.model.as_str()).or_insert(0) += 1;
    }
    db.records
        .iter()
        .filter(|r| !r.distortion.is_empty() || !r.tca.is_empty() || !r.vignetting.is_empty())
        .map(|r| {
            let shared = model_counts.get(r.model.as_str()).copied().unwrap_or(0) > 1;
            let key = if shared {
                format!("{}|{}|{}|{}", r.maker, r.model, r.crop, r.aspect)
            } else {
                r.model.clone()
            };
            LensSummary {
                key,
                maker: r.maker.clone(),
                model: r.model.clone(),
                name: r.name.clone(),
                mounts: r.mounts.clone(),
                calibration_crop: r.crop,
                calibration_aspect: r.aspect,
                // Found by the listed name and by the spelling a camera writes.
                search_text: matcher::normalize(&format!(
                    "{} {} {} {}",
                    r.maker,
                    r.name,
                    r.model,
                    r.mounts.join(" ")
                )),
            }
        })
        .collect()
}

/// Median calibration focal of a record (used when EXIF has no focal length).
fn representative_focal(rec: &LensRecord) -> f64 {
    let mut focals: Vec<f64> = rec
        .distortion
        .iter()
        .map(|c| c.focal)
        .chain(rec.tca.iter().map(|c| c.focal))
        .chain(rec.vignetting.iter().map(|c| c.focal))
        .collect();
    if focals.is_empty() {
        return 50.0;
    }
    focals.sort_by(f64::total_cmp);
    focals[focals.len() / 2]
}
