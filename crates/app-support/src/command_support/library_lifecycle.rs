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

//! Cancellation-safe lifecycle for the embedded library thread.
//! Initialization is started once and completed independently of its waiters.
//! Shutdown closes the admission gate before signalling the owning thread.

use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

const SHUTTING_DOWN: &str = "library store is shutting down";

struct Control {
    shutdown: mpsc::Sender<()>,
    stopped: mpsc::Receiver<()>,
}

struct State<T> {
    started: bool,
    shutdown_requested: bool,
    result: Option<Result<Arc<T>, String>>,
    control: Option<Control>,
}

impl<T> State<T> {
    const fn new() -> Self {
        Self {
            started: false,
            shutdown_requested: false,
            result: None,
            control: None,
        }
    }
}

struct Inner<T> {
    state: Mutex<State<T>>,
    changed: tokio::sync::Notify,
}

pub(super) struct OpenLifecycle<T> {
    inner: Arc<Inner<T>>,
}

impl<T> OpenLifecycle<T> {
    pub(super) fn new() -> Self {
        Self {
            inner: Arc::new(Inner {
                state: Mutex::new(State::new()),
                changed: tokio::sync::Notify::const_new(),
            }),
        }
    }

    pub(super) async fn open<F>(&self, start: F) -> Result<Arc<T>, String>
    where
        F: FnOnce(Completion<T>, mpsc::Receiver<()>, mpsc::Sender<()>),
    {
        let mut start = Some(start);
        loop {
            let notified = self.inner.changed.notified();
            let launch = {
                let mut state = self.inner.state.lock().expect("library lifecycle poisoned");
                if state.shutdown_requested {
                    return Err(SHUTTING_DOWN.to_string());
                }
                if let Some(result) = &state.result {
                    return result.clone();
                }
                if state.started {
                    None
                } else {
                    state.started = true;
                    let (shutdown_tx, shutdown_rx) = mpsc::channel();
                    let (stopped_tx, stopped_rx) = mpsc::channel();
                    state.control = Some(Control {
                        shutdown: shutdown_tx,
                        stopped: stopped_rx,
                    });
                    Some((
                        Completion {
                            inner: Arc::clone(&self.inner),
                        },
                        shutdown_rx,
                        stopped_tx,
                    ))
                }
            };
            if let Some((completion, shutdown, stopped)) = launch {
                start.take().expect("initializer consumed once")(completion, shutdown, stopped);
            }
            notified.await;
        }
    }

    pub(super) fn ready(&self) -> Option<Result<Arc<T>, String>> {
        self.inner
            .state
            .lock()
            .ok()
            .and_then(|state| state.result.clone())
    }

    pub(super) fn shutdown(&self, grace: Duration) -> ShutdownOutcome {
        let control = {
            let mut state = self.inner.state.lock().expect("library lifecycle poisoned");
            if state.shutdown_requested {
                return ShutdownOutcome::AlreadyRequested;
            }
            state.shutdown_requested = true;
            state.result = None;
            self.inner.changed.notify_waiters();
            state.control.take()
        };
        let Some(control) = control else {
            return ShutdownOutcome::NotStarted;
        };
        let _ = control.shutdown.send(());
        if control.stopped.recv_timeout(grace).is_ok() {
            ShutdownOutcome::Stopped
        } else {
            ShutdownOutcome::TimedOut
        }
    }
}

pub(super) struct Completion<T> {
    inner: Arc<Inner<T>>,
}

impl<T> Clone for Completion<T> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<T> Completion<T> {
    pub(super) fn finish(self, result: Result<T, String>) {
        let mut state = self.inner.state.lock().expect("library lifecycle poisoned");
        if !state.shutdown_requested {
            state.result = Some(result.map(Arc::new));
        }
        self.inner.changed.notify_waiters();
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum ShutdownOutcome {
    NotStarted,
    AlreadyRequested,
    Stopped,
    TimedOut,
}

#[cfg(test)]
#[path = "library_lifecycle_tests.rs"]
mod tests;
