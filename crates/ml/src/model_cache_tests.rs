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

use std::sync::{
    Barrier,
    atomic::{AtomicUsize, Ordering},
};

#[test]
fn keyed_cache_reuses_only_the_matching_model_identity() {
    let cache = KeyedModelLoadCache::<&str, usize>::new();
    let loads = AtomicUsize::new(0);
    let load = || {
        loads.fetch_add(1, Ordering::Relaxed);
        Ok(loads.load(Ordering::Relaxed))
    };

    let first = cache.get_or_load("general", load).expect("first load");
    let reused = cache.get_or_load("general", load).expect("cached load");
    let distinct = cache.get_or_load("matting", load).expect("distinct load");
    let reloaded = cache.get_or_load("general", load).expect("reloaded model");

    assert!(!first.cached);
    assert!(reused.cached);
    assert!(!distinct.cached);
    assert!(!reloaded.cached);
    assert!(Arc::ptr_eq(&first.model, &reused.model));
    assert!(!Arc::ptr_eq(&first.model, &distinct.model));
    assert!(!Arc::ptr_eq(&first.model, &reloaded.model));
    assert_eq!(loads.load(Ordering::Relaxed), 3);
}

#[test]
fn panicking_loader_wakes_cache_for_retry() {
    let cache = ModelLoadCache::<usize>::new();
    let panic = std::panic::catch_unwind(|| {
        let _ = cache.get_or_load(|| panic!("synthetic model loader failure"));
    });
    assert!(panic.is_err());
    assert!(
        !matches!(*cache.state.lock().unwrap(), ModelLoadState::InFlight),
        "a panicking loader must not leave future callers waiting forever"
    );
    let recovered = cache.get_or_load(|| Ok(42)).expect("retry after panic");
    assert_eq!(*recovered.model, 42);
    assert!(!recovered.cached);
}

#[test]
fn concurrent_waiters_share_one_model_load() {
    let cache = Arc::new(ModelLoadCache::new());
    let barrier = Arc::new(Barrier::new(8));
    let loads = Arc::new(AtomicUsize::new(0));
    let threads = (0..8)
        .map(|_| {
            let cache = cache.clone();
            let barrier = barrier.clone();
            let loads = loads.clone();
            std::thread::spawn(move || {
                barrier.wait();
                cache.get_or_load(|| {
                    loads.fetch_add(1, Ordering::Relaxed);
                    Ok(42)
                })
            })
        })
        .collect::<Vec<_>>();

    let results = threads
        .into_iter()
        .map(|thread| thread.join().expect("waiter panicked").expect("model load"))
        .collect::<Vec<_>>();

    assert_eq!(loads.load(Ordering::Relaxed), 1);
    assert_eq!(results.iter().filter(|loaded| !loaded.cached).count(), 1);
    assert!(results.iter().all(|loaded| *loaded.model == 42));
}
