//! Aditech ECU Studio — plugin system.
//!
//! A plugin carries the **vehicle- and manufacturer-specific knowledge** the
//! core deliberately lacks: how to address an ECU, which data identifiers and
//! routines it has, how to turn a security seed into a key, and how to verify a
//! calibration's checksum. The core ships none of this; plugins are supplied by
//! the user or the manufacturer.
//!
//! Format: a `.ecuplugin` is a ZIP containing `plugin.json` (this model) plus
//! any referenced map-definition files. A plain `.json` is also accepted.
//!
//! Security: plugins carry a SHA-256 **integrity digest** (`signature`) so
//! tampering/corruption is detected on load. This is an integrity check, not a
//! publisher trust (PKI) scheme — unsigned or unknown plugins load with a
//! warning, and the key transform is a fixed, non-executable op list
//! ([`key::KeyOp`]).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

pub mod key;

pub use ecu_core::checksum::Spec as ChecksumSpec;
pub use key::KeyOp;

/// Errors from loading or validating a plugin.
#[derive(Debug, thiserror::Error)]
pub enum PluginError {
    #[error("I/O error: {0}")]
    Io(String),
    #[error("JSON error: {0}")]
    Json(String),
    #[error("zip error: {0}")]
    Zip(String),
    #[error("not a valid plugin: {0}")]
    Invalid(String),
}

/// How a diagnostic link addresses the ECU.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Protocol {
    /// UDS over ISO-TP / CAN.
    UdsCan {
        tx_id: u32,
        rx_id: u32,
        #[serde(default)]
        ext: bool,
    },
    /// KWP2000 over K-Line.
    Kwp {
        ecu_addr: u8,
        tester_addr: u8,
        #[serde(default)]
        fast_init: bool,
    },
}

/// How to interpret the bytes returned for a data identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DidKind {
    Ascii,
    Hex,
    U8,
    U16,
    U32,
}

fn one() -> f64 {
    1.0
}

/// A ReadDataByIdentifier definition (what to read and how to show it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DidDef {
    pub did: u16,
    pub name: String,
    #[serde(default)]
    pub name_th: String,
    pub kind: DidKind,
    #[serde(default)]
    pub unit: String,
    #[serde(default = "one")]
    pub factor: f64,
    #[serde(default)]
    pub offset: f64,
    #[serde(default)]
    pub decimals: u8,
}

impl DidDef {
    /// Render raw bytes to a display string using this definition.
    pub fn render(&self, data: &[u8]) -> String {
        match self.kind {
            DidKind::Ascii => String::from_utf8_lossy(data)
                .trim_end_matches(['\0', ' '])
                .to_string(),
            DidKind::Hex => data.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" "),
            DidKind::U8 | DidKind::U16 | DidKind::U32 => {
                let mut raw: u64 = 0;
                for b in data.iter().take(8) {
                    raw = (raw << 8) | *b as u64;
                }
                let v = raw as f64 * self.factor + self.offset;
                let s = format!("{:.*}", self.decimals as usize, v);
                if self.unit.is_empty() { s } else { format!("{s} {}", self.unit) }
            }
        }
    }
}

/// A RoutineControl definition (e.g. a DPF regeneration or a checksum routine).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoutineDef {
    pub id: u16,
    pub name: String,
    #[serde(default)]
    pub name_th: String,
    /// Free-form category, e.g. "dpf_regen", "checksum", "other". Used by the UI
    /// to group routines; it does not unlock any behaviour.
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub start_data: Vec<u8>,
}

/// An InputOutputControlByIdentifier definition (an actuator test).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActuatorDef {
    pub did: u16,
    pub name: String,
    #[serde(default)]
    pub name_th: String,
    /// Control parameter + data to activate (e.g. shortTermAdjustment).
    pub on: Vec<u8>,
    /// Control parameter + data to return control to the ECU.
    #[serde(default)]
    pub off: Vec<u8>,
}

