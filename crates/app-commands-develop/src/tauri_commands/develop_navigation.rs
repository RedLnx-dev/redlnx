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
// Develop navigation owns both latest-wins identity and admission to the
// non-cancellable RAW-open leg. A newer arrow invalidates queued opens
// immediately; the mutex admits only the newest waiter after the current
// decode releases it, so a burst never becomes parallel rawler work.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use redlnx_engine::render_session::CancelToken;
use tokio::sync::{Mutex, MutexGuard};

#[derive(Default)]
pub struct DevelopNavigation {
    current: Arc<AtomicU64>,
    open_turn: Mutex<()>,
    closing: AtomicBool,
}

impl DevelopNavigation {
    pub fn claim(&self) -> CancelToken {
        let mine = self.current.fetch_add(1, Ordering::SeqCst) + 1;
        CancelToken::at(self.current.clone(), mine)
    }

    pub async fn wait_turn<'a>(&'a self, navigation: &CancelToken) -> Option<MutexGuard<'a, ()>> {
        let turn = self.open_turn.lock().await;
        (!self.closing.load(Ordering::SeqCst) && !navigation.is_stale()).then_some(turn)
    }

    pub async fn shutdown(&self) -> MutexGuard<'_, ()> {
        self.closing.store(true, Ordering::SeqCst);
        self.current.fetch_add(1, Ordering::SeqCst);
        self.open_turn.lock().await
    }

    /// The turn when no open or close holds it right now.
    pub fn try_turn(&self) -> Option<MutexGuard<'_, ()>> {
        self.open_turn.try_lock().ok()
    }

    pub fn is_closing(&self) -> bool {
        self.closing.load(Ordering::SeqCst)
    }
}
