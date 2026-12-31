//! ISO 15765-2 (ISO-TP) transport over classic CAN.
//!
//! Wraps a [`CanBus`] and turns multi-byte diagnostic payloads into the
//! Single-Frame / First-Frame / Consecutive-Frame / Flow-Control exchange, in
//! both directions. UDS-over-CAN ([`ecu_uds`](../ecu_uds)) is built on this.
//!
//! Scope: classic 8-byte CAN frames, 11-/29-bit addressing, 12-bit lengths for
//! sending (the 2016 escape length is accepted when *receiving*). Firmware
//! larger than one ISO-TP message is moved in blocks by the UDS layer, not here.

use std::time::{Duration, Instant};

use ecu_transport::{CanBus, CanFrame, TransportError};

/// Flow-control status (low nibble of an FC frame).
const FS_CTS: u8 = 0x0;
const FS_WAIT: u8 = 0x1;
const FS_OVERFLOW: u8 = 0x2;

/// Errors specific to the ISO-TP layer.
#[derive(Debug, thiserror::Error)]
pub enum IsoTpError {
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error("payload too large for a single ISO-TP message: {0} bytes")]
    PayloadTooLarge(usize),
    #[error("receiver reported buffer overflow")]
    Overflow,
    #[error("unexpected consecutive-frame sequence: expected {expected:#X}, got {got:#X}")]
    BadSequence { expected: u8, got: u8 },
    #[error("unexpected frame while expecting {0}")]
    UnexpectedFrame(&'static str),
    #[error("too many WAIT flow-control frames")]
    TooManyWaits,
}

/// ISO-TP timing and flow-control configuration.
#[derive(Debug, Clone, Copy)]
pub struct Config {
    /// Byte used to pad frames out to 8 bytes (common values: 0x00, 0xAA, 0xCC).
    pub pad_byte: u8,
    /// Whether to pad every frame to a full 8 bytes.
    pub pad_frames: bool,
    /// Block size we advertise as a receiver (0 = send everything, no more FCs).
    pub rx_block_size: u8,
    /// STmin we advertise as a receiver (0 = as fast as possible).
    pub rx_st_min: u8,
    /// Overall timeout for one transfer.
    pub timeout: Duration,
    /// Max number of WAIT flow-control frames to tolerate before giving up.
    pub max_waits: u32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            pad_byte: 0x00,
            pad_frames: true,
            rx_block_size: 0,
            rx_st_min: 0,
            timeout: Duration::from_millis(2000),
            max_waits: 10,
        }
    }
}

/// An ISO-TP channel bound to a transmit ID (to the ECU) and receive ID (from it).
pub struct IsoTp<'a> {
    bus: &'a mut dyn CanBus,
    tx_id: u32,
    rx_id: u32,
    ext: bool,
    cfg: Config,
}

impl<'a> IsoTp<'a> {
    /// Create a channel. `tx_id` is what the tester sends on, `rx_id` what the
    /// ECU replies on (e.g. 0x7E0 / 0x7E8 for a typical physical OBD address).
    pub fn new(bus: &'a mut dyn CanBus, tx_id: u32, rx_id: u32) -> Self {
        Self { bus, tx_id, rx_id, ext: false, cfg: Config::default() }
    }

    /// Use 29-bit extended addressing.
    pub fn extended(mut self, ext: bool) -> Self {
        self.ext = ext;
        self
    }

    /// Override the default [`Config`].
    pub fn with_config(mut self, cfg: Config) -> Self {
        self.cfg = cfg;
        self
    }

    fn frame(&self, mut data: Vec<u8>) -> Result<CanFrame, TransportError> {
        if self.cfg.pad_frames {
            while data.len() < 8 {
                data.push(self.cfg.pad_byte);
            }
        }
        CanFrame::try_new(self.tx_id, self.ext, data)
    }

