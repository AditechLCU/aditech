//! Service layer that the UI talks to: it builds a UDS link over the chosen
//! hardware (or the simulator) and exposes a few helpers on top of the raw
//! client. The manufacturer knowledge still comes from an [`ecu_plugin`].

use ecu_isotp::{Config, IsoTp};
use ecu_transport::{slcan::Bitrate, slcan::SlcanBus, CanBus};
use ecu_uds::{DiagChannel, UdsError};

pub mod sim;

pub use sim::UdsSim;

/// Errors from building a link.
#[derive(Debug, thiserror::Error)]
pub enum DiagError {
    #[error("transport error: {0}")]
    Transport(String),
    #[error("uds error: {0}")]
    Uds(#[from] UdsError),
}

/// An owned ISO-TP channel (owns its CAN bus) so it can be held by the worker.
///
/// Each request/response is one ISO-TP transaction; send and recv create a
/// short-lived [`IsoTp`] over the owned bus, which keeps lifetimes simple while
/// the bus lives for the whole session.
pub struct OwnedIsoTp<B: CanBus> {
    bus: B,
    tx: u32,
    rx: u32,
    ext: bool,
    cfg: Config,
}

impl<B: CanBus> OwnedIsoTp<B> {
    pub fn new(bus: B, tx: u32, rx: u32, ext: bool) -> Self {
        Self { bus, tx, rx, ext, cfg: Config::default() }
    }
}

impl<B: CanBus> DiagChannel for OwnedIsoTp<B> {
    fn send(&mut self, data: &[u8]) -> Result<(), UdsError> {
        IsoTp::new(&mut self.bus, self.tx, self.rx)
            .extended(self.ext)
            .with_config(self.cfg)
            .send(data)
            .map_err(|e| UdsError::Transport(e.to_string()))
    }
    fn recv(&mut self) -> Result<Vec<u8>, UdsError> {
        IsoTp::new(&mut self.bus, self.tx, self.rx)
            .extended(self.ext)
            .with_config(self.cfg)
            .recv()
            .map_err(|e| UdsError::Transport(e.to_string()))
    }
}

/// Which link to open.
#[derive(Debug, Clone)]
pub enum LinkKind {
    /// In-process simulated ECU (no hardware).
    Simulator,
    /// SLCAN USB-CAN adapter on a serial port.
    Slcan { path: String, serial_baud: u32, bitrate: Bitrate },
}

/// Open a link and return a boxed UDS channel the worker can own.
pub fn connect(
    kind: &LinkKind,
    tx_id: u32,
    rx_id: u32,
    ext: bool,
) -> Result<Box<dyn DiagChannel + Send>, DiagError> {
    match kind {
        LinkKind::Simulator => Ok(Box::new(UdsSim::new())),
        LinkKind::Slcan { path, serial_baud, bitrate } => {
            let bus = SlcanBus::open(path, *serial_baud, *bitrate)
                .map_err(|e| DiagError::Transport(e.to_string()))?;
            Ok(Box::new(OwnedIsoTp::new(bus, tx_id, rx_id, ext)))
        }
    }
}

/// Convert a 3-byte UDS DTC (code << 8 | failure-type) to a J2012 string like "P0302".
pub fn dtc_to_string(code3: u32) -> String {
    let code2 = (code3 >> 8) as u16;
    let letter = match code2 >> 14 {
        0 => 'P',
        1 => 'C',
        2 => 'B',
        _ => 'U',
    };
    let d2 = (code2 >> 12) & 0x3;
    let d3 = (code2 >> 8) & 0xF;
    let d4 = (code2 >> 4) & 0xF;
    let d5 = code2 & 0xF;
    format!("{letter}{d2}{d3:X}{d4:X}{d5:X}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dtc_strings() {
        assert_eq!(dtc_to_string(0x030200), "P0302");
        assert_eq!(dtc_to_string(0x017100), "P0171");
        assert_eq!(dtc_to_string(0x042000), "P0420");
        assert_eq!(dtc_to_string(0xC07300), "U0073");
    }

    #[test]
    fn simulator_link_works() {
        let mut ch = connect(&LinkKind::Simulator, 0x7E0, 0x7E8, false).unwrap();
        ch.send(&[0x22, 0xF1, 0x90]).unwrap();
        let resp = ch.recv().unwrap();
        assert_eq!(resp[0], 0x62);
    }
}
