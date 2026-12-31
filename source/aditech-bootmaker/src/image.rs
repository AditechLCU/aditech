//! Looks inside an image file to decide how it should be written.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Windows setup ISO: copied to a FAT32 drive (install.wim split when over 4 GB)
    Windows,
    /// "Hybrid" ISO (most Linux) or raw disk image: written sector by sector
    Raw,
    /// Other ISO that is not hybrid: files copied to FAT32, boots on UEFI
    FilesUefi,
    /// macOS Recovery (BaseSystem.dmg): partition written to a GPT drive for Intel Macs
    MacDmg,
}

#[derive(Clone, Debug)]
pub struct Info {
    pub kind: Kind,
    pub label: String,
    pub size: u64,
    pub is_iso: bool,
    /// compressed image (.xz, .gz, .bz2, .zip): unpacked while writing
    pub pack: crate::packed::Pack,
}

/// Reads the ISO 9660 volume label (sector 16), if there is one.
fn iso_label(head: &[u8]) -> Option<String> {
    let pvd = head.get(0x8000..0x8800)?;
    if pvd[0] != 1 || &pvd[1..6] != b"CD001" {
        return None;
    }
    Some(String::from_utf8_lossy(&pvd[40..72]).trim().to_string())
}

/// UDF volumes are announced with "NSR02"/"NSR03" after the ISO descriptors.
fn has_udf(head: &[u8]) -> bool {
    (16..32).any(|s| head.get(s * 2048 + 1..s * 2048 + 6).map(|id| id == b"NSR02" || id == b"NSR03").unwrap_or(false))
}

/// A boot sector with at least one partition entry: the image can be written as it is.
fn has_mbr(head: &[u8]) -> bool {
    if head.len() < 512 || head[510] != 0x55 || head[511] != 0xAA {
        return false;
    }
    (0..4).any(|i| {
        let e = &head[0x1BE + i * 16..0x1BE + i * 16 + 16];
        e[4] != 0 && e[12..16] != [0, 0, 0, 0]
    })
}

pub fn looks_windows(label: &str) -> bool {
    // Microsoft labels: CCCOMA_X64FRE_EN-US_DV9, CPBA_A64FRE_..., CENA_X64FREV_..., J_CCSA_X64FRE_...
    let l = label.to_ascii_uppercase();
    l.contains("FRE_") || l.contains("FREV_") || l.starts_with("CCCOMA") || l.starts_with("CCSA") || l.starts_with("CPBA") || l.contains("WIN")
}

pub fn classify(head: &[u8], size: u64, is_iso_name: bool) -> Info {
    let label = iso_label(head).unwrap_or_default();
    let is_iso = !label.is_empty() || is_iso_name;
    let kind = if has_mbr(head) {
        Kind::Raw
    } else if is_iso && (looks_windows(&label) || has_udf(head)) {
        Kind::Windows
    } else if is_iso {
        Kind::FilesUefi
    } else {
        Kind::Raw
    };
    Info { kind, label, size, is_iso, pack: crate::packed::detect_head(head) }
}

pub fn inspect(path: &Path) -> std::io::Result<Info> {
    if crate::dmg::is_dmg(path) {
        let size = std::fs::metadata(path)?.len();
        return Ok(Info { kind: Kind::MacDmg, label: "macOS".into(), size, is_iso: false, pack: crate::packed::Pack::None });
    }
    let mut f = File::open(path)?;
    let size = f.seek(SeekFrom::End(0))?;
    f.seek(SeekFrom::Start(0))?;
    let mut head = vec![0u8; 64 * 1024];
    let mut got = 0;
    while got < head.len() {
        let n = f.read(&mut head[got..])?;
        if n == 0 {
            break;
        }
        got += n;
    }
    head.truncate(got);
    let iso_name = path.extension().map(|e| e.eq_ignore_ascii_case("iso")).unwrap_or(false);
    let info = classify(&head, size, iso_name);
    if info.pack != crate::packed::Pack::None {
        return Ok(Info { kind: Kind::Raw, label: String::new(), size, is_iso: false, pack: info.pack });
    }
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn iso(label: &str, udf: bool, mbr: bool) -> Vec<u8> {
        let mut h = vec![0u8; 64 * 1024];
        h[0x8000] = 1;
        h[0x8001..0x8006].copy_from_slice(b"CD001");
        let mut l = label.as_bytes().to_vec();
        l.resize(32, b' ');
        h[0x8028..0x8048].copy_from_slice(&l);
        if udf {
            h[18 * 2048 + 1..18 * 2048 + 6].copy_from_slice(b"NSR02");
        }
        if mbr {
            h[510] = 0x55;
            h[511] = 0xAA;
            h[0x1BE + 4] = 0x17;
            h[0x1BE + 12] = 0x40;
        }
        h
    }

    #[test]
    fn kinds() {
        assert_eq!(classify(&iso("CCCOMA_X64FRE_EN-US_DV9", true, false), 6 << 30, true).kind, Kind::Windows);
        assert_eq!(classify(&iso("Ubuntu 24.04 LTS amd64", false, true), 6 << 30, true).kind, Kind::Raw);
        assert_eq!(classify(&iso("SOME_TOOL", false, false), 1 << 20, true).kind, Kind::FilesUefi);
        assert_eq!(classify(&iso("SOME_TOOL", false, false), 1 << 20, true).label, "SOME_TOOL");
        // raw .img without ISO descriptors
        let mut img = vec![0u8; 64 * 1024];
        img[510] = 0x55;
        img[511] = 0xAA;
        img[0x1BE + 4] = 0x0C;
        img[0x1BE + 12] = 1;
        let i = classify(&img, 4 << 30, false);
        assert_eq!(i.kind, Kind::Raw);
        assert!(!i.is_iso);
    }
}
