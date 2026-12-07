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

use serde::Serialize;

use super::PASTE_GROUPS;

#[derive(Clone, Debug, Serialize)]
pub struct PasteControl {
    pub key: String,
    pub group: &'static str,
    pub label: &'static str,
    #[serde(skip)]
    pub paths: Vec<&'static str>,
}

// Linked carriers form one user control so a partial paste cannot leave stale
// compatibility fields (WB offsets, legacy curves, clarity translation).
pub fn paste_controls() -> Vec<PasteControl> {
    let mut controls = Vec::new();
    for &(group, fields) in PASTE_GROUPS {
        for &field in fields {
            let splits: Vec<(&str, Vec<&str>)> = match field {
                "temperature" => vec![(
                    "whiteBalance",
                    vec![
                        "temperature",
                        "tint",
                        "incremental_temperature",
                        "incremental_tint",
                    ],
                )],
                "tint"
                | "incremental_temperature"
                | "incremental_tint"
                | "tone_curve_settings"
                | "clarity_mode"
                | "clarity_lr_translated"
                | "film_simulation_strength"
                | "camera_profile_source"
                | "colorize_grayscale" => continue,
                "camera_profile" => vec![(
                    "camera_profile",
                    vec!["camera_profile", "camera_profile_source"],
                )],
                "convert_to_grayscale" => vec![(
                    "convert_to_grayscale",
                    vec!["convert_to_grayscale", "colorize_grayscale"],
                )],
                "clarity" => vec![(
                    "clarity",
                    vec!["clarity", "clarity_mode", "clarity_lr_translated"],
                )],
                "film_simulation" => vec![(
                    "film_simulation",
                    vec!["film_simulation", "film_simulation_strength"],
                )],
                // The ISO-driven seed is its own switch in the develop panel.
                "noise_reduction" => vec![
                    (
                        "noise_reduction",
                        vec![
                            "noise_reduction.luminance",
                            "noise_reduction.luminance_detail",
                            "noise_reduction.luminance_contrast",
                            "noise_reduction.smoothness",
                        ],
                    ),
                    ("nr_auto_iso", vec!["noise_reduction.auto_iso"]),
                ],
                "tone_curve" => vec![
                    ("parametricCurve", vec!["tone_curve_settings.parametric"]),
                    (
                        "pointCurve",
                        vec![
                            "tone_curve",
                            "tone_curve_settings.point_curve",
                            "tone_curve_settings.use_point_curve",
                        ],
                    ),
                    ("rgbCurves", vec!["tone_curve_settings.rgb_curves"]),
                ],
                "transform" => vec![
                    ("crop", vec!["transform.crop"]),
                    ("rotation", vec!["transform.rotation"]),
                    ("perspective", vec!["transform.perspective"]),
                    ("upright", vec!["transform.upright_mode"]),
                    (
                        "flip",
                        vec!["transform.flip_horizontal", "transform.flip_vertical"],
                    ),
                    ("constrainCrop", vec!["transform.constrain_crop"]),
                ],
                "lens_corrections" => vec![
                    (
                        "lensProfile",
                        vec![
                            "lens_corrections.enable_profile_corrections",
                            "lens_corrections.profile_override",
                        ],
                    ),
                    (
                        "profileDistortion",
                        vec!["lens_corrections.distortion_amount"],
                    ),
                    (
                        "profileVignette",
                        vec!["lens_corrections.vignetting_amount"],
                    ),
                    ("profileCA", vec!["lens_corrections.profile_ca_scale"]),
                    (
                        "chromaticAberration",
                        vec!["lens_corrections.chromatic_aberration"],
                    ),
                    ("defringe", vec!["lens_corrections.defringe"]),
                    ("manualLens", vec!["lens_corrections.manual"]),
                ],
                _ => vec![(field, vec![field])],
            };
            for (label, paths) in splits {
                controls.push(PasteControl {
                    key: format!("{group}/{label}"),
                    group,
                    label,
                    paths,
                });
            }
        }
    }
    controls
}

