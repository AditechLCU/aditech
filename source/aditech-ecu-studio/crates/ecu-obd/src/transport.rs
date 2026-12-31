//! How bytes get to the adapter: serial port (USB and Bluetooth adapters appear as COM ports) or TCP (Wi-Fi adapters).

use std::io::{Read, Write};
use std::time::{Duration, Instant};

use crate::{Error, Result};

pub trait Transport: Send {
    fn write(&mut self, data: &[u8]) -> Result<()>;
    /// Reads whatever is available, waiting at most `wait`.
    fn read_some(&mut self, buf: &mut [u8], wait: Duration) -> Result<usize>;
    /// Description shown to the user.
    fn name(&self) -> String;
}

/// Reads until the ELM prompt '>' arrives. Returns the text before it.
pub fn read_until_prompt(t: &mut dyn Transport, timeout: Duration) -> Result<String> {
    let deadline = Instant::now() + timeout;
    let mut out = Vec::new();
    let mut buf = [0u8; 512];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(Error::Timeout);
        }
        let n = t.read_some(&mut buf, left.min(Duration::from_millis(100)))?;
        out.extend_from_slice(&buf[..n]);
        if let Some(p) = out.iter().position(|b| *b == b'>') {
            out.truncate(p);
            return Ok(String::from_utf8_lossy(&out).replace('\0', ""));
        }
    }
}

pub struct Serial {
    port: Box<dyn serialport::SerialPort>,
    name: String,
}

impl Serial {
    pub fn open(port: &str, baud: u32) -> Result<Serial> {
        let p = serialport::new(port, baud).timeout(Duration::from_millis(50)).open().map_err(|e| Error::Serial(e.to_string()))?;
        Ok(Serial { port: p, name: format!("{port} @ {baud}") })
    }

    /// COM ports Windows knows about (USB and paired Bluetooth adapters).
    pub fn ports() -> Vec<String> {
        serialport::available_ports().map(|v| v.into_iter().map(|p| p.port_name).collect()).unwrap_or_default()
    }
}

impl Transport for Serial {
    fn write(&mut self, data: &[u8]) -> Result<()> {
        self.port.write_all(data)?;
        self.port.flush()?;
        Ok(())
    }

    fn read_some(&mut self, buf: &mut [u8], wait: Duration) -> Result<usize> {
        let _ = self.port.set_timeout(wait.max(Duration::from_millis(1)));
        match self.port.read(buf) {
            Ok(n) => Ok(n),
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => Ok(0),
            Err(e) => Err(e.into()),
        }
    }

    fn name(&self) -> String {
        self.name.clone()
    }
}

pub struct Tcp {
    s: std::net::TcpStream,
    name: String,
}

impl Tcp {
    /// Wi-Fi adapters usually listen on 192.168.0.10:35000.
    pub fn connect(addr: &str) -> Result<Tcp> {
        use std::net::ToSocketAddrs;
        let a = addr.to_socket_addrs()?.next().ok_or_else(|| Error::Serial(format!("bad address {addr}")))?;
        let s = std::net::TcpStream::connect_timeout(&a, Duration::from_secs(5))?;
        s.set_nodelay(true)?;
        Ok(Tcp { s, name: addr.to_string() })
    }
}

impl Transport for Tcp {
    fn write(&mut self, data: &[u8]) -> Result<()> {
        self.s.write_all(data)?;
        Ok(())
    }

    fn read_some(&mut self, buf: &mut [u8], wait: Duration) -> Result<usize> {
        self.s.set_read_timeout(Some(wait.max(Duration::from_millis(1))))?;
        match self.s.read(buf) {
            Ok(0) => Err(Error::Serial("the adapter closed the connection".into())),
            Ok(n) => Ok(n),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => Ok(0),
            Err(e) => Err(e.into()),
        }
    }

    fn name(&self) -> String {
        self.name.clone()
    }
}
