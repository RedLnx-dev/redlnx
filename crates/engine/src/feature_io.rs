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

use std::sync::{Condvar, Mutex, OnceLock};

struct FeatureIoState {
    limit: usize,
    in_use: usize,
}

pub struct FeatureIoGate {
    state: Mutex<FeatureIoState>,
    ready: Condvar,
}

pub struct FeatureIoPermit<'a> {
    gate: &'a FeatureIoGate,
}

impl FeatureIoGate {
    fn new(capacity: usize) -> Self {
        Self {
            state: Mutex::new(FeatureIoState {
                limit: capacity.max(1),
                in_use: 0,
            }),
            ready: Condvar::new(),
        }
    }

    pub fn enter(&self) -> FeatureIoPermit<'_> {
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        while state.in_use >= state.limit {
            state = self
                .ready
                .wait(state)
                .unwrap_or_else(|error| error.into_inner());
        }
        state.in_use += 1;
        FeatureIoPermit { gate: self }
    }

    pub fn configure(&self, limit: usize) -> usize {
        let limit = limit.max(1);
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        state.limit = limit;
        self.ready.notify_all();
        limit
    }

    pub fn limit(&self) -> usize {
        self.state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .limit
    }

    fn release(&self) {
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        state.in_use = state.in_use.saturating_sub(1);
        self.ready.notify_all();
    }
}

impl Drop for FeatureIoPermit<'_> {
    fn drop(&mut self) {
        self.gate.release();
    }
}

pub fn feature_io_gate() -> &'static FeatureIoGate {
    static GATE: OnceLock<FeatureIoGate> = OnceLock::new();
    GATE.get_or_init(|| FeatureIoGate::new(2))
}

pub fn configure_feature_io_gate(contract_limit: usize) -> usize {
    feature_io_gate().configure(contract_limit.max(1))
}

pub fn training_feature_io_limit(decode_workers: usize, hdd_safe: bool) -> usize {
    if hdd_safe {
        decode_workers.clamp(1, 2)
    } else {
        decode_workers.max(1)
    }
}