/// Whether `key` names a paste group or control this build knows. A selection
/// saved before a control was retired still carries its key.
pub fn is_paste_key(key: &str) -> bool {
    PASTE_GROUPS.iter().any(|(group, _)| *group == key)
        || paste_controls().iter().any(|control| control.key == key)
}

/// Whether `keys` take `group` whole: its key, or every control of it, as the
/// paste dialog sends a group ticked whole.
pub(super) fn whole_group(keys: &[String], group: &str) -> bool {
    keys.iter().any(|key| key == group)
        || paste_controls()
            .iter()
            .filter(|control| control.group == group)
            .all(|control| keys.contains(&control.key))
}

pub fn selected_paths(keys: &[String]) -> Result<Vec<&'static str>, String> {
    let controls = paste_controls();
    let mut paths = Vec::new();
    for key in keys {
        if let Some((_, fields)) = PASTE_GROUPS.iter().find(|(group, _)| group == key) {
            paths.extend_from_slice(fields);
        } else if let Some(control) = controls.iter().find(|control| &control.key == key) {
            paths.extend_from_slice(&control.paths);
        } else {
            return Err(format!("unknown paste group or control: {key}"));
        }
    }
    paths.sort_unstable();
    paths.dedup();
    Ok(paths)
}

pub fn copy_path(
    dest: &mut serde_json::Value,
    src: &serde_json::Value,
    path: &str,
) -> Result<(), String> {
    let parts: Vec<_> = path.split('.').collect();
    let mut target = dest;
    let mut source = Some(src);
    for part in &parts[..parts.len() - 1] {
        target = target
            .get_mut(*part)
            .ok_or_else(|| format!("missing paste container: {path}"))?;
        source = source.and_then(|value| value.get(*part));
    }
    let key = parts[parts.len() - 1];
    let map = target
        .as_object_mut()
        .ok_or_else(|| format!("invalid paste container: {path}"))?;
    if let Some(value) = source.and_then(|value| value.get(key)) {
        map.insert(key.to_owned(), value.clone());
    } else {
        map.remove(key);
    }
    Ok(())
}

/// The paste controls a preset's `crs:` fields set, so applying the
/// preset changes those controls and nothing else of the photo. Fields with no
/// RedLnx control map to nothing; the preset reports them as approximations.
pub fn controls_for_crs_fields(fields: &[String]) -> Vec<String> {
    let mut keys: Vec<String> = fields
        .iter()
        .filter_map(|field| crs_field_control(field))
        .map(str::to_owned)
        .collect();
    keys.sort_unstable();
    keys.dedup();
    keys
}

/// The settings paths a preset writes, from the `crs:` fields it carries and the
/// controls it may set. A field that is one slider of a control grouping several
/// (`SaturationAdjustmentBlue`, `RedHue`) writes that slider alone; any other field
/// writes its whole control. A setting the preset does not carry is absent, not
/// zero: the photo keeps it.
pub fn preset_paths(fields: &[String], controls: &[String]) -> Result<Vec<String>, String> {
    let mut paths = Vec::new();
    for field in fields {
        let Some(control) = crs_field_control(field) else {
            continue;
        };
        if !controls.iter().any(|key| key == control) {
            continue;
        }
        match crs_field_slider(field) {
            Some(slider) => paths.extend(slider),
            None => paths.extend(
                selected_paths(&[control.to_owned()])?
                    .into_iter()
                    .map(str::to_owned),
            ),
        }
    }
    paths.sort_unstable();
    paths.dedup();
    Ok(paths)
}

const HSL_BANDS: [&str; 8] = [
    "red", "orange", "yellow", "green", "aqua", "blue", "purple", "magenta",
];

