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

//! RedLnx-native control persistence: `redlnx:*` Description attributes.
//!
//! Controls with no `crs:` equivalent (soften/bloom/halation, clarity engine,
//! RL capture sharpen, NR auto-ISO, grain film type) persist in the redlnx
//! namespace. Each group is emitted only when it differs from the struct
//! default, so an untouched sidecar carries none. `None` in a pair means
//! "strip the attribute on merge" (control back to default).

use super::format::bool_to_xmp_word;
use redlnx_common::{
    ClarityMode, DevelopSettings, FilmGrainType, HlReconMode, SharpeningAmount, SharpeningTarget,
};

fn encode_retouch_spots(spots: &[redlnx_common::RetouchSpot]) -> String {
    spots
        .iter()
        .map(|spot| {
            let id = escape_retouch_id(&spot.id);
            let (enabled, center) = (spot.enabled, spot.center);
            let (radius, feather, opacity) = (spot.radius, spot.feather, spot.opacity);
            match spot.mode {
                // No source fields: readers that only know the 10-field record
                // skip it instead of applying a heal.
                redlnx_common::RetouchMode::RedEye => format!(
                    "{id},{enabled},{},{},{radius},{feather},{opacity},red_eye",
                    center.x, center.y
                ),
                mode => format!(
                    "{id},{enabled},{},{},{},{},{radius},{feather},{opacity},{}",
                    center.x,
                    center.y,
                    spot.source_point.x,
                    spot.source_point.y,
                    match mode {
                        redlnx_common::RetouchMode::Clone => "clone",
                        redlnx_common::RetouchMode::Remove => "remove",
                        _ => "heal",
                    }
                ),
            }
        })
        .collect::<Vec<_>>()
        .join(";")
}

fn escape_retouch_id(id: &str) -> String {
    id.replace('%', "%25")
        .replace(',', "%2C")
        .replace(';', "%3B")
}

fn encode_retouch_sources(spots: &[redlnx_common::RetouchSpot]) -> Option<String> {
    let records = spots
        .iter()
        .filter(|spot| !spot.mode.in_place())
        .filter_map(|spot| match spot.source_mode {
            redlnx_common::RetouchSourceMode::Independent => None,
            redlnx_common::RetouchSourceMode::Aligned => {
                Some(format!("{},aligned", escape_retouch_id(&spot.id)))
            }
            redlnx_common::RetouchSourceMode::Perspective => {
                let quad = spot.source_quad?;
                Some(format!(
                    "{},perspective,{},{},{},{},{},{},{},{}",
                    escape_retouch_id(&spot.id),
                    quad[0].x,
                    quad[0].y,
                    quad[1].x,
                    quad[1].y,
                    quad[2].x,
                    quad[2].y,
                    quad[3].x,
                    quad[3].y,
                ))
            }
        })
        .collect::<Vec<_>>();
    (!records.is_empty()).then(|| records.join(";"))
}

fn encode_retouch_strokes(spots: &[redlnx_common::RetouchSpot]) -> Option<String> {
    let records = spots
        .iter()
        .filter_map(|spot| {
            let stroke = spot.stroke.as_ref()?;
            if stroke.points.is_empty() {
                return None;
            }
            let mut fields = vec![escape_retouch_id(&spot.id), stroke.flow.to_string()];
            for point in &stroke.points {
                fields.extend([
                    point.x.to_string(),
                    point.y.to_string(),
                    point.pressure.to_string(),
                    point.timestamp.to_string(),
                ]);
            }
            Some(fields.join(","))
        })
        .collect::<Vec<_>>();
    (!records.is_empty()).then(|| records.join(";"))
}

pub(crate) fn clarity_mode_to_str(mode: ClarityMode) -> &'static str {
    match mode {
        ClarityMode::UnsharpBands => "UnsharpBands",
        ClarityMode::LocalLaplacian => "LocalLaplacian",
        ClarityMode::ContrastTexture => "ContrastTexture",
        ClarityMode::HybridGate => "HybridGate",
    }
}

