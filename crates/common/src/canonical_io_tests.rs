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

#[test]
fn concurrent_writer_cannot_publish_another_writers_payload() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("写真-é.canonical");
    atomic_write_canonical(&target, &payload(0)).unwrap();
    let first = payload(111111);
    let second = payload(2);
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let (resume_tx, resume_rx) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        let target_ref = &target;
        let first_ref = &first;
        let writer = scope.spawn(move || {
            write_protocol_observed(target_ref, first_ref, None, |stage, _| {
                if stage == AbortAfter::TmpSync {
                    ready_tx.send(()).unwrap();
                    resume_rx.recv().unwrap();
                }
                Ok(())
            })
        });
        ready_rx.recv().unwrap();
        let result = write_protocol_observed(&target, &second, None, |stage, _| {
            if stage == AbortAfter::TmpWrite {
                return Err(std::io::Error::other("injected write failure"));
            }
            Ok(())
        });
        assert!(result.is_err());
        resume_tx.send(()).unwrap();
        writer.join().unwrap().unwrap();
    });
    assert_eq!(std::fs::read(&target).unwrap(), first);
}
fn payload(version: u32) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({ "schema": 1, "version": version })).unwrap()
}

fn parse_version(path: &Path) -> u32 {
    let text = std::fs::read_to_string(path).expect("target readable");
    let value: serde_json::Value = serde_json::from_str(&text).expect("target parsable");
    value["version"].as_u64().expect("version field") as u32
}
#[test]
fn crash_at_every_step_keeps_previous_file_parsable() {
    for abort in [
        AbortAfter::TmpWrite,
        AbortAfter::TmpSync,
        AbortAfter::Rename,
    ] {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("doc.canonical");
        atomic_write_canonical(&target, &payload(1)).unwrap();

        write_protocol(&target, &payload(2), Some(abort)).unwrap();
        let version = parse_version(&target);
        match abort {
            AbortAfter::TmpWrite | AbortAfter::TmpSync => {
                assert_eq!(
                    version, 1,
                    "pre-rename crash keeps the old file ({abort:?})"
                );
            }
            AbortAfter::Rename => {
                assert_eq!(version, 2, "post-rename crash keeps the new file");
            }
        }
        // Recovery: the next full write always converges to the new state.
        atomic_write_canonical(&target, &payload(3)).unwrap();
        assert_eq!(parse_version(&target), 3);
    }
}
