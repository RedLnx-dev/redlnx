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

//! The render version: which render math and calibration a develop was
//! saved and exported under.

/// Version of the render math and calibration. Every develop RedLnx saves
/// records it (the catalog develop row and `redlnx:RenderVersion` in the XMP
/// sidecar), an export that embeds metadata names it (EXIF `Software`), and
/// the develop view tells the photographer when the open develop was saved
/// under another one.
///
/// Bump it in the change that alters the output of an existing develop: a
/// re-captured `gpu_parity` golden, a new calibration table or constant, an
/// operator whose result moves for the same settings, a changed default that a
/// saved develop does not pin. A change that leaves the pixels of every
/// existing develop as they were (speed, a new control at its neutral default,
/// the UI) does not bump it. Older render math is never kept for an older
/// number: it only tells the photographer the photo may look different now.
pub const RENDER_VERSION: u32 = 2;

/// The render a develop saved in RedLnx before saves recorded one counts as:
/// the first numbered render, so it carries the older-render mark from the
/// first bump on, not before.
pub const UNSTAMPED_RENDER_VERSION: u32 = 1;
