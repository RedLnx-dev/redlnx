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
// The Subject and Background producer: its trigger on the develop frame, the
// people draft shown while the subject model waits, the landscape's subject
// drawn from the sky, and the subject's matting other selections reuse.

/// Least share of the frame a people draft must cover to be shown: RVM sees
/// only people and returns near nothing on a dog or a pair of shoes. Below it
/// the subject model found nobody either.
const PEOPLE_DRAFT_MIN_COVERAGE: f32 = 0.005;

#[path = "subject/passes.rs"]
mod passes;

#[path = "subject/landscape.rs"]
mod landscape;

#[path = "subject/draft.rs"]
mod draft;

#[path = "subject/request.rs"]
mod request;

#[path = "subject/inference.rs"]
mod inference;

pub(super) use inference::run_subject_producer;
pub use passes::smoke_auto_subject_mask;
pub(crate) use passes::{produced_subject_kinds, subject_matting};
pub(crate) use request::maybe_start_subject_producer;

#[path = "subject/tiers.rs"]
mod tiers;

#[path = "subject/worker.rs"]
mod worker;

#[path = "subject/completion.rs"]
mod completion;