/// A manufacturer-specific DTC description that extends the generic table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DtcDef {
    pub code: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub name_th: String,
}

/// A security-access level and the declarative transform for it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SecurityLevel {
    /// The odd (seed-request) level, e.g. 0x01, 0x03, 0x11.
    pub level: u8,
    pub ops: Vec<KeyOp>,
}

/// Configuration for reprogramming this ECU (used by the gated reprog engine).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReprogramConfig {
    /// Session to enter before writing (usually programming = 0x02).
    #[serde(default = "prog_session")]
    pub session: u8,
    /// Security level to unlock before writing.
    pub security_level: u8,
    /// Routine to run to erase the memory block, if any.
    #[serde(default)]
    pub erase_routine: Option<u16>,
    /// dataFormatIdentifier for RequestDownload.
    #[serde(default)]
    pub data_format: u8,
    /// memoryAddress bytes (big-endian) for RequestDownload. Required: the engine
    /// refuses to write when it is empty instead of assuming address 0.
    #[serde(default)]
    pub memory_address: Vec<u8>,
    /// A checksum to verify the file before writing. Its addresses are absolute ECU
    /// addresses: the first byte of the file sits at `memory_address`.
    #[serde(default)]
    pub checksum: Option<ChecksumSpec>,
    /// Or a routine the ECU runs to verify after writing.
    #[serde(default)]
    pub checksum_routine: Option<u16>,
    /// The exact routineStatusRecord bytes that mean "the written data is correct".
    /// Required with `checksum_routine`: the meaning is manufacturer-specific, so
    /// it is never guessed. (Left out when empty so older digests stay valid.)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checksum_routine_ok: Vec<u8>,
}

fn prog_session() -> u8 {
    0x02
}

/// Everything known about one ECU variant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EcuProfile {
    pub id: String,
    #[serde(default)]
    pub make: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub year_from: u16,
    #[serde(default)]
    pub year_to: u16,
    #[serde(default)]
    pub ecu_name: String,
    pub protocol: Protocol,
    #[serde(default)]
    pub security: Vec<SecurityLevel>,
    #[serde(default)]
    pub dids: Vec<DidDef>,
    #[serde(default)]
    pub routines: Vec<RoutineDef>,
    #[serde(default)]
    pub actuators: Vec<ActuatorDef>,
    #[serde(default)]
    pub dtcs: Vec<DtcDef>,
    #[serde(default)]
    pub reprogram: Option<ReprogramConfig>,
    /// Map-definition files bundled in the `.ecuplugin` (e.g. XDF file names).
    #[serde(default)]
    pub maps: Vec<String>,
}

impl EcuProfile {
    /// A security provider usable as [`ecu_uds::SecurityAlgorithm`].
    pub fn security_provider(&self) -> SecurityProvider {
        let mut levels = HashMap::new();
        for s in &self.security {
            levels.insert(s.level, s.ops.clone());
        }
        SecurityProvider { levels }
    }
}

/// Supplies security-access keys from a profile's declarative transforms.
pub struct SecurityProvider {
    levels: HashMap<u8, Vec<KeyOp>>,
}

impl ecu_uds::SecurityAlgorithm for SecurityProvider {
    fn compute_key(&self, level: u8, seed: &[u8]) -> Vec<u8> {
        // `level` is the seed-request (odd) level the client asked with.
        match self.levels.get(&level) {
            Some(ops) => key::apply(ops, seed),
            None => seed.to_vec(), // no transform known; echoing is harmless (ECU will reject)
        }
    }
}

/// Trust state of a loaded plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trust {
    /// A valid integrity digest was present and matched.
    IntegrityVerified,
    /// No digest, or it did not match (loads with a warning).
    Unsigned,
}

fn version_one() -> u32 {
    1
}

/// A loaded plugin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Plugin {
    pub format: String,
    #[serde(default = "version_one")]
    pub version: u32,
    pub name: String,
    #[serde(default)]
    pub author: String,
    /// SHA-256 integrity digest over the ECU list (hex). See crate docs.
    #[serde(default)]
    pub signature: Option<String>,
    pub ecus: Vec<EcuProfile>,
}

