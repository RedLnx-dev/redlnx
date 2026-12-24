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

use std::collections::BTreeSet;
use std::path::Path;

use redlnx_common::{CameraProfile, DevelopSettings, PhotoStyleError, Result};

use super::extract::{extract_string_value, extract_xml_element, unescape_xml_attr};
use super::parse_xmp_content;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LrPreset {
    pub name: String,
    pub group: Option<String>,
    pub adjustments: DevelopSettings,
    pub skipped: Vec<String>,
    /// The `crs:` settings the preset carries: applying it changes these and
    /// leaves every other setting of the photo alone.
    #[serde(default)]
    pub fields: Vec<String>,
    /// The carried fields left at their neutral value (0, false): applying
    /// them resets a control, but where RedLnx has no counterpart nothing is
    /// lost.
    #[serde(default)]
    pub neutral: Vec<String>,
}

/// Local adjustments travel as one block each; their inner fields describe
/// the masks, not settings of their own.
const LOCAL_BLOCKS: [&str; 4] = [
    "MaskGroupBasedCorrections",
    "PaintBasedCorrections",
    "GradientBasedCorrections",
    "CircularGradientBasedCorrections",
];

pub fn parse_lr_preset(content: &str) -> Result<LrPreset> {
    parse_lr_preset_with_name(content, None)
}

pub fn parse_lr_preset_file(path: &Path) -> Result<LrPreset> {
    let content = std::fs::read_to_string(path).map_err(PhotoStyleError::Io)?;
    let fallback = path
        .file_stem()
        .and_then(|name| name.to_str())
        .map(str::to_string);
    parse_lr_preset_with_name(&content, fallback)
}

fn parse_lr_preset_with_name(content: &str, fallback_name: Option<String>) -> Result<LrPreset> {
    // A creative profile travels as a nested `crs:Look` with its own name and
    // group; read the preset's own fields without it.
    let (content, look) = without_look(content);
    let mut normalized = normalize_preset_elements(&content);
    let mut fields = preset_fields(&content);
    if let Some(look) = look.filter(|_| !fields.iter().any(|field| field == "CameraProfile")) {
        normalized.push_str(&format!(
            "\n<rdf:Description crs:CameraProfile=\"{}\"/>",
            escape_attr(&look)
        ));
        fields.push("CameraProfile".to_string());
    }
    let adjustments = parse_xmp_content(&normalized)?;
    let name = preset_name(&content)
        .or(fallback_name)
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "Imported Lightroom Preset".to_string());
    let group = preset_group(&content);
    let neutral = fields
        .iter()
        .filter(|field| {
            extract_string_value(&normalized, &format!("crs:{field}")).is_some_and(|value| {
                let value = value.trim();
                value.eq_ignore_ascii_case("false")
                    || value.parse::<f64>().is_ok_and(|number| number == 0.0)
            })
        })
        .cloned()
        .collect();
    Ok(LrPreset {
        name,
        group,
        skipped: skipped_crs_fields(&normalized, &adjustments),
        adjustments,
        fields,
        neutral,
    })
}

fn preset_name(content: &str) -> Option<String> {
    alt_text(content, "crs:Name")
        .or_else(|| extract_string_value(content, "crs:Name"))
        .or_else(|| extract_xml_element(content, "lr:name"))
        .map(|value| unescape_xml_attr(value.trim()))
        .filter(|value| !value.is_empty())
}

fn preset_group(content: &str) -> Option<String> {
    alt_text(content, "crs:Group")
        .or_else(|| extract_string_value(content, "lr:category"))
        .or_else(|| extract_xml_element(content, "lr:category"))
        .map(|value| unescape_xml_attr(value.trim()))
        .filter(|value| !value.is_empty())
}

/// The text of `<tag>`: its `rdf:Alt` default entry, or its plain content.
fn alt_text(content: &str, tag: &str) -> Option<String> {
    let start = content.find(&format!("<{tag}>"))? + tag.len() + 2;
    let body = &content[start..start + content[start..].find(&format!("</{tag}>"))?];
    let text = match body.find("<rdf:li") {
        Some(li) => {
            let open = li + body[li..].find('>')? + 1;
            &body[open..open + body[open..].find("</rdf:li>")?]
        }
        None => body,
    };
    Some(text.trim().to_string()).filter(|text| !text.is_empty() && !text.contains('<'))
}