/// The settings a `crs:` field fills when it is one slider of a control that
/// groups several, as the XMP parser fills them; `None` for a field that owns
/// its whole control or whose parse couples it to its neighbours (white
/// balance, colour noise, lens, perspective, curves).
fn crs_field_slider(field: &str) -> Option<Vec<String>> {
    for (prefix, slider) in [
        ("HueAdjustment", "hue"),
        ("SaturationAdjustment", "saturation"),
        ("LuminanceAdjustment", "luminance"),
    ] {
        if let Some(band) = field.strip_prefix(prefix) {
            let band = band.to_ascii_lowercase();
            return HSL_BANDS
                .contains(&band.as_str())
                .then(|| vec![format!("hsl.{band}.{slider}")]);
        }
    }
    let paths: &[&str] = match field {
        "ShadowTint" => &["calibration.shadows.tint"],
        "RedHue" => &["calibration.red_hue", "calibration.primaries.red_hue"],
        "RedSaturation" => &[
            "calibration.red_saturation",
            "calibration.primaries.red_saturation",
        ],
        "GreenHue" => &["calibration.green_hue", "calibration.primaries.green_hue"],
        "GreenSaturation" => &[
            "calibration.green_saturation",
            "calibration.primaries.green_saturation",
        ],
        "BlueHue" => &["calibration.blue_hue", "calibration.primaries.blue_hue"],
        "BlueSaturation" => &[
            "calibration.blue_saturation",
            "calibration.primaries.blue_saturation",
        ],
        "SplitToningShadowHue" => &["shadows_tint.hue"],
        "SplitToningShadowSaturation" => &["shadows_tint.saturation"],
        "ColorGradeShadowLum" => &["shadows_tint.luminance"],
        "SplitToningHighlightHue" => &["highlights_tint.hue"],
        "SplitToningHighlightSaturation" => &["highlights_tint.saturation"],
        "ColorGradeHighlightLum" => &["highlights_tint.luminance"],
        "ColorGradeMidtoneHue" => &["midtones_tint.hue"],
        "ColorGradeMidtoneSat" => &["midtones_tint.saturation"],
        "ColorGradeMidtoneLum" => &["midtones_tint.luminance"],
        "ColorGradeGlobalHue" => &["global_tint.hue"],
        "ColorGradeGlobalSat" => &["global_tint.saturation"],
        "ColorGradeGlobalLum" => &["global_tint.luminance"],
        "ParametricShadows" => &["tone_curve_settings.parametric.shadows"],
        "ParametricDarks" => &["tone_curve_settings.parametric.darks"],
        "ParametricLights" => &["tone_curve_settings.parametric.lights"],
        "ParametricHighlights" => &["tone_curve_settings.parametric.highlights"],
        "ParametricShadowSplit" => &["tone_curve_settings.parametric.shadow_split"],
        "ParametricMidtoneSplit" => &["tone_curve_settings.parametric.midtone_split"],
        "ParametricHighlightSplit" => &["tone_curve_settings.parametric.highlight_split"],
        "Sharpness" => &["sharpening.amount"],
        "SharpenRadius" => &["sharpening.radius"],
        "SharpenDetail" => &["sharpening.detail"],
        "SharpenEdgeMasking" => &["sharpening.masking"],
        "LuminanceSmoothing" => &["noise_reduction.luminance"],
        "LuminanceNoiseReductionDetail" => &["noise_reduction.luminance_detail"],
        "LuminanceNoiseReductionContrast" => &["noise_reduction.luminance_contrast"],
        "LuminanceNoiseReductionSmoothness" => &["noise_reduction.smoothness"],
        "GrainAmount" => &["grain.amount", "grain.enabled"],
        "GrainSize" => &["grain.size"],
        "GrainFrequency" => &["grain.roughness"],
        "PostCropVignetteAmount" => &["post_crop_vignette.amount", "post_crop_vignette.enabled"],
        "PostCropVignetteMidpoint" => &["post_crop_vignette.midpoint"],
        "PostCropVignetteRoundness" => &["post_crop_vignette.roundness"],
        "PostCropVignetteFeather" => &["post_crop_vignette.feather"],
        "PostCropVignetteStyle" => &["post_crop_vignette.style"],
        "PostCropVignetteHighlightContrast" => &["post_crop_vignette.highlight_contrast"],
        _ => return None,
    };
    Some(paths.iter().map(|path| (*path).to_owned()).collect())
}

