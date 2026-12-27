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

//! RedLnx-native (`redlnx:*`) field parsing — attribute form (ours) plus the
//! element form a third-party XMP processor may re-serialize to.
//!
//! Runs last in `parse_xmp_content` so the native values win over the `crs:`
//! import fallbacks (e.g. negative-clarity → soften/bloom translation).
//! Absent attributes leave the struct defaults untouched; unknown enum
//! strings fall back to the default variant instead of failing the parse.

use super::doc::*;
use redlnx_common::{
    ClarityMode, DevelopSettings, FilmGrainType, HlReconMode, SharpeningAmount, SharpeningTarget,
};

fn parse_retouch_spots(raw: &str) -> Vec<redlnx_common::RetouchSpot> {
    raw.split(';')
        .filter_map(|record| {
            let fields: Vec<&str> = record.split(',').collect();
            let number = |index: usize| fields[index].parse::<f32>().ok();
            let point = |x: usize| {
                Some(redlnx_common::RetouchPoint {
                    x: number(x)?,
                    y: number(x + 1)?,
                })
            };
            let spot = match fields.as_slice() {
                // Red eye has no source: `id,enabled,cx,cy,radius,feather,opacity,red_eye`.
                [.., "red_eye"] if fields.len() == 8 => redlnx_common::RetouchSpot {
                    center: point(2)?,
                    radius: number(4)?,
                    feather: number(5)?,
                    opacity: number(6)?,
                    mode: redlnx_common::RetouchMode::RedEye,
                    ..Default::default()
                },
                _ if fields.len() == 10 => redlnx_common::RetouchSpot {
                    center: point(2)?,
                    source_point: point(4)?,
                    radius: number(6)?,
                    feather: number(7)?,
                    opacity: number(8)?,
                    mode: match fields[9] {
                        "clone" => redlnx_common::RetouchMode::Clone,
                        "remove" => redlnx_common::RetouchMode::Remove,
                        _ => redlnx_common::RetouchMode::Heal,
                    },
                    ..Default::default()
                },
                _ => return None,
            };
            Some(
                redlnx_common::RetouchSpot {
                    id: unescape_retouch_id(fields[0]),
                    enabled: fields[1].parse().ok()?,
                    ..spot
                }
                .sanitized(),
            )
        })
        .collect()
}

fn unescape_retouch_id(id: &str) -> String {
    id.replace("%3B", ";")
        .replace("%2C", ",")
        .replace("%25", "%")
}

fn apply_retouch_sources(raw: &str, spots: &mut [redlnx_common::RetouchSpot]) {
    for record in raw.split(';') {
        let fields: Vec<&str> = record.split(',').collect();
        let Some(id) = fields.first().map(|id| unescape_retouch_id(id)) else {
            continue;
        };
        let Some(spot) = spots
            .iter_mut()
            .find(|spot| spot.id == id && !spot.mode.in_place())
        else {
            continue;
        };
        let invalid = || {
            (
                redlnx_common::RetouchSourceMode::Independent,
                None::<[redlnx_common::RetouchPoint; 4]>,
            )
        };
        let (mode, quad) = match fields.as_slice() {
            [_, "aligned"] => (redlnx_common::RetouchSourceMode::Aligned, None),
            [_, "perspective", coords @ ..] if coords.len() == 8 => {
                let parsed = coords
                    .iter()
                    .map(|value| value.parse::<f32>().ok().filter(|value| value.is_finite()))
                    .collect::<Option<Vec<_>>>();
                match parsed {
                    Some(values) => (
                        redlnx_common::RetouchSourceMode::Perspective,
                        Some([
                            redlnx_common::RetouchPoint {
                                x: values[0],
                                y: values[1],
                            },
                            redlnx_common::RetouchPoint {
                                x: values[2],
                                y: values[3],
                            },
                            redlnx_common::RetouchPoint {
                                x: values[4],
                                y: values[5],
                            },
                            redlnx_common::RetouchPoint {
                                x: values[6],
                                y: values[7],
                            },
                        ]),
                    ),
                    None => invalid(),
                }
            }
            _ => invalid(),
        };
        spot.source_mode = mode;
        spot.source_quad = quad;
    }
}