/// The preset without its `<crs:Look>` block, and the look's name.
fn without_look(content: &str) -> (String, Option<String>) {
    let Some(start) = content.find("<crs:Look>") else {
        return (content.to_string(), None);
    };
    let Some(end) = content[start..]
        .find("</crs:Look>")
        .map(|end| start + end + 11)
    else {
        return (content.to_string(), None);
    };
    let block = &content[start..end];
    let name = extract_string_value(block, "crs:Name")
        .or_else(|| alt_text(block, "crs:Name"))
        .map(|name| unescape_xml_attr(name.trim()))
        .filter(|name| !name.is_empty());
    (format!("{}{}", &content[..start], &content[end..]), name)
}

/// Every `crs:` setting the preset carries, without its own metadata; a block
/// of local adjustments counts as the one field that names it.
fn preset_fields(content: &str) -> Vec<String> {
    let mut rest = content.to_string();
    let mut blocks = Vec::new();
    for tag in LOCAL_BLOCKS {
        let (open, close) = (format!("<crs:{tag}>"), format!("</crs:{tag}>"));
        while let Some(start) = rest.find(&open) {
            let Some(end) = rest[start..]
                .find(&close)
                .map(|end| start + end + close.len())
            else {
                break;
            };
            rest.replace_range(start..end, "");
            blocks.push(tag.to_string());
        }
    }
    let mut fields: Vec<String> = crs_fields(&rest)
        .into_iter()
        .filter(|field| !is_preset_metadata(field))
        .collect();
    blocks.dedup();
    fields.extend(blocks);
    fields
}

fn is_preset_metadata(field: &str) -> bool {
    field.starts_with("Supports")
        || matches!(
            field,
            "Name"
                | "ShortName"
                | "SortName"
                | "Group"
                | "Description"
                | "UUID"
                | "Version"
                | "ProcessVersion"
                | "PresetType"
                | "Cluster"
                | "CameraModelRestriction"
                | "Copyright"
                | "ContactInfo"
                | "HasSettings"
                | "RawFileName"
                | "CameraProfileDigest"
                | "CompatibleVersion"
                | "RequiresRGBTables"
                | "OverrideLookVignette"
        )
}

fn normalize_preset_elements(content: &str) -> String {
    let mut attrs = Vec::new();
    for prefix in ["crs", "lr"] {
        collect_simple_elements_as_attrs(content, prefix, &mut attrs);
    }
    if attrs.is_empty() {
        return content.to_string();
    }
    format!("{content}\n<rdf:Description {}/>", attrs.join(" "))
}

