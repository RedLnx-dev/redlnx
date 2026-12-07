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

//! Cancellation of an export render. The exporting thread scopes its render
//! with the flag the cancel command raises; the pipeline reads it at each row
//! and inside the AI denoise inference, and stops with [`CANCELLED`].

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The error text of a cancelled export, for callers telling it from a failure.
pub const CANCELLED: &str = "export cancelled";

thread_local! {
    static FLAG: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
}

/// Run `render` with `flag` as this thread's export cancellation.
pub fn scope<R>(flag: Arc<AtomicBool>, render: impl FnOnce() -> R) -> R {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            FLAG.with(|slot| *slot.borrow_mut() = None);
        }
    }
    FLAG.with(|slot| *slot.borrow_mut() = Some(flag));
    let _reset = Reset;
    render()
}

/// This thread's flag, to probe from other threads (the ONNX inference).
pub(crate) fn current() -> Option<Arc<AtomicBool>> {
    FLAG.with(|slot| slot.borrow().clone())
}

pub(crate) fn raised(flag: &Option<Arc<AtomicBool>>) -> bool {
    flag.as_ref()
        .is_some_and(|flag| flag.load(Ordering::Relaxed))
}

pub(crate) fn error() -> crate::RenderError {
    crate::RenderError::Pipeline(CANCELLED.to_string())
}
