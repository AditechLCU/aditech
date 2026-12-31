//! Gated UDS reprogramming engine.
//!
//! This runs the **standard ISO 14229 download sequence** only; everything
//! manufacturer-specific (security key, memory address, erase/checksum routines)
//! comes from an [`ecu_plugin::ReprogramConfig`]. Writing to an ECU can brick it,
//! so nothing is sent on the bus unless all of this holds:
//!
//! - the plugin gives a security key and a memory address for this ECU,
//! - the plugin gives a way to verify the write: a checksum of the file, a routine
//!   the ECU runs after writing (with the result that means "correct"), or both,
//! - if the plugin gives a checksum, **this engine computes it** over the exact
//!   bytes to be written and it matches ([`check_file`]),
//! - every one of the [`Guards`] is satisfied. Those are statements by the user;
//!   the program does not measure them.
//!
//! There is **no flag to skip these checks**. [`Report`] says what was really
//! verified, so the UI never claims more than that.

use ecu_core::{checksum, Format, Image};
use ecu_plugin::ReprogramConfig;
use ecu_uds::{routine, DiagChannel, SecurityAlgorithm, UdsClient};

/// Safety pre-conditions stated by the user. None of these is measured.
#[derive(Debug, Clone, Copy)]
pub struct Guards {
    /// The user has a backup of the original ECU content.
    pub backup_saved: bool,
    /// The user checked the file themselves. Not needed when the engine computed a
    /// checksum that covers the whole file.
    pub file_confirmed: bool,
    /// The user checked that the battery / supply voltage is stable and sufficient.
    pub voltage_ok: bool,
    /// The user explicitly confirmed this write (not a default, not remembered).
    pub user_confirmed: bool,
}

impl Guards {
    /// The first unmet guard, if any (used for a precise refusal message).
    fn first_unmet(&self, whole_file_verified: bool) -> Option<&'static str> {
        if !self.backup_saved {
            Some("no backup of the current ECU content is confirmed")
        } else if !whole_file_verified && !self.file_confirmed {
            Some("the file to write has not been checked")
        } else if !self.voltage_ok {
            Some("battery voltage is not confirmed to be safe")
        } else if !self.user_confirmed {
            Some("the write has not been explicitly confirmed")
        } else {
            None
        }
    }
}

/// Progress steps reported to an observer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Preconditions,
    EnterSession,
    SecurityAccess,
    Erase,
    RequestDownload,
    Transfer { done: usize, total: usize },
    TransferExit,
    VerifyChecksum,
    Reset,
    Done,
}

/// Receives progress callbacks during a reprogramming run.
pub trait Observer {
    fn on_step(&mut self, step: &Step);
}

/// A no-op observer.
pub struct NullObserver;
impl Observer for NullObserver {
    fn on_step(&mut self, _step: &Step) {}
}

/// Errors from the reprogramming engine.
#[derive(Debug, thiserror::Error)]
pub enum ReprogError {
    #[error("refused for safety: {0}")]
    Refused(&'static str),
    #[error("plugin provides no security key for level {0:#04X}")]
    NoSecurityKey(u8),
    #[error("plugin gives no memory address to write to")]
    NoMemoryAddress,
    #[error("plugin gives neither a file checksum nor a verification routine")]
    NoVerification,
    #[error("plugin does not say which result of routine {0:#06X} means the data is correct")]
    UnknownRoutineResult(u16),
    #[error("the file has gaps between its memory areas")]
    FileHasGaps,
    #[error("the file starts at {file:#X} but the plugin writes at {plugin:#X}")]
    AddressMismatch { file: u64, plugin: u64 },
    #[error("the plugin's checksum range does not fit this file")]
    ChecksumRange,
    #[error("file checksum mismatch: stored {stored:#X}, computed {computed:#X}")]
    FileChecksumMismatch { stored: u64, computed: u64 },
    /// The ECU ran the verification routine and did not report the expected result.
    #[error("the ECU did not confirm the written data (routine result: {0:02X?})")]
    EcuVerifyFailed(Vec<u8>),
    #[error("UDS error: {0}")]
    Uds(#[from] ecu_uds::UdsError),
    #[error("nothing to write")]
    Empty,
}

/// A reprogramming job: the ECU configuration and the memory image to write.
///
/// It takes the decoded [`Image`], not file bytes, so that an Intel HEX or
/// S-record file can never be sent to the ECU as text.
pub struct Job<'a> {
    pub config: &'a ReprogramConfig,
    pub image: &'a Image,
}

/// Result of checking the file against the plugin's checksum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileChecksum {
    /// The value that is both stored in the file and computed from it.
    pub value: u64,
    /// Bytes covered by the checksum, out of `total` in the file.
    pub covered: u64,
    pub total: u64,
}

