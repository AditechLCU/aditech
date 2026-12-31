//! SLCAN (LAWICEL) line codec for USB-CAN adapters such as CANable.
//!
//! This module implements the ASCII wire format only — encoding a [`CanFrame`]
//! into an SLCAN command and parsing an incoming line back into a frame. Binding
//! it to a real serial port (open/close, bitrate, timeouts) lands in a later
//! stage; keeping the codec separate lets it be unit-tested with no hardware.

use crate::{CanFrame, TransportError};

/// Common CAN bitrates and their SLCAN setup digit (`Sn`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bitrate {
    B10k,
    B20k,
    B50k,
    B100k,
    B125k,
    B250k,
    B500k,
    B800k,
    B1M,
}

impl Bitrate {
    /// The `Sn` digit SLCAN uses to select this bitrate.
    pub fn code(self) -> char {
        match self {
            Bitrate::B10k => '0',
            Bitrate::B20k => '1',
            Bitrate::B50k => '2',
            Bitrate::B100k => '3',
            Bitrate::B125k => '4',
            Bitrate::B250k => '5',
            Bitrate::B500k => '6',
            Bitrate::B800k => '7',
            Bitrate::B1M => '8',
        }
    }
}

/// The command lines to send, in order, to configure and open the channel.
pub fn open_commands(bitrate: Bitrate) -> Vec<String> {
    vec![
        "C\r".to_string(),                  // make sure it is closed first
        format!("S{}\r", bitrate.code()),   // set bitrate
        "O\r".to_string(),                  // open the channel
    ]
}

/// The command line to close the channel.
pub fn close_command() -> &'static str {
    "C\r"
}

/// Encode a frame as an SLCAN transmit command (including the trailing `\r`).
///
/// Standard IDs use `t<iii><l><data>`, extended IDs use `T<iiiiiiii><l><data>`.
pub fn encode(frame: &CanFrame) -> String {
    let mut s = String::new();
    if frame.ext {
        s.push('T');
        s.push_str(&format!("{:08X}", frame.id & 0x1FFF_FFFF));
    } else {
        s.push('t');
        s.push_str(&format!("{:03X}", frame.id & 0x7FF));
    }
    s.push_str(&format!("{:X}", frame.dlc()));
    for b in frame.data() {
        s.push_str(&format!("{b:02X}"));
    }
    s.push('\r');
    s
}

/// Parse one SLCAN line. Returns `Ok(None)` for lines that are not data frames
/// (status replies, `\r` acknowledgements, the `\x07` error bell).
pub fn parse(line: &str) -> Result<Option<CanFrame>, TransportError> {
    let line = line.trim_end_matches(['\r', '\n']);
    let mut chars = line.chars();
    let kind = match chars.next() {
        Some(c) => c,
        None => return Ok(None),
    };
    let (ext, id_len) = match kind {
        't' => (false, 3),
        'T' => (true, 8),
        // 'r'/'R' are remote frames; we do not use them for diagnostics.
        'r' | 'R' => return Ok(None),
        _ => return Ok(None), // status/ack/other: not a data frame
    };
    let rest = &line[1..];
    if rest.len() < id_len + 1 {
        return Err(TransportError::Framing(format!("SLCAN line too short: {line:?}")));
    }
    let id = u32::from_str_radix(&rest[..id_len], 16)
        .map_err(|_| TransportError::Framing(format!("bad SLCAN id in {line:?}")))?;
    let dlc = u8::from_str_radix(&rest[id_len..id_len + 1], 16)
        .map_err(|_| TransportError::Framing(format!("bad SLCAN dlc in {line:?}")))? as usize;
    if dlc > 8 {
        return Err(TransportError::Framing(format!("SLCAN dlc {dlc} > 8")));
    }
    let data_hex = &rest[id_len + 1..];
    if data_hex.len() < dlc * 2 {
        return Err(TransportError::Framing(format!("SLCAN data shorter than dlc in {line:?}")));
    }
    let mut data = Vec::with_capacity(dlc);
    for i in 0..dlc {
        let byte = u8::from_str_radix(&data_hex[i * 2..i * 2 + 2], 16)
            .map_err(|_| TransportError::Framing(format!("bad SLCAN data byte in {line:?}")))?;
        data.push(byte);
    }
    CanFrame::try_new(id, ext, data).map(Some)
}

