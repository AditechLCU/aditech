//! Calibration maps.
//!
//! A map is only ever read through a definition the user supplies (typed in by hand or
//! imported from a TunerPro XDF file), or from a tune file that names its own ([`tune`]). Nothing here guesses where maps are or what they mean.

pub mod expr;
pub mod map;
pub mod tune;
pub mod xdf;

pub use map::{Axis, AxisSource, CellType, Conversion, Limits, MapDef};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Xml(String),
    #[error("{0}")]
    Def(String),
    #[error("the map is outside the file (address {0:#X})")]
    OutOfRange(u64),
    #[error("this map's formula cannot be reversed, so it is read-only")]
    ReadOnly,
}

pub type Result<T> = std::result::Result<T, Error>;