pub(crate) fn film_grain_type_to_str(film_type: FilmGrainType) -> &'static str {
    match film_type {
        FilmGrainType::Generic => "Generic",
        FilmGrainType::KodakTriX => "KodakTriX",
        FilmGrainType::KodakPortra => "KodakPortra",
        FilmGrainType::IlfordDelta => "IlfordDelta",
        FilmGrainType::FujifilmNeopan => "FujifilmNeopan",
        FilmGrainType::Custom => "Custom",
    }
}

pub(crate) fn hl_recon_mode_to_str(mode: HlReconMode) -> &'static str {
    match mode {
        // Clip/Luminance/ColorPropagation are retired tokens: a stale
        // in-memory value serialises as Opposed.
        HlReconMode::Opposed
        | HlReconMode::Clip
        | HlReconMode::Luminance
        | HlReconMode::ColorPropagation => "Opposed",
    }
}

pub(crate) fn sharpening_target_to_str(target: SharpeningTarget) -> &'static str {
    match target {
        SharpeningTarget::Screen => "Screen",
        SharpeningTarget::Matte => "Matte",
        SharpeningTarget::Glossy => "Glossy",
        SharpeningTarget::HighGloss => "HighGloss",
        SharpeningTarget::Canvas => "Canvas",
        SharpeningTarget::Newsprint => "Newsprint",
    }
}

/// Preset name for the unit variants; `Custom(v)` serializes as the bare
/// number so it round-trips exactly (the parser tries the names first, then
/// parses a number back into `Custom`).
pub(crate) fn sharpening_amount_to_string(amount: SharpeningAmount) -> String {
    match amount {
        SharpeningAmount::Off => "Off".to_string(),
        SharpeningAmount::Low => "Low".to_string(),
        SharpeningAmount::Standard => "Standard".to_string(),
        SharpeningAmount::Medium => "Medium".to_string(),
        SharpeningAmount::High => "High".to_string(),
        SharpeningAmount::Maximum => "Maximum".to_string(),
        SharpeningAmount::Custom(v) => v.to_string(),
    }
}

