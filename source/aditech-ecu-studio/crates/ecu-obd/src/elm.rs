//! The ELM327 command protocol.

use std::time::Duration;

use crate::pid;
use crate::transport::{read_until_prompt, Transport};
use crate::{Error, Result};

/// A connected adapter.
pub struct Elm {
    t: Box<dyn Transport>,
    pub version: String,
    /// protocol description, e.g. "ISO 15765-4 (CAN 11/500)"
    pub protocol: String,
    can: bool,
    /// every command and answer, for the session log
    pub log: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DtcKind {
    /// mode 03: confirmed codes that turn on the warning light
    Stored,
    /// mode 07: seen once, not confirmed yet
    Pending,
    /// mode 0A: cannot be cleared by a scan tool; the ECU clears them itself after it re-tests
    Permanent,
}

fn hex_line(l: &str) -> Option<Vec<u8>> {
    let c: String = l.chars().filter(|c| !c.is_whitespace()).collect();
    if c.is_empty() || c.len() % 2 != 0 || !c.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some((0..c.len()).step_by(2).map(|i| u8::from_str_radix(&c[i..i + 2], 16).unwrap()).collect())
}

/// Turns the adapter's text into one byte list per answering ECU.
/// Handles multi-frame CAN answers ("0: 49 02 01 …", "1: …").
pub fn frames(text: &str) -> Result<Vec<Vec<u8>>> {
    let mut out: Vec<Vec<u8>> = vec![];
    let mut multi: Option<Vec<u8>> = None;
    for raw in text.split(['\r', '\n']) {
        let l = raw.trim();
        if l.is_empty() || l.starts_with("SEARCHING") || l == "OK" {
            continue;
        }
        let up = l.to_ascii_uppercase();
        if up.contains("NO DATA") {
            return Err(Error::NoData);
        }
        for bad in ["UNABLE TO CONNECT", "CAN ERROR", "BUS ERROR", "BUS INIT", "BUFFER FULL", "FB ERROR", "DATA ERROR", "STOPPED", "ERROR"] {
            if up.contains(bad) {
                if bad == "BUS INIT" && up.ends_with("OK") {
                    break;
                }
                return Err(Error::Bus(l.to_string()));
            }
        }
        if up == "?" {
            return Err(Error::Unexpected("?".into()));
        }
        if let Some((n, rest)) = l.split_once(':') {
            if n.trim().len() <= 2 && n.trim().chars().all(|c| c.is_ascii_hexdigit()) {
                multi.get_or_insert_with(Vec::new).extend(hex_line(rest).unwrap_or_default());
                continue;
            }
        }
        // the byte count line before a multi-frame answer ("014")
        if l.len() == 3 && l.chars().all(|c| c.is_ascii_hexdigit()) {
            if let Some(m) = multi.take() {
                out.push(m);
            }
            multi = Some(vec![]);
            continue;
        }
        if let Some(b) = hex_line(l) {
            out.push(b);
        }
    }
    if let Some(m) = multi {
        if !m.is_empty() {
            out.push(m);
        }
    }
    if out.is_empty() {
        return Err(Error::NoData);
    }
    Ok(out)
}

impl Elm {
    /// Resets and sets up the adapter, then finds the car's protocol.
    pub fn connect(t: Box<dyn Transport>) -> Result<Elm> {
        let mut e = Elm { t, version: String::new(), protocol: String::new(), can: false, log: vec![] };
        // wake up and clear anything half-typed
        let _ = e.t.write(b"\r");
        let _ = read_until_prompt(e.t.as_mut(), Duration::from_millis(800));
        let z = e.cmd("ATZ", Duration::from_secs(4))?;
        let id = z.lines().map(str::trim).find(|l| l.to_ascii_uppercase().contains("ELM") || l.to_ascii_uppercase().contains("STN") || l.to_ascii_uppercase().contains("OBD")).map(str::to_string);
        let Some(id) = id else {
            return Err(Error::NotElm(z.trim().chars().take(60).collect()));
        };
        e.version = id;
        for c in ["ATE0", "ATL0", "ATS1", "ATH0", "ATAT1", "ATSP0"] {
            e.cmd(c, Duration::from_secs(2))?;
        }
        // first request makes the adapter search for the protocol (can take ~10 s)
        e.request(0x01, &[0x00], Duration::from_secs(15))?;
        e.protocol = e.cmd("ATDP", Duration::from_secs(2))?.trim().trim_start_matches("AUTO,").trim().to_string();
        let n = e.cmd("ATDPN", Duration::from_secs(2))?;
        let n = n.trim().trim_start_matches('A');
        e.can = matches!(n, "6" | "7" | "8" | "9" | "A" | "B" | "C");
        Ok(e)
    }

