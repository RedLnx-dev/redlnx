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

#[derive(Clone, Copy, Debug, PartialEq)]
enum FakeSession {
    BrokenEp,
    Cpu,
}

#[test]
fn run_failure_downgrades_once_and_keeps_cpu_session() {
    let mut session = Some(FakeSession::BrokenEp);
    let mut downgrade_attempted = false;
    let mut cpu_loads = 0;
    let mut runs = 0;

    let first = run_with_one_cpu_downgrade(
        &mut session,
        &mut downgrade_attempted,
        |_| true,
        |active| {
            runs += 1;
            match active {
                FakeSession::BrokenEp => Err("ep run failed"),
                FakeSession::Cpu => Ok(42),
            }
        },
        |_| {
            cpu_loads += 1;
            Ok::<_, &str>(FakeSession::Cpu)
        },
    )
    .expect("CPU retry should succeed");

    assert_eq!(first.value, 42);
    assert!(first.downgraded);
    assert_eq!(session, Some(FakeSession::Cpu));
    assert_eq!(cpu_loads, 1);
    assert_eq!(runs, 2);

    let second = run_with_one_cpu_downgrade(
        &mut session,
        &mut downgrade_attempted,
        |_| true,
        |_| Ok::<_, &str>(84),
        |_| {
            cpu_loads += 1;
            Ok::<_, &str>(FakeSession::Cpu)
        },
    )
    .expect("cached CPU session should serve later runs");

    assert_eq!(second.value, 84);
    assert!(!second.downgraded);
    assert_eq!(cpu_loads, 1);
}

#[test]
fn releases_failed_provider_before_constructing_cpu_and_survives_load_failure() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    struct TrackedSession(Arc<AtomicBool>);
    impl Drop for TrackedSession {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }
    let dropped = Arc::new(AtomicBool::new(false));
    let mut session = Some(TrackedSession(dropped.clone()));
    let mut attempted = false;
    let result = run_with_one_cpu_downgrade(
        &mut session,
        &mut attempted,
        |_| true,
        |_| Err::<(), _>("GPU failed"),
        |_| {
            assert!(
                dropped.load(Ordering::SeqCst),
                "GPU allocations overlap CPU load"
            );
            Err::<TrackedSession, _>("CPU load failed")
        },
    );
    assert!(matches!(result, Err(RunWithFallbackError::Load { .. })));
    assert!(session.is_none());
    let retry = run_with_one_cpu_downgrade(
        &mut session,
        &mut attempted,
        |_| true,
        |_| Ok::<_, &str>(()),
        |_| -> std::result::Result<TrackedSession, &str> {
            unreachable!("failed recovery must not reload in a loop")
        },
    );
    assert!(matches!(
        retry,
        Err(RunWithFallbackError::<&str, &str>::Unavailable)
    ));
}