/// `(attribute, Some(value) = write / None = strip)` for every RedLnx-native
/// control. Float values use `to_string` (shortest round-tripping repr), so
/// write→parse is exact.
pub(crate) fn native_attr_pairs(adj: &DevelopSettings) -> Vec<(&'static str, Option<String>)> {
    let d = DevelopSettings::default();
    let mut pairs: Vec<(&'static str, Option<String>)> = vec![
        ("redlnx:LookPack", adj.look_pack.clone()),
        (
            "redlnx:LookPackAmount",
            adj.look_pack
                .as_ref()
                .and(adj.look_pack_amount)
                .map(|amount| amount.to_string()),
        ),
        (
            "redlnx:ColorizeGrayscale",
            adj.colorize_grayscale.then(|| bool_to_xmp_word(true)),
        ),
        // Only the off: a reader ignores `crs:CropConstrainToWarp`.
        (
            "redlnx:CropConstrainToImage",
            (!adj.transform.crop.constrain_to_image).then(|| bool_to_xmp_word(false)),
        ),
        (
            "redlnx:RetouchSpots",
            (!adj.spots.is_empty()).then(|| encode_retouch_spots(&adj.spots)),
        ),
        ("redlnx:RetouchSources", encode_retouch_sources(&adj.spots)),
        ("redlnx:RetouchStrokes", encode_retouch_strokes(&adj.spots)),
        (
            "redlnx:PointColorsTranslated",
            adj.point_colors
                .as_ref()
                .is_some_and(|payload| payload.translated)
                .then(|| bool_to_xmp_word(true)),
        ),
    ];

    let soften = (adj.soften != d.soften).then_some(&adj.soften);
    pairs.push((
        "redlnx:SoftenEnabled",
        soften.map(|s| bool_to_xmp_word(s.enabled)),
    ));
    pairs.push(("redlnx:SoftenSize", soften.map(|s| s.size.to_string())));
    pairs.push((
        "redlnx:SoftenSaturation",
        soften.map(|s| s.saturation.to_string()),
    ));
    pairs.push((
        "redlnx:SoftenBrightness",
        soften.map(|s| s.brightness.to_string()),
    ));
    pairs.push(("redlnx:SoftenMix", soften.map(|s| s.mix.to_string())));

    let bloom = (adj.bloom != d.bloom).then_some(&adj.bloom);
    pairs.push((
        "redlnx:BloomEnabled",
        bloom.map(|b| bool_to_xmp_word(b.enabled)),
    ));
    pairs.push(("redlnx:BloomSize", bloom.map(|b| b.size.to_string())));
    pairs.push((
        "redlnx:BloomThreshold",
        bloom.map(|b| b.threshold.to_string()),
    ));
    pairs.push((
        "redlnx:BloomStrength",
        bloom.map(|b| b.strength.to_string()),
    ));

    pairs.push((
        "redlnx:Anamorphic",
        (adj.anamorphic != d.anamorphic)
            .then(|| serde_json::to_string(&adj.anamorphic).ok())
            .flatten(),
    ));
    pairs.push((
        "redlnx:ProMist",
        (adj.pro_mist != d.pro_mist)
            .then(|| serde_json::to_string(&adj.pro_mist).ok())
            .flatten(),
    ));
    pairs.push((
        "redlnx:DarkOrton",
        (adj.dark_orton != d.dark_orton)
            .then(|| serde_json::to_string(&adj.dark_orton).ok())
            .flatten(),
    ));
    pairs.push((
        "redlnx:Crisp",
        (adj.crisp != d.crisp)
            .then(|| serde_json::to_string(&adj.crisp).ok())
            .flatten(),
    ));
    pairs.push((
        "redlnx:Mood",
        adj.mood
            .as_ref()
            .and_then(|mood| serde_json::to_string(mood).ok()),
    ));
    pairs.push((
        "redlnx:Record",
        adj.record
            .as_ref()
            .and_then(|record| serde_json::to_string(record).ok()),
    ));
    pairs.push((
        "redlnx:FilmNegative",
        (adj.film_negative != d.film_negative)
            .then(|| serde_json::to_string(&adj.film_negative).ok())
            .flatten(),
    ));
    pairs.push((
        "redlnx:LightWrap",
        (adj.light_wrap != d.light_wrap)
            .then(|| serde_json::to_string(&adj.light_wrap).ok())
            .flatten(),
    ));
    pairs.push((
        "redlnx:BleachBypass",
        (adj.bleach_bypass != d.bleach_bypass)
            .then(|| serde_json::to_string(&adj.bleach_bypass).ok())
            .flatten(),
    ));
    pairs.push((
        "redlnx:SplitToning",
        (adj.split_toning != d.split_toning)
            .then(|| serde_json::to_string(&adj.split_toning).ok())
            .flatten(),
    ));
    pairs.push((
        "redlnx:Colorize",
        (adj.colorize != d.colorize)
            .then(|| serde_json::to_string(&adj.colorize).ok())
            .flatten(),
    ));

    let halation = (adj.halation != d.halation).then_some(&adj.halation);
    pairs.push((
        "redlnx:HalationEnabled",
        halation.map(|h| bool_to_xmp_word(h.enabled)),
    ));
    pairs.push(("redlnx:HalationSize", halation.map(|h| h.size.to_string())));
    pairs.push((
        "redlnx:HalationThreshold",
        halation.map(|h| h.threshold.to_string()),
    ));
    pairs.push((
        "redlnx:HalationStrength",
        halation.map(|h| h.strength.to_string()),
    ));
    pairs.push((
        "redlnx:HalationWarmth",
        halation.map(|h| h.warmth.to_string()),
    ));

    pairs.push((
        "redlnx:ClarityMode",
        (adj.clarity_mode != d.clarity_mode)
            .then(|| clarity_mode_to_str(adj.clarity_mode).to_string()),
    ));
    // The colour modes: no `crs:` field carries them, and none approximates
    // them, so a reader of `crs:` alone opens the Classic part.
    pairs.push((
        "redlnx:ColourMode",
        (adj.colour_mode != d.colour_mode).then(|| adj.colour_mode.token().to_string()),
    ));
    pairs.push((
        "redlnx:HslPerceptual",
        (adj.hsl_perceptual != d.hsl_perceptual)
            .then(|| serde_json::to_string(&adj.hsl_perceptual).ok())
            .flatten(),
    ));
    pairs.push((
        "redlnx:Colorist",
        (adj.colorist != d.colorist)
            .then(|| serde_json::to_string(&adj.colorist).ok())
            .flatten(),
    ));
    let ceq = (adj.contrast_equalizer != d.contrast_equalizer).then_some(adj.contrast_equalizer);
    pairs.push((
        "redlnx:ContrastEqFine",
        ceq.map(|settings| settings.fine.to_string()),
    ));
    pairs.push((
        "redlnx:ContrastEqCoarse",
        ceq.map(|settings| settings.coarse.to_string()),
    ));
    pairs.push((
        "redlnx:ContrastEqEdge",
        ceq.map(|settings| settings.edge.to_string()),
    ));
    // Written with Contrast too, or a reader derives it from Contrast.
    pairs.push((
        "redlnx:ChromaContrast",
        (adj.chroma_contrast != d.chroma_contrast || adj.contrast != d.contrast)
            .then(|| adj.chroma_contrast.to_string()),
    ));

    // Custom tonal zones: versioned native schema as compact JSON. An absent
    // attribute is the empty set; older readers drop the unknown key.
    pairs.push((
        "redlnx:TonalZones",
        (adj.tonal_zones != d.tonal_zones)
            .then(|| serde_json::to_string(&adj.tonal_zones.sanitized()).ok())
            .flatten(),
    ));

    let cs = (adj.capture_sharpen != d.capture_sharpen).then_some(&adj.capture_sharpen);
    pairs.push((
        "redlnx:CaptureSharpenAmount",
        cs.map(|c| c.amount.to_string()),
    ));
    pairs.push((
        "redlnx:CaptureSharpenSigma",
        cs.map(|c| c.sigma.to_string()),
    ));
    pairs.push((
        "redlnx:CaptureSharpenIterations",
        cs.map(|c| c.iterations.to_string()),
    ));
    pairs.push((
        "redlnx:CaptureSharpenEarly",
        cs.map(|c| bool_to_xmp_word(c.early_pipeline)),
    ));

    // Retired control: always stripped when re-saving an older sidecar.
    pairs.push(("redlnx:NRAutoIso", None));

    let nr_ai = (adj.ai_denoise != d.ai_denoise).then_some(adj.ai_denoise);
    pairs.push((
        "redlnx:AiDenoiseEnabled",
        nr_ai.map(|ai| bool_to_xmp_word(ai.enabled)),
    ));
    pairs.push((
        "redlnx:AiDenoiseStrength",
        nr_ai.map(|ai| ai.strength.to_string()),
    ));
    pairs.push((
        "redlnx:AiDenoiseModel",
        nr_ai.map(|ai| ai.model.wire_name().to_string()),
    ));

    pairs.push((
        "redlnx:GrainFilmType",
        // Written whenever grain is on, or a reader converts it from AL's scale.
        (adj.grain.film_type != d.grain.film_type || adj.grain.enabled)
            .then(|| film_grain_type_to_str(adj.grain.film_type).to_string()),
    ));

    pairs.push((
        "redlnx:HLReconMode",
        (adj.hl_recon_mode != d.hl_recon_mode)
            .then(|| hl_recon_mode_to_str(adj.hl_recon_mode).to_string()),
    ));

    // Output sharpening: amount preset, target medium, detail boost, edge
    // masking. `output_ppi`/`viewing_distance` are unused by the operator and
    // not persisted.
    let os = (adj.output_sharpening != d.output_sharpening).then_some(&adj.output_sharpening);
    pairs.push((
        "redlnx:OutputSharpenAmount",
        os.map(|o| sharpening_amount_to_string(o.amount)),
    ));
    pairs.push((
        "redlnx:OutputSharpenTarget",
        os.map(|o| sharpening_target_to_str(o.target).to_string()),
    ));
    pairs.push((
        "redlnx:OutputSharpenDetailBoost",
        os.map(|o| o.detail_boost.to_string()),
    ));
    pairs.push((
        "redlnx:OutputSharpenEdgeMasking",
        os.map(|o| o.edge_masking.to_string()),
    ));

    pairs
}

pub(crate) fn has_native_attrs(pairs: &[(&'static str, Option<String>)]) -> bool {
    pairs.iter().any(|(_, value)| value.is_some())
}