fn collect_simple_elements_as_attrs(content: &str, prefix: &str, out: &mut Vec<String>) {
    let needle = format!("<{prefix}:");
    let mut cursor = 0usize;
    while let Some(start_rel) = content[cursor..].find(&needle) {
        let tag_start = cursor + start_rel + 1;
        let Some(open_end_rel) = content[tag_start..].find('>') else {
            break;
        };
        let open_end = tag_start + open_end_rel;
        let tag = &content[tag_start..open_end];
        if tag.contains(' ') || tag.ends_with('/') {
            cursor = open_end + 1;
            continue;
        }
        let close = format!("</{tag}>");
        let value_start = open_end + 1;
        let Some(close_rel) = content[value_start..].find(&close) else {
            cursor = value_start;
            continue;
        };
        let raw_value = content[value_start..value_start + close_rel].trim();
        if !raw_value.contains('<') {
            out.push(format!(r#"{tag}="{}""#, escape_attr(raw_value)));
        }
        cursor = value_start + close_rel + close.len();
    }
}

fn escape_attr(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn skipped_crs_fields(content: &str, adjustments: &DevelopSettings) -> Vec<String> {
    let mut skipped = BTreeSet::new();
    for field in crs_fields(content) {
        if is_local_or_mask_field(&field) {
            // Masks the parser understood travel with the preset.
            if adjustments.masks.is_empty() {
                skipped.insert(format!("adaptive_masks/local_corrections:crs:{field}"));
            }
        } else if field == "CameraProfile" {
            if let CameraProfile::Custom(name) = &adjustments.camera_profile {
                skipped.insert(format!("camera_profile:{name}"));
            }
        } else if !is_known_crs_field(&field) && !is_preset_metadata(&field) {
            skipped.insert(format!("unknown:crs:{field}"));
        }
    }
    skipped.into_iter().collect()
}

fn crs_fields(content: &str) -> BTreeSet<String> {
    let mut fields = BTreeSet::new();
    let mut cursor = 0usize;
    while let Some(pos) = content[cursor..].find("crs:") {
        let start = cursor + pos + "crs:".len();
        let name: String = content[start..]
            .chars()
            .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
            .collect();
        if !name.is_empty() {
            fields.insert(name);
        }
        cursor = start.saturating_add(1);
    }
    fields
}

fn is_local_or_mask_field(field: &str) -> bool {
    field.starts_with("Local")
        || field.starts_with("Mask")
        || matches!(
            field,
            "CorrectionMasks"
                | "FilterList"
                | "PaintBasedCorrections"
                | "RetouchAreas"
                | "What"
                | "Masks"
        )
}

fn is_known_crs_field(field: &str) -> bool {
    matches!(
        field,
        "Name"
            | "PresetType"
            | "UUID"
            | "Version"
            | "ProcessVersion"
            | "HasSettings"
            | "SupportsAmount"
            | "SupportsColor"
            | "SupportsMonochrome"
            | "SupportsHighDynamicRange"
            | "SupportsNormalDynamicRange"
            | "SupportsSceneReferred"
            | "Exposure"
            | "Exposure2012"
            | "Contrast"
            | "Contrast2012"
            | "Highlights2012"
            | "Shadows2012"
            | "Whites2012"
            | "Blacks2012"
            | "Clarity"
            | "Clarity2012"
            | "Texture"
            | "Dehaze"
            | "Vibrance"
            | "Saturation"
            | "Temperature"
            | "Tint"
            | "IncrementalTemperature"
            | "IncrementalTint"
            | "WhiteBalance"
            | "ToneCurveName2012"
            | "ToneCurvePV2012"
            | "ToneCurvePV2012Red"
            | "ToneCurvePV2012Green"
            | "ToneCurvePV2012Blue"
            | "ParametricShadows"
            | "ParametricDarks"
            | "ParametricLights"
            | "ParametricHighlights"
            | "ParametricShadowSplit"
            | "ParametricMidtoneSplit"
            | "ParametricHighlightSplit"
            | "HueAdjustmentRed"
            | "HueAdjustmentOrange"
            | "HueAdjustmentYellow"
            | "HueAdjustmentGreen"
            | "HueAdjustmentAqua"
            | "HueAdjustmentBlue"
            | "HueAdjustmentPurple"
            | "HueAdjustmentMagenta"
            | "SaturationAdjustmentRed"
            | "SaturationAdjustmentOrange"
            | "SaturationAdjustmentYellow"
            | "SaturationAdjustmentGreen"
            | "SaturationAdjustmentAqua"
            | "SaturationAdjustmentBlue"
            | "SaturationAdjustmentPurple"
            | "SaturationAdjustmentMagenta"
            | "LuminanceAdjustmentRed"
            | "LuminanceAdjustmentOrange"
            | "LuminanceAdjustmentYellow"
            | "LuminanceAdjustmentGreen"
            | "LuminanceAdjustmentAqua"
            | "LuminanceAdjustmentBlue"
            | "LuminanceAdjustmentPurple"
            | "LuminanceAdjustmentMagenta"
            | "SplitToningShadowHue"
            | "SplitToningShadowSaturation"
            | "SplitToningHighlightHue"
            | "SplitToningHighlightSaturation"
            | "SplitToningBalance"
            | "ColorGradeShadowHue"
            | "ColorGradeShadowSat"
            | "ColorGradeMidtoneHue"
            | "ColorGradeMidtoneSat"
            | "ColorGradeHighlightHue"
            | "ColorGradeHighlightSat"
            | "ColorGradeBlending"
            | "ColorGradeGlobalHue"
            | "ColorGradeGlobalSat"
            | "ShadowTint"
            | "RedHue"
            | "RedSaturation"
            | "GreenHue"
            | "GreenSaturation"
            | "BlueHue"
            | "BlueSaturation"
            | "Sharpness"
            | "SharpenRadius"
            | "SharpenDetail"
            | "SharpenEdgeMasking"
            | "LuminanceSmoothing"
            | "LuminanceNoiseReductionDetail"
            | "LuminanceNoiseReductionContrast"
            | "ColorNoiseReduction"
            | "ColorNoiseReductionDetail"
            | "ColorNoiseReductionSmoothness"
            | "LensProfileEnable"
            | "LensProfileSetup"
            | "LensProfileDistortionScale"
            | "LensProfileChromaticAberrationScale"
            | "RemoveChromaticAberration"
            | "DefringePurpleAmount"
            | "DefringePurpleHueLo"
            | "DefringePurpleHueHi"
            | "DefringeGreenAmount"
            | "DefringeGreenHueLo"
            | "DefringeGreenHueHi"
            | "LensManualDistortionAmount"
            | "VignetteAmount"
            | "VignetteMidpoint"
            | "PerspectiveVertical"
            | "PerspectiveHorizontal"
            | "PerspectiveRotate"
            | "PerspectiveScale"
            | "PerspectiveAspect"
            | "UprightMode"
            | "CropLeft"
            | "CropTop"
            | "CropRight"
            | "CropBottom"
            | "CropAngle"
            | "GrainAmount"
            | "GrainSize"
            | "GrainFrequency"
            | "PostCropVignetteAmount"
            | "PostCropVignetteMidpoint"
            | "PostCropVignetteRoundness"
            | "PostCropVignetteFeather"
            | "PostCropVignetteHighlightContrast"
            | "PostCropVignetteStyle"
            | "ConvertToGrayscale"
            | "DynamicRange"
            | "CameraProfileDigest"
            | "RawFileName"
            | "Look"
            | "LookName"
            | "LookAmount"
            | "PointColors"
            | "ColorVariance"
            | "LensBlur"
            | "BlurAmount"
            | "DepthMapInfo"
            | "FilmSimulation"
            | "FilmSimulationStrength"
            | "HighlightTone"
            | "ShadowTone"
            | "FilmColor"
            | "FilmSharpness"
            | "FilmNoiseReduction"
            | "Active"
            | "AutoLateralCA"
            | "BokehAspect"
            | "BokehRotation"
            | "BokehShape"
            | "BokehShapeDetail"
            | "CatEyeAmount"
            | "CatEyeScale"
            | "ColorGradeGlobalLum"
            | "ColorGradeHighlightLum"
            | "ColorGradeMidtoneLum"
            | "ColorGradeShadowLum"
            | "DefringeRadius"
            | "DefringeThreshold"
            | "DepthSource"
            | "FilmMode"
            | "FlipHorizontal"
            | "FlipVertical"
            | "FocalRange"
            | "FocalRangeSource"
            | "HDREditMode"
            | "HasCrop"
            | "HighlightsBoost"
            | "HighlightsThreshold"
            | "LensManualDistortionMidpoint"
            | "LensManualVignettingAmount"
            | "LensProfileDistortionAmount"
            | "LensProfileVignettingAmount"
            | "LensProfileVignettingScale"
            | "LuminanceNoiseReductionSmoothness"
            | "PerspectiveUpright"
            | "PerspectiveX"
            | "PerspectiveY"
            | "Rotate"
            | "SampledArea"
            | "SampledRange"
            | "SphericalAberration"
            | "StraightenAngle"
            | "SubjectRange"
    )
}
