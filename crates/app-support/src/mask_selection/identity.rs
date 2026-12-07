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

use std::collections::HashMap;
use std::path::PathBuf;

/// The producers whose rasters the collateral keeps, one identity each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProducerFamily {
    /// Subject and Background: BiRefNet, its matting and the edge passes.
    Subject,
    /// The sky and the landscape planes, the people by the sky included.
    Landscape,
    Depth,
    /// A click selection, and an object drawn from its points.
    Click,
    /// A person's parts.
    Parts,
}

impl ProducerFamily {
    const ALL: [Self; 5] = [
        Self::Subject,
        Self::Landscape,
        Self::Depth,
        Self::Click,
        Self::Parts,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Subject => "subject",
            Self::Landscape => "landscape",
            Self::Depth => "depth",
            Self::Click => "click",
            Self::Parts => "parts",
        }
    }

    /// Raise a family's version when its code draws other pixels from the
    /// same model files: its saved layers are drawn again on reopen.
    fn version(self) -> u32 {
        match self {
            Self::Subject | Self::Depth | Self::Click | Self::Parts => 1,
            Self::Landscape => 8,
        }
    }

    /// The tier and the model files this build runs for the family here, as
    /// its resolvers pick them.
    fn models(self) -> (Option<&'static str>, Vec<PathBuf>) {
        use crate::runtime_setup as setup;
        match self {
            Self::Subject => {
                let coarse = setup::resolve_birefnet_model_path();
                let matting = setup::resolve_matting_model_path().map(|matting| matting.path);
                let light = setup::resolve_light_matting_model().map(|light| light.path);
                match setup::resolve_mask_engine_tier() {
                    setup::MaskEngineTier::Auto => {
                        use setup::SubjectModelPreference as Preference;
                        let preference = Preference::from_env();
                        let pick = |only: Preference, unless: Preference| {
                            (preference != unless)
                                .then(|| setup::resolve_birefnet_model_path_for(only))
                                .flatten()
                        };
                        (
                            Some("auto"),
                            [
                                pick(Preference::General, Preference::Lite),
                                pick(Preference::Lite, Preference::General),
                                matting,
                                setup::resolve_hr_matting_model_path(),
                                setup::resolve_vitmatte_model_path(),
                            ]
                            .into_iter()
                            .flatten()
                            .collect(),
                        )
                    }
                    setup::MaskEngineTier::Light if light.is_some() => (
                        Some("light"),
                        [coarse, light].into_iter().flatten().collect(),
                    ),
                    _ => (
                        Some("quality"),
                        [coarse, matting].into_iter().flatten().collect(),
                    ),
                }
            }
            Self::Landscape => (
                None,
                [
                    setup::resolve_sky_mask_model_path(),
                    setup::resolve_light_matting_model()
                        .filter(|light| light.model == setup::LightMattingModel::Rvm)
                        .map(|light| light.path),
                    setup::resolve_hr_matting_model_path(),
                    // The people by the sky's edge where the hair matting is
                    // missing; with it the identity stays as it was.
                    setup::resolve_matting_model_path()
                        .is_none()
                        .then(setup::resolve_vitmatte_model_path)
                        .flatten(),
                    // Only where it is offered and installed: elsewhere the
                    // identity, and the layers it drew, stay as they were.
                    setup::resolve_sky_edge_model_path(),
                ]
                .into_iter()
                .flatten()
                .collect(),
            ),
            Self::Depth => (
                None,
                setup::resolve_depth_model_path().into_iter().collect(),
            ),
            Self::Click => (
                None,
                match setup::resolve_click_model() {
                    Some(setup::ClickModel::Zim { encoder, decoder }) => vec![encoder, decoder],
                    Some(setup::ClickModel::EfficientSam(path)) => vec![path],
                    None => Vec::new(),
                },
            ),
            Self::Parts => (
                None,
                [
                    setup::resolve_face_parser_model_path(),
                    setup::resolve_cull_face_detector_model_path(),
                ]
                .into_iter()
                .flatten()
                .collect(),
            ),
        }
    }
}

/// The producer this build runs for `family`: its name, its version and the
/// model files its configuration picks, e.g. `subject/1:auto:a.onnx+b.onnx`.
/// Read from the resolvers (file lookups), never from the models' bytes, and
/// the same function at commit and at reopen: a layer is drawn again only when
/// a build or a setting changes the models or the version.
pub fn producer_identity(family: ProducerFamily) -> String {
    let (tier, models) = family.models();
    let names: Vec<&str> = models
        .iter()
        .filter_map(|path| path.file_name()?.to_str())
        .collect();
    let tier = tier.map(|tier| format!("{tier}:")).unwrap_or_default();
    format!(
        "{}/{}:{tier}{}",
        family.name(),
        family.version(),
        names.join("+")
    )
}

/// The identities of this build, each read once per use.
#[derive(Default)]
pub(super) struct Producers(std::cell::RefCell<HashMap<&'static str, String>>);

impl Producers {
    /// A record without an identity predates it and is reused as it is.
    pub(super) fn accepts(&self, producer: Option<&str>) -> bool {
        let Some(producer) = producer else {
            return true;
        };
        let Some(family) = ProducerFamily::ALL.into_iter().find(|family| {
            producer
                .split_once('/')
                .is_some_and(|(name, _)| name == family.name())
        }) else {
            return false;
        };
        self.0
            .borrow_mut()
            .entry(family.name())
            .or_insert_with(|| producer_identity(family))
            == producer
    }
}
