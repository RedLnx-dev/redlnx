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
fn checkpoint_quarantine_preserves_bytes_and_is_idempotent() {
    for bytes in [vec![], vec![0; 7], vec![0; 8]] {
        let root = tempfile::tempdir().unwrap();
        let logical = root.path().join("pg_logical");
        std::fs::create_dir(&logical).unwrap();
        let path = logical.join("replorigin_checkpoint");
        std::fs::write(&path, &bytes).unwrap();
        quarantine_checkpoint(root.path()).unwrap();
        quarantine_checkpoint(root.path()).unwrap();
        assert!(!path.exists());
        let files: Vec<_> = std::fs::read_dir(logical).unwrap().collect();
        assert_eq!(files.len(), 1);
        assert_eq!(
            std::fs::read(files[0].as_ref().unwrap().path()).unwrap(),
            bytes
        );
    }
    let root = tempfile::tempdir().unwrap();
    quarantine_checkpoint(root.path()).unwrap();
    std::fs::create_dir(root.path().join("pg_logical")).unwrap();
    let path = root.path().join("pg_logical/replorigin_checkpoint");
    let bytes = [REPLICATION_STATE_MAGIC.to_ne_bytes(), [0; 4]].concat();
    std::fs::write(&path, &bytes).unwrap();
    quarantine_checkpoint(root.path()).unwrap();
    assert_eq!(std::fs::read(path).unwrap(), bytes);
}
