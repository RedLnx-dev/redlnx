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
// ACES 2.0 ODT limit-gamut data, one set per output profile.
//
// The Output Transform closes on a limit gamut: the cusp/hue/upper-hull tables and
// the CAM16-c -> RGB matrix all describe the hull the gamut mapper compresses onto,
// hence one set per profile: a wide container filled with sRGB-limited pixels
// carries no colour the sRGB hull already removed.
//
// Provenance: aces-core 5ac93ba (Apache-2.0, Copyright Contributors to the ACES
// Project), `lib/Lib.Academy.OutputTransform.ctl` `init_ODTParams`, run at
// peak=100, input=Rec.2020, reach=AP1, adapting white D65. Each data module states
// the parameters it was generated with; the generator is an f64 port of the CTL
// table builders whose sRGB run reproduces the sRGB literals here to f32
// round-trip, which validates the other three.
//
// Conventions differ per table and are baked as-is; do not re-apply a factor:
// cusp M already carries ×(1+smooth_m·smooth_cusps)=×1.0324; reach M is raw; the
// upper-hull table is already gamma_inv. Indexing helpers live in `cam_odt.rs`.
//
// The reach table is shared (`reach_ap1`): `make_reach_m_table` (:1386) reads only
// the reach params (AP1) and limit_J_max (100 at peak=100), so it is identical for
// the four profiles.

#![allow(clippy::excessive_precision)]

mod adobe_rgb;
mod display_p3;
mod reach_ap1;
mod rec2020;
mod srgb;

use std::sync::LazyLock;

use crate::color::OutputProfile;

/// CTL padded layout: 362 entries, baseIndex=1, real data at [1..=360], with [0]
/// and [361] hue-wrap copies that keep the hue axis monotone across the seam.
pub const ODT_TABLE_SIZE: usize = 362;

/// The limit-gamut data one Output Transform run closes on. Selected once per
/// frame from [`OutputProfile`]; the kernels take a `&'static` reference and never
/// branch on the profile per pixel.
pub struct OdtLimitProfile {
    /// Matches [`OutputProfile::token`]. Carried so a test can assert which data
    /// set a transport actually ran, not merely that it produced numbers.
    pub token: &'static str,
    /// Display gamut cusp [J, M, h] per hue, M pre-scaled ×1.0324.
    pub cusps: &'static [[f32; 3]; ODT_TABLE_SIZE],
    /// Hue axis of `cusps` (its h column), the search key of `lookup_hue_interval`.
    pub hues: &'static [f32; ODT_TABLE_SIZE],
    /// Upper-hull gamma_inv, used directly as `gamma_top_inv`.
    pub upper_hull_gamma: &'static [f32; ODT_TABLE_SIZE],
    /// Reach-gamut M at limit_J_max (AP1) — the same table for every profile.
    pub reach_m: &'static [f32; ODT_TABLE_SIZE],
    /// `determine_hue_linearity_search_range` (:1608) window for the narrowed hue
    /// bisection. Rec.2020's hue axis dips one entry below the uniform position,
    /// so this is per-profile and not the [0, 2] of the other three.
    pub hue_linearity_search_range: [i32; 2],
    /// Partition point of every whole degree in `hues`, so the per-pixel cusp
    /// search collapses to two probes. Derived from `cusps`, never hand-written.
    pub cusp_hue_partition: &'static [u16; 361],
    /// CAM16-c -> linear output RGB, row-form (CTL `v @ M`, like `cam_jmh::rvm`).
    pub cam16c_to_rgb: &'static [[f32; 3]; 3],
}

impl OdtLimitProfile {
    /// The data set for an output profile. sRGB is the default.
    #[inline]
    pub fn for_output(profile: OutputProfile) -> &'static Self {
        match profile {
            OutputProfile::Srgb => &SRGB,
            OutputProfile::AdobeRgb => &ADOBE_RGB,
            OutputProfile::DisplayP3 => &DISPLAY_P3,
            OutputProfile::Rec2020 => &REC2020,
            OutputProfile::ProPhoto => &PROPHOTO,
        }
    }

    /// Every profile, for tests and for GPU table packing.
    pub const ALL: [&'static Self; 4] = [&SRGB, &ADOBE_RGB, &DISPLAY_P3, &REC2020];
}

