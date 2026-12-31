//! In-memory CAN bus for tests and offline development.
//!
//! [`MockCanBus::pair`] returns two endpoints wired together: a frame sent on
//! one is received on the other. This lets the ISO-TP and UDS crates be tested
//! against a simulated ECU without any hardware.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

use crate::{CanBus, CanFrame, TransportError};

/// One endpoint of a connected mock bus pair.
pub struct MockCanBus {
    tx: Sender<CanFrame>,
    rx: Receiver<CanFrame>,
    filter: Option<u32>,
}

impl MockCanBus {
    /// Create two endpoints connected to each other.
    pub fn pair() -> (MockCanBus, MockCanBus) {
        let (tx_a, rx_b) = channel();
        let (tx_b, rx_a) = channel();
        (
            MockCanBus { tx: tx_a, rx: rx_a, filter: None },
            MockCanBus { tx: tx_b, rx: rx_b, filter: None },
        )
    }
}

impl CanBus for MockCanBus {
    fn send(&mut self, frame: &CanFrame) -> Result<(), TransportError> {
        self.tx.send(frame.clone()).map_err(|_| TransportError::Closed)
    }

    fn recv(&mut self, timeout: Duration) -> Result<CanFrame, TransportError> {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            let frame = match self.rx.recv_timeout(remaining) {
                Ok(f) => f,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => return Err(TransportError::Timeout),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Err(TransportError::Closed),
            };
            match self.filter {
                Some(id) if frame.id != id => continue, // filtered out, keep waiting
                _ => return Ok(frame),
            }
        }
    }

    fn set_filter(&mut self, id: u32) -> Result<(), TransportError> {
        self.filter = Some(id);
        Ok(())
    }

    fn clear(&mut self) -> Result<(), TransportError> {
        while self.rx.try_recv().is_ok() {}
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_cross_the_pair() {
        let (mut a, mut b) = MockCanBus::pair();
        a.send(&CanFrame::new(0x7E0, [0x01, 0x02])).unwrap();
        let got = b.recv(Duration::from_millis(50)).unwrap();
        assert_eq!(got.id, 0x7E0);
        assert_eq!(got.data(), &[0x01, 0x02]);
    }

    #[test]
    fn timeout_when_silent() {
        let (_a, mut b) = MockCanBus::pair();
        assert!(matches!(b.recv(Duration::from_millis(5)), Err(TransportError::Timeout)));
    }

    #[test]
    fn filter_drops_other_ids() {
        let (mut a, mut b) = MockCanBus::pair();
        b.set_filter(0x7E8).unwrap();
        a.send(&CanFrame::new(0x123, [0xAA])).unwrap();
        a.send(&CanFrame::new(0x7E8, [0xBB])).unwrap();
        let got = b.recv(Duration::from_millis(50)).unwrap();
        assert_eq!(got.id, 0x7E8);
        assert_eq!(got.data(), &[0xBB]);
    }
}
