//! Aditech ECU Studio — Hardware Abstraction Layer (HAL).
//!
//! Defines the transport traits the protocol stack (ISO-TP, UDS, KWP2000)
//! talks to, plus a small set of adapters. The protocol crates never touch a
//! real device directly: they only see [`CanBus`] / [`KLine`], so swapping
//! hardware (SLCAN USB-CAN, J2534 pass-thru, SocketCAN, a mock) changes nothing
//! above this layer.
//!
//! This crate contains **no vehicle- or manufacturer-specific knowledge**.

use std::time::Duration;

pub mod mock;
pub mod slcan;

/// A classic CAN 2.0 data frame (up to 8 data bytes).
///
/// CAN-FD is intentionally out of scope for now; the type can grow a `fd` flag
/// and a larger buffer later without changing the traits below.
#[derive(Clone, PartialEq, Eq)]
pub struct CanFrame {
    /// Arbitration ID (11-bit standard or 29-bit extended).
    pub id: u32,
    /// `true` for a 29-bit extended identifier.
    pub ext: bool,
    /// Payload, 0..=8 bytes.
    data: Vec<u8>,
}

impl CanFrame {
    /// Build a standard (11-bit) frame. Panics if `data` is longer than 8 bytes;
    /// use [`CanFrame::try_new`] to handle that case.
    pub fn new(id: u32, data: impl Into<Vec<u8>>) -> Self {
        Self::try_new(id, false, data).expect("CAN frame data must be <= 8 bytes")
    }

    /// Build a frame, returning an error if the payload exceeds 8 bytes.
    pub fn try_new(id: u32, ext: bool, data: impl Into<Vec<u8>>) -> Result<Self, TransportError> {
        let data = data.into();
        if data.len() > 8 {
            return Err(TransportError::FrameTooLong(data.len()));
        }
        Ok(Self { id, ext, data })
    }

    /// The payload bytes.
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// Data length code (number of payload bytes).
    pub fn dlc(&self) -> usize {
        self.data.len()
    }
}

impl std::fmt::Debug for CanFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let hex: String = self.data.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ");
        write!(
            f,
            "CanFrame {{ id: {:#X}{}, data: [{}] }}",
            self.id,
            if self.ext { " ext" } else { "" },
            hex
        )
    }
}

/// Errors from the transport layer.
#[derive(Debug, thiserror::Error)]
pub enum TransportError {
    #[error("CAN frame payload too long: {0} bytes (max 8)")]
    FrameTooLong(usize),
    #[error("timed out waiting for a frame")]
    Timeout,
    #[error("the transport link is closed")]
    Closed,
    #[error("I/O error: {0}")]
    Io(String),
    #[error("protocol framing error: {0}")]
    Framing(String),
    #[error("feature not supported by this adapter: {0}")]
    Unsupported(&'static str),
}

/// A raw CAN bus: send and receive individual frames.
///
/// Implemented by SLCAN, J2534, SocketCAN and the in-memory [`mock::MockCanBus`].
/// ISO-TP (and therefore UDS over CAN) is built on top of this trait.
pub trait CanBus {
    /// Transmit one frame.
    fn send(&mut self, frame: &CanFrame) -> Result<(), TransportError>;

    /// Receive one frame, waiting up to `timeout`. Returns
    /// [`TransportError::Timeout`] if none arrives in time.
    fn recv(&mut self, timeout: Duration) -> Result<CanFrame, TransportError>;

    /// Restrict received frames to a single ID (best-effort; adapters that
    /// cannot filter in hardware may filter in software or ignore this).
    fn set_filter(&mut self, _id: u32) -> Result<(), TransportError> {
        Ok(())
    }

    /// Drop any buffered inbound frames.
    fn clear(&mut self) -> Result<(), TransportError> {
        Ok(())
    }
}

/// Initialisation mode for a K-Line link (ISO 9141-2 / ISO 14230).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KLineInit {
    /// Classic 5-baud address init.
    FiveBaud { address: u8 },
    /// ISO 14230 fast init (wake-up pulse).
    Fast,
}

/// A byte-oriented K-Line (single-wire) link, used by KWP2000 / ISO 9141.
///
/// Raw K-Line timing needs real hardware (an interface that bit-bangs or an
/// adapter that exposes it); the [`crate::slcan`] and J2534 adapters surface it
/// where supported.
pub trait KLine {
    /// Perform the wake-up / address init sequence and return the key bytes.
    fn init(&mut self, mode: KLineInit) -> Result<Vec<u8>, TransportError>;
    /// Write raw bytes to the line.
    fn write_bytes(&mut self, bytes: &[u8]) -> Result<(), TransportError>;
    /// Read up to `max` bytes, waiting up to `timeout`.
    fn read_bytes(&mut self, max: usize, timeout: Duration) -> Result<Vec<u8>, TransportError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_rejects_long_payload() {
        assert!(CanFrame::try_new(0x7E0, false, vec![0u8; 9]).is_err());
        assert!(CanFrame::try_new(0x7E0, false, vec![0u8; 8]).is_ok());
    }

    #[test]
    fn frame_reports_dlc() {
        let f = CanFrame::new(0x7E0, [0x02, 0x10, 0x01]);
        assert_eq!(f.dlc(), 3);
        assert_eq!(f.data(), &[0x02, 0x10, 0x01]);
        assert!(!f.ext);
    }
}
