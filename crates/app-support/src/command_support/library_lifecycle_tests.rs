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
use std::sync::atomic::{AtomicUsize, Ordering};

#[tokio::test]
async fn shutdown_during_initialization_is_sticky_and_closes_late_result() {
    let lifecycle = Arc::new(OpenLifecycle::new());
    let starts = Arc::new(AtomicUsize::new(0));
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let opening_lifecycle = Arc::clone(&lifecycle);
    let opening_starts = Arc::clone(&starts);
    let opening = tokio::spawn(async move {
        opening_lifecycle
            .open(move |completion, shutdown, stopped| {
                opening_starts.fetch_add(1, Ordering::SeqCst);
                started_tx.send(()).unwrap();
                std::thread::spawn(move || {
                    shutdown.recv().unwrap();
                    completion.finish(Ok(11));
                    stopped.send(()).unwrap();
                });
            })
            .await
    });
    started_rx.await.unwrap();
    let shutdown_lifecycle = Arc::clone(&lifecycle);
    let outcome =
        tokio::task::spawn_blocking(move || shutdown_lifecycle.shutdown(Duration::from_secs(1)))
            .await
            .unwrap();
    assert_eq!(outcome, ShutdownOutcome::Stopped);
    assert_eq!(opening.await.unwrap().unwrap_err(), SHUTTING_DOWN);
    let later_starts = Arc::clone(&starts);
    let later = lifecycle
        .open(move |_, _, _| {
            later_starts.fetch_add(1, Ordering::SeqCst);
        })
        .await;
    assert_eq!(later.unwrap_err(), SHUTTING_DOWN);
    assert_eq!(starts.load(Ordering::SeqCst), 1);
    assert_eq!(
        lifecycle.shutdown(Duration::from_secs(1)),
        ShutdownOutcome::AlreadyRequested
    );
}