fn crs_field_control(field: &str) -> Option<&'static str> {
    let prefixed = |prefixes: &[&str]| prefixes.iter().any(|prefix| field.starts_with(prefix));
    Some(match field {
        "Exposure" | "Exposure2012" => "basic/exposure",
        "Contrast" | "Contrast2012" => "basic/contrast",
        "Highlights2012" => "basic/highlights",
        "Shadows2012" => "basic/shadows",
        "Whites2012" => "basic/whites",
        "Blacks2012" => "basic/blacks",
        "WhiteBalance" | "Temperature" | "Tint" | "IncrementalTemperature" | "IncrementalTint" => {
            "basic/whiteBalance"
        }
        "Vibrance" => "basic/vibrance",
        "Saturation" => "basic/saturation",
        "Texture" => "effects/texture",
        "Clarity" | "Clarity2012" => "effects/clarity",
        "Dehaze" => "effects/dehaze",
        "ToneCurveName2012" | "ToneCurvePV2012" => "toneCurve/pointCurve",
        "ToneCurvePV2012Red" | "ToneCurvePV2012Green" | "ToneCurvePV2012Blue" => {
            "toneCurve/rgbCurves"
        }
        "PointColors" | "ColorVariance" => "hsl/point_colors",
        "SplitToningBalance" => "colorGrading/split_toning_balance",
        "ColorGradeBlending" => "colorGrading/color_grading_blending",
        "Sharpness" | "SharpenRadius" | "SharpenDetail" | "SharpenEdgeMasking" => {
            "detail/sharpening"
        }
        "LensProfileEnable" | "LensProfileSetup" | "LensProfileName" => "lens/lensProfile",
        "LensProfileDistortionScale" => "lens/profileDistortion",
        "LensProfileVignettingScale" => "lens/profileVignette",
        "LensProfileChromaticAberrationScale" => "lens/profileCA",
        "AutoLateralCA" | "RemoveChromaticAberration" => "lens/chromaticAberration",
        "LensManualDistortionAmount" | "VignetteAmount" | "VignetteMidpoint" => "lens/manualLens",
        "UprightMode" => "geometry/upright",
        "CameraProfile" => "calibration/camera_profile",
        "ConvertToGrayscale" => "calibration/convert_to_grayscale",
        "ShadowTint" | "RedHue" | "RedSaturation" | "GreenHue" | "GreenSaturation" | "BlueHue"
        | "BlueSaturation" => "calibration/calibration",
        "LensBlur" => "effects/lens_blur",
        "MaskGroupBasedCorrections"
        | "GradientBasedCorrections"
        | "CircularGradientBasedCorrections"
        | "PaintBasedCorrections"
        | "CorrectionMasks" => "masks",
        _ if prefixed(&["Parametric"]) => "toneCurve/parametricCurve",
        _ if prefixed(&[
            "HueAdjustment",
            "SaturationAdjustment",
            "LuminanceAdjustment",
        ]) =>
        {
            "hsl/hsl"
        }
        _ if prefixed(&["SplitToningShadow", "ColorGradeShadow"]) => "colorGrading/shadows_tint",
        _ if prefixed(&["SplitToningHighlight", "ColorGradeHighlight"]) => {
            "colorGrading/highlights_tint"
        }
        _ if prefixed(&["ColorGradeMidtone"]) => "colorGrading/midtones_tint",
        _ if prefixed(&["ColorGradeGlobal"]) => "colorGrading/global_tint",
        _ if prefixed(&["LuminanceSmoothing", "LuminanceNoiseReduction"]) => {
            "detail/noise_reduction"
        }
        _ if prefixed(&["ColorNoiseReduction"]) => "detail/color_noise_reduction",
        _ if prefixed(&["Defringe"]) => "lens/defringe",
        _ if prefixed(&["Perspective"]) => "geometry/perspective",
        _ if prefixed(&["GrainAmount", "GrainSize", "GrainFrequency"]) => "effects/grain",
        _ if prefixed(&["PostCropVignette"]) => "effects/post_crop_vignette",
        _ => return None,
    })
}