fn apply_retouch_strokes(raw: &str, spots: &mut [redlnx_common::RetouchSpot]) {
    for record in raw.split(';') {
        let fields = record.split(',').collect::<Vec<_>>();
        if fields.len() < 6 || (fields.len() - 2) % 4 != 0 {
            continue;
        }
        let id = unescape_retouch_id(fields[0]);
        let Some(spot) = spots.iter_mut().find(|spot| spot.id == id) else {
            continue;
        };
        let Some(flow) = fields[1]
            .parse::<f32>()
            .ok()
            .filter(|value| value.is_finite())
        else {
            continue;
        };
        let mut points = Vec::with_capacity((fields.len() - 2) / 4);
        let mut valid = true;
        for values in fields[2..].as_chunks::<4>().0 {
            let parsed = (
                values[0].parse::<f32>().ok(),
                values[1].parse::<f32>().ok(),
                values[2].parse::<f32>().ok(),
                values[3].parse::<u64>().ok(),
            );
            match parsed {
                (Some(x), Some(y), Some(pressure), Some(timestamp))
                    if x.is_finite() && y.is_finite() && pressure.is_finite() =>
                {
                    points.push(redlnx_common::BrushPoint {
                        x,
                        y,
                        pressure,
                        timestamp,
                    });
                }
                _ => {
                    valid = false;
                    break;
                }
            }
        }
        if valid {
            spot.stroke = Some(redlnx_common::RetouchStroke { points, flow });
            *spot = spot.sanitized();
        }
    }
}

fn parse_clarity_mode(raw: &str) -> ClarityMode {
    match raw.trim() {
        "LocalLaplacian" => ClarityMode::LocalLaplacian,
        "ContrastTexture" => ClarityMode::ContrastTexture,
        "HybridGate" => ClarityMode::HybridGate,
        _ => ClarityMode::UnsharpBands,
    }
}

fn parse_film_grain_type(raw: &str) -> FilmGrainType {
    match raw.trim() {
        "KodakTriX" => FilmGrainType::KodakTriX,
        "KodakPortra" => FilmGrainType::KodakPortra,
        "IlfordDelta" => FilmGrainType::IlfordDelta,
        "FujifilmNeopan" => FilmGrainType::FujifilmNeopan,
        "Custom" => FilmGrainType::Custom,
        _ => FilmGrainType::Generic,
    }
}

fn parse_hl_recon_mode(raw: &str) -> HlReconMode {
    match raw.trim() {
        // Opposed is the only highlight rebuild: Clip/Luminance/ColorPropagation
        // in an older sidecar normalise to it, so no retired token is re-emitted.
        "Clip" | "Luminance" | "ColorPropagation" => {
            tracing::debug!(mode = raw.trim(), "HLReconMode normalised to Opposed");
            HlReconMode::Opposed
        }
        _ => HlReconMode::Opposed,
    }
}

fn parse_sharpening_target(raw: &str) -> SharpeningTarget {
    match raw.trim() {
        "Matte" => SharpeningTarget::Matte,
        "Glossy" => SharpeningTarget::Glossy,
        "HighGloss" => SharpeningTarget::HighGloss,
        "Canvas" => SharpeningTarget::Canvas,
        "Newsprint" => SharpeningTarget::Newsprint,
        _ => SharpeningTarget::Screen,
    }
}

/// Preset names first, then a bare number back into `Custom` (the writer's
/// `sharpening_amount_to_string` inverse). Unknown strings fall back to `Off`
/// (the struct default = no-op).
fn parse_sharpening_amount(raw: &str) -> SharpeningAmount {
    match raw.trim() {
        "Off" => SharpeningAmount::Off,
        "Low" => SharpeningAmount::Low,
        "Standard" => SharpeningAmount::Standard,
        "Medium" => SharpeningAmount::Medium,
        "High" => SharpeningAmount::High,
        "Maximum" => SharpeningAmount::Maximum,
        other => other
            .parse::<u8>()
            .map(SharpeningAmount::Custom)
            .unwrap_or(SharpeningAmount::Off),
    }
}