impl FileChecksum {
    pub fn whole_file(&self) -> bool {
        self.covered == self.total
    }
}

/// What a finished run really verified.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    /// The file checksum computed before writing (if the plugin defines one).
    pub file_checksum: Option<FileChecksum>,
    /// The ECU's own routine confirmed the written data.
    pub ecu_verified: bool,
}

/// Checks that `image` can be written with `cfg`, without any bus traffic, and
/// computes the plugin's file checksum. `Ok(None)` means the plugin defines no file
/// checksum (only a routine that the ECU runs afterwards). [`run`] always repeats
/// this on the bytes it writes; the UI calls it to show the result beforehand.
pub fn check_file(cfg: &ReprogramConfig, image: &Image) -> Result<Option<FileChecksum>, ReprogError> {
    match cfg.checksum_routine {
        None if cfg.checksum.is_none() => return Err(ReprogError::NoVerification),
        Some(rid) if cfg.checksum_routine_ok.is_empty() => return Err(ReprogError::UnknownRoutineResult(rid)),
        _ => {}
    }
    if image.is_empty() {
        return Err(ReprogError::Empty);
    }
    if cfg.memory_address.is_empty() || cfg.memory_address.len() > 8 {
        return Err(ReprogError::NoMemoryAddress);
    }
    let address = cfg.memory_address.iter().fold(0u64, |a, b| (a << 8) | *b as u64);
    let total = image.data.len() as u64;
    let end = address.checked_add(total).ok_or(ReprogError::NoMemoryAddress)?;
    if image.segments.len() > 1 {
        // The download is one contiguous block: gap filler would overwrite real memory.
        return Err(ReprogError::FileHasGaps);
    }
    // A BIN file has no address of its own; the other formats do, and it must agree.
    if image.format != Format::Bin && image.base != address {
        return Err(ReprogError::AddressMismatch { file: image.base, plugin: address });
    }
    let Some(spec) = &cfg.checksum else { return Ok(None) };
    // ecu-core shortens a range that runs past the end of the file; here that means
    // the file is not the one the plugin describes.
    if spec.start < address || spec.end > end {
        return Err(ReprogError::ChecksumRange);
    }
    let mut placed = image.clone();
    placed.base = address;
    match checksum::check(&placed, spec).map_err(|_| ReprogError::ChecksumRange)? {
        checksum::Outcome::Match { value } => Ok(Some(FileChecksum { value, covered: spec.end - spec.start, total })),
        checksum::Outcome::Mismatch { stored, computed } => Err(ReprogError::FileChecksumMismatch { stored, computed }),
    }
}

