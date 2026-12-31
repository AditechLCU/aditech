//! ISO 14229 (UDS) diagnostic client.
//!
//! Transport-agnostic: it talks to anything implementing [`DiagChannel`], so the
//! same client works over ISO-TP/CAN ([`ecu_isotp`]) or a K-Line KWP2000 link.
//! It contains **no manufacturer data** — security-access keys come from a
//! [`SecurityAlgorithm`] that a plugin supplies, never from this crate.
//!
//! Negative responses are decoded to typed [`Nrc`] values, and the
//! `responsePending` (0x78) flow is handled transparently.

use std::collections::VecDeque;

pub mod service {
    //! UDS service identifiers (request SIDs).
    pub const DIAGNOSTIC_SESSION_CONTROL: u8 = 0x10;
    pub const ECU_RESET: u8 = 0x11;
    pub const CLEAR_DIAGNOSTIC_INFORMATION: u8 = 0x14;
    pub const READ_DTC_INFORMATION: u8 = 0x19;
    pub const READ_DATA_BY_IDENTIFIER: u8 = 0x22;
    pub const SECURITY_ACCESS: u8 = 0x27;
    pub const WRITE_DATA_BY_IDENTIFIER: u8 = 0x2E;
    pub const INPUT_OUTPUT_CONTROL_BY_IDENTIFIER: u8 = 0x2F;
    pub const ROUTINE_CONTROL: u8 = 0x31;
    pub const REQUEST_DOWNLOAD: u8 = 0x34;
    pub const TRANSFER_DATA: u8 = 0x36;
    pub const REQUEST_TRANSFER_EXIT: u8 = 0x37;
    pub const TESTER_PRESENT: u8 = 0x3E;
}

/// Positive-response offset added to the request SID.
const POSITIVE: u8 = 0x40;
/// Negative response service id.
const NEGATIVE: u8 = 0x7F;

/// Common diagnostic session types (sub-function of service 0x10).
pub mod session {
    pub const DEFAULT: u8 = 0x01;
    pub const PROGRAMMING: u8 = 0x02;
    pub const EXTENDED: u8 = 0x03;
    pub const SAFETY_SYSTEM: u8 = 0x04;
}

/// Routine control sub-functions (service 0x31).
pub mod routine {
    pub const START: u8 = 0x01;
    pub const STOP: u8 = 0x02;
    pub const REQUEST_RESULTS: u8 = 0x03;
}

/// Decoded UDS negative response codes (a useful subset; others pass through raw).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nrc {
    GeneralReject,
    ServiceNotSupported,
    SubFunctionNotSupported,
    IncorrectMessageLengthOrInvalidFormat,
    ConditionsNotCorrect,
    RequestSequenceError,
    RequestOutOfRange,
    SecurityAccessDenied,
    InvalidKey,
    ExceededNumberOfAttempts,
    RequiredTimeDelayNotExpired,
    ResponsePending,
    Other(u8),
}

impl Nrc {
    fn from_code(code: u8) -> Self {
        match code {
            0x10 => Nrc::GeneralReject,
            0x11 => Nrc::ServiceNotSupported,
            0x12 => Nrc::SubFunctionNotSupported,
            0x13 => Nrc::IncorrectMessageLengthOrInvalidFormat,
            0x22 => Nrc::ConditionsNotCorrect,
            0x24 => Nrc::RequestSequenceError,
            0x31 => Nrc::RequestOutOfRange,
            0x33 => Nrc::SecurityAccessDenied,
            0x35 => Nrc::InvalidKey,
            0x36 => Nrc::ExceededNumberOfAttempts,
            0x37 => Nrc::RequiredTimeDelayNotExpired,
            0x78 => Nrc::ResponsePending,
            other => Nrc::Other(other),
        }
    }

    /// Human description (English; the UI maps to Thai from its own tables).
    pub fn describe(&self) -> &'static str {
        match self {
            Nrc::GeneralReject => "general reject",
            Nrc::ServiceNotSupported => "service not supported",
            Nrc::SubFunctionNotSupported => "sub-function not supported",
            Nrc::IncorrectMessageLengthOrInvalidFormat => "incorrect length or format",
            Nrc::ConditionsNotCorrect => "conditions not correct",
            Nrc::RequestSequenceError => "request sequence error",
            Nrc::RequestOutOfRange => "request out of range",
            Nrc::SecurityAccessDenied => "security access denied",
            Nrc::InvalidKey => "invalid key",
            Nrc::ExceededNumberOfAttempts => "exceeded number of attempts",
            Nrc::RequiredTimeDelayNotExpired => "required time delay not expired",
            Nrc::ResponsePending => "response pending",
            Nrc::Other(_) => "manufacturer-specific / reserved",
        }
    }
}

