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
fn verified_copy_never_commits_wrong_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.jpg");
    let target = dir.path().join("target.jpg");
    std::fs::write(&source, b"source bytes").unwrap();
    let fingerprint = fingerprint_file(&source).unwrap();

    let (_, copied_fingerprint) = copy_verified(&source, &target, None).unwrap();
    assert_eq!(copied_fingerprint, fingerprint);
    assert_eq!(std::fs::read(&target).unwrap(), b"source bytes");

    let bad_target = dir.path().join("bad.jpg");
    std::fs::write(&source, b"changed after preflight").unwrap();
    assert!(copy_verified(&source, &bad_target, Some(&fingerprint)).is_err());
    assert!(!bad_target.exists());
}

/// A transfer killed mid-copy leaves a `.redlnx-part` of unknown length. The
/// retry has to restart it and publish the whole file, and it must not
/// produce a second copy when the target is already complete.
#[test]
fn a_killed_transfer_restarts_from_its_orphan_and_never_copies_twice() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("DSC_0001.NEF");
    let target = dir.path().join("archive").join("DSC_0001.NEF");
    std::fs::write(&source, vec![7u8; 4096]).unwrap();
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    let orphan = target.with_file_name(".DSC_0001.NEF.redlnx-part");
    std::fs::write(&orphan, vec![7u8; 1000]).unwrap();

    let (bytes, _) = copy_verified(&source, &target, None).unwrap();

    assert_eq!(bytes, 4096, "the retry published a partial file");
    assert_eq!(std::fs::read(&target).unwrap(), vec![7u8; 4096]);
    assert!(!orphan.exists(), "the orphan part file survived the retry");

    let inode_before = std::fs::metadata(&target).unwrap().len();
    copy_verified(&source, &target, None).unwrap();
    assert_eq!(std::fs::metadata(&target).unwrap().len(), inode_before);
    let entries: Vec<_> = std::fs::read_dir(target.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(entries.len(), 1, "a second copy was made: {entries:?}");
}
