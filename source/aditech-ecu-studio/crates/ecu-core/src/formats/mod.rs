//! Readers and writers for ECU file formats.

pub mod ihex;
pub mod srec;

use crate::Format;

/// Detects the format from the content (file names are often wrong).
pub fn detect(bytes: &[u8]) -> Format {
    let head = &bytes[..bytes.len().min(4096)];
    let text = head.iter().all(|b| b.is_ascii_hexdigit() || matches!(b, b':' | b'S' | b's' | b'\r' | b'\n' | b' ' | b'\t'));
    if !text {
        return Format::Bin;
    }
    let first = head.iter().copied().find(|b| !b.is_ascii_whitespace());
    match first {
        Some(b':') => Format::IntelHex,
        Some(b'S') | Some(b's') => Format::SRecord,
        _ => Format::Bin,
    }
}

pub(crate) fn hex_bytes(s: &str, line: usize) -> crate::Result<Vec<u8>> {
    if s.len() % 2 != 0 {
        return Err(crate::Error::Parse { line, msg: "odd number of hex digits".into() });
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|_| crate::Error::Parse { line, msg: format!("not a hex number: {}", &s[i..i + 2]) }))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects() {
        assert_eq!(detect(b":020000040800F2\n"), Format::IntelHex);
        assert_eq!(detect(b"S00F000068656C6C6F202020202000003C\n"), Format::SRecord);
        assert_eq!(detect(&[0x00, 0xFF, 0x3A]), Format::Bin);
        assert_eq!(detect(b"0123"), Format::Bin);
    }
}
