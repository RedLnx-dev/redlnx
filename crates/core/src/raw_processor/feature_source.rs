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

use super::{
    ExifExtractionDiagnostics, ExifExtractionSource, RawLinearWbEstimate, RawProcessor,
    build_xyz_to_cam_from_color_matrix, compute_camera_neutral_estimate, invert_xyz_to_cam_3x3,
    merge_raw_linear_wb_estimate,
};
use image::DynamicImage;
use rawler::formats::tiff::IFD;
use rawler::imgop::xyz::Illuminant;
use rawler::tags::DngTag;
use redlnx_common::{ExifMetadata, ImageFeatures};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

type MetadataWbParts = ([f32; 4], HashMap<Illuminant, Vec<f32>>);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeaturePreviewSource {
    ScaledEmbedded,
    FullFallback,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeatureWbSource {
    MetadataFast,
    DummyFallback,
    Unavailable,
}

#[derive(Debug, Clone)]
pub struct FeatureSourceDiagnostics {
    pub format: String,
    pub preview_source: FeaturePreviewSource,
    pub wb_source: FeatureWbSource,
    pub wb_fast_error: Option<String>,
    pub container_read_seek_ms: u128,
    pub jpeg_decode_ms: u128,
    pub full_raw_fallback_ms: u128,
    pub exif_ms: u128,
    pub wb_metadata_ms: u128,
    pub embedded_bundle_hit: bool,
    pub core_exif_complete: bool,
    pub raf_container_open: bool,
    pub raf_preview_span_read: bool,
    pub raf_wb_from_same_session: bool,
    pub raf_reopen_fallback: bool,
    pub container_small_fill: bool,
    pub full_raw_exif_fallback: bool,
}

pub struct FeatureSourceBundle {
    pub image: DynamicImage,
    pub exif_diagnostics: ExifExtractionDiagnostics,
    pub diagnostics: FeatureSourceDiagnostics,
    wb_estimate: Option<RawLinearWbEstimate>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FeatureFormatStats {
    pub scaled_preview: u64,
    pub full_fallback: u64,
    pub wb_metadata_fast: u64,
    pub wb_dummy_fallback: u64,
    pub wb_unavailable: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FeatureSourceStats {
    pub scaled_preview: u64,
    pub full_fallback: u64,
    pub wb_metadata_fast: u64,
    pub wb_dummy_fallback: u64,
    pub wb_unavailable: u64,
    pub container_read_seek_ms: u64,
    pub jpeg_decode_ms: u64,
    pub full_raw_fallback_ms: u64,
    pub exif_ms: u64,
    pub wb_metadata_ms: u64,
    pub embedded_bundle_hit: u64,
    pub core_exif_complete: u64,
    pub raf_container_open: u64,
    pub raf_preview_span_read: u64,
    pub raf_wb_from_same_session: u64,
    pub raf_reopen_fallback: u64,
    pub container_small_fill: u64,
    pub full_raw_exif_fallback: u64,
    pub by_format: BTreeMap<String, FeatureFormatStats>,
}

impl FeatureSourceStats {
    pub fn saturating_sub(&self, earlier: &Self) -> Self {
        let mut by_format = BTreeMap::new();
        for (format, current) in &self.by_format {
            let old = earlier.by_format.get(format).cloned().unwrap_or_default();
            by_format.insert(
                format.clone(),
                FeatureFormatStats {
                    scaled_preview: current.scaled_preview.saturating_sub(old.scaled_preview),
                    full_fallback: current.full_fallback.saturating_sub(old.full_fallback),
                    wb_metadata_fast: current
                        .wb_metadata_fast
                        .saturating_sub(old.wb_metadata_fast),
                    wb_dummy_fallback: current
                        .wb_dummy_fallback
                        .saturating_sub(old.wb_dummy_fallback),
                    wb_unavailable: current.wb_unavailable.saturating_sub(old.wb_unavailable),
                },
            );
        }
        Self {
            scaled_preview: self.scaled_preview.saturating_sub(earlier.scaled_preview),
            full_fallback: self.full_fallback.saturating_sub(earlier.full_fallback),
            wb_metadata_fast: self
                .wb_metadata_fast
                .saturating_sub(earlier.wb_metadata_fast),
            wb_dummy_fallback: self
                .wb_dummy_fallback
                .saturating_sub(earlier.wb_dummy_fallback),
            wb_unavailable: self.wb_unavailable.saturating_sub(earlier.wb_unavailable),
            container_read_seek_ms: self
                .container_read_seek_ms
                .saturating_sub(earlier.container_read_seek_ms),
            jpeg_decode_ms: self.jpeg_decode_ms.saturating_sub(earlier.jpeg_decode_ms),
            full_raw_fallback_ms: self
                .full_raw_fallback_ms
                .saturating_sub(earlier.full_raw_fallback_ms),
            exif_ms: self.exif_ms.saturating_sub(earlier.exif_ms),
            wb_metadata_ms: self.wb_metadata_ms.saturating_sub(earlier.wb_metadata_ms),
            embedded_bundle_hit: self
                .embedded_bundle_hit
                .saturating_sub(earlier.embedded_bundle_hit),
            core_exif_complete: self
                .core_exif_complete
                .saturating_sub(earlier.core_exif_complete),
            raf_container_open: self
                .raf_container_open
                .saturating_sub(earlier.raf_container_open),
            raf_preview_span_read: self
                .raf_preview_span_read
                .saturating_sub(earlier.raf_preview_span_read),
            raf_wb_from_same_session: self
                .raf_wb_from_same_session
                .saturating_sub(earlier.raf_wb_from_same_session),
            raf_reopen_fallback: self
                .raf_reopen_fallback
                .saturating_sub(earlier.raf_reopen_fallback),
            container_small_fill: self
                .container_small_fill
                .saturating_sub(earlier.container_small_fill),
            full_raw_exif_fallback: self
                .full_raw_exif_fallback
                .saturating_sub(earlier.full_raw_exif_fallback),
            by_format,
        }
    }
}

fn feature_source_stats() -> &'static Mutex<FeatureSourceStats> {
    static STATS: OnceLock<Mutex<FeatureSourceStats>> = OnceLock::new();
    STATS.get_or_init(|| Mutex::new(FeatureSourceStats::default()))
}

pub fn feature_source_stats_snapshot() -> FeatureSourceStats {
    feature_source_stats()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone()
}

fn record_diagnostics(diagnostics: &FeatureSourceDiagnostics) {
    let mut stats = feature_source_stats()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    match diagnostics.preview_source {
        FeaturePreviewSource::ScaledEmbedded => stats.scaled_preview += 1,
        FeaturePreviewSource::FullFallback => stats.full_fallback += 1,
    }
    match diagnostics.wb_source {
        FeatureWbSource::MetadataFast => stats.wb_metadata_fast += 1,
        FeatureWbSource::DummyFallback => stats.wb_dummy_fallback += 1,
        FeatureWbSource::Unavailable => stats.wb_unavailable += 1,
    }
    stats.container_read_seek_ms = stats
        .container_read_seek_ms
        .saturating_add(diagnostics.container_read_seek_ms.min(u64::MAX as u128) as u64);
    stats.jpeg_decode_ms = stats
        .jpeg_decode_ms
        .saturating_add(diagnostics.jpeg_decode_ms.min(u64::MAX as u128) as u64);
    stats.full_raw_fallback_ms = stats
        .full_raw_fallback_ms
        .saturating_add(diagnostics.full_raw_fallback_ms.min(u64::MAX as u128) as u64);
    stats.exif_ms = stats
        .exif_ms
        .saturating_add(diagnostics.exif_ms.min(u64::MAX as u128) as u64);
    stats.wb_metadata_ms = stats
        .wb_metadata_ms
        .saturating_add(diagnostics.wb_metadata_ms.min(u64::MAX as u128) as u64);
    stats.embedded_bundle_hit += u64::from(diagnostics.embedded_bundle_hit);
    stats.core_exif_complete += u64::from(diagnostics.core_exif_complete);
    stats.raf_container_open += u64::from(diagnostics.raf_container_open);
    stats.raf_preview_span_read += u64::from(diagnostics.raf_preview_span_read);
    stats.raf_wb_from_same_session += u64::from(diagnostics.raf_wb_from_same_session);
    stats.raf_reopen_fallback += u64::from(diagnostics.raf_reopen_fallback);
    stats.container_small_fill += u64::from(diagnostics.container_small_fill);
    stats.full_raw_exif_fallback += u64::from(diagnostics.full_raw_exif_fallback);
    let format = stats
        .by_format
        .entry(diagnostics.format.clone())
        .or_default();
    match diagnostics.preview_source {
        FeaturePreviewSource::ScaledEmbedded => format.scaled_preview += 1,
        FeaturePreviewSource::FullFallback => format.full_fallback += 1,
    }
    match diagnostics.wb_source {
        FeatureWbSource::MetadataFast => format.wb_metadata_fast += 1,
        FeatureWbSource::DummyFallback => format.wb_dummy_fallback += 1,
        FeatureWbSource::Unavailable => format.wb_unavailable += 1,
    }
}

fn with_feature_io<EnterFeatureIo, FeatureIoPermit, Operation, Output>(
    enter_feature_io: &mut EnterFeatureIo,
    operation: Operation,
) -> Output
where
    EnterFeatureIo: FnMut() -> FeatureIoPermit,
    Operation: FnOnce() -> Output,
{
    let _io_permit = enter_feature_io();
    operation()
}

impl RawProcessor {
    pub fn load_feature_source(
        &self,
        path: &Path,
    ) -> Result<FeatureSourceBundle, Box<dyn std::error::Error>> {
        let container_started = Instant::now();
        let packet = crate::preview_decoders::read_embedded_preview_packet(path);
        let container_read_seek_ms = container_started.elapsed().as_millis();
        self.load_feature_source_after_packet_read(path, packet, container_read_seek_ms, || ())
    }

    pub fn load_feature_source_after_packet_read<EnterFeatureIo, FeatureIoPermit>(
        &self,
        path: &Path,
        packet: Option<crate::preview_decoders::EmbeddedPreviewPacket>,
        container_read_seek_ms: u128,
        mut enter_feature_io: EnterFeatureIo,
    ) -> Result<FeatureSourceBundle, Box<dyn std::error::Error>>
    where
        EnterFeatureIo: FnMut() -> FeatureIoPermit,
    {
        self.load_feature_source_with_packet(
            path,
            packet,
            container_read_seek_ms,
            &mut enter_feature_io,
        )
    }

    fn load_feature_source_with_packet<EnterFeatureIo, FeatureIoPermit>(
        &self,
        path: &Path,
        packet: Option<crate::preview_decoders::EmbeddedPreviewPacket>,
        container_read_seek_ms: u128,
        enter_feature_io: &mut EnterFeatureIo,
    ) -> Result<FeatureSourceBundle, Box<dyn std::error::Error>>
    where
        EnterFeatureIo: FnMut() -> FeatureIoPermit,
    {
        let format = path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or("unknown")
            .to_ascii_lowercase();
        let is_raw = crate::files::is_raw_extension(&format);
        let raf_packet = packet.as_ref().is_some_and(|packet| {
            matches!(
                packet.format,
                crate::preview_decoders::EmbeddedPreviewFormat::Raf
            )
        });
        let embedded_raf_wb = packet.as_ref().and_then(|packet| packet.raf_wb);

        let mut embedded_metadata = None;
        let decoded = packet.map(|packet| {
            crate::preview_decoders::decode_embedded_preview_packet(
                packet,
                self.max_dimension.saturating_mul(2).max(self.max_dimension),
            )
        });
        let jpeg_decode_ms = decoded.as_ref().map_or(0, |decoded| decoded.jpeg_decode_ms);
        let embedded_exif_ms = decoded
            .as_ref()
            .map_or(0, |decoded| decoded.embedded_exif_ms);
        let mut full_raw_fallback_ms = 0;
        let (image, orientation, preview_source, orientation_baked) = if let Some(bundle) =
            decoded.and_then(|decoded| decoded.bundle)
            && bundle.image.width().max(bundle.image.height()) >= self.max_dimension
        {
            let orientation = bundle.metadata.orientation;
            embedded_metadata = Some(bundle.metadata);
            (
                bundle.image,
                orientation,
                FeaturePreviewSource::ScaledEmbedded,
                false,
            )
        } else {
            let fallback_started = Instant::now();
            let (image, orientation_baked) =
                with_feature_io(enter_feature_io, || self.load_raw_with_orientation(path))?;
            full_raw_fallback_ms = fallback_started.elapsed().as_millis();
            (
                image,
                None,
                FeaturePreviewSource::FullFallback,
                orientation_baked,
            )
        };

        let exif_started = Instant::now();
        let embedded_bundle_hit = embedded_metadata.is_some();
        let core_exif_complete = embedded_metadata
            .as_ref()
            .is_some_and(|metadata| !super::needs_embedded_recovery(metadata));
        let exif_diagnostics = if let Some(mut metadata) = embedded_metadata {
            metadata.raw_format = Some(format.clone());
            ExifExtractionDiagnostics {
                metadata,
                source: ExifExtractionSource::KamadakExif,
                primary_error: None,
                fallback_error: None,
                recovered_from_embedded: Vec::new(),
            }
        } else {
            with_feature_io(enter_feature_io, || {
                self.extract_exif_metadata_diagnostics_with_orientation(path, orientation)
            })
        };
        let image = if orientation_baked {
            image
        } else {
            super::apply_exif_orientation(image, exif_diagnostics.metadata.orientation)
        };
        let exif_ms = embedded_exif_ms.saturating_add(exif_started.elapsed().as_millis());

        let wb_started = Instant::now();
        let (wb_estimate, wb_source, wb_fast_error, raf_reopen_fallback) = if is_raw {
            let fast_requires_io = fast_metadata_wb_reads_container(path, embedded_raf_wb);
            let (fast_result, raf_reopen_fallback) = if fast_requires_io {
                with_feature_io(enter_feature_io, || {
                    fast_metadata_wb_estimate(path, &exif_diagnostics.metadata, embedded_raf_wb)
                })
            } else {
                fast_metadata_wb_estimate(path, &exif_diagnostics.metadata, embedded_raf_wb)
            };
            let (wb_estimate, wb_source, wb_fast_error) = match fast_result {
                Ok(estimate) => (Some(estimate), FeatureWbSource::MetadataFast, None),
                Err(fast_error) => match with_feature_io(enter_feature_io, || {
                    self.raw_metadata_wb_estimate_dummy(path)
                }) {
                    Ok(estimate) => (
                        Some(estimate),
                        FeatureWbSource::DummyFallback,
                        Some(fast_error),
                    ),
                    Err(dummy_error) => {
                        tracing::debug!(
                            path = %path.display(),
                            %fast_error,
                            %dummy_error,
                            "RAW metadata WB unavailable"
                        );
                        (None, FeatureWbSource::Unavailable, Some(fast_error))
                    }
                },
            };
            (wb_estimate, wb_source, wb_fast_error, raf_reopen_fallback)
        } else {
            (None, FeatureWbSource::Unavailable, None, false)
        };
        let wb_metadata_ms = wb_started.elapsed().as_millis();
        let diagnostics = FeatureSourceDiagnostics {
            format,
            preview_source,
            wb_source,
            wb_fast_error,
            container_read_seek_ms,
            jpeg_decode_ms,
            full_raw_fallback_ms,
            exif_ms,
            wb_metadata_ms,
            embedded_bundle_hit,
            core_exif_complete,
            raf_container_open: raf_packet,
            raf_preview_span_read: raf_packet,
            raf_wb_from_same_session: embedded_raf_wb.is_some(),
            raf_reopen_fallback,
            container_small_fill: false,
            full_raw_exif_fallback: is_raw && !embedded_bundle_hit,
        };
        record_diagnostics(&diagnostics);

        Ok(FeatureSourceBundle {
            image,
            exif_diagnostics,
            diagnostics,
            wb_estimate,
        })
    }

    pub fn augment_features_with_feature_source_wb(
        &self,
        source: &FeatureSourceBundle,
        features: &mut ImageFeatures,
    ) -> Result<(), String> {
        let estimate = source
            .wb_estimate
            .ok_or_else(|| "RAW metadata WB estimate unavailable".to_string())?;
        merge_raw_linear_wb_estimate(&mut features.color_distribution, estimate);
        Ok(())
    }
}

fn fast_metadata_wb_estimate(
    path: &Path,
    exif: &ExifMetadata,
    embedded_raf_wb: Option<[f32; 4]>,
) -> (Result<RawLinearWbEstimate, String>, bool) {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default();
    if extension.eq_ignore_ascii_case("raf") {
        let (wb_coeffs, reopened) = resolve_raf_wb(path, embedded_raf_wb);
        let estimate = wb_coeffs.and_then(|wb_coeffs| {
            camera_color_matrix(exif)
                .and_then(|color_matrix| estimate_from_metadata(wb_coeffs, color_matrix))
        });
        (estimate, reopened)
    } else if extension.eq_ignore_ascii_case("dng") {
        let estimate = read_dng_wb(path)
            .and_then(|(wb_coeffs, color_matrix)| estimate_from_metadata(wb_coeffs, color_matrix));
        (estimate, false)
    } else {
        let estimate = read_decoder_metadata_wb(path)
            .and_then(|(wb_coeffs, color_matrix)| estimate_from_metadata(wb_coeffs, color_matrix));
        (estimate, false)
    }
}

fn fast_metadata_wb_reads_container(path: &Path, embedded_raf_wb: Option<[f32; 4]>) -> bool {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default();
    !extension.eq_ignore_ascii_case("raf") || embedded_raf_wb.is_none()
}

fn resolve_raf_wb(
    path: &Path,
    embedded_raf_wb: Option<[f32; 4]>,
) -> (Result<[f32; 4], String>, bool) {
    match embedded_raf_wb {
        Some(wb_coeffs) => (Ok(wb_coeffs), false),
        None => (crate::preview_decoders::read_raf_wb(path), true),
    }
}

fn estimate_from_metadata(
    wb_coeffs: [f32; 4],
    color_matrix: HashMap<Illuminant, Vec<f32>>,
) -> Result<RawLinearWbEstimate, String> {
    let xyz_to_cam = build_xyz_to_cam_from_color_matrix(&color_matrix, &wb_coeffs);
    let cam_to_xyz = invert_xyz_to_cam_3x3(&xyz_to_cam);
    let (camera_neutral_cct, camera_neutral_tint, camera_neutral_confidence) =
        compute_camera_neutral_estimate(&wb_coeffs, &cam_to_xyz);
    if camera_neutral_cct == 0 {
        return Err("metadata-only WB estimate unavailable".to_string());
    }
    Ok(RawLinearWbEstimate {
        camera_neutral_cct,
        camera_neutral_tint,
        camera_neutral_confidence,
        ..RawLinearWbEstimate::default()
    })
}

fn camera_color_matrix(exif: &ExifMetadata) -> Result<HashMap<Illuminant, Vec<f32>>, String> {
    let make = exif.make.as_deref().unwrap_or_default().trim();
    let model = exif.model.as_deref().unwrap_or_default().trim();
    rawler::global_loader()
        .get_cameras()
        .values()
        .filter(|camera| {
            (camera.make.eq_ignore_ascii_case(make) || camera.clean_make.eq_ignore_ascii_case(make))
                && (camera.model.eq_ignore_ascii_case(model)
                    || camera.clean_model.eq_ignore_ascii_case(model))
        })
        .min_by_key(|camera| {
            (
                !camera.mode.is_empty(),
                !camera.make.eq_ignore_ascii_case(make),
                !camera.model.eq_ignore_ascii_case(model),
            )
        })
        .map(|camera| camera.color_matrix.clone())
        .filter(|matrix| !matrix.is_empty())
        .ok_or_else(|| format!("camera color matrix missing for {make} {model}"))
}

/// Reads the as-shot WB from the decoder's metadata path, which leaves the image data
/// untouched, unlike the dummy decode.
fn read_decoder_metadata_wb(path: &Path) -> Result<MetadataWbParts, String> {
    let raw_source = rawler::rawsource::RawSource::new_for_metadata(path)
        .map_err(|error| format!("failed to open RAW metadata: {error}"))?;
    let decoder = rawler::get_decoder(&raw_source)
        .map_err(|error| format!("failed to resolve RAW decoder: {error}"))?;
    decoder
        .metadata_wb(&raw_source, &rawler::decoders::RawDecodeParams::default())
        .map_err(|error| format!("failed to read RAW metadata WB: {error}"))?
        .ok_or_else(|| "no metadata WB path in the RAW decoder".to_string())
}

fn read_dng_wb(path: &Path) -> Result<MetadataWbParts, String> {
    let mut file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    let root = IFD::new_root(&mut file, 0).map_err(|error| error.to_string())?;
    let neutral_ifd = root
        .find_first_ifd_with_tag(DngTag::AsShotNeutral)
        .ok_or_else(|| "DNG AsShotNeutral missing".to_string())?;
    let neutral = neutral_ifd
        .get_entry(DngTag::AsShotNeutral)
        .ok_or_else(|| "DNG AsShotNeutral missing".to_string())?;
    if neutral.count() < 3 {
        return Err("DNG AsShotNeutral has fewer than three channels".to_string());
    }
    let wb_coeffs = [
        1.0 / neutral.force_f32(0),
        1.0 / neutral.force_f32(1),
        1.0 / neutral.force_f32(2),
        f32::NAN,
    ];
    let mut matrices = HashMap::new();
    for (illuminant_tag, matrix_tag) in [
        (DngTag::CalibrationIlluminant1, DngTag::ColorMatrix1),
        (DngTag::CalibrationIlluminant2, DngTag::ColorMatrix2),
    ] {
        let Some(ifd) = root.find_first_ifd_with_tag(matrix_tag) else {
            continue;
        };
        let Some(matrix) = ifd.get_entry(matrix_tag) else {
            continue;
        };
        let illuminant = ifd
            .get_entry(illuminant_tag)
            .map(|entry| entry.force_u16(0))
            .and_then(|value| Illuminant::try_from(value).ok())
            .unwrap_or(Illuminant::D65);
        let values: Vec<f32> = (0..matrix.count().min(12))
            .map(|index| matrix.force_f32(index as usize))
            .collect();
        if matches!(values.len(), 9 | 12) {
            matrices.insert(illuminant, values);
        }
    }
    if matrices.is_empty() {
        return Err("DNG ColorMatrix missing".to_string());
    }
    Ok((wb_coeffs, matrices))
}

#[cfg(test)]
#[path = "feature_source_tests.rs"]
mod tests;
