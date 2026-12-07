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

use super::*;

#[test]
fn forced_bayer_rejections_are_loud_while_auto_preserves_linear_fallback() {
    let reason = NotEligibleReason::HighlightP0 { clipped: 2 };
    let auto = reject_or_fallback(RequestedVariant::Auto, reason.clone()).unwrap();
    assert!(matches!(
        auto,
        ApplyResult::FinalLinear {
            requested: RequestedVariant::Auto,
            reason: NotEligibleReason::HighlightP0 { clipped: 2 }
        }
    ));
    let error = match reject_or_fallback(RequestedVariant::Bayer, reason) {
        Ok(_) => panic!("forced Bayer rejection must be loud"),
        Err(error) => error,
    };
    assert!(error.to_string().contains("highlight-p0-changed"));
}

#[test]
fn interactive_cache_miss_is_provisional_without_starting_joint_work() {
    assert!(matches!(
        reuse_only_miss(BayerExecutionMode::ReuseOnly),
        Some(ApplyResult::ProvisionalLinearNeedsBayer)
    ));
    assert!(reuse_only_miss(BayerExecutionMode::ProduceOrReuse).is_none());
}
