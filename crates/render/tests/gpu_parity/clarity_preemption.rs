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
// Texture/clarity GPU contracts: both selectable modes match the CPU operator,
// bounded submissions preserve batch output, and cancellation cannot publish a
// partially processed resident frame.

use std::sync::atomic::{AtomicUsize, Ordering};

use redlnx_common::{ClarityMode, DevelopSettings};
use redlnx_render::gpu::spatial::chain::{self, ChainOpKind, PlannedChains, ResidentLifetime};
use redlnx_render::operators::detail::DetailScale;

use super::{chain_econ_ctx, hard_edge, harness};

#[test]
fn clarity_abort_does_not_publish_partial_frame() {
    let _ = harness::require_gpu();
    let input = hard_edge(4097, 1025);
    let mut adjustments = DevelopSettings::default();
    adjustments
        .lens_corrections
        .chromatic_aberration
        .remove_chromatic_aberration = false;
    adjustments.capture_sharpen.amount = 0;
    adjustments.texture = 100;
    adjustments.clarity = 100;
    adjustments.clarity_mode = ClarityMode::LocalLaplacian;
    let (_, breaks) =
        chain::plan_export_tail(&adjustments, &chain_econ_ctx(&input, 1.0)).into_parts();
    assert!(!breaks.contains(&"lc_texture_clarity"));
    // The export tail carries the clarity row inside the run that starts
    // before it; the cut's own planner (the shape the preview path uses) is
    // what still hands back a Clarity-first resident run.
    let run = chain::plan_clarity_dehaze(&adjustments, DetailScale::NATIVE);
    let mut chains = PlannedChains::new(vec![run], ResidentLifetime::Run);
    let mut host = input.clone();
    let probes = AtomicUsize::new(0);
    let outcome = chains.advance_cancellable(ChainOpKind::Clarity, &mut host, &|| {
        probes.fetch_add(1, Ordering::Relaxed) >= 5
    });
    assert_eq!(outcome, None);
    assert_eq!(host.pixels, input.pixels);
    assert!(!chains.done(ChainOpKind::Clarity));
}