    /// Send a complete diagnostic payload.
    pub fn send(&mut self, payload: &[u8]) -> Result<(), IsoTpError> {
        if payload.len() <= 7 {
            // Single Frame: PCI = 0x0<len>
            let mut d = Vec::with_capacity(1 + payload.len());
            d.push(payload.len() as u8);
            d.extend_from_slice(payload);
            self.bus.send(&self.frame(d)?)?;
            return Ok(());
        }
        if payload.len() > 0x0FFF {
            return Err(IsoTpError::PayloadTooLarge(payload.len()));
        }
        // First Frame: PCI = 0x1<len_hi> <len_lo>, then 6 data bytes.
        let len = payload.len();
        let mut ff = Vec::with_capacity(8);
        ff.push(0x10 | ((len >> 8) & 0x0F) as u8);
        ff.push((len & 0xFF) as u8);
        ff.extend_from_slice(&payload[..6]);
        self.bus.send(&self.frame(ff)?)?;

        let mut offset = 6;
        let mut seq: u8 = 1;
        let deadline = Instant::now() + self.cfg.timeout;

        // Wait for the first flow control.
        let (mut block_size, mut st_min) = self.await_flow_control(deadline)?;
        let mut in_block: u8 = 0;

        while offset < len {
            let end = (offset + 7).min(len);
            let mut cf = Vec::with_capacity(8);
            cf.push(0x20 | (seq & 0x0F));
            cf.extend_from_slice(&payload[offset..end]);
            self.bus.send(&self.frame(cf)?)?;
            offset = end;
            seq = seq.wrapping_add(1) & 0x0F;
            // seq nibble wraps 0..15; after 15 comes 0.

            if offset >= len {
                break;
            }
            st_min_delay(st_min);

            if block_size != 0 {
                in_block += 1;
                if in_block == block_size {
                    in_block = 0;
                    let (bs, st) = self.await_flow_control(deadline)?;
                    block_size = bs;
                    st_min = st;
                }
            }
        }
        Ok(())
    }

    fn await_flow_control(&mut self, deadline: Instant) -> Result<(u8, u8), IsoTpError> {
        let mut waits = 0u32;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(IsoTpError::Transport(TransportError::Timeout));
            }
            let f = self.recv_from_ecu(remaining)?;
            let d = f.data();
            if d.is_empty() || (d[0] & 0xF0) != 0x30 {
                return Err(IsoTpError::UnexpectedFrame("flow control"));
            }
            match d[0] & 0x0F {
                FS_CTS => {
                    let bs = *d.get(1).unwrap_or(&0);
                    let st = *d.get(2).unwrap_or(&0);
                    return Ok((bs, st));
                }
                FS_WAIT => {
                    waits += 1;
                    if waits > self.cfg.max_waits {
                        return Err(IsoTpError::TooManyWaits);
                    }
                    continue;
                }
                FS_OVERFLOW => return Err(IsoTpError::Overflow),
                _ => return Err(IsoTpError::UnexpectedFrame("flow control status")),
            }
        }
    }

    /// Receive a complete diagnostic payload.
    pub fn recv(&mut self) -> Result<Vec<u8>, IsoTpError> {
        let deadline = Instant::now() + self.cfg.timeout;
        let first = self.recv_from_ecu(self.cfg.timeout)?;
        let d = first.data();
        if d.is_empty() {
            return Err(IsoTpError::UnexpectedFrame("non-empty frame"));
        }
        match d[0] & 0xF0 {
            0x00 => {
                // Single Frame
                let len = (d[0] & 0x0F) as usize;
                if d.len() < 1 + len {
                    return Err(IsoTpError::Transport(TransportError::Framing(
                        "single frame shorter than declared length".into(),
                    )));
                }
                Ok(d[1..1 + len].to_vec())
            }
            0x10 => {
                // First Frame
                let (total, header) = if (d[0] & 0x0F) == 0 && d[1] == 0 && d.len() >= 6 {
                    // 2016 escape: 12-bit length is zero, FF_DL = next 4 bytes (32-bit)
                    let len = u32::from_be_bytes([d[2], d[3], d[4], d[5]]) as usize;
                    (len, 6)
                } else {
                    let len = (((d[0] & 0x0F) as usize) << 8) | d[1] as usize;
                    (len, 2)
                };
                let mut out = Vec::with_capacity(total);
                out.extend_from_slice(&d[header..]);
                out.truncate(total);

                // Send flow control (CTS) back.
                let fc = vec![0x30, self.cfg.rx_block_size, self.cfg.rx_st_min];
                self.bus.send(&self.frame(fc)?)?;

                let mut expected_seq: u8 = 1;
                let mut in_block: u8 = 0;
                while out.len() < total {
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    if remaining.is_zero() {
                        return Err(IsoTpError::Transport(TransportError::Timeout));
                    }
                    let cf = self.recv_from_ecu(remaining)?;
                    let cd = cf.data();
                    if cd.is_empty() || (cd[0] & 0xF0) != 0x20 {
                        return Err(IsoTpError::UnexpectedFrame("consecutive frame"));
                    }
                    let got = cd[0] & 0x0F;
                    if got != expected_seq {
                        return Err(IsoTpError::BadSequence { expected: expected_seq, got });
                    }
                    let need = total - out.len();
                    let take = need.min(cd.len() - 1);
                    out.extend_from_slice(&cd[1..1 + take]);
                    expected_seq = expected_seq.wrapping_add(1) & 0x0F;

                    // If we advertised a block size, send a fresh CTS after each block.
                    if self.cfg.rx_block_size != 0 && out.len() < total {
                        in_block += 1;
                        if in_block == self.cfg.rx_block_size {
                            in_block = 0;
                            let fc = vec![0x30, self.cfg.rx_block_size, self.cfg.rx_st_min];
                            self.bus.send(&self.frame(fc)?)?;
                        }
                    }
                }
                Ok(out)
            }
            _ => Err(IsoTpError::UnexpectedFrame("single or first frame")),
        }
    }

    /// Receive the next frame addressed to us (filtering on `rx_id`).
    fn recv_from_ecu(&mut self, timeout: Duration) -> Result<CanFrame, IsoTpError> {
        let deadline = Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(IsoTpError::Transport(TransportError::Timeout));
            }
            let f = self.bus.recv(remaining)?;
            if f.id == self.rx_id {
                return Ok(f);
            }
            // Ignore frames for other IDs on a shared bus.
        }
    }
}

