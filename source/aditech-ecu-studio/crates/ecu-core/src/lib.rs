//! Core file engine of Aditech ECU Studio.
//!
//! Everything here works on files only: no vehicle, adapter or network is needed.
//! An [`image::Image`] is the flat memory picture of an ECU file (BIN, Intel HEX or
//! Motorola S-record); the other modules hash, compare, search and checksum it.

pub mod checksum;
pub mod compare;
pub mod formats;
pub mod hash;
pub mod image;
pub mod search;
pub mod strings;

pub use image::{Format, Image, Segment};

/// Errors from reading or writing ECU files.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("line {line}: {msg}")]
    Parse { line: usize, msg: String },
    #[error("the file is empty")]
    Empty,
    #[error("the memory range is too large ({0} bytes); ECU files are at most 64 MB")]
    TooLarge(u64),
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, Error>;
