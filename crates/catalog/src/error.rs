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

use thiserror::Error;
use uuid::Uuid;

#[derive(Error, Debug)]
pub enum CatalogError {
    #[error("postgres lifecycle error: {0}")]
    Lifecycle(#[from] postgresql_embedded::Error),

    #[error("sql error: {0}")]
    Sqlx(#[from] sqlx::Error),

    #[error("migration error: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),

    #[error("import target store is not empty: {0} assets already present")]
    ImportTargetNotEmpty(i64),

    #[error("lrcat read error: {0}")]
    LrcatRead(String),

    #[error(
        "Lightroom history requires explicit confirmation: {steps} steps, {stored_bytes} source bytes"
    )]
    HistoryConfirmationRequired { steps: u64, stored_bytes: u64 },

    #[error("catalog io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("collection file json error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("invalid cull data for asset {asset_id}: {reason}")]
    CullData { asset_id: Uuid, reason: String },

    #[error("invalid input: {0}")]
    Invalid(String),

    #[error("file operation failed: {0}")]
    FileOp(String),

    #[error("the catalog is open in another RedLnx: {0}")]
    Busy(String),

    #[error("the catalog belongs to another user account: {0}")]
    ForeignOwner(String),

    /// A program of the PostgreSQL shipped with the app cannot be read:
    /// removed or refused by security software, or a damaged install.
    #[error("cannot read {}: {source}", .path.display())]
    Server {
        path: std::path::PathBuf,
        source: std::io::Error,
    },
}

impl CatalogError {
    /// The store holds a migration this build does not know: a newer RedLnx
    /// migrated it, so reopening it with this build cannot succeed.
    pub fn is_newer_schema(&self) -> bool {
        matches!(
            self,
            Self::Migrate(sqlx::migrate::MigrateError::VersionMissing(_))
        )
    }

    /// Another process holds the catalog: a second RedLnx on the same folder.
    pub fn is_busy(&self) -> bool {
        matches!(self, Self::Busy(_))
    }

    /// Another user account of this computer owns the catalog's database.
    pub fn is_foreign_owner(&self) -> bool {
        matches!(self, Self::ForeignOwner(_))
    }

    /// The catalog server's own programs cannot be read (see [`Self::Server`]).
    pub fn is_server_unreadable(&self) -> bool {
        matches!(self, Self::Server { .. })
    }

    /// The catalog's disk has no room for the open, or for the copy a schema
    /// upgrade keeps first.
    pub fn is_out_of_space(&self) -> bool {
        matches!(self, Self::Io(error) if error.kind() == std::io::ErrorKind::StorageFull)
    }
}

pub type Result<T> = std::result::Result<T, CatalogError>;

impl From<CatalogError> for redlnx_common::PhotoStyleError {
    fn from(error: CatalogError) -> Self {
        redlnx_common::PhotoStyleError::Config(format!("catalog: {error}"))
    }
}