const FORMAT_TAG: &str = "aditech-ecuplugin";

impl Plugin {
    /// Parse a plugin from a JSON string.
    pub fn from_json(s: &str) -> Result<Plugin, PluginError> {
        let p: Plugin = serde_json::from_str(s).map_err(|e| PluginError::Json(e.to_string()))?;
        if p.format != FORMAT_TAG {
            return Err(PluginError::Invalid(format!(
                "format must be {FORMAT_TAG:?}, got {:?}",
                p.format
            )));
        }
        Ok(p)
    }

    /// Serialize to pretty JSON.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// Load from a `.ecuplugin` ZIP or a plain `.json` file.
    pub fn from_file(path: &std::path::Path) -> Result<Plugin, PluginError> {
        let bytes = std::fs::read(path).map_err(|e| PluginError::Io(e.to_string()))?;
        if bytes.starts_with(b"PK") {
            Self::from_zip_bytes(&bytes)
        } else {
            Self::from_json(std::str::from_utf8(&bytes).map_err(|e| PluginError::Invalid(e.to_string()))?)
        }
    }

    /// Load from `.ecuplugin` ZIP bytes (reads `plugin.json` inside).
    pub fn from_zip_bytes(bytes: &[u8]) -> Result<Plugin, PluginError> {
        let reader = std::io::Cursor::new(bytes);
        let mut zip = zip::ZipArchive::new(reader).map_err(|e| PluginError::Zip(e.to_string()))?;
        let mut file = zip
            .by_name("plugin.json")
            .map_err(|_| PluginError::Invalid("plugin.json missing from .ecuplugin".into()))?;
        let mut s = String::new();
        std::io::Read::read_to_string(&mut file, &mut s).map_err(|e| PluginError::Io(e.to_string()))?;
        Self::from_json(&s)
    }

    /// The integrity digest over the ECU list (hex SHA-256).
    pub fn content_digest(&self) -> String {
        let bytes = serde_json::to_vec(&self.ecus).unwrap_or_default();
        ecu_core::hash::sha256(&bytes)
    }

    /// Set `signature` to the current content digest.
    pub fn sign(&mut self) {
        self.signature = Some(self.content_digest());
    }

    /// Check the integrity digest.
    pub fn trust(&self) -> Trust {
        match &self.signature {
            Some(sig) if *sig == self.content_digest() => Trust::IntegrityVerified,
            _ => Trust::Unsigned,
        }
    }

    /// Find an ECU profile by its id.
    pub fn ecu(&self, id: &str) -> Option<&EcuProfile> {
        self.ecus.iter().find(|e| e.id == id)
    }
}