/// Run the reprogramming sequence.
///
/// `block_size_hint` caps how many bytes go in each TransferData (the ECU's
/// reported maximum still wins). `security_has_level` lets the caller assert the
/// plugin actually has a key for the required level before any bus traffic.
pub fn run<C: DiagChannel, O: Observer>(
    uds: &mut UdsClient<C>,
    job: &Job<'_>,
    security: &dyn SecurityAlgorithm,
    security_has_level: bool,
    guards: Guards,
    block_size_hint: usize,
    observer: &mut O,
) -> Result<Report, ReprogError> {
    // --- Safety gate (cannot be bypassed) ---
    observer.on_step(&Step::Preconditions);
    let cfg = job.config;
    let data = &job.image.data;
    let file_checksum = check_file(cfg, job.image)?;
    if let Some(reason) = guards.first_unmet(file_checksum.is_some_and(|c| c.whole_file())) {
        return Err(ReprogError::Refused(reason));
    }
    if !security_has_level {
        return Err(ReprogError::NoSecurityKey(cfg.security_level));
    }

    // --- Standard UDS download flow ---
    observer.on_step(&Step::EnterSession);
    uds.diagnostic_session(cfg.session)?;

    observer.on_step(&Step::SecurityAccess);
    uds.security_access(cfg.security_level, security)?;

    if let Some(rid) = cfg.erase_routine {
        observer.on_step(&Step::Erase);
        uds.routine_control(routine::START, rid, &[])?;
    }

    observer.on_step(&Step::RequestDownload);
    let size = (data.len() as u32).to_be_bytes();
    let max_block = uds.request_download(cfg.data_format, &cfg.memory_address, &size)?;
    // Leave room for the SID (0x36) and the block sequence counter.
    let mut block = max_block.saturating_sub(2);
    if block == 0 {
        block = block_size_hint.max(1);
    } else if block_size_hint != 0 {
        block = block.min(block_size_hint);
    }

    let total = data.len();
    let mut offset = 0usize;
    let mut seq: u8 = 1;
    while offset < total {
        let end = (offset + block).min(total);
        uds.transfer_data(seq, &data[offset..end])?;
        offset = end;
        seq = seq.wrapping_add(1);
        observer.on_step(&Step::Transfer { done: offset, total });
    }

    observer.on_step(&Step::TransferExit);
    uds.request_transfer_exit(&[])?;

    let mut ecu_verified = false;
    if let Some(rid) = cfg.checksum_routine {
        observer.on_step(&Step::VerifyChecksum);
        let resp = uds.routine_control(routine::START, rid, &[])?;
        // resp = [0x71, control, rid_hi, rid_lo, routineStatusRecord...]. A positive
        // response only says that the routine ran; its result is in the status record.
        // On failure the ECU is left as it is (no reset) so the write can be repeated.
        let echo = [routine::START, (rid >> 8) as u8, rid as u8];
        let status = resp.get(4..).unwrap_or(&[]);
        if resp.get(1..4) != Some(&echo[..]) || status != cfg.checksum_routine_ok {
            return Err(ReprogError::EcuVerifyFailed(status.to_vec()));
        }
        ecu_verified = true;
    }

    observer.on_step(&Step::Reset);
    uds.ecu_reset(0x01)?; // hard reset

    observer.on_step(&Step::Done);
    Ok(Report { file_checksum, ecu_verified })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ecu_core::checksum::{Algorithm, Finish, Spec};
    use ecu_core::Segment;
    use ecu_uds::{DiagChannel, UdsError};

    /// A minimal simulated ECU that accepts the download flow and records bytes.
    struct ReprogSim {
        pending: Option<Vec<u8>>,
        pub requests: usize,
        pub status: Vec<u8>,
        pub address: Vec<u8>,
        pub written: Vec<u8>,
        pub security_done: bool,
        pub erased: bool,
        pub checksum_checked: bool,
        pub reset: bool,
    }
    impl ReprogSim {
        fn new() -> Self {
            Self {
                pending: None,
                requests: 0,
                status: vec![0x00],
                address: Vec::new(),
                written: Vec::new(),
                security_done: false,
                erased: false,
                checksum_checked: false,
                reset: false,
            }
        }
    }
    impl DiagChannel for ReprogSim {
        fn send(&mut self, data: &[u8]) -> Result<(), UdsError> {
            self.requests += 1;
            let r = match data[0] {
                0x10 => vec![0x50, data[1]],
                0x27 => {
                    if data[1] % 2 == 1 {
                        vec![0x67, data[1], 0x11, 0x22, 0x33, 0x44] // seed
                    } else {
                        self.security_done = true;
                        vec![0x67, data[1]] // key accepted
                    }
                }
                0x31 => {
                    let rid = ((data[2] as u16) << 8) | data[3] as u16;
                    if rid == 0xFF00 {
                        self.erased = true;
                    } else if rid == 0x0202 {
                        self.checksum_checked = true;
                    }
                    let mut r = vec![0x71, data[1], data[2], data[3]];
                    r.extend_from_slice(&self.status);
                    r
                }
                0x34 => {
                    self.address = data[3..3 + (data[2] & 0x0F) as usize].to_vec();
                    vec![0x74, 0x20, 0x00, 0x12] // max block length 18
                }
                0x36 => {
                    self.written.extend_from_slice(&data[2..]);
                    vec![0x76, data[1]]
                }
                0x37 => vec![0x77],
                0x11 => {
                    self.reset = true;
                    vec![0x51, data[1]]
                }
                other => vec![0x7F, other, 0x11],
            };
            self.pending = Some(r);
            Ok(())
        }
        fn recv(&mut self) -> Result<Vec<u8>, UdsError> {
            self.pending.take().ok_or_else(|| UdsError::Transport("no response".into()))
        }
    }

    struct NoKey;
    impl SecurityAlgorithm for NoKey {
        fn compute_key(&self, _l: u8, seed: &[u8]) -> Vec<u8> {
            seed.to_vec()
        }
    }

    fn cfg() -> ReprogramConfig {
        ReprogramConfig {
            session: 0x02,
            security_level: 0x01,
            erase_routine: Some(0xFF00),
            data_format: 0x00,
            memory_address: vec![0x00, 0x00, 0x00, 0x00],
            checksum: None,
            checksum_routine: Some(0x0202),
            checksum_routine_ok: vec![0x00],
        }
    }

    fn all_guards() -> Guards {
        Guards { backup_saved: true, file_confirmed: true, voltage_ok: true, user_confirmed: true }
    }

    #[test]
    fn refuses_without_backup() {
        let mut uds = UdsClient::new(ReprogSim::new());
        let config = cfg();
        let image = Image::from_bin(vec![0xAAu8; 40]);
        let job = Job { config: &config, image: &image };
        let mut g = all_guards();
        g.backup_saved = false;
        let err = run(&mut uds, &job, &NoKey, true, g, 8, &mut NullObserver).unwrap_err();
        assert!(matches!(err, ReprogError::Refused(_)));
        // Nothing was written.
        assert!(uds.channel_mut().written.is_empty());
    }

    #[test]
    fn refuses_without_confirmation() {
        let mut uds = UdsClient::new(ReprogSim::new());
        let config = cfg();
        let image = Image::from_bin(vec![0xAAu8; 10]);
        let job = Job { config: &config, image: &image };
        let mut g = all_guards();
        g.user_confirmed = false;
        assert!(matches!(
            run(&mut uds, &job, &NoKey, true, g, 8, &mut NullObserver),
            Err(ReprogError::Refused(_))
        ));
    }

    #[test]
    fn refuses_without_security_key() {
        let mut uds = UdsClient::new(ReprogSim::new());
        let config = cfg();
        let image = Image::from_bin(vec![0xAAu8; 10]);
        let job = Job { config: &config, image: &image };
        assert!(matches!(
            run(&mut uds, &job, &NoKey, false, all_guards(), 8, &mut NullObserver),
            Err(ReprogError::NoSecurityKey(0x01))
        ));
    }

    #[test]
    fn full_flow_writes_all_bytes() {
        let mut uds = UdsClient::new(ReprogSim::new());
        let config = cfg();
        let data: Vec<u8> = (0..100u8).collect();
        let image = Image::from_bin(data.clone());
        let job = Job { config: &config, image: &image };
        let rep = run(&mut uds, &job, &NoKey, true, all_guards(), 0, &mut NullObserver).unwrap();
        assert_eq!(rep, Report { file_checksum: None, ecu_verified: true });
        let sim = uds.channel_mut();
        assert!(sim.security_done);
        assert!(sim.erased);
        assert!(sim.checksum_checked);
        assert!(sim.reset);
        assert_eq!(sim.written, data); // every byte transferred, in order
    }

    // ---- verification ----

    const ADDR: u64 = 0x8000;

    /// Plugin with only a file checksum: Sum16 over the whole 64-byte block at 0x8000.
    fn cfg_file_checksum() -> ReprogramConfig {
        ReprogramConfig {
            memory_address: vec![0x00, 0x00, 0x80, 0x00],
            checksum: Some(Spec {
                name: "main".into(),
                algorithm: Algorithm::Sum16Be,
                start: ADDR,
                end: ADDR + 64,
                store_at: ADDR + 62,
                big_endian: true,
                finish: Finish::None,
                skip_store: true,
            }),
            checksum_routine: None,
            checksum_routine_ok: vec![],
            ..cfg()
        }
    }

    /// 64 bytes with a correct checksum for [`cfg_file_checksum`].
    fn good_bytes() -> Vec<u8> {
        let mut img = Image::from_bin((0..64u8).collect());
        img.base = ADDR;
        ecu_core::checksum::fix(&mut img, cfg_file_checksum().checksum.as_ref().unwrap()).unwrap();
        img.data
    }

    /// Runs and returns the result with the simulated ECU.
    fn go(config: &ReprogramConfig, image: &Image, g: Guards, sim: ReprogSim) -> (Result<Report, ReprogError>, ReprogSim) {
        let mut uds = UdsClient::new(sim);
        let r = run(&mut uds, &Job { config, image }, &NoKey, true, g, 0, &mut NullObserver);
        (r, std::mem::replace(uds.channel_mut(), ReprogSim::new()))
    }

    #[test]
    fn file_checksum_is_computed_and_reported() {
        let image = Image::from_bin(good_bytes());
        // the user's own statement about the file is not needed: it was computed
        let g = Guards { file_confirmed: false, ..all_guards() };
        let (r, sim) = go(&cfg_file_checksum(), &image, g, ReprogSim::new());
        let r = r.unwrap();
        let c = r.file_checksum.unwrap();
        assert_eq!((c.covered, c.total), (64, 64));
        assert!(!r.ecu_verified, "no routine ran, so it must not be reported as verified");
        assert_eq!(sim.written, image.data);
        assert_eq!(sim.address, vec![0x00, 0x00, 0x80, 0x00]);
    }

    #[test]
    fn one_wrong_byte_is_refused_before_any_traffic() {
        for at in 0..64 {
            let mut bytes = good_bytes();
            bytes[at] ^= 0x01;
            // even though the user ticked every box
            let (r, sim) = go(&cfg_file_checksum(), &Image::from_bin(bytes), all_guards(), ReprogSim::new());
            assert!(matches!(r, Err(ReprogError::FileChecksumMismatch { .. })), "byte {at}");
            assert_eq!(sim.requests, 0);
        }
    }

    #[test]
    fn no_verification_method_is_refused() {
        let config = ReprogramConfig { checksum: None, checksum_routine: None, ..cfg() };
        let (r, sim) = go(&config, &Image::from_bin(vec![1; 10]), all_guards(), ReprogSim::new());
        assert!(matches!(r, Err(ReprogError::NoVerification)));
        assert_eq!(sim.requests, 0);
    }

    #[test]
    fn routine_without_known_result_is_refused() {
        let config = ReprogramConfig { checksum_routine_ok: vec![], ..cfg() };
        let (r, sim) = go(&config, &Image::from_bin(vec![1; 10]), all_guards(), ReprogSim::new());
        assert!(matches!(r, Err(ReprogError::UnknownRoutineResult(0x0202))));
        assert_eq!(sim.requests, 0);
    }

    #[test]
    fn ecu_reporting_bad_data_is_a_failure() {
        // positive response, but the status record is wrong, missing or longer
        for status in [vec![0x01], vec![], vec![0x00, 0x01]] {
            let sim = ReprogSim { status: status.clone(), ..ReprogSim::new() };
            let (r, sim) = go(&cfg(), &Image::from_bin(vec![1; 10]), all_guards(), sim);
            assert!(matches!(r, Err(ReprogError::EcuVerifyFailed(s)) if s == status));
            assert!(!sim.reset, "a failed write must not be booted");
        }
    }

    #[test]
    fn without_file_checksum_the_user_must_confirm_the_file() {
        let g = Guards { file_confirmed: false, ..all_guards() };
        let (r, sim) = go(&cfg(), &Image::from_bin(vec![1; 10]), g, ReprogSim::new());
        assert!(matches!(r, Err(ReprogError::Refused(_))));
        assert_eq!(sim.requests, 0);
    }

    #[test]
    fn partial_checksum_still_needs_the_user() {
        let mut bytes = good_bytes();
        bytes.extend_from_slice(&[0; 8]); // outside the checksum range
        let image = Image::from_bin(bytes);
        let g = Guards { file_confirmed: false, ..all_guards() };
        let (r, sim) = go(&cfg_file_checksum(), &image, g, ReprogSim::new());
        assert!(matches!(r, Err(ReprogError::Refused(_))));
        assert_eq!(sim.requests, 0);
        let (r, _) = go(&cfg_file_checksum(), &image, all_guards(), ReprogSim::new());
        assert_eq!(r.unwrap().file_checksum.map(|c| (c.covered, c.total)), Some((64, 72)));
    }

    #[test]
    fn hex_file_is_written_as_memory_not_text() {
        let img = Image::from_records(Format::IntelHex, vec![(ADDR, good_bytes())]).unwrap();
        let parsed = Image::parse(&img.to_bytes()).unwrap();
        assert_eq!(parsed.format, Format::IntelHex);
        let (r, sim) = go(&cfg_file_checksum(), &parsed, all_guards(), ReprogSim::new());
        r.unwrap();
        assert_eq!(sim.written, good_bytes());
    }

    #[test]
    fn wrong_place_or_shape_is_refused() {
        let c = cfg_file_checksum();
        let none = |r: Result<_, ReprogError>| r.err().unwrap();
        // HEX file made for another address
        let img = Image::from_records(Format::IntelHex, vec![(0x9000, good_bytes())]).unwrap();
        assert!(matches!(none(check_file(&c, &img)), ReprogError::AddressMismatch { file: 0x9000, plugin: ADDR }));
        // gaps
        let img = Image::from_records(Format::IntelHex, vec![(ADDR, vec![1]), (ADDR + 9, vec![2])]).unwrap();
        assert_eq!(img.segments[1], Segment { start: ADDR + 9, len: 1 });
        assert!(matches!(none(check_file(&c, &img)), ReprogError::FileHasGaps));
        // truncated file
        let img = Image::from_bin(good_bytes()[..63].to_vec());
        assert!(matches!(none(check_file(&c, &img)), ReprogError::ChecksumRange));
        // no address in the plugin: never assume 0
        let c0 = ReprogramConfig { memory_address: vec![], ..c.clone() };
        assert!(matches!(none(check_file(&c0, &Image::from_bin(good_bytes()))), ReprogError::NoMemoryAddress));
        let c1 = ReprogramConfig { memory_address: vec![0xFF; 8], ..c };
        assert!(matches!(none(check_file(&c1, &Image::from_bin(good_bytes()))), ReprogError::NoMemoryAddress));
        assert!(matches!(none(check_file(&cfg(), &Image::from_bin(vec![]))), ReprogError::Empty));
    }
}