/// Errors from the UDS client.
#[derive(Debug, thiserror::Error)]
pub enum UdsError {
    #[error("transport error: {0}")]
    Transport(String),
    #[error("negative response to service {service:#04X}: {nrc:?} ({code:#04X})")]
    Negative { service: u8, nrc: Nrc, code: u8 },
    #[error("unexpected response: {0}")]
    Unexpected(String),
    #[error("empty response")]
    Empty,
    #[error("too many response-pending replies")]
    TooManyPending,
}

/// A bidirectional diagnostic message channel (one request → one response).
///
/// `send` queues a request payload (service id + data); `recv` returns the next
/// complete response payload. Keeping them separate lets the UDS layer handle
/// the `responsePending` flow (read again without re-sending).
pub trait DiagChannel {
    fn send(&mut self, data: &[u8]) -> Result<(), UdsError>;
    fn recv(&mut self) -> Result<Vec<u8>, UdsError>;
}

/// Computes a security-access key from a seed. **Supplied by a plugin** — this
/// crate ships no key algorithms.
pub trait SecurityAlgorithm {
    fn compute_key(&self, level: u8, seed: &[u8]) -> Vec<u8>;
}

/// A single decoded diagnostic trouble code and its status byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DtcRecord {
    /// 3-byte DTC packed into the low 24 bits (e.g. 0x010203).
    pub code: u32,
    /// Status-of-DTC byte (ISO 14229 bit meanings).
    pub status: u8,
}

/// The UDS client.
pub struct UdsClient<C: DiagChannel> {
    ch: C,
    /// Max `responsePending` (0x78) replies to wait through before erroring.
    pub max_pending: u32,
}

impl<C: DiagChannel> UdsClient<C> {
    pub fn new(ch: C) -> Self {
        Self { ch, max_pending: 30 }
    }

    /// Send a request and return the positive-response payload (SID byte and
    /// echoed sub-function included, exactly as received).
    pub fn request(&mut self, req: &[u8]) -> Result<Vec<u8>, UdsError> {
        let sid = *req.first().ok_or(UdsError::Empty)?;
        self.ch.send(req)?;
        let mut pending = 0u32;
        loop {
            let resp = self.ch.recv()?;
            let first = *resp.first().ok_or(UdsError::Empty)?;
            if first == NEGATIVE {
                let svc = *resp.get(1).unwrap_or(&0);
                let code = *resp.get(2).unwrap_or(&0);
                let nrc = Nrc::from_code(code);
                if nrc == Nrc::ResponsePending {
                    pending += 1;
                    if pending > self.max_pending {
                        return Err(UdsError::TooManyPending);
                    }
                    continue; // wait for the real response
                }
                return Err(UdsError::Negative { service: svc, nrc, code });
            }
            if first != sid + POSITIVE {
                return Err(UdsError::Unexpected(format!(
                    "expected positive response {:#04X}, got {:#04X}",
                    sid + POSITIVE,
                    first
                )));
            }
            return Ok(resp);
        }
    }

    /// 0x10 DiagnosticSessionControl.
    pub fn diagnostic_session(&mut self, session: u8) -> Result<Vec<u8>, UdsError> {
        self.request(&[service::DIAGNOSTIC_SESSION_CONTROL, session])
    }

    /// 0x11 ECUReset.
    pub fn ecu_reset(&mut self, reset_type: u8) -> Result<Vec<u8>, UdsError> {
        self.request(&[service::ECU_RESET, reset_type])
    }

    /// 0x3E TesterPresent (suppress positive response bit not set).
    pub fn tester_present(&mut self) -> Result<Vec<u8>, UdsError> {
        self.request(&[service::TESTER_PRESENT, 0x00])
    }

    /// 0x27 request seed for an odd security level; returns the seed bytes.
    pub fn security_request_seed(&mut self, level: u8) -> Result<Vec<u8>, UdsError> {
        let resp = self.request(&[service::SECURITY_ACCESS, level])?;
        Ok(resp.get(2..).unwrap_or(&[]).to_vec())
    }