/// Build the synthetic demo plugin that matches the in-app simulator, so the
/// whole chain (plugin → UDS → ECU) can be exercised with no hardware.
pub fn demo_plugin() -> Plugin {
    let ecu = EcuProfile {
        id: "aditech-demo".into(),
        make: "Aditech".into(),
        model: "Demo".into(),
        year_from: 2026,
        year_to: 2026,
        ecu_name: "Aditech Demo ECU (simulator)".into(),
        protocol: Protocol::UdsCan { tx_id: 0x7E0, rx_id: 0x7E8, ext: false },
        security: vec![SecurityLevel {
            level: 0x01,
            // Demo scheme: key = (seed as u32 rotl 8) xor 0x1234ABCD, matching the simulator.
            ops: vec![KeyOp::RotlU32 { value: 8 }, KeyOp::XorU32 { value: 0x1234_ABCD }],
        }],
        dids: vec![
            DidDef { did: 0xF190, name: "VIN".into(), name_th: "VIN".into(), kind: DidKind::Ascii, unit: String::new(), factor: 1.0, offset: 0.0, decimals: 0 },
            DidDef { did: 0xF195, name: "Software version".into(), name_th: "เวอร์ชันซอฟต์แวร์".into(), kind: DidKind::Ascii, unit: String::new(), factor: 1.0, offset: 0.0, decimals: 0 },
            DidDef { did: 0x0105, name: "Coolant temp".into(), name_th: "อุณหภูมิน้ำหล่อเย็น".into(), kind: DidKind::U8, unit: "°C".into(), factor: 1.0, offset: -40.0, decimals: 0 },
        ],
        routines: vec![
            RoutineDef { id: 0xDF00, name: "DPF regeneration".into(), name_th: "รีเจน DPF".into(), category: "dpf_regen".into(), start_data: vec![] },
            RoutineDef { id: 0x0202, name: "Verify checksum".into(), name_th: "ตรวจ checksum".into(), category: "checksum".into(), start_data: vec![] },
        ],
        actuators: vec![ActuatorDef {
            did: 0x1001,
            name: "Cooling fan".into(),
            name_th: "พัดลมหม้อน้ำ".into(),
            on: vec![0x03, 0x01],  // shortTermAdjustment = on
            off: vec![0x00],        // returnControlToECU
        }],
        dtcs: vec![],
        reprogram: Some(ReprogramConfig {
            session: 0x02,
            security_level: 0x01,
            erase_routine: Some(0xFF00),
            data_format: 0x00,
            memory_address: vec![0x00, 0x00, 0x00, 0x00],
            checksum: None,
            checksum_routine: Some(0x0202),
            checksum_routine_ok: vec![0x00],
        }),
        maps: vec![],
    };
    let mut p = Plugin {
        format: FORMAT_TAG.into(),
        version: 1,
        name: "Aditech Demo ECU".into(),
        author: "Aditech".into(),
        signature: None,
        ecus: vec![ecu],
    };
    p.sign();
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use ecu_uds::SecurityAlgorithm;

    #[test]
    fn demo_round_trips_and_is_signed() {
        let p = demo_plugin();
        assert_eq!(p.trust(), Trust::IntegrityVerified);
        let json = p.to_json();
        let back = Plugin::from_json(&json).unwrap();
        assert_eq!(back, p);
        assert_eq!(back.trust(), Trust::IntegrityVerified);
    }

    #[test]
    fn tampering_breaks_trust() {
        let mut p = demo_plugin();
        p.ecus[0].dids[0].name = "tampered".into();
        assert_eq!(p.trust(), Trust::Unsigned);
    }

    #[test]
    fn rejects_wrong_format() {
        let bad = r#"{"format":"something-else","name":"x","ecus":[]}"#;
        assert!(Plugin::from_json(bad).is_err());
    }

    #[test]
    fn security_provider_matches_demo_scheme() {
        let p = demo_plugin();
        let prov = p.ecus[0].security_provider();
        // seed 0x11223344 -> rotl8 = 0x22334411 -> xor 0x1234ABCD
        let key = prov.compute_key(0x01, &[0x11, 0x22, 0x33, 0x44]);
        let expect = (0x2233_4411u32 ^ 0x1234_ABCD).to_be_bytes();
        assert_eq!(key, expect);
    }

    #[test]
    fn older_reprogram_config_keeps_its_digest() {
        // Plugins signed before `checksum_routine_ok` existed must still verify.
        let mut p = demo_plugin();
        p.ecus[0].reprogram.as_mut().unwrap().checksum_routine_ok.clear();
        p.sign();
        let json = p.to_json();
        assert!(!json.contains("checksum_routine_ok"));
        assert_eq!(Plugin::from_json(&json).unwrap().trust(), Trust::IntegrityVerified);
    }

    #[test]
    fn did_render() {
        let d = DidDef { did: 0x0105, name: "ect".into(), name_th: String::new(), kind: DidKind::U8, unit: "°C".into(), factor: 1.0, offset: -40.0, decimals: 0 };
        assert_eq!(d.render(&[0x5A]), "50 °C"); // 90 - 40
    }
}
