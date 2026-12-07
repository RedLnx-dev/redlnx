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

//! AI mask edges on the photo's edges, on the device: the placement a
//! producer runs on its frame ([`EdgeRefiner`]) and the render stage of a
//! semantic selection, its snap where the frame is finer than its raster and
//! its colour edge ([`fine`]). `mask_edge_refine.wgsl`
//! holds the kernels; `operators::masks_edge` the CPU twins, constants, tiles
//! and windows.
//!
//! Both work one tile at a time on f32 buffers of the tile's window; the
//! whole-image planes they leave are 0..1 packed as unorm16, two bytes a
//! pixel, so neither stage ever holds a stack of full-size f32 planes.

#[path = "edge_refine/dispatch.rs"]
mod dispatch;

#[path = "edge_refine/tile.rs"]
mod tile;

#[path = "edge_refine/colour.rs"]
mod colour;

#[path = "edge_refine/placement.rs"]
mod placement;

#[path = "edge_refine/render_stage.rs"]
mod render_stage;

#[path = "edge_refine/cache.rs"]
mod cache;

pub(crate) use cache::{FINE_CACHE_CAP_BYTES, FineKey, cached_plane, fine_cached};
pub use placement::EdgeRefiner;
pub(crate) use render_stage::{
    colour_tile_bytes, fine, fine_tile_bytes, fine_tiles, packed_bytes, unpack_selection,
};

pub(super) use dispatch::words;