/// A live SLCAN USB-CAN adapter over a serial port.
///
/// The ASCII framing is handled by [`encode`]/[`parse`] above; this type adds
/// the serial I/O (open, set bitrate, read lines). It is only meaningfully
/// exercised with real hardware attached.
pub struct SlcanBus {
    port: Box<dyn serialport::SerialPort>,
    buf: String,
    filter: Option<u32>,
}

impl SlcanBus {
    /// Open `path` (e.g. `COM5` or `/dev/ttyACM0`) and bring the channel up at
    /// `bitrate`. `serial_baud` is the USB serial speed (115200 is typical).
    pub fn open(path: &str, serial_baud: u32, bitrate: Bitrate) -> Result<Self, TransportError> {
        let port = serialport::new(path, serial_baud)
            .timeout(std::time::Duration::from_millis(50))
            .open()
            .map_err(|e| TransportError::Io(e.to_string()))?;
        let mut bus = SlcanBus { port, buf: String::new(), filter: None };
        for cmd in open_commands(bitrate) {
            bus.write_line(&cmd)?;
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        Ok(bus)
    }

    fn write_line(&mut self, line: &str) -> Result<(), TransportError> {
        use std::io::Write;
        self.port.write_all(line.as_bytes()).map_err(|e| TransportError::Io(e.to_string()))?;
        self.port.flush().map_err(|e| TransportError::Io(e.to_string()))?;
        Ok(())
    }
}

impl Drop for SlcanBus {
    fn drop(&mut self) {
        let _ = self.write_line(close_command());
    }
}

impl crate::CanBus for SlcanBus {
    fn send(&mut self, frame: &CanFrame) -> Result<(), TransportError> {
        let line = encode(frame);
        self.write_line(&line)
    }

    fn recv(&mut self, timeout: std::time::Duration) -> Result<CanFrame, TransportError> {
        use std::io::Read;
        let deadline = std::time::Instant::now() + timeout;
        let mut chunk = [0u8; 256];
        loop {
            // Drain any complete lines already buffered.
            while let Some(pos) = self.buf.find('\r') {
                let line: String = self.buf.drain(..=pos).collect();
                if let Some(frame) = parse(&line)? {
                    match self.filter {
                        Some(id) if frame.id != id => continue,
                        _ => return Ok(frame),
                    }
                }
            }
            if std::time::Instant::now() >= deadline {
                return Err(TransportError::Timeout);
            }
            match self.port.read(&mut chunk) {
                Ok(0) => {}
                Ok(n) => self.buf.push_str(&String::from_utf8_lossy(&chunk[..n])),
                Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {}
                Err(e) => return Err(TransportError::Io(e.to_string())),
            }
        }
    }

    fn set_filter(&mut self, id: u32) -> Result<(), TransportError> {
        self.filter = Some(id);
        Ok(())
    }

    fn clear(&mut self) -> Result<(), TransportError> {
        self.buf.clear();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_standard_frame() {
        let f = CanFrame::new(0x7E0, [0x02, 0x10, 0x01]);
        assert_eq!(encode(&f), "t7E03021001\r");
    }

    #[test]
    fn encode_extended_frame() {
        let f = CanFrame::try_new(0x18DAF110, true, [0x02, 0x3E, 0x00]).unwrap();
        assert_eq!(encode(&f), "T18DAF1103023E00\r");
    }

    #[test]
    fn round_trip() {
        let f = CanFrame::new(0x7E8, [0x06, 0x41, 0x00, 0xBE, 0x3F, 0xA8, 0x13]);
        let line = encode(&f);
        let back = parse(&line).unwrap().unwrap();
        assert_eq!(back, f);
    }

    #[test]
    fn parse_ignores_status_lines() {
        assert_eq!(parse("\r").unwrap(), None);
        assert_eq!(parse("z\r").unwrap(), None); // tx ack
        assert_eq!(parse("\x07").unwrap(), None); // error bell
    }

    #[test]
    fn parse_rejects_truncated() {
        assert!(parse("t7E0").is_err()); // dlc says 0 but... actually len check
        assert!(parse("t7E03021001").unwrap().is_some());
        assert!(parse("t7E0302").is_err()); // dlc 3 but only 1 byte
    }
}