    /// 0x27 send key for an even security level.
    pub fn security_send_key(&mut self, level: u8, key: &[u8]) -> Result<Vec<u8>, UdsError> {
        let mut req = vec![service::SECURITY_ACCESS, level];
        req.extend_from_slice(key);
        self.request(&req)
    }

    /// Full security access: request seed at `level` (odd), compute the key with
    /// `algo`, and send it at `level + 1` (even). A zero seed means already
    /// unlocked, which is accepted.
    pub fn security_access(
        &mut self,
        level: u8,
        algo: &dyn SecurityAlgorithm,
    ) -> Result<(), UdsError> {
        let seed = self.security_request_seed(level)?;
        if seed.iter().all(|&b| b == 0) {
            return Ok(()); // already unlocked
        }
        let key = algo.compute_key(level, &seed);
        self.security_send_key(level + 1, &key)?;
        Ok(())
    }

    /// 0x22 ReadDataByIdentifier; returns the data bytes after the echoed DID.
    pub fn read_data_by_id(&mut self, did: u16) -> Result<Vec<u8>, UdsError> {
        let resp = self.request(&[
            service::READ_DATA_BY_IDENTIFIER,
            (did >> 8) as u8,
            (did & 0xFF) as u8,
        ])?;
        // resp = [0x62, did_hi, did_lo, data...]
        Ok(resp.get(3..).unwrap_or(&[]).to_vec())
    }

    /// 0x2E WriteDataByIdentifier.
    pub fn write_data_by_id(&mut self, did: u16, data: &[u8]) -> Result<(), UdsError> {
        let mut req = vec![
            service::WRITE_DATA_BY_IDENTIFIER,
            (did >> 8) as u8,
            (did & 0xFF) as u8,
        ];
        req.extend_from_slice(data);
        self.request(&req)?;
        Ok(())
    }

    /// 0x14 ClearDiagnosticInformation for a 3-byte group (0xFFFFFF = all).
    pub fn clear_diagnostic_information(&mut self, group: u32) -> Result<(), UdsError> {
        self.request(&[
            service::CLEAR_DIAGNOSTIC_INFORMATION,
            ((group >> 16) & 0xFF) as u8,
            ((group >> 8) & 0xFF) as u8,
            (group & 0xFF) as u8,
        ])?;
        Ok(())
    }

    /// 0x19 0x02 reportDTCByStatusMask; returns decoded DTC records.
    pub fn read_dtcs_by_status_mask(&mut self, mask: u8) -> Result<Vec<DtcRecord>, UdsError> {
        let resp = self.request(&[service::READ_DTC_INFORMATION, 0x02, mask])?;
        // resp = [0x59, 0x02, availabilityMask, (d1,d2,d3,status)*]
        let body = resp.get(3..).unwrap_or(&[]);
        let mut out = Vec::new();
        for chunk in body.chunks_exact(4) {
            out.push(DtcRecord {
                code: ((chunk[0] as u32) << 16) | ((chunk[1] as u32) << 8) | chunk[2] as u32,
                status: chunk[3],
            });
        }
        Ok(out)
    }

    /// 0x31 RoutineControl. `control` is start/stop/requestResults.
    pub fn routine_control(
        &mut self,
        control: u8,
        routine_id: u16,
        data: &[u8],
    ) -> Result<Vec<u8>, UdsError> {
        let mut req = vec![
            service::ROUTINE_CONTROL,
            control,
            (routine_id >> 8) as u8,
            (routine_id & 0xFF) as u8,
        ];
        req.extend_from_slice(data);
        self.request(&req)
    }

    /// 0x2F InputOutputControlByIdentifier (actuator test).
    pub fn io_control(&mut self, did: u16, control_param: u8, data: &[u8]) -> Result<Vec<u8>, UdsError> {
        let mut req = vec![
            service::INPUT_OUTPUT_CONTROL_BY_IDENTIFIER,
            (did >> 8) as u8,
            (did & 0xFF) as u8,
            control_param,
        ];
        req.extend_from_slice(data);
        self.request(&req)
    }

