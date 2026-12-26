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

//! XMP sidecar writer (`crs:` develop settings). `XmpWriter` and its
//! `write`/`generate`/`merge` live here; per-concern encoders in the sibling
//! submodules.

mod attrs;
pub mod camera;
mod crop;
mod document;
mod editor;
mod format;
pub mod gps;
mod grading;
pub mod iptc;
pub(crate) mod keywords;
mod lens_blur;
mod mask_groups;
mod masks;
mod native;
mod tone_curve;

use attrs::*;
use camera::*;
use document::*;
use format::*;
use lens_blur::*;
use masks::*;
use native::*;
use tone_curve::*;

use redlnx_common::{DevelopSettings, Result};
use std::path::Path;

const CRS_NS: &str = "http://ns.adobe.com/camera-raw-settings/1.0/";

/// RedLnx XMP namespace for the lens-profile override, prefix `redlnxLens`.
/// Declared on the `rdf:Description` only when an override is present.
const REDLNX_LENS_NS: &str = "http://ns.redlnx.dev/lens/1.0/";

/// Namespace for the RedLnx-native controls (prefix `redlnx`). The parser
/// also accepts older sidecars that declare the lens URI for `redlnx` (it
/// matches by prefix).
const REDLNX_NATIVE_NS: &str = "http://ns.redlnx.dev/native/1.0/";

/// The [`redlnx_common::RENDER_VERSION`] a develop write saved the sidecar
/// under. Grading, keyword and capture-time writes leave it as it was.
pub(crate) const RENDER_VERSION_ATTR: &str = "redlnx:RenderVersion";

#[cfg(test)]
use redlnx_common::{
    BackgroundMask, CameraProfile, SkyMask,
    masking::{Mask, MaskAdjustments},
};

/// Writes XMP sidecar files in the `crs:` namespace.
pub struct XmpWriter {
    orientation: Option<u16>,
    render_version: Option<u32>,
}

impl XmpWriter {
    /// Create a new XMP writer. Its develop writes stamp the current render
    /// version.
    pub fn new() -> Self {
        Self {
            orientation: None,
            render_version: Some(redlnx_common::RENDER_VERSION),
        }
    }

    /// The render version develop writes stamp, the one the develop was saved
    /// under. `None` for a develop authored in another application (an lrcat
    /// catalog) or saved before develops carried one: its writes carry none
    /// and drop the one a RedLnx save left.
    pub fn with_render_version(mut self, version: Option<u32>) -> Self {
        self.render_version = version;
        self
    }

    fn stamp_render_version(&self, content: String) -> String {
        match self.render_version {
            Some(version) => {
                let content = set_description_attr(&content, "xmlns:redlnx", REDLNX_NATIVE_NS);
                set_description_attr(&content, RENDER_VERSION_ATTR, &version.to_string())
            }
            None => remove_description_attr(&content, RENDER_VERSION_ATTR),
        }
    }

    /// The photo's EXIF orientation, for a sidecar that does not declare one:
    /// crop and masks are then written in the unrotated sensor frame and the
    /// orientation is declared alongside them.
    pub fn with_orientation(mut self, orientation: Option<u16>) -> Self {
        self.orientation = orientation;
        self
    }

    /// Crop and masks go on disk in the unrotated sensor frame of the edit's
    /// frame orientation, else the one the sidecar declares (or the caller
    /// supplied), as `crs:Crop*` defines them; the parser moves them back onto
    /// the oriented canvas.
    fn frame_orientation(
        &self,
        adjustments: &DevelopSettings,
        existing: Option<&str>,
    ) -> Option<u16> {
        adjustments
            .transform
            .orientation
            .or_else(|| existing.and_then(declared_orientation))
            .or(self.orientation)
    }

    /// An edit that sets the frame orientation declares it; otherwise a
    /// sidecar keeps the orientation it declares.
    fn declare_orientation(content: String, orientation: Option<u16>, edit_sets: bool) -> String {
        match orientation {
            Some(orientation) if edit_sets || declared_orientation(&content).is_none() => {
                let content =
                    set_description_attr(&content, "xmlns:tiff", "http://ns.adobe.com/tiff/1.0/");
                set_description_attr(&content, "tiff:Orientation", &orientation.to_string())
            }
            _ => content,
        }
    }

