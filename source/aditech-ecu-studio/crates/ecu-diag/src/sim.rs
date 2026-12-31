//! A full in-process UDS ECU simulator.
//!
//! It answers the services the app uses — session control, security access,
//! read/write data by identifier, read/clear DTCs, routine control, I/O control
//! and the download sequence — so the whole stack (plugin → UDS → ECU) can be
//! demonstrated and tested with no hardware. It matches [`ecu_plugin::demo_plugin`].
//!
//! Everything it returns is clearly simulated data.

use ecu_uds::{DiagChannel, UdsError};

/// Simulated ECU state, usable directly as a [`DiagChannel`].
pub struct UdsSim {
    session: u8,
    last_seed: [u8; 4],
    unlocked: bool,
    dtcs: Vec<(u32, u8)>,
    written: Vec<u8>,
    /// Size announced by the last RequestDownload.
    expected: Option<usize>,
    pending: Option<Vec<u8>>,
}

impl Default for UdsSim {
    fn default() -> Self {
        Self::new()
    }
}

impl UdsSim {
    pub fn new() -> Self {
        Self {
            session: 0x01,
            last_seed: [0x11, 0x22, 0x33, 0x44],
            unlocked: false,
            // P0302 confirmed, P0171 confirmed, P0420 pending (3-byte DTC + status)
            dtcs: vec![(0x030200, 0x2F), (0x017100, 0x2F), (0x042000, 0x08)],
            written: Vec::new(),
            expected: None,
            pending: None,
        }
    }

    /// The expected key for the demo security scheme: (seed as u32 rotl 8) xor 0x1234ABCD.
    fn expected_key(&self) -> [u8; 4] {
        let s = u32::from_be_bytes(self.last_seed);
        (s.rotate_left(8) ^ 0x1234_ABCD).to_be_bytes()
    }

    fn handle(&mut self, req: &[u8]) -> Vec<u8> {
        if req.is_empty() {
            return vec![0x7F, 0x00, 0x13];
        }
        match req[0] {
            0x10 => {
                self.session = *req.get(1).unwrap_or(&1);
                vec![0x50, self.session, 0x00, 0x32, 0x01, 0xF4]
            }
            0x11 => {
                self.unlocked = false;
                self.session = 0x01;
                vec![0x51, *req.get(1).unwrap_or(&1)]
            }
            0x3E => vec![0x7E, 0x00],
            0x27 => {
                let level = *req.get(1).unwrap_or(&0);
                if level % 2 == 1 {
                    // request seed
                    if self.unlocked {
                        vec![0x67, level, 0, 0, 0, 0]
                    } else {
                        let mut r = vec![0x67, level];
                        r.extend_from_slice(&self.last_seed);
                        r
                    }
                } else {
                    // send key
                    let key = &req[2..];
                    if key == self.expected_key() {
                        self.unlocked = true;
                        vec![0x67, level]
                    } else {
                        vec![0x7F, 0x27, 0x35] // invalid key
                    }
                }
            }
            0x22 => {
                let did = ((*req.get(1).unwrap_or(&0) as u16) << 8) | *req.get(2).unwrap_or(&0) as u16;
                let mut r = vec![0x62, (did >> 8) as u8, (did & 0xFF) as u8];
                match did {
                    0xF190 => r.extend_from_slice(b"ADITECHSIM0000001"),
                    0xF195 => r.extend_from_slice(b"SIM-SW-2026.12"),
                    0x0105 => r.push(0x5A), // coolant raw 90 -> 50C
                    0x1A01 => r.push(0x01), // immobilizer: learned/armed, comms OK
                    _ => return vec![0x7F, 0x22, 0x31], // request out of range
                }
                r
            }
            0x2E => {
                vec![0x6E, *req.get(1).unwrap_or(&0), *req.get(2).unwrap_or(&0)]
            }
            0x19 => {
                // reportDTCByStatusMask
                let mut r = vec![0x59, 0x02, 0xFF];
                for (code, status) in &self.dtcs {
                    r.push((code >> 16) as u8);
                    r.push((code >> 8) as u8);
                    r.push(*code as u8);
                    r.push(*status);
                }
                r
            }
            0x14 => {
                self.dtcs.clear();
                vec![0x54]
            }
            0x31 => {
                // routine control: positive, echo control + routine id
                let mut r = vec![0x71, *req.get(1).unwrap_or(&1), *req.get(2).unwrap_or(&0), *req.get(3).unwrap_or(&0)];
                // routineStatusRecord: 0x00 = OK. The verify routine (0x0202) reports
                // 0x01 unless a complete download was received.
                let verify = req.get(2..4) == Some(&[0x02, 0x02][..]);
                let bad = verify && self.expected != Some(self.written.len());
                r.push(bad as u8);
                r
            }
            0x2F => {
                vec![0x6F, *req.get(1).unwrap_or(&0), *req.get(2).unwrap_or(&0), *req.get(3).unwrap_or(&0)]
            }
            0x34 => {
                if !self.unlocked {
                    return vec![0x7F, 0x34, 0x33]; // security access denied
                }
                self.written.clear();
                // [0x34, format, size_len << 4 | addr_len, address.., size..]
                let lens = *req.get(2).unwrap_or(&0);
                let at = 3 + (lens & 0x0F) as usize;
                self.expected = req
                    .get(at..at + (lens >> 4) as usize)
                    .map(|s| s.iter().fold(0usize, |a, b| (a << 8) | *b as usize));
                vec![0x74, 0x20, 0x00, 0x12] // max block length 18
            }
            0x36 => {
                self.written.extend_from_slice(&req[2..]);
                vec![0x76, *req.get(1).unwrap_or(&0)]
            }
            0x37 => vec![0x77],
            other => vec![0x7F, other, 0x11], // service not supported
        }
    }

