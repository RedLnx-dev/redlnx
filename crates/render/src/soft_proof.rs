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
//! Soft proof of the presented photo. Once per choice of profile or option,
//! every space the preview closes on gets a table on the CPU: its
//! display-linear RGB through the print and back, with how far the print
//! misses the colour beside each entry. The display pass reads it
//! (`presenter/display.wgsl`); no frame, scope or export goes through here.

use std::sync::Arc;

use half::f16;
use moxcms::{
    BarycentricWeightScale, CmsError, ColorProfile, DataColorSpace, InterpolationMethod, Layout,
    ProfileClass, ProfileText, ProfileVersion, RenderingIntent, TransformF32Executor,
    TransformOptions,
};
use rayon::prelude::*;
use serde::Deserialize;
use wgpu::util::DeviceExt;

use crate::color::{
    BRADFORD_D50_TO_D65, IDENTITY3, OutputProfile, d65_white_xyz, inv3, mat3_mul_mat3,
    mat3_mul_vec3, srgb_decode, srgb_encode,
};
use crate::gpu::context::{GpuContext, ResidentSlot};
use crate::icc::icc_bytes;
use crate::operators::colour::cam_odt_tables::OdtLimitProfile;

/// Nodes per side. The colour engine samples a table profile on 33 nodes per
/// side of the source cube, and these are the same nodes: a finer table would
/// only interpolate between them.
const GRID: usize = 33;

/// The space a print is read back in. It holds what ink and paper make, so
/// nothing clips before the frame's own primaries.
const WIDE: OutputProfile = OutputProfile::ProPhoto;

/// CIELAB distance between a colour and its print past which the profile
/// cannot make the colour. The tables of a printer profile miss by about as
/// much the colours the printer does make.
const GAMUT_TOLERANCE: f32 = 5.0;

/// Luminance of the black a v4 perceptual table starts from (ICC.1:2010, the
/// perceptual reference medium).
const PERCEPTUAL_BLACK: f32 = 0.003_473_1;