    /// Write adjustments to an XMP file.
    pub fn write(&self, path: &Path, adjustments: &DevelopSettings) -> Result<()> {
        let guard = redlnx_common::canonical_io::lock_canonical_path(path)?;
        self.write_locked(&guard, adjustments)
    }

    /// Use the caller's transaction lock, acquired before revision checking
    /// and journal snapshotting. Avoids a second, nested lock during commit.
    pub fn write_locked(
        &self,
        guard: &redlnx_common::canonical_io::CanonicalWriteGuard,
        adjustments: &DevelopSettings,
    ) -> Result<()> {
        let path = guard.path();
        let existing = read_existing_xmp(path)?.or_else(|| embedded_seed(path));
        let orientation = self.frame_orientation(adjustments, existing.as_deref());
        let adjustments = &in_sensor_frame(adjustments, orientation);
        let mut xmp_content = match existing {
            Some(existing) => {
                let merged = self.merge_or_generate(&existing, adjustments);
                if merged == existing { existing } else { merged }
            }
            None => self.generate_xmp(adjustments),
        };
        xmp_content = Self::declare_orientation(
            xmp_content,
            orientation,
            adjustments.transform.orientation.is_some(),
        );
        xmp_content = self.stamp_render_version(xmp_content);

        if let Some(raw_filename) = find_raw_filename_for_xmp(path) {
            xmp_content = set_description_attr(&xmp_content, "crs:RawFileName", &raw_filename);
        }

        // Canonical sidecar: atomic + durable (contract D2); a torn write on
        // power loss would lose the develop state.
        publish(path, &xmp_content).map_err(redlnx_common::PhotoStyleError::Io)?;

        Ok(())
    }

    /// Write rating/label (`xmp:Rating`/`xmp:Label`) and, when supplied, the
    /// pick state into an XMP sidecar without disturbing develop settings.
    /// `None` preserves any existing pick tag.
    pub fn write_rating_label_pick(
        &self,
        path: &Path,
        rating: i8,
        label: Option<&str>,
        pick_status: Option<i8>,
    ) -> Result<()> {
        self.write_grading(path, Some(rating), Some(label), pick_status)
    }

    /// Patch only the supplied grading axes, preserving every omitted XMP
    /// field and all develop settings in the sidecar.
    pub fn write_grading(
        &self,
        path: &Path,
        rating: Option<i8>,
        label: Option<Option<&str>>,
        pick_status: Option<i8>,
    ) -> Result<()> {
        let _guard = redlnx_common::canonical_io::lock_canonical_path(path)?;
        let existing = read_existing_xmp(path)?;
        // A new sidecar holds the grading alone: no develop the user did not make.
        let mut xmp_content = match &existing {
            Some(existing) => existing.clone(),
            None => {
                embedded_seed(path).unwrap_or_else(|| keywords::EMPTY_METADATA_PACKET.to_string())
            }
        };

        if rating.is_some() || label.is_some() || pick_status.is_some() {
            xmp_content = declare_xmp_namespace(&xmp_content);
        }
        if let Some(rating) = rating {
            xmp_content =
                set_simple_property(&xmp_content, "xmp:Rating", &rating.clamp(-1, 5).to_string());
        }
        if let Some(label) = label {
            xmp_content = set_simple_property(&xmp_content, "xmp:Label", label.unwrap_or(""));
        }
        if let Some(pick_status) = pick_status {
            xmp_content = set_simple_property(
                &xmp_content,
                "xmp:Pick",
                &pick_status.clamp(-1, 1).to_string(),
            );
        }
        // Grading already as asked: leave the file, and its date, alone.
        if existing.as_deref() == Some(xmp_content.as_str()) {
            return Ok(());
        }

        publish(path, &xmp_content).map_err(redlnx_common::PhotoStyleError::Io)?;
        Ok(())
    }