pub(crate) fn apply_redlnx_native(content: &XmpDoc<'_>, adj: &mut DevelopSettings) {
    if let Some(value) = extract_bool_value(content, "redlnx:ColorizeGrayscale") {
        adj.colorize_grayscale = value;
    }
    if let Some(value) = extract_bool_value(content, "redlnx:CropConstrainToImage") {
        adj.transform.crop.constrain_to_image = value;
        adj.transform.constrain_crop = value;
    }
    if let Some(v) = extract_string_value(content, "redlnx:RetouchSpots") {
        adj.spots = parse_retouch_spots(&v);
    }
    if let Some(v) = extract_string_value(content, "redlnx:RetouchSources") {
        apply_retouch_sources(&v, &mut adj.spots);
    }
    if let Some(v) = extract_string_value(content, "redlnx:RetouchStrokes") {
        apply_retouch_strokes(&v, &mut adj.spots);
    }
    if let Some(v) = extract_bool_value(content, "redlnx:SoftenEnabled") {
        adj.soften.enabled = v;
    }
    if let Some(v) = extract_float_value(content, "redlnx:SoftenSize") {
        adj.soften.size = v;
    }
    if let Some(v) = extract_float_value(content, "redlnx:SoftenSaturation") {
        adj.soften.saturation = v;
    }
    if let Some(v) = extract_float_value(content, "redlnx:SoftenBrightness") {
        adj.soften.brightness = v;
    }
    if let Some(v) = extract_float_value(content, "redlnx:SoftenMix") {
        adj.soften.mix = v;
    }

    if let Some(v) = extract_bool_value(content, "redlnx:BloomEnabled") {
        adj.bloom.enabled = v;
    }
    if let Some(v) = extract_float_value(content, "redlnx:BloomSize") {
        adj.bloom.size = v;
    }
    if let Some(v) = extract_float_value(content, "redlnx:BloomThreshold") {
        adj.bloom.threshold = v;
    }
    if let Some(v) = extract_float_value(content, "redlnx:BloomStrength") {
        adj.bloom.strength = v;
    }

    if let Some(v) = extract_string_value(content, "redlnx:Anamorphic")
        && let Ok(settings) = serde_json::from_str(&unescape_xml_attr(&v))
    {
        adj.anamorphic = settings;
    }
    if let Some(v) = extract_string_value(content, "redlnx:ProMist")
        && let Ok(settings) = serde_json::from_str(&unescape_xml_attr(&v))
    {
        adj.pro_mist = settings;
    }
    if let Some(v) = extract_string_value(content, "redlnx:DarkOrton")
        && let Ok(settings) = serde_json::from_str(&unescape_xml_attr(&v))
    {
        adj.dark_orton = settings;
    }
    if let Some(v) = extract_string_value(content, "redlnx:Crisp")
        && let Ok(settings) = serde_json::from_str(&unescape_xml_attr(&v))
    {
        adj.crisp = settings;
    }
    // The levers above already carry the Mood: reading it back restores the
    // positions and contributions, it never applies them again.
    if let Some(v) = extract_string_value(content, "redlnx:Mood")
        && let Ok(mood) = serde_json::from_str(&unescape_xml_attr(&v))
    {
        adj.mood = Some(mood);
    }
    if let Some(v) = extract_string_value(content, "redlnx:Record")
        && let Ok(record) = serde_json::from_str(&unescape_xml_attr(&v))
    {
        adj.record = Some(record);
    }
    if let Some(v) = extract_string_value(content, "redlnx:FilmNegative")
        && let Ok(settings) = serde_json::from_str(&unescape_xml_attr(&v))
    {
        adj.film_negative = settings;
    }
    if let Some(v) = extract_string_value(content, "redlnx:LightWrap")
        && let Ok(settings) = serde_json::from_str(&unescape_xml_attr(&v))
    {
        adj.light_wrap = settings;
    }
    if let Some(v) = extract_string_value(content, "redlnx:BleachBypass")
        && let Ok(settings) = serde_json::from_str(&unescape_xml_attr(&v))
    {
        adj.bleach_bypass = settings;
    }
    if let Some(v) = extract_string_value(content, "redlnx:SplitToning")
        && let Ok(settings) = serde_json::from_str(&unescape_xml_attr(&v))
    {
        adj.split_toning = settings;
    }
    if let Some(v) = extract_string_value(content, "redlnx:Colorize")
        && let Ok(settings) = serde_json::from_str(&unescape_xml_attr(&v))
    {
        adj.colorize = settings;
    }

    if let Some(v) = extract_bool_value(content, "redlnx:HalationEnabled") {
        adj.halation.enabled = v;
    }
    if let Some(v) = extract_float_value(content, "redlnx:HalationSize") {
        adj.halation.size = v;
    }
    if let Some(v) = extract_float_value(content, "redlnx:HalationThreshold") {
        adj.halation.threshold = v;
    }
    if let Some(v) = extract_float_value(content, "redlnx:HalationStrength") {
        adj.halation.strength = v;
    }
    if let Some(v) = extract_float_value(content, "redlnx:HalationWarmth") {
        adj.halation.warmth = v;
    }

    if let Some(v) = extract_string_value(content, "redlnx:ClarityMode") {
        adj.clarity_mode = parse_clarity_mode(&v);
    }
    // Absent, each colour mode set and the mode itself stay at their default:
    // the writer leaves out a default, and a `crs:` reader never writes them.
    if let Some(mode) = extract_string_value(content, "redlnx:ColourMode")
        .and_then(|v| redlnx_common::ColourMode::from_token(&v))
    {
        adj.colour_mode = mode;
    }
    if let Some(v) = extract_string_value(content, "redlnx:HslPerceptual")
        && let Ok(settings) = serde_json::from_str(&unescape_xml_attr(&v))
    {
        adj.hsl_perceptual = settings;
    }
    if let Some(v) = extract_string_value(content, "redlnx:Colorist")
        && let Ok(settings) = serde_json::from_str(&unescape_xml_attr(&v))
    {
        adj.colorist = settings;
    }
    if let Some(v) = extract_int_value(content, "redlnx:ContrastEqFine") {
        adj.contrast_equalizer.fine = v;
    }
    if let Some(v) = extract_int_value(content, "redlnx:ContrastEqCoarse") {
        adj.contrast_equalizer.coarse = v;
    }
    if let Some(v) = extract_int_value(content, "redlnx:ContrastEqEdge") {
        adj.contrast_equalizer.edge = v;
    }
    if let Some(v) = extract_int_value(content, "redlnx:ChromaContrast") {
        adj.chroma_contrast = v;
    }
    adj.look_pack = extract_string_value(content, "redlnx:LookPack")
        .map(|value| unescape_xml_attr(&value))
        .filter(|key| !key.trim().is_empty());
    adj.look_pack_amount = extract_float_value(content, "redlnx:LookPackAmount")
        .filter(|amount| amount.is_finite() && adj.look_pack.is_some())
        .map(|amount| amount.clamp(0.0, 1.0));
    // Attribute values arrive XML-escaped; the JSON payload is decoded first.
    if let Some(v) = extract_string_value(content, "redlnx:TonalZones")
        && let Ok(set) = serde_json::from_str::<redlnx_common::TonalZoneSet>(&unescape_xml_attr(&v))
    {
        adj.tonal_zones = set.sanitized();
    }

    if let Some(v) = extract_int_value(content, "redlnx:CaptureSharpenAmount") {
        adj.capture_sharpen.amount = v;
    }
    if let Some(v) = extract_float_value(content, "redlnx:CaptureSharpenSigma") {
        adj.capture_sharpen.sigma = v;
    }
    if let Some(v) = extract_int_value(content, "redlnx:CaptureSharpenIterations") {
        adj.capture_sharpen.iterations = v;
    }
    if let Some(v) = extract_bool_value(content, "redlnx:CaptureSharpenEarly") {
        adj.capture_sharpen.early_pipeline = v;
    }
    // Keys are looked up one by one, so retired keys such as
    // `redlnx:DemosaicSharpenStrength` and `redlnx:NRAutoIso` are dropped,
    // never an error.

    if let Some(v) = extract_bool_value(content, "redlnx:AiDenoiseEnabled") {
        adj.ai_denoise.enabled = v;
    }
    if let Some(v) = extract_float_value(content, "redlnx:AiDenoiseStrength") {
        adj.ai_denoise.strength = v;
    }
    if let Some(v) = extract_string_value(content, "redlnx:AiDenoiseModel")
        && let Some(model) = redlnx_common::AiDenoiseModel::from_wire(&v)
    {
        adj.ai_denoise.model = model;
    }

    if let Some(v) = extract_string_value(content, "redlnx:GrainFilmType") {
        adj.grain.film_type = parse_film_grain_type(&v);
    }

    if let Some(v) = extract_string_value(content, "redlnx:HLReconMode") {
        adj.hl_recon_mode = parse_hl_recon_mode(&v);
    }

    if let Some(v) = extract_string_value(content, "redlnx:OutputSharpenAmount") {
        adj.output_sharpening.amount = parse_sharpening_amount(&v);
    }
    if let Some(v) = extract_string_value(content, "redlnx:OutputSharpenTarget") {
        adj.output_sharpening.target = parse_sharpening_target(&v);
    }
    if let Some(v) = extract_float_value(content, "redlnx:OutputSharpenDetailBoost") {
        adj.output_sharpening.detail_boost = v;
    }
    if let Some(v) = extract_float_value(content, "redlnx:OutputSharpenEdgeMasking") {
        adj.output_sharpening.edge_masking = v;
    }
}