/// Luminance past which a printed black is not compensated for (L* 50).
const LIGHTEST_BLACK: f32 = 0.184;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProofIntent {
    #[default]
    Relative,
    Perceptual,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProofOptions {
    pub intent: ProofIntent,
    /// Show the paper's white and the ink's black as they are, instead of as
    /// the white and the black of the screen.
    pub paper_white: bool,
    pub gamut_warning: bool,
}

/// The tables of one proof, one per space a presented frame can be closed on.
pub struct SoftProof {
    tables: Vec<ProofTable>,
    gamut_warning: bool,
}

impl SoftProof {
    pub fn build(icc: &[u8], options: ProofOptions) -> Result<Self, String> {
        let press = Press::open(icc)?;
        let srgb = frame_profile(OutputProfile::Srgb)?;
        let relative = RenderingIntent::RelativeColorimetric;
        let ink = press.black(&srgb, relative, 0.0)?;
        // Black point compensation: the photo's black goes in as the darkest
        // the intent prints, and what it prints comes back as black.
        let (intent, lift, printed_black) = match options.intent {
            ProofIntent::Relative => (relative, ink, ink),
            ProofIntent::Perceptual => {
                let intent = RenderingIntent::Perceptual;
                let lift = press.perceptual_black();
                (intent, lift, press.black(&srgb, intent, lift)?)
            }
        };
        let (floor, paper) = if options.paper_white {
            (0.0, press.paper())
        } else {
            (printed_black, IDENTITY3)
        };
        let wide_to_xyz = WIDE.rgb_to_xyz();
        let print_to_xyz = mat3_mul_mat3(&paper, &wide_to_xyz);
        let asked = nodes(0.0);
        let sent = nodes(lift);
        let tables = OdtLimitProfile::ALL
            .par_iter()
            .filter_map(|limit| OutputProfile::from_token(limit.token))
            .map(|source| -> Result<ProofTable, String> {
                let frame = frame_profile(source)?;
                let printed = press.print(&frame, intent, &sent)?;
                // The gamut is what the relative print reaches, whatever the
                // intent shown: a perceptual one moves every colour.
                let reached = (options.gamut_warning && intent != relative)
                    .then(|| press.print(&frame, relative, &nodes(ink)))
                    .transpose()?;
                let reached = reached.as_ref().unwrap_or(&printed);
                let frame_to_xyz = source.rgb_to_xyz();
                let xyz_to_frame = inv3(&frame_to_xyz).expect("output primaries invertible");
                let print_to_frame = mat3_mul_mat3(&xyz_to_frame, &print_to_xyz);
                let mut texels = Vec::with_capacity(printed.len() * 8);
                for ((node, print), reach) in
                    asked.as_chunks::<3>().0.iter().zip(&printed).zip(reached)
                {
                    let seen = mat3_mul_vec3(&print_to_frame, compensate(*print, floor));
                    let miss = if options.gamut_warning {
                        let wanted = lab(mat3_mul_vec3(&frame_to_xyz, node.map(srgb_decode)));
                        let made = lab(mat3_mul_vec3(&wide_to_xyz, compensate(*reach, ink)));
                        let [l, a, b] = std::array::from_fn(|c| wanted[c] - made[c]);
                        (l * l + a * a + b * b).sqrt() / GAMUT_TOLERANCE
                    } else {
                        0.0
                    };
                    let [r, g, b] = seen.map(srgb_encode);
                    for value in [r, g, b, miss] {
                        texels.extend(f16::from_f32(value).to_le_bytes());
                    }
                }
                Ok(ProofTable {
                    source,
                    texels,
                    resident: ResidentSlot::new(),
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(Self {
            tables,
            gamut_warning: options.gamut_warning,
        })
    }

    /// The table of a frame closed on `source`.
    pub fn table(&self, source: OutputProfile) -> Option<&ProofTable> {
        self.tables.iter().find(|table| table.source == source)
    }

    /// The share of `pixels`, closed on `source`, that the gamut warning
    /// marks; `None` while it is off.
    pub fn out_of_gamut(&self, pixels: &[[f32; 3]], source: OutputProfile) -> Option<f32> {
        let table = self.table(source).filter(|_| self.gamut_warning)?;
        let missed = pixels.iter().filter(|rgb| table.miss(**rgb) > 1.0).count();
        Some(missed as f32 / pixels.len().max(1) as f32)
    }
}

/// One table: sRGB-encoded frame RGB in, red fastest, so the nodes crowd in
/// the shadows as the eye does. Out come the proofed RGB of the same frame,
/// sRGB-encoded too, and the gamut miss in units of the tolerance.
pub struct ProofTable {
    source: OutputProfile,
    texels: Vec<u8>,
    resident: ResidentSlot<wgpu::TextureView>,
}

impl ProofTable {
    /// The gamut miss of one frame colour, interpolated as the sampler does.
    fn miss(&self, rgb: [f32; 3]) -> f32 {
        let at = rgb.map(|channel| srgb_encode(channel) * (GRID - 1) as f32);
        let low = at.map(|position| (position as usize).min(GRID - 2));
        (0..8_usize)
            .map(|corner| {
                let (mut texel, mut weight) = (0, 1.0);
                for axis in (0..3).rev() {
                    let up = corner >> axis & 1;
                    let along = at[axis] - low[axis] as f32;
                    texel = texel * GRID + low[axis] + up;
                    weight *= if up == 1 { along } else { 1.0 - along };
                }
                let alpha = texel * 8 + 6;
                let miss = f16::from_le_bytes([self.texels[alpha], self.texels[alpha + 1]]);
                weight * miss.to_f32()
            })
            .sum()
    }

    /// The table on the device: uploaded at its first draw, and again when the
    /// device was lost or handed over in between.
    pub(crate) fn view(&self, ctx: &GpuContext) -> wgpu::TextureView {
        self.resident.map(Clone::clone).unwrap_or_else(|| {
            let view = ctx
                .device
                .create_texture_with_data(
                    &ctx.queue,
                    &texture_descriptor(GRID as u32),
                    wgpu::util::TextureDataOrder::LayerMajor,
                    &self.texels,
                )
                .create_view(&wgpu::TextureViewDescriptor::default());
            self.resident.park(view.clone());
            view
        })
    }
}

/// The texture of a table of `side` nodes per side.
pub(crate) fn texture_descriptor(side: u32) -> wgpu::TextureDescriptor<'static> {
    wgpu::TextureDescriptor {
        label: Some("redlnx-soft-proof-table"),
        size: wgpu::Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: side,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D3,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    }
}

/// The name in a profile's description tag.
pub fn profile_name(icc: &[u8]) -> Result<Option<String>, String> {
    let profile = ColorProfile::new_from_slice(icc).map_err(refused)?;
    let name = match profile.description {
        Some(ProfileText::PlainString(text)) => text,
        Some(ProfileText::Description(text)) => text.ascii_string,
        Some(ProfileText::Localizable(texts)) => texts
            .iter()
            .find(|text| text.language == "en")
            .or(texts.first())
            .map(|text| text.value.clone())
            .unwrap_or_default(),
        None => String::new(),
    };
    let name = name.trim_matches(|c: char| c.is_whitespace() || c == '\0');
    Ok((!name.is_empty()).then(|| name.to_string()))
}

/// The profile being proofed, and the way back from its device colours.
struct Press {
    profile: ColorProfile,
    layout: Layout,
    /// Device colours to [`WIDE`], relative to the paper's white.
    read: Arc<TransformF32Executor>,
}

impl Press {
    fn open(icc: &[u8]) -> Result<Self, String> {
        let profile = ColorProfile::new_from_slice(icc).map_err(refused)?;
        let layout = match profile.color_space {
            DataColorSpace::Rgb => Layout::Rgb,
            DataColorSpace::Cmyk => Layout::Rgba,
            other => {
                return Err(format!(
                    "only RGB and CMYK profiles can be proofed, this one is {other:?}"
                ));
            }
        };
        let wide = ColorProfile::new_from_slice(&icc_bytes(WIDE)).map_err(refused)?;
        let intent = table_intent(
            RenderingIntent::RelativeColorimetric,
            profile.lut_a_to_b_colorimetric.is_some(),
        );
        let read = profile
            .create_transform_f32(layout, &wide, Layout::Rgb, transform_options(intent))
            .map_err(refused)?;
        Ok(Self {
            profile,
            layout,
            read,
        })
    }

    /// The print of `encoded` colours of `frame`, as linear [`WIDE`] relative
    /// to the paper's white.
    fn print(
        &self,
        frame: &ColorProfile,
        intent: RenderingIntent,
        encoded: &[f32],
    ) -> Result<Vec<[f32; 3]>, String> {
        let intent = table_intent(intent, self.profile.lut_b_to_a_colorimetric.is_some());
        let press = frame
            .create_transform_f32(
                Layout::Rgb,
                &self.profile,
                self.layout,
                transform_options(intent),
            )
            .map_err(refused)?;
        let mut device = vec![0.0_f32; encoded.len() / 3 * self.layout.channels()];
        press.transform(encoded, &mut device).map_err(refused)?;
        let mut read = vec![0.0_f32; encoded.len()];
        self.read.transform(&device, &mut read).map_err(refused)?;
        Ok(read
            .as_chunks::<3>()
            .0
            .iter()
            .map(|rgb| rgb.map(|channel| WIDE.eotf(channel)))
            .collect())
    }

    /// Luminance of the print of a neutral of luminance `lift`, the darkest one
    /// `intent` takes.
    fn black(
        &self,
        frame: &ColorProfile,
        intent: RenderingIntent,
        lift: f32,
    ) -> Result<f32, String> {
        let printed = self.print(frame, intent, &[srgb_encode(lift); 3])?;
        let [_, luminance, _] = mat3_mul_vec3(&WIDE.rgb_to_xyz(), printed[0]);
        Ok(luminance.min(LIGHTEST_BLACK))
    }

    fn perceptual_black(&self) -> f32 {
        if self.profile.version() >= ProfileVersion::V4_0
            && self.profile.lut_b_to_a_perceptual.is_some()
        {
            PERCEPTUAL_BLACK
        } else {
            0.0
        }
    }

    /// Absolute colorimetry, on XYZ (D65): the print beside the screen's white
    /// instead of its own. In a profile of any other class the tag is no paper.
    fn paper(&self) -> [[f32; 3]; 3] {
        let Some(white) = self
            .profile
            .media_white_point
            .filter(|_| self.profile.profile_class == ProfileClass::OutputDevice)
        else {
            return IDENTITY3;
        };
        let d65_to_d50 = inv3(&BRADFORD_D50_TO_D65).expect("Bradford invertible");
        let [x, y, z] = mat3_mul_vec3(&d65_to_d50, d65_white_xyz());
        let scale = [
            [white.x as f32 / x, 0.0, 0.0],
            [0.0, white.y as f32 / y, 0.0],
            [0.0, 0.0, white.z as f32 / z],
        ];
        mat3_mul_mat3(&BRADFORD_D50_TO_D65, &mat3_mul_mat3(&scale, &d65_to_d50))
    }
}

fn refused(error: CmsError) -> String {
    format!("this ICC profile cannot be proofed: {error}")
}

/// The perceptual table stands in for an intent the profile leaves out, as
/// ICC.1 prescribes. A matrix profile has no tables and one rendering.
fn table_intent(intent: RenderingIntent, has_colorimetric: bool) -> RenderingIntent {
    if has_colorimetric {
        intent
    } else {
        RenderingIntent::Perceptual
    }
}

/// The defaults round the interpolation weights and the values to a few bits.
fn transform_options(rendering_intent: RenderingIntent) -> TransformOptions {
    TransformOptions {
        rendering_intent,
        prefer_fixed_point: false,
        interpolation_method: InterpolationMethod::Tetrahedral,
        barycentric_weight_scale: BarycentricWeightScale::High,
        ..Default::default()
    }
}

/// The primaries of `source` under the sRGB curve the table is indexed by.
fn frame_profile(source: OutputProfile) -> Result<ColorProfile, String> {
    let srgb = ColorProfile::new_from_slice(&icc_bytes(OutputProfile::Srgb)).map_err(refused)?;
    let mut profile = ColorProfile::new_from_slice(&icc_bytes(source)).map_err(refused)?;
    profile.red_trc = srgb.red_trc;
    profile.green_trc = srgb.green_trc;
    profile.blue_trc = srgb.blue_trc;
    Ok(profile)
}

/// Every node of a table, sRGB-encoded, red fastest, with black raised to the
/// luminance `lift`.
fn nodes(lift: f32) -> Vec<f32> {
    let axis: [f32; GRID] = std::array::from_fn(|index| {
        let linear = srgb_decode(index as f32 / (GRID - 1) as f32);
        srgb_encode(linear * (1.0 - lift) + lift)
    });
    let mut nodes = Vec::with_capacity(GRID.pow(3) * 3);
    for b in axis {
        for g in axis {
            for r in axis {
                nodes.extend([r, g, b]);
            }
        }
    }
    nodes
}

/// Bring a neutral of luminance `black` down to black, white staying put.
fn compensate(rgb: [f32; 3], black: f32) -> [f32; 3] {
    rgb.map(|channel| (channel - black) / (1.0 - black))
}

/// CIELAB of an XYZ (D65) colour.
fn lab(xyz: [f32; 3]) -> [f32; 3] {
    const EPSILON: f32 = 216.0 / 24389.0;
    const KAPPA: f32 = 24389.0 / 27.0;
    let white = d65_white_xyz();
    let [x, y, z] = std::array::from_fn(|c| {
        let t = xyz[c] / white[c];
        if t > EPSILON {
            t.cbrt()
        } else {
            (KAPPA * t + 16.0) / 116.0
        }
    });
    [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
}
