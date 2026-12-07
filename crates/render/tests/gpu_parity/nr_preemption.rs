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
// Noise-reduction cancellation contracts: banded execution is numerically
// identical to the throughput batch, tier-sized frames pay one synchronization,
// and cancellation never publishes the partially processed resident frame.

use std::sync::atomic::{AtomicUsize, Ordering};

use redlnx_common::DevelopSettings;
use redlnx_render::gpu::spatial::chain::{self, ChainOpKind, PlannedChains, ResidentLifetime};
use redlnx_render::gpu::spatial::{GpuImage, nr_gpu};
use redlnx_render::operators::detail::DetailScale;
use redlnx_render::operators::detail::noise_reduction::SensorNoise;

use super::{chain_econ_ctx, cnr, harness, nr, nr_noisy};

#[test]
fn nr_abort_between_chunks_does_not_publish_partial_frame() {
    let ctx = harness::require_gpu();
    let input = nr_noisy(4097, 1025);
    let luma = nr(60, 30, 20);
    let chroma = cnr(50, 20, 30);
    let frame = GpuImage::upload(ctx, &input).expect("abort upload");
    let probes = AtomicUsize::new(0);
    let stats = nr_gpu::apply_resident_cancellable_with_stats(
        ctx,
        &frame,
        &luma,
        &chroma,
        DetailScale::NATIVE,
        SensorNoise::fallback(),
        &|| probes.fetch_add(1, Ordering::Relaxed) >= 3,
    )
    .expect("abort NR");
    assert!(!stats.completed);
    assert_eq!((stats.submits, stats.polls), (1, 1));

    let mut adjustments = DevelopSettings::default();
    adjustments.capture_sharpen.amount = 0;
    adjustments.noise_reduction = luma;
    adjustments.color_noise_reduction = chroma;
    adjustments.clarity_mode = redlnx_common::ClarityMode::UnsharpBands;
    adjustments.clarity = 100;
    let (runs, _) =
        chain::plan_export_tail(&adjustments, &chain_econ_ctx(&input, 1.0)).into_parts();
    let run = runs
        .into_iter()
        .find(|run| run.kinds().first() == Some(&ChainOpKind::Nr))
        .expect("NR resident run");
    let mut chains = PlannedChains::new(vec![run], ResidentLifetime::Run);
    let mut host = input.clone();
    let chain_probes = AtomicUsize::new(0);
    let outcome = chains.advance_cancellable(ChainOpKind::Nr, &mut host, &|| {
        chain_probes.fetch_add(1, Ordering::Relaxed) >= 5
    });
    assert_eq!(outcome, None);
    assert_eq!(host.pixels, input.pixels);
    assert!(!chains.done(ChainOpKind::Nr));
}
