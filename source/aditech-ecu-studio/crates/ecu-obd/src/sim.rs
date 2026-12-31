//! A pretend car behind a pretend ELM327, for learning the screens and for tests.
//! Every value it gives is made up; the app labels it "SIMULATED" everywhere.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::transport::Transport;
use crate::Result;

pub struct Simulator {
    out: VecDeque<u8>,
    line: String,
    start: Instant,
    pub dtcs: Vec<(u8, u8)>,
    pending: Vec<(u8, u8)>,
}

impl Default for Simulator {
    fn default() -> Self {
        Simulator { out: VecDeque::new(), line: String::new(), start: Instant::now(), dtcs: vec![(0x03, 0x02), (0x01, 0x71)], pending: vec![(0x04, 0x20)] }
    }
}

impl Simulator {
    fn t(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }

    fn answer(&mut self, cmd: &str) -> String {
        let c = cmd.trim().to_ascii_uppercase().replace(' ', "");
        if let Some(at) = c.strip_prefix("AT") {
            return match at {
                "Z" => "\r\rELM327 v1.5 (SIMULATOR)".into(),
                "RV" => format!("{:.1}V", 12.4 + 1.8 * ((self.t() / 7.0).sin() * 0.5 + 0.5)),
                "DP" => "AUTO, ISO 15765-4 (CAN 11/500)".into(),
                "DPN" => "A6".into(),
                _ => "OK".into(),
            };
        }
        let Some(b) = (0..c.len()).step_by(2).map(|i| c.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok())).collect::<Option<Vec<u8>>>() else {
            return "?".into();
        };
        let hex = |v: &[u8]| v.iter().map(|x| format!("{x:02X}")).collect::<Vec<_>>().join(" ");
        let t = self.t();
        let rpm = 820.0 + 1900.0 * ((t / 3.0).sin() * 0.5 + 0.5);
        let pid_data = |p: u8| -> Option<Vec<u8>> {
            Some(match p {
                0x00 => vec![0xBE, 0x3F, 0xB8, 0x13],
                0x20 => vec![0x80, 0x07, 0x00, 0x01],
                0x40 => vec![0x44, 0x00, 0x00, 0x10],
                0x01 => vec![0x82, 0x07, 0x65, 0x04],
                0x04 => vec![((30.0 + 40.0 * ((t / 3.0).sin() * 0.5 + 0.5)) * 2.55) as u8],
                0x05 => vec![(40.0 + (60.0 + t.min(600.0) / 20.0).min(90.0)) as u8],
                0x06 => vec![(128.0 + 6.0 * (t / 1.3).sin()) as u8],
                0x07 => vec![140],
                0x0B => vec![(35.0 + 40.0 * ((t / 3.0).sin() * 0.5 + 0.5)) as u8],
                0x0C => ((rpm * 4.0) as u16).to_be_bytes().to_vec(),
                0x0D => vec![(40.0 + 20.0 * (t / 9.0).sin()) as u8],
                0x0E => vec![((12.0 + 8.0 * (t / 3.0).sin() + 64.0) * 2.0) as u8],
                0x0F => vec![73],
                0x10 => ((rpm * 0.6) as u16).to_be_bytes().to_vec(),
                0x11 => vec![((15.0 + 30.0 * ((t / 3.0).sin() * 0.5 + 0.5)) * 2.55) as u8],
                0x1F => (t as u16).to_be_bytes().to_vec(),
                0x21 => 154u16.to_be_bytes().to_vec(),
                0x2F => vec![150],
                0x31 => 2300u16.to_be_bytes().to_vec(),
                0x33 => vec![101],
                0x42 => (((13.9 + 0.2 * (t / 5.0).sin()) * 1000.0) as u16).to_be_bytes().to_vec(),
                0x46 => vec![72],
                0x5C => vec![130],
                _ => return None,
            })
        };
        match b.first() {
            Some(0x01) if b.len() == 2 => pid_data(b[1]).map(|d| format!("41 {:02X} {}", b[1], hex(&d))).unwrap_or_else(|| "NO DATA".into()),
            Some(0x02) if b.len() == 3 => match b[1] {
                0x02 => "42 02 00 03 02".into(),
                p => pid_data(p).map(|d| format!("42 {p:02X} 00 {}", hex(&d))).unwrap_or_else(|| "NO DATA".into()),
            },
            Some(m @ (0x03 | 0x07 | 0x0A)) => {
                let list: Vec<(u8, u8)> = match m {
                    0x03 => self.dtcs.clone(),
                    0x07 => self.pending.clone(),
                    _ => vec![],
                };
                let mut v = vec![0x40 | m, list.len() as u8];
                for (a, c) in list {
                    v.extend([a, c]);
                }
                hex(&v)
            }
            Some(0x04) => {
                self.dtcs.clear();
                self.pending.clear();
                "44".into()
            }
            Some(0x09) if b.get(1) == Some(&0x02) => {
                "014\r0: 49 02 01 53 49 4D\r1: 55 4C 41 54 45 44 30\r2: 30 30 30 30 30 31 32".into() // "SIMULATED00000012"
            }
            Some(0x09) if b.get(1) == Some(&0x04) => "013\r0: 49 04 01 53 49 4D\r1: 2D 43 41 4C 49 44 2D\r2: 30 30 31 00 00 00 00".into(),
            _ => "NO DATA".into(),
        }
    }
}

