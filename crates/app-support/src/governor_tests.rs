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

// The tests share the process-wide Governor (serialized via
// `test_lock`): each one restores the default settings on exit and
// never leaks a Quota, so ordering between them cannot matter.

#[test]
fn foreground_is_exclusive_and_clears_on_drop() {
    let _serial = test_lock();
    let g = governor();
    g.force_foreground_clear();
    assert!(!g.is_foreground());
    let lease = g.try_enter_foreground().expect("first foreground");
    assert!(g.is_foreground());
    // A second foreground pass is refused while the first holds the lease
    // (the caller keeps its begin_profiling_run fail-loud).
    assert!(
        g.try_enter_foreground().is_none(),
        "foreground must be exclusive"
    );
    // Dropping the lease clears the flag on every exit path (here: normal
    // scope end — the same Drop runs on cancel/error/panic unwind).
    drop(lease);
    assert!(!g.is_foreground());
    // Reusable once cleared.
    let again = g.try_enter_foreground().expect("re-enter after drop");
    assert!(g.is_foreground());
    drop(again);
    g.force_foreground_clear();
}
#[test]
fn initial_acquire_aborts_on_pause_without_waiting_for_the_holder() {
    let _serial = test_lock();
    let g = governor();
    g.force_quiet();
    let holder = g.acquire_blocking(JobKind::Embedding).expect("holder");
    let stop = Arc::new(AtomicBool::new(false));
    let (result_tx, result_rx) = std::sync::mpsc::channel();
    let stop_thread = Arc::clone(&stop);
    let waiter = std::thread::spawn(move || {
        let result = g.acquire_blocking_until(JobKind::Semantic, &stop_thread);
        let _ = result_tx.send(result.map(|quota| quota.is_some()));
    });
    let deadline = Instant::now() + Duration::from_secs(30);
    while g.gpu_waiters() == 0 {
        assert!(Instant::now() < deadline, "waiter never registered");
        std::thread::sleep(Duration::from_millis(2));
    }
    stop.store(true, Ordering::SeqCst);
    let outcome = result_rx
        .recv_timeout(Duration::from_secs(30))
        .expect("aborted acquire returns");
    assert!(
        !outcome.expect("no governor error"),
        "a paused waiter must return None before the grant"
    );
    waiter.join().expect("waiter join");
    assert_eq!(g.gpu_permits_available(), 0, "the holder keeps the device");
    assert_eq!(g.gpu_waiters(), 0, "no ghost waiter left");
    drop(holder);
    assert_eq!(g.gpu_permits_available(), 1);
    g.configure(GovernorSettings::default());
}