    /// Merge a corrected capture time without disturbing develop metadata.
    /// `date_time_original` must be an ISO-8601 value carrying its signed offset.
    pub fn write_capture_time(
        &self,
        path: &Path,
        date_time_original: &str,
        cumulative_shift_seconds: i64,
    ) -> Result<()> {
        let _guard = redlnx_common::canonical_io::lock_canonical_path(path)?;
        let mut xmp_content = read_existing_xmp(path)?
            .or_else(|| embedded_seed(path))
            .unwrap_or_else(|| keywords::EMPTY_METADATA_PACKET.to_string());
        xmp_content =
            set_description_attr(&xmp_content, "xmlns:exif", "http://ns.adobe.com/exif/1.0/");
        xmp_content = set_description_attr(&xmp_content, "xmlns:redlnx", REDLNX_NATIVE_NS);
        xmp_content =
            set_simple_property(&xmp_content, "exif:DateTimeOriginal", date_time_original);
        xmp_content = set_description_attr(
            &xmp_content,
            "redlnx:CaptureTimeShiftSeconds",
            &cumulative_shift_seconds.to_string(),
        );
        publish(path, &xmp_content).map_err(redlnx_common::PhotoStyleError::Io)?;
        Ok(())
    }

    /// Generate XMP XML content from adjustments: the document a new sidecar
    /// of `adj` holds.
    pub fn generate_xmp(&self, adj: &DevelopSettings) -> String {
        let timestamp = chrono::Utc::now().to_rfc3339();
        let tone_curve_name = if has_custom_tone_curve(adj) {
            "Custom"
        } else {
            "Linear"
        };
        let tone_curve_blocks = encode_tone_curve_blocks(adj);
        let point_color_blocks = encode_point_color_blocks(adj);
        let lens_blur_blocks = encode_lens_blur_blocks(adj);
        let exposure_str = signed_dec2(adj.exposure);
        let camera_profile_str = escape_xml_attr(&camera_profile_value(adj));
        let upright_mode_str = encode_upright_mode(&adj.transform.upright_mode);
        let wb_attrs = encode_white_balance_attrs(adj);
        let extended_attrs = encode_extended_adjustment_attrs(adj);
        let metadata_attrs = encode_metadata_attrs(adj);
        let mask_blocks = encode_mask_blocks(adj);

        let mut extra_attrs = String::new();

        if let Some(ref film_sim) = adj.film_simulation {
            extra_attrs.push_str(&format!(
                r#"
    crs:FilmMode="{}""#,
                film_simulation_to_string(film_sim)
            ));
        }

        // RedLnx-namespaced attrs: the lens-profile override and the native
        // controls with no `crs:` equivalent (soften/bloom/halation, clarity
        // engine, capture sharpen, NR auto-ISO, grain film type). Namespace and
        // attrs are emitted only when non-default.
        let native_pairs = native_attr_pairs(adj);
        if adj.lens_corrections.profile_override.is_some()
            || !adj.lens_corrections.auto_scale
            || adj.lens_corrections.defringe.automatic
        {
            extra_attrs.push_str(&format!("\n    xmlns:redlnxLens=\"{}\"", REDLNX_LENS_NS));
        }
        if let Some(key) = &adj.lens_corrections.profile_override {
            extra_attrs.push_str(&format!(
                "\n    redlnxLens:LensProfileOverride=\"{}\"",
                escape_xml_attr(key)
            ));
        }
        if !adj.lens_corrections.auto_scale {
            extra_attrs.push_str("\n    redlnxLens:AutoScale=\"False\"");
        }
        if adj.lens_corrections.defringe.automatic {
            extra_attrs.push_str("\n    redlnxLens:AutoDefringe=\"True\"");
        }
        if has_native_attrs(&native_pairs) || has_native_point_colors(adj) {
            extra_attrs.push_str(&format!("\n    xmlns:redlnx=\"{}\"", REDLNX_NATIVE_NS));
        }
        for (attr, value) in &native_pairs {
            if let Some(value) = value {
                extra_attrs.push_str(&format!("\n    {}=\"{}\"", attr, escape_xml_attr(value)));
            }
        }

        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="RedLnx 0.1.0">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"
    xmlns:xmp="http://ns.adobe.com/xap/1.0/"
    xmlns:tiff="http://ns.adobe.com/tiff/1.0/"
    crs:Version="17.4"
    crs:CompatibleVersion="285212672"
    crs:ProcessVersion="15.4"
    crs:HasSettings="True"
    crs:AlreadyApplied="False"
    crs:Exposure2012="{exposure}"
    crs:Contrast2012="{contrast}"
    crs:Highlights2012="{highlights}"
    crs:Shadows2012="{shadows}"
    crs:Whites2012="{whites}"
    crs:Blacks2012="{blacks}"
    crs:Clarity2012="{clarity}"
    crs:Texture="{texture}"
    crs:Dehaze="{dehaze}"
    crs:Vibrance="{vibrance}"
    crs:Saturation="{saturation}"
    {extended_attrs}
    {wb_attrs}
    crs:Sharpness="{sharpness}"
    crs:SharpenRadius="{sharpen_radius}"
    crs:SharpenDetail="{sharpen_detail}"
    crs:SharpenEdgeMasking="{sharpen_masking}"
    crs:LuminanceSmoothing="{luminance_smoothing}"
    crs:ColorNoiseReduction="{color_noise_reduction}"
    crs:ToneCurveName2012="{tone_curve_name}"
    crs:CameraProfile="{camera_profile}"
    crs:UprightMode="{upright_mode}"{extra_attrs}
    xmp:ModifyDate="{timestamp}"
    xmp:MetadataDate="{timestamp}"{metadata_attrs}>
      {camera_info}
      {tone_curve_blocks}
      {point_color_blocks}
      {lens_blur_blocks}
      {mask_blocks}
    </rdf:Description>
  </rdf:RDF>
</x:xmpmeta>"#,
            exposure = exposure_str,
            contrast = signed_int(adj.contrast),
            highlights = signed_int(adj.highlights),
            shadows = signed_int(adj.shadows),
            whites = signed_int(adj.whites),
            blacks = signed_int(adj.blacks),
            clarity = signed_int(adj.clarity),
            texture = signed_int(adj.texture),
            dehaze = signed_int(adj.dehaze),
            vibrance = signed_int(adj.vibrance),
            saturation = signed_int(adj.saturation),
            extended_attrs = extended_attrs,
            wb_attrs = wb_attrs,
            sharpness = adj.sharpening.amount,
            sharpen_radius = signed_dec1(adj.sharpening.radius),
            sharpen_detail = adj.sharpening.detail,
            sharpen_masking = adj.sharpening.masking,
            luminance_smoothing = adj.noise_reduction.luminance,
            color_noise_reduction = adj.color_noise_reduction.amount,
            tone_curve_name = tone_curve_name,
            tone_curve_blocks = tone_curve_blocks,
            point_color_blocks = point_color_blocks,
            lens_blur_blocks = lens_blur_blocks,
            camera_profile = camera_profile_str,
            upright_mode = upright_mode_str,
            extra_attrs = extra_attrs,
            camera_info = encode_camera_info(adj),
            mask_blocks = mask_blocks,
            timestamp = timestamp,
            metadata_attrs = metadata_attrs,
        )
    }

    fn merge_or_generate(&self, existing: &str, adj: &DevelopSettings) -> String {
        let mut merged = existing.to_string();
        let timestamp = chrono::Utc::now().to_rfc3339();

        let wb_mode = if adj.temperature > 0 || adj.tint != 0 {
            "Custom"
        } else {
            "As Shot"
        };

        let mut attrs: Vec<(&str, String)> = vec![
            ("crs:Version", "17.4".to_string()),
            ("crs:CompatibleVersion", "285212672".to_string()),
            ("crs:ProcessVersion", "15.4".to_string()),
            ("crs:HasSettings", "True".to_string()),
            ("crs:AlreadyApplied", "False".to_string()),
            ("crs:Exposure2012", signed_dec2(adj.exposure)),
            ("crs:Contrast2012", signed_int(adj.contrast)),
            ("crs:Highlights2012", signed_int(adj.highlights)),
            ("crs:Shadows2012", signed_int(adj.shadows)),
            ("crs:Whites2012", signed_int(adj.whites)),
            ("crs:Blacks2012", signed_int(adj.blacks)),
            ("crs:Texture", signed_int(adj.texture)),
            ("crs:Clarity2012", signed_int(adj.clarity)),
            ("crs:Dehaze", signed_int(adj.dehaze)),
            ("crs:Vibrance", signed_int(adj.vibrance)),
            ("crs:Saturation", signed_int(adj.saturation)),
            ("crs:WhiteBalance", wb_mode.to_string()),
            ("crs:Sharpness", adj.sharpening.amount.to_string()),
            ("crs:SharpenRadius", signed_dec1(adj.sharpening.radius)),
            ("crs:SharpenDetail", adj.sharpening.detail.to_string()),
            ("crs:SharpenEdgeMasking", adj.sharpening.masking.to_string()),
            (
                "crs:LuminanceSmoothing",
                adj.noise_reduction.luminance.to_string(),
            ),
            (
                "crs:ColorNoiseReduction",
                adj.color_noise_reduction.amount.to_string(),
            ),
            (
                "crs:ToneCurveName2012",
                if has_custom_tone_curve(adj) {
                    "Custom".to_string()
                } else {
                    "Linear".to_string()
                },
            ),
            ("crs:CameraProfile", camera_profile_value(adj)),
            ("xmp:ModifyDate", timestamp.clone()),
            ("xmp:MetadataDate", timestamp),
        ];
        if let Some(rating) = adj.rating {
            attrs.push(("xmp:Rating", rating.clamp(-1, 5).to_string()));
        }
        if let Some(label) = adj.label.as_deref() {
            attrs.push(("xmp:Label", label.to_string()));
        }
        if adj.temperature > 0 {
            attrs.push(("crs:Temperature", adj.temperature.to_string()));
        }
        // Custom always names its tint (see `attrs.rs`); it also replaces a
        // stale one a merged sidecar still carries.
        if wb_mode == "Custom" {
            attrs.push(("crs:Tint", signed_int(adj.tint)));
        }

        attrs.extend(encode_extended_attr_pairs(adj));

        merged = declare_xmp_namespace(&merged);
        for (key, value) in attrs {
            merged = if key.starts_with("xmp:") {
                set_simple_property(&merged, key, &value)
            } else {
                set_description_attr(&merged, key, &value)
            };
        }

        if wb_mode == "As Shot" {
            merged = remove_description_attr(&merged, "crs:Temperature");
            merged = remove_description_attr(&merged, "crs:Tint");
        }

        match &adj.film_simulation {
            Some(simulation) => {
                merged = set_description_attr(
                    &merged,
                    "crs:FilmMode",
                    &film_simulation_to_string(simulation),
                );
            }
            // A sidecar whose simulation RedLnx reads loses every spelling the
            // reader takes, whatever the others name. One RedLnx does not read
            // is another application's and stays as it is.
            None if crate::xmp_parser::film_simulation_of(existing).is_some() => {
                for name in [
                    "crs:FilmMode",
                    "fuji:FilmMode",
                    "crs:FilmSimulation",
                    "FilmSimulation",
                ] {
                    merged = remove_simple_property(&merged, name);
                }
            }
            None => {}
        }

        // UprightMode behaves like the Crop* attributes: an existing value is
        // the photo's own geometry and survives the merge; the style's value
        // fills only a document that has none.
        if !description_attr_present(&merged, "crs:UprightMode") {
            merged = set_description_attr(
                &merged,
                "crs:UprightMode",
                &encode_upright_mode(&adj.transform.upright_mode),
            );
        }

        let (primary_curve, red_curve, green_curve, blue_curve) = resolve_tone_curves(adj);

        merged = upsert_tone_curve_block(&merged, "ToneCurvePV2012", &primary_curve);
        merged = upsert_tone_curve_block(&merged, "ToneCurvePV2012Red", &red_curve);
        merged = upsert_tone_curve_block(&merged, "ToneCurvePV2012Green", &green_curve);
        merged = upsert_tone_curve_block(&merged, "ToneCurvePV2012Blue", &blue_curve);
        merged = replace_sequence_block(
            &merged,
            "PointColors",
            &adj.point_colors
                .as_ref()
                .map(|payload| tone_curve::crs_point_color_entries(&payload.entries))
                .unwrap_or_default(),
        );
        let variance_values = adj
            .point_colors
            .as_ref()
            .map(|payload| {
                payload
                    .variances
                    .iter()
                    .map(|value| format!("{:.6}", value))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        merged = replace_sequence_block(&merged, "ColorVariance", &variance_values);
        merged = replace_prefixed_sequence_block(
            &merged,
            tone_curve::GLOBAL_NATIVE_POINT_COLORS,
            &tone_curve::global_native_point_colors(adj),
        );

        // Lens-profile override: set the tag (and its namespace decl, once)
        // when present, strip it when back to auto-match.
        // `set_description_attr` escapes the value.
        match &adj.lens_corrections.profile_override {
            Some(key) => {
                if !description_attr_present(&merged, "xmlns:redlnxLens") {
                    merged = set_description_attr(&merged, "xmlns:redlnxLens", REDLNX_LENS_NS);
                }
                merged = set_description_attr(&merged, "redlnxLens:LensProfileOverride", key);
            }
            None => {
                merged = remove_description_attr(&merged, "redlnxLens:LensProfileOverride");
            }
        }
        if !adj.lens_corrections.auto_scale {
            merged = set_description_attr(&merged, "xmlns:redlnxLens", REDLNX_LENS_NS);
            merged = set_description_attr(&merged, "redlnxLens:AutoScale", "False");
        } else {
            merged = remove_description_attr(&merged, "redlnxLens:AutoScale");
        }
        if adj.lens_corrections.defringe.automatic {
            merged = set_description_attr(&merged, "xmlns:redlnxLens", REDLNX_LENS_NS);
            merged = set_description_attr(&merged, "redlnxLens:AutoDefringe", "True");
        } else {
            merged = remove_description_attr(&merged, "redlnxLens:AutoDefringe");
        }
        if adj.lens_corrections.auto_scale
            && !adj.lens_corrections.defringe.automatic
            && adj.lens_corrections.profile_override.is_none()
        {
            merged = remove_description_attr(&merged, "xmlns:redlnxLens");
        }
        // Legacy spelling (pre namespace-split): always migrated/stripped.
        merged = remove_description_attr(&merged, "redlnx:LensProfileOverride");

        // Native controls: set non-default values, strip defaults. The xmlns
        // is set, not merely ensured, so a sidecar declaring the lens URI for
        // `redlnx` moves to the native URI.
        let native_pairs = native_attr_pairs(adj);
        if has_native_attrs(&native_pairs) || has_native_point_colors(adj) {
            merged = set_description_attr(&merged, "xmlns:redlnx", REDLNX_NATIVE_NS);
        }
        for (attr, value) in native_pairs {
            merged = match value {
                Some(value) => set_description_attr(&merged, attr, &value),
                None => remove_description_attr(&merged, attr),
            };
        }

        if adj.lens_blur.is_some() {
            merged = upsert_lens_blur_blocks(&merged, adj);
        }

        if has_local_masks(adj) {
            let orientation = self.frame_orientation(adj, Some(existing));
            merged = mask_groups::upsert_masks(&merged, adj, orientation);
        }

        merged
    }
}

/// A sidecar as every edit below expects it. A self-closing
/// `<rdf:Description …/>` (valid XMP, exiftool writes it) is opened first:
/// attribute inserts target the open tag's `>` and element inserts its close
/// tag. The `xmp:` namespace is declared because every merge writes
/// `xmp:ModifyDate`.
fn editable_sidecar(content: String) -> String {
    let Some((start, end)) = description_open_tag_bounds(&content) else {
        return content;
    };
    let head = content[start..end].trim_end();
    let content = if head.ends_with('/') {
        let slash = start + head.len() - 1;
        format!(
            "{}></rdf:Description>{}",
            &content[..slash],
            &content[end + 1..]
        )
    } else {
        content
    };
    if description_attr_present(&content, "xmlns:xmp") {
        content
    } else {
        set_description_attr(&content, "xmlns:xmp", "http://ns.adobe.com/xap/1.0/")
    }
}

/// Writes the sidecar at `path`, which states the photo it is of.
pub(crate) fn publish(path: &Path, content: &str) -> std::io::Result<()> {
    let content = stating_photo(path, content);
    redlnx_common::canonical_io::atomic_write_canonical(path, content.as_bytes())
}

/// `content`, of the sidecar at `path`, naming its photo (`crs:RawFileName`)
/// where it named none or one of another format: the name on the disk alone does
/// not tell whose a sidecar is once a namesake lies beside it
/// (`redlnx_core::files`).
pub fn stating_photo<'a>(path: &Path, content: &'a str) -> std::borrow::Cow<'a, str> {
    const NAME: &str = "crs:RawFileName";
    let extension = |name: &str| {
        Path::new(name)
            .extension()
            .map(|extension| extension.to_string_lossy().to_lowercase())
    };
    let Some(photo) = redlnx_core::files::photo_of_sidecar(path) else {
        return content.into();
    };
    let stated = crate::xmp_load::crs_property(content, "RawFileName");
    if stated.is_some_and(|stated| extension(stated) == extension(&photo)) {
        return content.into();
    }
    let Some((_, end)) = document::description_open_tag_bounds(content) else {
        return content.into();
    };
    let declared = if content[..end].contains("xmlns:crs=") {
        content.into()
    } else {
        std::borrow::Cow::Owned(set_description_attr(content, "xmlns:crs", CRS_NS))
    };
    set_simple_property(&declared, NAME, &photo).into()
}

