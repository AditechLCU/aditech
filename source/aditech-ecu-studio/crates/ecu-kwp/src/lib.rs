//! ISO 14230 (KWP2000) message framing and a thin K-Line client.
//!
//! The message codec (header + length + checksum) is fully implemented and
//! unit-tested here. Binding it to real K-Line timing needs hardware that
//! exposes a [`KLine`](ecu_transport::KLine); that path is exercised in a later
//! stage. This crate contains no manufacturer-specific data.

use std::time::Duration;

use ecu_transport::{KLine, KLineInit, TransportError};

/// Header addressing mode (the two most-significant bits of the format byte).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Addressing {
    /// No target/source address bytes in the header.
    None,
    /// Physical addressing (target + source present).
    Physical,
    /// Functional addressing (target + source present).
    Functional,
}

impl Addressing {
    fn bits(self) -> u8 {
        match self {
            Addressing::None => 0x00,
            Addressing::Physical => 0x80,
            Addressing::Functional => 0xC0,
        }
    }
    fn from_fmt(fmt: u8) -> Self {
        match fmt & 0xC0 {
            0x80 => Addressing::Physical,
            0xC0 => Addressing::Functional,
            _ => Addressing::None,
        }
    }
}

/// A decoded KWP2000 message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub addressing: Addressing,
    pub target: u8,
    pub source: u8,
    /// Service id + parameters.
    pub data: Vec<u8>,
}

/// Errors from the KWP layer.
#[derive(Debug, thiserror::Error)]
pub enum KwpError {
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error("message too long: {0} bytes")]
    TooLong(usize),
    #[error("truncated message")]
    Truncated,
    #[error("bad checksum: expected {expected:#04X}, got {got:#04X}")]
    BadChecksum { expected: u8, got: u8 },
    #[error("empty data")]
    Empty,
}

impl Message {
    /// Build a physically-addressed message.
    pub fn physical(target: u8, source: u8, data: impl Into<Vec<u8>>) -> Self {
        Self { addressing: Addressing::Physical, target, source, data: data.into() }
    }

    /// Encode to bytes: format [target source] [length] data checksum.
    pub fn encode(&self) -> Result<Vec<u8>, KwpError> {
        let len = self.data.len();
        if len > 255 {
            return Err(KwpError::TooLong(len));
        }
        let mut out = Vec::with_capacity(len + 4);
        let embed = (1..=63).contains(&len);
        out.push(self.addressing.bits() | if embed { len as u8 } else { 0 });
        if self.addressing != Addressing::None {
            out.push(self.target);
            out.push(self.source);
        }
        if !embed {
            out.push(len as u8); // separate length byte (len == 0 or len > 63)
        }
        out.extend_from_slice(&self.data);
        out.push(checksum(&out));
        Ok(out)
    }

    /// Decode one message from a byte buffer, verifying the checksum.
    pub fn decode(buf: &[u8]) -> Result<Message, KwpError> {
        if buf.len() < 2 {
            return Err(KwpError::Truncated);
        }
        let fmt = buf[0];
        let addressing = Addressing::from_fmt(fmt);
        let mut idx = 1;
        let (target, source) = if addressing != Addressing::None {
            if buf.len() < idx + 2 {
                return Err(KwpError::Truncated);
            }
            let t = buf[idx];
            let s = buf[idx + 1];
            idx += 2;
            (t, s)
        } else {
            (0, 0)
        };
        let len = if (fmt & 0x3F) != 0 {
            (fmt & 0x3F) as usize
        } else {
            if buf.len() < idx + 1 {
                return Err(KwpError::Truncated);
            }
            let l = buf[idx] as usize;
            idx += 1;
            l
        };
        if buf.len() < idx + len + 1 {
            return Err(KwpError::Truncated);
        }
        let data = buf[idx..idx + len].to_vec();
        let got_cs = buf[idx + len];
        let expected = checksum(&buf[..idx + len]);
        if got_cs != expected {
            return Err(KwpError::BadChecksum { expected, got: got_cs });
        }
        Ok(Message { addressing, target, source, data })
    }
}

/// KWP2000 running sum checksum (all header + data bytes, mod 256).
pub fn checksum(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0u8, |acc, &b| acc.wrapping_add(b))
}

/// A minimal KWP2000 client over a K-Line transport.
///
/// `tester` and `ecu` are the source/target addresses. The read side depends on
/// real K-Line timing, so this is intended for use with hardware; the framing it
/// relies on is covered by this crate's tests.
pub struct KwpClient<L: KLine> {
    link: L,
    ecu: u8,
    tester: u8,
    read_timeout: Duration,
}

impl<L: KLine> KwpClient<L> {
    pub fn new(link: L, ecu: u8, tester: u8) -> Self {
        Self { link, ecu, tester, read_timeout: Duration::from_millis(1000) }
    }

    /// Wake the ECU (fast init by default) and return the key bytes.
    pub fn start(&mut self, mode: KLineInit) -> Result<Vec<u8>, KwpError> {
        Ok(self.link.init(mode)?)
    }

    /// Send a service request (SID + params) and return the response data.
    pub fn request(&mut self, data: &[u8]) -> Result<Vec<u8>, KwpError> {
        if data.is_empty() {
            return Err(KwpError::Empty);
        }
        let msg = Message::physical(self.ecu, self.tester, data.to_vec());
        self.link.write_bytes(&msg.encode()?)?;
        let raw = self.link.read_bytes(260, self.read_timeout)?;
        let resp = Message::decode(&raw)?;
        Ok(resp.data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physical_round_trip() {
        let msg = Message::physical(0x10, 0xF1, vec![0x21, 0x01]);
        let bytes = msg.encode().unwrap();
        // Fmt=0x82 (physical, len 2), target 0x10, source 0xF1, data 21 01, cs
        assert_eq!(&bytes[..5], &[0x82, 0x10, 0xF1, 0x21, 0x01]);
        let back = Message::decode(&bytes).unwrap();
        assert_eq!(back, msg);
    }

    #[test]
    fn no_address_round_trip() {
        let msg = Message { addressing: Addressing::None, target: 0, source: 0, data: vec![0x3E] };
        let bytes = msg.encode().unwrap();
        assert_eq!(bytes[0], 0x01); // len embedded, no address
        assert_eq!(Message::decode(&bytes).unwrap(), msg);
    }

    #[test]
    fn long_message_uses_length_byte() {
        let data: Vec<u8> = (0..100u8).collect();
        let msg = Message::physical(0x10, 0xF1, data.clone());
        let bytes = msg.encode().unwrap();
        // Fmt low 6 bits == 0 -> separate length byte after address
        assert_eq!(bytes[0] & 0x3F, 0);
        assert_eq!(bytes[3], 100); // length byte
        assert_eq!(Message::decode(&bytes).unwrap().data, data);
    }

    #[test]
    fn bad_checksum_detected() {
        let mut bytes = Message::physical(0x10, 0xF1, vec![0x21, 0x01]).encode().unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 0xFF;
        assert!(matches!(Message::decode(&bytes), Err(KwpError::BadChecksum { .. })));
    }

    #[test]
    fn truncated_detected() {
        assert!(matches!(Message::decode(&[0x82, 0x10]), Err(KwpError::Truncated)));
    }
}