    /// Bytes received during the last download (for tests/inspection).
    pub fn written(&self) -> &[u8] {
        &self.written
    }
}

impl DiagChannel for UdsSim {
    fn send(&mut self, data: &[u8]) -> Result<(), UdsError> {
        let resp = self.handle(data);
        self.pending = Some(resp);
        Ok(())
    }
    fn recv(&mut self) -> Result<Vec<u8>, UdsError> {
        self.pending.take().ok_or_else(|| UdsError::Transport("simulator: no pending response".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ecu_uds::UdsClient;

    #[test]
    fn identify_and_dtcs() {
        let mut uds = UdsClient::new(UdsSim::new());
        assert_eq!(&uds.read_data_by_id(0xF190).unwrap(), b"ADITECHSIM0000001");
        let dtcs = uds.read_dtcs_by_status_mask(0xFF).unwrap();
        assert_eq!(dtcs.len(), 3);
        assert_eq!(dtcs[0].code, 0x030200);
        uds.clear_diagnostic_information(0xFFFFFF).unwrap();
        assert!(uds.read_dtcs_by_status_mask(0xFF).unwrap().is_empty());
    }

    #[test]
    fn security_then_download() {
        use ecu_plugin::demo_plugin;
        let p = demo_plugin();
        let prov = p.ecus[0].security_provider();
        let mut uds = UdsClient::new(UdsSim::new());
        uds.diagnostic_session(0x02).unwrap();
        // download before unlock is denied
        assert!(uds.request_download(0, &[0, 0, 0, 0], &[0, 0, 0, 16]).is_err());
        uds.security_access(0x01, &prov).unwrap();
        let max = uds.request_download(0, &[0, 0, 0, 0], &[0, 0, 0, 16]).unwrap();
        assert_eq!(max, 18);
        uds.transfer_data(1, &[1, 2, 3, 4]).unwrap();
        assert_eq!(uds.channel_mut().written(), &[1, 2, 3, 4]);
    }

    #[test]
    fn verify_routine_reports_an_incomplete_download() {
        use ecu_plugin::demo_plugin;
        let prov = demo_plugin().ecus[0].security_provider();
        let mut uds = UdsClient::new(UdsSim::new());
        uds.security_access(0x01, &prov).unwrap();
        uds.request_download(0, &[0, 0, 0, 0], &[0, 0, 0, 4]).unwrap();
        uds.transfer_data(1, &[1, 2]).unwrap();
        assert_eq!(uds.routine_control(0x01, 0x0202, &[]).unwrap()[4..], [0x01]);
        uds.transfer_data(2, &[3, 4]).unwrap();
        assert_eq!(uds.routine_control(0x01, 0x0202, &[]).unwrap()[4..], [0x00]);
    }
}
