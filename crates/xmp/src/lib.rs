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

//! RedLnx - XMP Library
//!
//! XMP sidecar parsing and writing of `crs:` develop adjustments.

mod embedded;
mod identity;
pub mod sidecar_path;
mod xmp_load;
pub mod xmp_parser;
pub mod xmp_writer;

pub use embedded::embedded_packet;
pub use identity::strip_location_properties;
pub use sidecar_path::{
    claim_locked, claim_sidecar, default_sidecar_path, existing_sidecar_path, landing_sidecar,
    photo_of_sidecar, reads_shared_sidecar, resolve_sidecar_path, states_photo,
    writable_sidecar_path,
};
pub use xmp_load::{
    XmpLoadError, XmpLoadState, foreign_sidecar_yields, load_embedded_training_develop, load_xmp,
    load_xmp_over_catalog, metadata_date_unix,
};
pub use xmp_parser::keywords::parse_xmp_keywords_content_checked;
pub use xmp_parser::{
    XmpKeywords, parse_lr_preset, parse_lr_preset_file, parse_xmp, parse_xmp_gps_content,
    parse_xmp_keywords, parse_xmp_keywords_content, saved_render_version,
};
pub use xmp_writer::XmpWriter;
pub use xmp_writer::camera::encode_camera_profile;
pub use xmp_writer::iptc::{IptcFields, apply_iptc_to_packet, read_iptc};