/// Delay between consecutive frames per the STmin value (ISO 15765-2).
fn st_min_delay(st_min: u8) {
    let d = match st_min {
        0x00..=0x7F => Duration::from_millis(st_min as u64),
        0xF1..=0xF9 => Duration::from_micros(((st_min - 0xF0) as u64) * 100),
        _ => Duration::from_millis(0),
    };
    if !d.is_zero() {
        std::thread::sleep(d);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ecu_transport::mock::MockCanBus;

    #[test]
    fn single_frame_round_trip() {
        let (mut tester_bus, mut ecu_bus) = MockCanBus::pair();
        // tester sends on 0x7E0, ecu listens there and replies on 0x7E8
        let payload = vec![0x22, 0xF1, 0x90];
        {
            let mut tp = IsoTp::new(&mut tester_bus, 0x7E0, 0x7E8);
            tp.send(&payload).unwrap();
        }
        let mut ecu = IsoTp::new(&mut ecu_bus, 0x7E8, 0x7E0);
        let got = ecu.recv().unwrap();
        assert_eq!(got, payload);
    }

    #[test]
    fn multi_frame_round_trip() {
        // 40-byte payload -> FF + CFs, with flow control.
        let payload: Vec<u8> = (0..40u8).collect();
        let (mut tester_bus, mut ecu_bus) = MockCanBus::pair();

        // Run the ECU receiver on a thread; it sends FC back through the bus.
        let p2 = payload.clone();
        let handle = std::thread::spawn(move || {
            let mut ecu = IsoTp::new(&mut ecu_bus, 0x7E8, 0x7E0);
            let got = ecu.recv().unwrap();
            assert_eq!(got, p2);
        });

        let mut tp = IsoTp::new(&mut tester_bus, 0x7E0, 0x7E8);
        tp.send(&payload).unwrap();
        handle.join().unwrap();
    }

    #[test]
    fn multi_frame_with_block_size() {
        let payload: Vec<u8> = (0..60u8).map(|i| i.wrapping_mul(3)).collect();
        let (mut tester_bus, mut ecu_bus) = MockCanBus::pair();
        let cfg = Config { rx_block_size: 4, rx_st_min: 0, ..Config::default() };

        let handle = std::thread::spawn(move || {
            let mut ecu = IsoTp::new(&mut ecu_bus, 0x7E8, 0x7E0).with_config(cfg);
            ecu.recv().unwrap()
        });

        let mut tp = IsoTp::new(&mut tester_bus, 0x7E0, 0x7E8);
        tp.send(&payload).unwrap();
        let got = handle.join().unwrap();
        assert_eq!(got, payload);
    }

    #[test]
    fn rejects_oversized_single_message() {
        let (mut bus, _e) = MockCanBus::pair();
        let mut tp = IsoTp::new(&mut bus, 0x7E0, 0x7E8);
        assert!(matches!(tp.send(&vec![0u8; 5000]), Err(IsoTpError::PayloadTooLarge(5000))));
    }
}