/// Partition point of each whole degree: the smallest `i` with `h <= cusps[i][2]`,
/// by the same comparison the runtime bisection uses, so the two select the same
/// interval bit for bit.
const fn cusp_hue_partition(cusps: &[[f32; 3]; ODT_TABLE_SIZE]) -> [u16; 361] {
    let mut lut = [0_u16; 361];
    let mut d = 0_usize;
    while d <= 360 {
        let h = d as f32;
        let mut low: i32 = 0;
        let mut high: i32 = 361;
        while low + 1 < high {
            let mid = (low + high) / 2;
            if h > cusps[mid as usize][2] {
                low = mid;
            } else {
                high = mid;
            }
        }
        lut[d] = high as u16;
        d += 1;
    }
    lut
}

const SRGB_PARTITION: [u16; 361] = cusp_hue_partition(&srgb::CUSPS);
const ADOBE_RGB_PARTITION: [u16; 361] = cusp_hue_partition(&adobe_rgb::CUSPS);
const DISPLAY_P3_PARTITION: [u16; 361] = cusp_hue_partition(&display_p3::CUSPS);
const REC2020_PARTITION: [u16; 361] = cusp_hue_partition(&rec2020::CUSPS);

pub static SRGB: OdtLimitProfile = OdtLimitProfile {
    token: "srgb",
    cusps: &srgb::CUSPS,
    hues: &srgb::HUES,
    upper_hull_gamma: &srgb::UPPER_HULL_GAMMA,
    reach_m: &reach_ap1::REACH_M,
    hue_linearity_search_range: srgb::HUE_LINEARITY_SEARCH_RANGE,
    cusp_hue_partition: &SRGB_PARTITION,
    cam16c_to_rgb: &srgb::CAM16C_TO_RGB,
};

pub static ADOBE_RGB: OdtLimitProfile = OdtLimitProfile {
    token: "adobe-rgb",
    cusps: &adobe_rgb::CUSPS,
    hues: &adobe_rgb::HUES,
    upper_hull_gamma: &adobe_rgb::UPPER_HULL_GAMMA,
    reach_m: &reach_ap1::REACH_M,
    hue_linearity_search_range: adobe_rgb::HUE_LINEARITY_SEARCH_RANGE,
    cusp_hue_partition: &ADOBE_RGB_PARTITION,
    cam16c_to_rgb: &adobe_rgb::CAM16C_TO_RGB,
};

pub static DISPLAY_P3: OdtLimitProfile = OdtLimitProfile {
    token: "display-p3",
    cusps: &display_p3::CUSPS,
    hues: &display_p3::HUES,
    upper_hull_gamma: &display_p3::UPPER_HULL_GAMMA,
    reach_m: &reach_ap1::REACH_M,
    hue_linearity_search_range: display_p3::HUE_LINEARITY_SEARCH_RANGE,
    cusp_hue_partition: &DISPLAY_P3_PARTITION,
    cam16c_to_rgb: &display_p3::CAM16C_TO_RGB,
};

/// ProPhoto closes on the Rec.2020 hull, the working space's own, so the wider
/// container holds every colour the working space does. Its matrix is
/// Rec.2020's carried on into ProPhoto primaries.
pub static PROPHOTO: LazyLock<OdtLimitProfile> = LazyLock::new(|| OdtLimitProfile {
    token: "prophoto",
    cam16c_to_rgb: &PROPHOTO_CAM16C_TO_RGB,
    ..REC2020
});

static PROPHOTO_CAM16C_TO_RGB: LazyLock<[[f32; 3]; 3]> = LazyLock::new(|| {
    // Row form: `v @ M`, so the column-form working-to-ProPhoto matrix enters
    // transposed.
    let to = OutputProfile::ProPhoto.working_to_output();
    let m = rec2020::CAM16C_TO_RGB;
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| m[i][k] * to[j][k]).sum()))
});

pub static REC2020: OdtLimitProfile = OdtLimitProfile {
    token: "rec2020",
    cusps: &rec2020::CUSPS,
    hues: &rec2020::HUES,
    upper_hull_gamma: &rec2020::UPPER_HULL_GAMMA,
    reach_m: &reach_ap1::REACH_M,
    hue_linearity_search_range: rec2020::HUE_LINEARITY_SEARCH_RANGE,
    cusp_hue_partition: &REC2020_PARTITION,
    cam16c_to_rgb: &rec2020::CAM16C_TO_RGB,
};