    pub fn adapter(&self) -> String {
        self.t.name()
    }

    pub fn is_can(&self) -> bool {
        self.can
    }

    fn cmd(&mut self, c: &str, timeout: Duration) -> Result<String> {
        self.t.write(format!("{c}\r").as_bytes())?;
        let r = read_until_prompt(self.t.as_mut(), timeout)?;
        // some clones echo even with ATE0
        let r = r.trim_start().strip_prefix(c).map(str::to_string).unwrap_or(r);
        self.log.push(format!("> {c}"));
        self.log.push(format!("< {}", r.trim().replace(['\r', '\n'], " | ")));
        if self.log.len() > 2000 {
            self.log.drain(..500);
        }
        Ok(r)
    }

    /// Sends one OBD request; returns each ECU's answer with the mode/PID echo removed.
    pub fn request(&mut self, mode: u8, args: &[u8], timeout: Duration) -> Result<Vec<Vec<u8>>> {
        let mut c = format!("{mode:02X}");
        for a in args {
            c.push_str(&format!("{a:02X}"));
        }
        let text = self.cmd(&c, timeout)?;
        let answer = 0x40 | mode;
        let mut out = vec![];
        for f in frames(&text)? {
            if f.first() == Some(&0x7F) {
                continue; // negative response from one ECU
            }
            if f.first() != Some(&answer) {
                continue;
            }
            let skip = 1 + args.len().min(match mode {
                0x01 | 0x09 => 1,
                0x02 => 2,
                _ => 0,
            });
            out.push(f.get(skip..).unwrap_or(&[]).to_vec());
        }
        if out.is_empty() {
            return Err(Error::NoData);
        }
        Ok(out)
    }

    /// Battery voltage measured by the adapter at the OBD socket.
    pub fn voltage(&mut self) -> Result<f64> {
        let r = self.cmd("ATRV", Duration::from_secs(2))?;
        r.trim().trim_end_matches(['V', 'v']).trim().parse().map_err(|_| Error::Unexpected(r))
    }

    /// Mode 01 PIDs the car supports.
    pub fn supported_pids(&mut self) -> Result<Vec<u8>> {
        let mut all = vec![];
        let mut base = 0u8;
        loop {
            let Ok(ans) = self.request(0x01, &[base], Duration::from_secs(3)) else { break };
            let bits = ans.iter().fold([0u8; 4], |mut acc, a| {
                for (i, b) in a.iter().take(4).enumerate() {
                    acc[i] |= b;
                }
                acc
            });
            let s = pid::supported(base, &bits);
            let next = base.wrapping_add(0x20);
            let more = s.contains(&next);
            all.extend(s.into_iter().filter(|p| p % 0x20 != 0));
            if !more || base >= 0xC0 {
                break;
            }
            base = next;
        }
        Ok(all)
    }

    /// Reads one live value.
    pub fn live(&mut self, p: &pid::Pid) -> Result<f64> {
        let ans = self.request(0x01, &[p.id], Duration::from_secs(2))?;
        p.value(&ans[0]).ok_or_else(|| Error::Unexpected(format!("PID {:02X}: short answer", p.id)))
    }

    /// Freeze frame (mode 02, frame 0) for one PID.
    pub fn freeze(&mut self, p: &pid::Pid) -> Result<f64> {
        let ans = self.request(0x02, &[p.id, 0x00], Duration::from_secs(2))?;
        p.value(&ans[0]).ok_or(Error::NoData)
    }

    /// The code that caused the freeze frame.
    pub fn freeze_dtc(&mut self) -> Result<Option<String>> {
        let ans = self.request(0x02, &[0x02, 0x00], Duration::from_secs(2))?;
        Ok(ans[0].get(..2).filter(|b| b != &[0, 0]).map(|b| ecu_dtc::from_bytes(b[0], b[1])))
    }