    /// 0x34 RequestDownload. Returns the maxNumberOfBlockLength reported by the ECU.
    pub fn request_download(
        &mut self,
        data_format: u8,
        memory_address: &[u8],
        memory_size: &[u8],
    ) -> Result<usize, UdsError> {
        let addr_len_fmt = ((memory_size.len() as u8) << 4) | (memory_address.len() as u8);
        let mut req = vec![service::REQUEST_DOWNLOAD, data_format, addr_len_fmt];
        req.extend_from_slice(memory_address);
        req.extend_from_slice(memory_size);
        let resp = self.request(&req)?;
        // resp = [0x74, lengthFormatIdentifier, maxNumberOfBlockLength...]
        let lfi = (*resp.get(1).unwrap_or(&0) >> 4) as usize;
        let mut max = 0usize;
        for b in resp.get(2..2 + lfi).unwrap_or(&[]) {
            max = (max << 8) | *b as usize;
        }
        Ok(max)
    }

    /// 0x36 TransferData for a block (sequence counter + data).
    pub fn transfer_data(&mut self, block_seq: u8, data: &[u8]) -> Result<Vec<u8>, UdsError> {
        let mut req = vec![service::TRANSFER_DATA, block_seq];
        req.extend_from_slice(data);
        self.request(&req)
    }

    /// 0x37 RequestTransferExit.
    pub fn request_transfer_exit(&mut self, data: &[u8]) -> Result<Vec<u8>, UdsError> {
        let mut req = vec![service::REQUEST_TRANSFER_EXIT];
        req.extend_from_slice(data);
        self.request(&req)
    }

    /// Borrow the underlying channel (e.g. to send a raw request).
    pub fn channel_mut(&mut self) -> &mut C {
        &mut self.ch
    }
}

// ---- DiagChannel for a boxed channel (lets the UI hold one of several) -------

impl DiagChannel for Box<dyn DiagChannel + Send> {
    fn send(&mut self, data: &[u8]) -> Result<(), UdsError> {
        (**self).send(data)
    }
    fn recv(&mut self) -> Result<Vec<u8>, UdsError> {
        (**self).recv()
    }
}

// ---- DiagChannel over ISO-TP ------------------------------------------------

impl<'a> DiagChannel for ecu_isotp::IsoTp<'a> {
    fn send(&mut self, data: &[u8]) -> Result<(), UdsError> {
        ecu_isotp::IsoTp::send(self, data).map_err(|e| UdsError::Transport(e.to_string()))
    }
    fn recv(&mut self) -> Result<Vec<u8>, UdsError> {
        ecu_isotp::IsoTp::recv(self).map_err(|e| UdsError::Transport(e.to_string()))
    }
}

// ---- A scripted channel for tests and dry runs ------------------------------

/// A [`DiagChannel`] driven by scripted responses, recording each request.
/// Useful for unit tests and for a "dry run" mode in the UI.
pub struct ScriptedChannel {
    pub requests: Vec<Vec<u8>>,
    responses: VecDeque<Vec<u8>>,
}

impl ScriptedChannel {
    pub fn new(responses: impl IntoIterator<Item = Vec<u8>>) -> Self {
        Self { requests: Vec::new(), responses: responses.into_iter().collect() }
    }
}

