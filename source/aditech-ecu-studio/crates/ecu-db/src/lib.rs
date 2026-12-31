//! Aditech ECU Database.
//!
//! * [`discover`] finds resources in a repository and records what they are.
//! * [`license`] decides what may be done with each file. Every resource has its own
//!   license record; a repository's software license is never assumed to cover OEM
//!   firmware, calibrations or third-party definitions.
//! * [`parsers`] reads each file format, [`rules`] adds ECU-maker knowledge. Both can be
//!   extended with JSON plugins that contain only patterns, never code.
//! * [`db`] stores everything in SQLite and keeps working without a network.

pub mod checkout;
pub mod db;
pub mod discover;
pub mod github;
pub mod license;
pub mod model;
pub mod parsers;
pub mod rules;
pub mod seed;

pub use db::Db;
pub use license::State as LicenseState;
pub use model::*;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Db(#[from] rusqlite::Error),
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    #[error("cannot read this file: {0}")]
    Parse(String),
    /// The server cannot be reached; the local database still works.
    #[error("no connection: {0}")]
    Offline(String),
    #[error("not found at the source (removed, renamed or private)")]
    NotFound,
    /// Seconds until GitHub accepts requests again, if it said so.
    #[error("GitHub request limit reached")]
    RateLimited(Option<u64>),
    #[error("server answered {0}")]
    Http(u16),
    #[error("refused: license state is \"{}\"", .0.id())]
    LicenseRefused(LicenseState),
    #[error("the license terms must be accepted first")]
    NeedsAcceptance(LicenseState),
    #[error("the downloaded file is not the one that was indexed")]
    IntegrityMismatch,
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, Error>;