    pub fn readiness(&mut self) -> Result<pid::Readiness> {
        let ans = self.request(0x01, &[0x01], Duration::from_secs(2))?;
        pid::readiness(&ans[0]).ok_or(Error::NoData)
    }

    /// Trouble codes of one kind from every ECU that answers.
    pub fn dtcs(&mut self, kind: DtcKind) -> Result<Vec<String>> {
        let mode = match kind {
            DtcKind::Stored => 0x03,
            DtcKind::Pending => 0x07,
            DtcKind::Permanent => 0x0A,
        };
        let ans = match self.request(mode, &[], Duration::from_secs(5)) {
            Ok(a) => a,
            Err(Error::NoData) => return Ok(vec![]),
            Err(e) => return Err(e),
        };
        let mut out: Vec<String> = vec![];
        for a in ans {
            // on CAN the first byte is the number of codes
            let body = if self.can && a.len() % 2 == 1 { &a[1..] } else { &a[..] };
            for p in body.chunks(2) {
                if p.len() == 2 && (p[0], p[1]) != (0, 0) {
                    let c = ecu_dtc::from_bytes(p[0], p[1]);
                    if !out.contains(&c) {
                        out.push(c);
                    }
                }
            }
        }
        Ok(out)
    }

    /// Mode 04: clears codes, freeze frame and readiness. Only call after the user confirmed.
    pub fn clear_dtcs(&mut self) -> Result<()> {
        let text = self.cmd("04", Duration::from_secs(5))?;
        let f = frames(&text)?;
        if f.iter().any(|b| b.first() == Some(&0x44)) {
            Ok(())
        } else {
            Err(Error::Unexpected(text.trim().to_string()))
        }
    }

    fn info_text(&mut self, pid: u8) -> Result<Vec<String>> {
        let ans = self.request(0x09, &[pid], Duration::from_secs(4))?;
        Ok(ans
            .iter()
            .map(|a| {
                // first byte is the number of data items
                let b = if a.len() > 1 { &a[1..] } else { &a[..] };
                b.iter().filter(|c| c.is_ascii_graphic()).map(|c| *c as char).collect::<String>()
            })
            .filter(|s| !s.is_empty())
            .collect())
    }

    /// Vehicle Identification Number.
    pub fn vin(&mut self) -> Result<String> {
        let v = self.info_text(0x02)?;
        v.into_iter().map(|s| if s.len() > 17 { s[s.len() - 17..].to_string() } else { s }).find(|s| s.len() == 17).ok_or(Error::NoData)
    }

    /// Calibration IDs (software numbers) of the ECUs that answer.
    pub fn calibration_ids(&mut self) -> Result<Vec<String>> {
        self.info_text(0x04)
    }

    /// ECU names (where the car supports it).
    pub fn ecu_names(&mut self) -> Result<Vec<String>> {
        self.info_text(0x0A)
    }

    /// Closes the session politely.
    pub fn close(mut self) {
        let _ = self.cmd("ATPC", Duration::from_millis(500));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_parsing() {
        assert_eq!(frames("SEARCHING...\r41 0C 1A F8 \r\r").unwrap(), vec![vec![0x41, 0x0C, 0x1A, 0xF8]]);
        let vin = "014\r0: 49 02 01 31 44 34\r1: 47 50 30 30 52 35 35\r2: 42 31 32 33 34 35 36\r";
        let f = frames(vin).unwrap();
        assert_eq!(f.len(), 1);
        assert_eq!(&f[0][..3], &[0x49, 0x02, 0x01]);
        assert_eq!(f[0].len(), 20);
        assert!(matches!(frames("NO DATA"), Err(Error::NoData)));
        assert!(matches!(frames("UNABLE TO CONNECT"), Err(Error::Bus(_))));
        assert_eq!(frames("BUS INIT: ...OK\r41 00 BE 1F A8 13").unwrap().len(), 1);
        assert_eq!(frames("43 01 33 00 00 00 00\r43 01 71 00 00 00 00").unwrap().len(), 2);
    }
}