impl DiagChannel for ScriptedChannel {
    fn send(&mut self, data: &[u8]) -> Result<(), UdsError> {
        self.requests.push(data.to_vec());
        Ok(())
    }
    fn recv(&mut self) -> Result<Vec<u8>, UdsError> {
        self.responses
            .pop_front()
            .ok_or_else(|| UdsError::Transport("no scripted response".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_control_ok() {
        let ch = ScriptedChannel::new([vec![0x50, 0x03, 0x00, 0x32, 0x01, 0xF4]]);
        let mut uds = UdsClient::new(ch);
        let resp = uds.diagnostic_session(session::EXTENDED).unwrap();
        assert_eq!(resp[0], 0x50);
        assert_eq!(uds.channel_mut().requests[0], vec![0x10, 0x03]);
    }

    #[test]
    fn negative_response_is_typed() {
        let ch = ScriptedChannel::new([vec![0x7F, 0x27, 0x35]]);
        let mut uds = UdsClient::new(ch);
        let err = uds.security_request_seed(0x01).unwrap_err();
        match err {
            UdsError::Negative { service: 0x27, nrc: Nrc::InvalidKey, code: 0x35 } => {}
            other => panic!("wrong error: {other:?}"),
        }
    }

    #[test]
    fn response_pending_is_awaited() {
        let ch = ScriptedChannel::new([
            vec![0x7F, 0x31, 0x78], // pending
            vec![0x7F, 0x31, 0x78], // pending again
            vec![0x71, 0x01, 0x12, 0x34], // final positive
        ]);
        let mut uds = UdsClient::new(ch);
        let resp = uds.routine_control(routine::START, 0x1234, &[]).unwrap();
        assert_eq!(resp, vec![0x71, 0x01, 0x12, 0x34]);
    }

    #[test]
    fn read_data_by_id_strips_header() {
        // VIN DID 0xF190
        let mut resp = vec![0x62, 0xF1, 0x90];
        resp.extend_from_slice(b"ADITECH0000000001");
        let ch = ScriptedChannel::new([resp]);
        let mut uds = UdsClient::new(ch);
        let data = uds.read_data_by_id(0xF190).unwrap();
        assert_eq!(&data, b"ADITECH0000000001");
        assert_eq!(uds.channel_mut().requests[0], vec![0x22, 0xF1, 0x90]);
    }

    #[test]
    fn dtc_decoding() {
        // availability mask 0xFF, then two DTCs
        let ch = ScriptedChannel::new([vec![
            0x59, 0x02, 0xFF, 0x01, 0x71, 0x00, 0x2F, 0x04, 0x20, 0x00, 0x08,
        ]]);
        let mut uds = UdsClient::new(ch);
        let dtcs = uds.read_dtcs_by_status_mask(0xFF).unwrap();
        assert_eq!(dtcs.len(), 2);
        assert_eq!(dtcs[0], DtcRecord { code: 0x017100, status: 0x2F });
        assert_eq!(dtcs[1], DtcRecord { code: 0x042000, status: 0x08 });
    }

    #[test]
    fn security_access_computes_key() {
        struct Xor55;
        impl SecurityAlgorithm for Xor55 {
            fn compute_key(&self, _level: u8, seed: &[u8]) -> Vec<u8> {
                seed.iter().map(|b| b ^ 0x55).collect()
            }
        }
        let ch = ScriptedChannel::new([
            vec![0x67, 0x01, 0x11, 0x22, 0x33, 0x44], // seed
            vec![0x67, 0x02],                         // key accepted
        ]);
        let mut uds = UdsClient::new(ch);
        uds.security_access(0x01, &Xor55).unwrap();
        // second request must be the key = seed ^ 0x55
        assert_eq!(
            uds.channel_mut().requests[1],
            vec![0x27, 0x02, 0x11 ^ 0x55, 0x22 ^ 0x55, 0x33 ^ 0x55, 0x44 ^ 0x55]
        );
    }

    #[test]
    fn request_download_parses_max_block() {
        // lengthFormatIdentifier 0x20 -> 2 bytes follow: 0x0F 0xFE
        let ch = ScriptedChannel::new([vec![0x74, 0x20, 0x0F, 0xFE]]);
        let mut uds = UdsClient::new(ch);
        let max = uds.request_download(0x00, &[0x00, 0x00, 0x00, 0x00], &[0x00, 0x01, 0x00, 0x00]).unwrap();
        assert_eq!(max, 0x0FFE);
    }

    #[test]
    fn end_to_end_over_isotp() {
        use ecu_isotp::IsoTp;
        use ecu_transport::mock::MockCanBus;

        let (mut tester_bus, mut ecu_bus) = MockCanBus::pair();

        // Simulated ECU: answer one RDBI(0xF190) with a VIN.
        let handle = std::thread::spawn(move || {
            let mut tp = IsoTp::new(&mut ecu_bus, 0x7E8, 0x7E0);
            let req = tp.recv().unwrap();
            assert_eq!(req, vec![0x22, 0xF1, 0x90]);
            let mut resp = vec![0x62, 0xF1, 0x90];
            resp.extend_from_slice(b"ADITECHSIM0000001");
            tp.send(&resp).unwrap();
        });

        let tp = IsoTp::new(&mut tester_bus, 0x7E0, 0x7E8);
        let mut uds = UdsClient::new(tp);
        let vin = uds.read_data_by_id(0xF190).unwrap();
        assert_eq!(&vin, b"ADITECHSIM0000001");
        handle.join().unwrap();
    }
}