impl Transport for Simulator {
    fn write(&mut self, data: &[u8]) -> Result<()> {
        for &b in data {
            if b == b'\r' {
                let cmd = std::mem::take(&mut self.line);
                let a = if cmd.trim().is_empty() { String::new() } else { self.answer(&cmd) };
                self.out.extend(a.bytes());
                self.out.extend(b"\r\r>");
            } else {
                self.line.push(b as char);
            }
        }
        Ok(())
    }

    fn read_some(&mut self, buf: &mut [u8], wait: Duration) -> Result<usize> {
        if self.out.is_empty() {
            std::thread::sleep(wait.min(Duration::from_millis(5)));
            return Ok(0);
        }
        // answer a little slowly, like a real adapter
        std::thread::sleep(Duration::from_millis(2));
        let n = buf.len().min(self.out.len());
        for (i, b) in self.out.drain(..n).enumerate() {
            buf[i] = b;
        }
        Ok(n)
    }

    fn name(&self) -> String {
        "SIMULATOR".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::elm::DtcKind;
    use crate::{pid, Elm};

    #[test]
    fn whole_session() {
        let mut e = Elm::connect(Box::new(Simulator::default())).unwrap();
        assert!(e.version.contains("ELM327"));
        assert!(e.is_can());
        assert!(e.protocol.contains("15765"));
        let v = e.voltage().unwrap();
        assert!((12.0..15.0).contains(&v));
        let sup = e.supported_pids().unwrap();
        assert!(sup.contains(&0x0C) && sup.contains(&0x42) && sup.contains(&0x5C));
        for p in pid::PIDS {
            if sup.contains(&p.id) {
                e.live(p).unwrap();
            }
        }
        let rpm = e.live(pid::get(0x0C).unwrap()).unwrap();
        assert!((800.0..3000.0).contains(&rpm));
        assert_eq!(e.dtcs(DtcKind::Stored).unwrap(), vec!["P0302", "P0171"]);
        assert_eq!(e.dtcs(DtcKind::Pending).unwrap(), vec!["P0420"]);
        assert!(e.dtcs(DtcKind::Permanent).unwrap().is_empty());
        assert_eq!(e.freeze_dtc().unwrap().as_deref(), Some("P0302"));
        assert_eq!(e.freeze(pid::get(0x05).unwrap()).unwrap(), e.live(pid::get(0x05).unwrap()).unwrap());
        assert!(e.readiness().unwrap().mil_on);
        assert_eq!(e.vin().unwrap(), "SIMULATED00000012");
        assert_eq!(e.calibration_ids().unwrap(), vec!["SIM-CALID-001"]);
        e.clear_dtcs().unwrap();
        assert!(e.dtcs(DtcKind::Stored).unwrap().is_empty());
        assert!(!e.log.is_empty());
        e.close();
    }

    #[test]
    fn not_an_elm() {
        struct Echo(VecDeque<u8>);
        impl Transport for Echo {
            fn write(&mut self, d: &[u8]) -> Result<()> {
                self.0.extend(b"HELLO WORLD\r>");
                let _ = d;
                Ok(())
            }
            fn read_some(&mut self, buf: &mut [u8], _: Duration) -> Result<usize> {
                let n = buf.len().min(self.0.len());
                for (i, b) in self.0.drain(..n).enumerate() {
                    buf[i] = b;
                }
                Ok(n)
            }
            fn name(&self) -> String {
                "echo".into()
            }
        }
        assert!(matches!(Elm::connect(Box::new(Echo(VecDeque::new()))), Err(crate::Error::NotElm(_))));
    }
}