/// The document a first sidecar at `path` starts from: the packet embedded in
/// the photo it belongs to, so the develop, grading and keywords another
/// application stored there carry into it. A develop that is not the photo's
/// own to apply (an export's) stays out of it.
pub fn embedded_seed(path: &Path) -> Option<String> {
    let (photo, packet) = crate::embedded::packet_for_sidecar(path)?;
    let packet = if crate::xmp_load::develop_to_apply(&packet, &photo) {
        packet
    } else {
        let stripped = crate::identity::strip_develop_properties(packet.as_bytes()).ok()?;
        String::from_utf8(stripped).ok()?
    };
    Some(editable_sidecar(packet))
}

/// A sidecar packet as an export embeds it. The export's pixels carry the
/// develop and the orientation, so the packet marks its develop applied
/// (`crs:AlreadyApplied`) and declares the pixels upright: a reader would
/// otherwise apply both a second time.
pub fn export_packet(packet: &[u8]) -> std::result::Result<Vec<u8>, String> {
    let mut content = std::str::from_utf8(packet)
        .map_err(|error| format!("XMP packet is not UTF-8: {error}"))?
        .to_string();
    if content.contains("xmlns:crs=") {
        content = set_simple_property(&content, "crs:AlreadyApplied", "True");
    }
    if declared_orientation(&content).is_some() {
        content = set_simple_property(&content, "tiff:Orientation", "1");
    }
    Ok(content.into_bytes())
}

