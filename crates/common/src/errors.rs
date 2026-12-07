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

//! Error types for the RedLnx system.

use thiserror::Error;

/// The main error type for all RedLnx operations.
#[derive(Error, Debug)]
pub enum PhotoStyleError {
    /// I/O errors (file operations, network, etc.)
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// XMP parsing errors.
    #[error("XMP parsing error: {0}")]
    XmpParse(String),

    /// RAW image decoding errors.
    #[error("RAW decoding error: {0}")]
    RawDecode(String),

    /// Model inference errors.
    #[error("Model inference error: {0}")]
    Inference(String),

    /// Training errors.
    #[error("Training error: {0}")]
    Training(String),

    /// Configuration errors.
    #[error("Configuration error: {0}")]
    Config(String),

    /// Validation errors.
    #[error("Validation error: {0}")]
    Validation(String),

    /// Not found errors.
    #[error("Not found: {0}")]
    NotFound(String),
}

/// Result type alias for PhotoStyleError.
pub type Result<T> = std::result::Result<T, PhotoStyleError>;

/// Convert anyhow::Error to PhotoStyleError.
impl From<anyhow::Error> for PhotoStyleError {
    fn from(e: anyhow::Error) -> Self {
        PhotoStyleError::Config(e.to_string())
    }
}
