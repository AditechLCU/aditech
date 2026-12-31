//! OBD-II diagnostics through ELM327-compatible adapters.
//!
//! What it does: identify the adapter and protocol, read battery voltage, read stored /
//! pending / permanent trouble codes, clear codes (only when the caller asks), read the
//! VIN and calibration IDs, readiness monitors, live data (mode 01) and freeze frame (mode 02).
//!
//! What it does not do: write or flash anything to an ECU.

pub mod elm;
pub mod pid;
pub mod sim;
pub mod transport;

pub use elm::Elm;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Serial(String),
    #[error("the adapter did not answer in time")]
    Timeout,
    #[error("this does not look like an ELM327 adapter (it answered: {0})")]
    NotElm(String),
    #[error("the car did not answer (check the ignition is ON)")]
    NoData,
    #[error("the adapter could not talk to the car: {0}")]
    Bus(String),
    #[error("unexpected answer: {0}")]
    Unexpected(String),
}

pub type Result<T> = std::result::Result<T, Error>;