fn read_existing_xmp(path: &Path) -> Result<Option<String>> {
    Ok(read_sidecar(path)?.map(editable_sidecar))
}

/// The sidecar exactly as it is on disk; `None` when there is none.
fn read_sidecar(path: &Path) -> Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(content) => Ok(Some(content)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(redlnx_common::PhotoStyleError::Io(error)),
    }
}

impl Default for XmpWriter {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "../xmp_writer_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../mask_codec_golden_tests.rs"]
mod mask_codec_golden_tests;

#[cfg(test)]
#[path = "../crop_roundtrip_golden_tests.rs"]
mod crop_roundtrip_golden_tests;

#[cfg(test)]
#[path = "../tone_curve_roundtrip_golden_tests.rs"]
mod tone_curve_roundtrip_golden_tests;

#[cfg(test)]
#[path = "../ai_denoise_roundtrip_golden_tests.rs"]
mod ai_denoise_roundtrip_golden_tests;

#[cfg(test)]
#[path = "../combined_mask_roundtrip_tests.rs"]
mod combined_mask_roundtrip_tests;

#[cfg(test)]
#[path = "../editor_mask_delete_tests.rs"]
mod editor_mask_delete_tests;

/// The EXIF orientation a sidecar declares (`tiff:Orientation`, attribute or
/// element form).
fn declared_orientation(content: &str) -> Option<u16> {
    let value = content
        .split_once("tiff:Orientation=\"")
        .map(|(_, rest)| rest)
        .or_else(|| {
            content
                .split_once("<tiff:Orientation>")
                .map(|(_, rest)| rest)
        })?;
    let digits: String = value.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

fn in_sensor_frame(
    adjustments: &DevelopSettings,
    orientation: Option<u16>,
) -> std::borrow::Cow<'_, DevelopSettings> {
    match orientation {
        Some(orientation @ 2..=8) => {
            let mut sensor = adjustments.clone();
            redlnx_common::sensor_geometry::sensor_frame_geometry(&mut sensor, orientation);
            std::borrow::Cow::Owned(sensor)
        }
        _ => std::borrow::Cow::Borrowed(adjustments),
    }
}
