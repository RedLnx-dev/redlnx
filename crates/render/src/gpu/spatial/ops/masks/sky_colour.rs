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

//! The sky's colour edge among the leaves, on the device
//! (`mask_sky_colour.wgsl`): in the vegetation, and in the sky within reach
//! of it, each pixel's sky weight is its position between the local colour of
//! the sure leaves and that of the sure sky, as a Range mask's band set by
//! the photo. It opens the sky between branches the sky model drew solid and
//! closes the model's soft edge over leaves it drew as sky; elsewhere (ridges,
//! buildings, water) the colour band over the snapped model edge stands.
//!
//! The local colours are cell means over a coarse grid of the whole canvas:
//! a near window, or a wide one where the near window holds no sure pixel.
//! Without the wide window the holes deep in a crown stay shut;
//! with the photo's mean instead, sunlit grass far from any sky opens.
//! The grid is in canvas proportions, so a region of the native
//! canvas reads the grid its whole-canvas render left: the stats are kept per
//! sky and vegetation raster, like the render stage's planes, edits aside.

#[path = "sky_colour/policy.rs"]
mod policy;

#[path = "sky_colour/dispatch.rs"]
mod dispatch;

#[path = "sky_colour/cache.rs"]
mod cache;

#[path = "sky_colour/analysis.rs"]
mod analysis;

#[path = "sky_colour/edge.rs"]
mod edge;

#[path = "sky_colour/application.rs"]
mod application;

pub(super) use application::vegetation;
pub(super) use cache::StatsKey;
pub(super) use edge::edge;
pub(super) use policy::halo;
