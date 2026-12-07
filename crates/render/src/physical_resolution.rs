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
// Physical output density for raster containers. This value changes print-size
// metadata only; pixel dimensions and resampling remain owned by max_dimension.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize};

pub use redlnx_common::DEFAULT_EXPORT_RESOLUTION_DPI;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct PhysicalResolutionDpi(u16);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidPhysicalResolutionDpi(u32);

impl PhysicalResolutionDpi {
    pub const MIN: u32 = 1;
    pub const MAX: u32 = u16::MAX as u32;

    pub fn new(value: u32) -> Result<Self, InvalidPhysicalResolutionDpi> {
        u16::try_from(value)
            .ok()
            .filter(|value| *value > 0)
            .map(Self)
            .ok_or(InvalidPhysicalResolutionDpi(value))
    }

    pub const fn get(self) -> u16 {
        self.0
    }

    pub const fn pixels_per_metre(self) -> u32 {
        ((self.0 as u64 * 10_000 + 127) / 254) as u32
    }
}

impl Default for PhysicalResolutionDpi {
    fn default() -> Self {
        Self(DEFAULT_EXPORT_RESOLUTION_DPI)
    }
}

impl TryFrom<u32> for PhysicalResolutionDpi {
    type Error = InvalidPhysicalResolutionDpi;

    fn try_from(value: u32) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl fmt::Display for InvalidPhysicalResolutionDpi {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "resolution DPI must be an integer from {} through {}, got {}",
            PhysicalResolutionDpi::MIN,
            PhysicalResolutionDpi::MAX,
            self.0
        )
    }
}

impl std::error::Error for InvalidPhysicalResolutionDpi {}

impl<'de> Deserialize<'de> for PhysicalResolutionDpi {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = u32::deserialize(deserializer)?;
        Self::new(value).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
#[path = "physical_resolution_tests.rs"]
mod tests;
