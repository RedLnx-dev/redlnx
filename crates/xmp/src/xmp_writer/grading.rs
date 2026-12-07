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

//! Import fills absent grading axes; existing canonical metadata always wins.

use super::document::{declare_xmp_namespace, set_simple_property};
use super::{XmpWriter, embedded_seed, keywords::EMPTY_METADATA_PACKET, read_existing_xmp};
use crate::xmp_parser::{XmpImportGrading, parse_import_grading};
use redlnx_common::{PhotoStyleError, Result, canonical_io::CanonicalWriteGuard};

impl XmpWriter {
    /// Seed an absent destination with the source packet, then fill missing
    /// axes under the caller's canonical lock. No develop defaults are created.
    pub fn write_import_grading_locked(
        &self,
        guard: &CanonicalWriteGuard,
        source_content: Option<&str>,
        rating: Option<i8>,
        label: Option<&str>,
    ) -> Result<Option<XmpImportGrading>> {
        let original = read_existing_xmp(guard.path())?;
        if original.is_none() && source_content.is_none() && rating.is_none() && label.is_none() {
            return Ok(None);
        }
        let embedded = (original.is_none() && source_content.is_none())
            .then(|| embedded_seed(guard.path()))
            .flatten();
        let content = original
            .as_deref()
            .or(source_content)
            .or(embedded.as_deref())
            .unwrap_or(EMPTY_METADATA_PACKET);
        let current = parse_import_grading(content).map_err(PhotoStyleError::XmpParse)?;
        let rating = rating.filter(|_| !current.rating_present);
        let label = label.filter(|_| !current.label_present);
        if rating.is_some_and(|rating| !(0..=5).contains(&rating)) {
            return Err(PhotoStyleError::Validation("invalid import rating".into()));
        }
        let mut updated = content.to_string();
        if rating.is_some() || label.is_some() {
            if current.description.is_none() {
                return Err(PhotoStyleError::XmpParse(
                    "XMP has no primary RDF description".into(),
                ));
            }
            // The attribute form every other grading write uses.
            updated = declare_xmp_namespace(&updated);
            if let Some(rating) = rating {
                updated = set_simple_property(&updated, "xmp:Rating", &rating.to_string());
            }
            if let Some(label) = label {
                updated = set_simple_property(&updated, "xmp:Label", label);
            }
        }
        let grading = parse_import_grading(&updated).map_err(PhotoStyleError::XmpParse)?;
        // External editors do not share the process-local canonical lock.
        if read_existing_xmp(guard.path())? != original {
            return Err(PhotoStyleError::Validation("stale import sidecar".into()));
        }
        // A packet the import adds nothing to stays in the photo alone.
        if original.as_deref().or(embedded.as_deref()) != Some(updated.as_str()) {
            redlnx_common::canonical_io::atomic_write_canonical(guard.path(), updated.as_bytes())
                .map_err(PhotoStyleError::Io)?;
        }
        Ok(Some(grading))
    }
}
