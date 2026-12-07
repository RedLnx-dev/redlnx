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

//! Identity of the decoded source behind persisted mask geometry.
//!
//! The first fingerprint reads the whole file. It is cached per session and
//! computed off the cache lock, so readers on the develop path never wait for
//! a hash in progress and never touch the filesystem.

use std::path::Path;
use std::sync::{Arc, Mutex};

#[derive(Clone, PartialEq, Eq)]
struct SourceStamp {
    len: u64,
    modified: std::time::SystemTime,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
}

fn source_stamp(photo: &Path) -> Result<SourceStamp, String> {
    let metadata = std::fs::metadata(photo).map_err(|error| error.to_string())?;
    Ok(SourceStamp {
        len: metadata.len(),
        modified: metadata.modified().map_err(|error| error.to_string())?,
        #[cfg(unix)]
        identity: {
            use std::os::unix::fs::MetadataExt;
            (
                metadata.dev(),
                metadata.ino(),
                metadata.ctime(),
                metadata.ctime_nsec(),
            )
        },
    })
}

#[derive(Default)]
pub struct MaskSourceIdentity {
    known: Mutex<Option<(SourceStamp, String)>>,
    hashing: Mutex<()>,
}

pub type MaskSourceFingerprint = Arc<MaskSourceIdentity>;

const SOURCE_CHANGED: &str = "mask source changed since decode; reopen the photo";

impl MaskSourceIdentity {
    /// Stamp the source as decoded; the content hash follows on first use.
    pub fn for_decoded(photo: &Path) -> Result<MaskSourceFingerprint, String> {
        Ok(Arc::new(Self {
            known: Mutex::new(Some((source_stamp(photo)?, String::new()))),
            hashing: Mutex::new(()),
        }))
    }

    /// The cached tagged fingerprint, without filesystem access.
    pub fn cached(&self) -> Option<String> {
        self.known
            .lock()
            .ok()?
            .as_ref()
            .map(|(_, fingerprint)| fingerprint.clone())
            .filter(|fingerprint| !fingerprint.is_empty())
    }

    pub fn validate(&self, photo: &Path) -> Result<(), String> {
        let current = source_stamp(photo)?;
        if self
            .known
            .lock()
            .map_err(|_| "mask source fingerprint lock poisoned")?
            .as_ref()
            .is_some_and(|(previous, _)| previous != &current)
        {
            return Err(SOURCE_CHANGED.into());
        }
        Ok(())
    }

    /// Tagged content fingerprint of the decoded source. The first call reads
    /// the whole file: never call it with the manual-edit session lock held.
    pub fn fingerprint(&self, photo: &Path) -> Result<String, String> {
        let current = source_stamp(photo)?;
        let check = |known: &Option<(SourceStamp, String)>| match known {
            Some((previous, _)) if previous != &current => Err(SOURCE_CHANGED.to_string()),
            Some((_, fingerprint)) if !fingerprint.is_empty() => Ok(Some(fingerprint.clone())),
            _ => Ok(None),
        };
        let poisoned = || "mask source fingerprint lock poisoned".to_string();
        if let Some(fingerprint) = check(&*self.known.lock().map_err(|_| poisoned())?)? {
            return Ok(fingerprint);
        }
        let _hashing = self.hashing.lock().map_err(|_| poisoned())?;
        if let Some(fingerprint) = check(&*self.known.lock().map_err(|_| poisoned())?)? {
            return Ok(fingerprint);
        }
        let fingerprint = redlnx_core::content_identity::fingerprint_file_tagged(photo)
            .map_err(|error| format!("mask source fingerprint failed: {error}"))?;
        if source_stamp(photo)? != current {
            return Err("mask source changed while reading its fingerprint".into());
        }
        let mut known = self.known.lock().map_err(|_| poisoned())?;
        check(&known)?;
        *known = Some((current, fingerprint.clone()));
        Ok(fingerprint)
    }
}
