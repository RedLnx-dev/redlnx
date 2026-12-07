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

//! Which queue a device stage of this thread waits in. The open photo's
//! renders go ahead of the stages already waiting; background bases (Mood,
//! the denoise precompute) draw on the render part, never on the editor's,
//! whose idle caches (the open photo's prebuilt base) a waiter there reclaims.
//! A thread outside any scope keeps the plain arrival order.

use std::cell::Cell;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lane {
    #[default]
    Default,
    Foreground,
    Background,
}

thread_local! {
    static LANE: Cell<Lane> = const { Cell::new(Lane::Default) };
}

/// Run `run` with `lane` as this thread's admission lane.
pub fn scope<R>(lane: Lane, run: impl FnOnce() -> R) -> R {
    struct Reset(Lane);
    impl Drop for Reset {
        fn drop(&mut self) {
            LANE.with(|slot| slot.set(self.0));
        }
    }
    let _reset = Reset(LANE.with(|slot| slot.replace(lane)));
    run()
}

#[cfg_attr(not(feature = "gpu"), allow(dead_code))]
pub(crate) fn current() -> Lane {
    LANE.with(Cell::get)
}
