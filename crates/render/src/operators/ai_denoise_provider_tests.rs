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
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Debug)]
struct FakeSession {
    provider: String,
}

fn providers(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_string()).collect()
}

#[test]
fn injected_auto_policy_falls_from_provider_run_failure_to_cpu() {
    let events = Rc::new(RefCell::new(Vec::new()));
    let load_events = Rc::clone(&events);
    let run_events = Rc::clone(&events);
    let remembered = Rc::clone(&events);
    let mut cache = PolicyCache::default();
    let selected = run_with_injected_policy(
        &mut cache,
        "model",
        "auto",
        providers(&["CUDA", "CPU"]),
        |_| None,
        move |provider, _| remembered.borrow_mut().push(format!("remember:{provider}")),
        move |provider| {
            load_events.borrow_mut().push(format!("load:{provider}"));
            Ok(FakeSession {
                provider: provider.to_string(),
            })
        },
        move |provider, session, _| {
            assert_eq!(provider, session.provider);
            run_events.borrow_mut().push(format!("run:{provider}"));
            if provider == "CUDA" {
                Err(RunError::Provider("unsupported kernel".to_string()))
            } else {
                Ok(42)
            }
        },
    )
    .unwrap();
    assert_eq!(selected.provider, "CPU");
    assert_eq!(selected.output, 42);
    assert_eq!(
        events.borrow().as_slice(),
        [
            "load:CUDA",
            "run:CUDA",
            "remember:CUDA",
            "load:CPU",
            "run:CPU"
        ]
    );
}

#[test]
fn injected_explicit_gpu_failure_is_loud_without_cpu() {
    let loaded = Rc::new(RefCell::new(Vec::new()));
    let loaded_by_closure = Rc::clone(&loaded);
    let mut cache = PolicyCache::default();
    let error = run_with_injected_policy(
        &mut cache,
        "model",
        "cuda",
        providers(&["CUDA"]),
        |_| None,
        |_, _| {},
        move |provider| {
            loaded_by_closure.borrow_mut().push(provider.to_string());
            Ok(FakeSession {
                provider: provider.to_string(),
            })
        },
        |_, _, _| Err::<(), _>(RunError::Provider("launch failed".to_string())),
    )
    .unwrap_err();
    assert!(error.contains("CUDA run: launch failed"));
    assert_eq!(loaded.borrow().as_slice(), ["CUDA"]);
}
