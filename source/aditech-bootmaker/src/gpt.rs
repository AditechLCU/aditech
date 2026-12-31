//! A GUID partition table with one partition, for the macOS Recovery drive (512-byte sectors).

pub const SECTOR: u64 = 512;
/// partition starts at 1 MiB
pub const START_LBA: u64 = 2048;

pub const HFS_PLUS: &str = "48465300-0000-11AA-AA11-00306543ECAC";
pub const APFS: &str = "7C3457EF-0000-11AA-AA11-00306543ECAC";

/// GUID text to the mixed-endian bytes GPT stores.
pub fn guid_bytes(s: &str) -> [u8; 16] {
    let hex: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    let b: Vec<u8> = (0..16).map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap()).collect();
    let mut o = [0u8; 16];
    o[0..4].copy_from_slice(&[b[3], b[2], b[1], b[0]]);
    o[4..6].copy_from_slice(&[b[5], b[4]]);
    o[6..8].copy_from_slice(&[b[7], b[6]]);
    o[8..16].copy_from_slice(&b[8..16]);
    o
}

fn random_guid() -> [u8; 16] {
    use std::hash::{BuildHasher, Hasher};
    let mut g = [0u8; 16];
    for half in 0..2 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(half);
        g[half as usize * 8..half as usize * 8 + 8].copy_from_slice(&h.finish().to_le_bytes());
    }
    g[6] = (g[6] & 0x0F) | 0x40;
    g[8] = (g[8] & 0x3F) | 0x80;
    g
}

pub struct Layout {
    /// LBA 0..2048 (protective MBR, primary header, entries, padding)
    pub primary: Vec<u8>,
    /// the last 33 sectors of the disk (backup entries + backup header)
    pub backup: Vec<u8>,
    pub backup_offset: u64,
}

/// `disk_bytes`: size of the whole drive; `part_bytes`: size of the partition (multiple of 512).
pub fn build(disk_bytes: u64, part_bytes: u64, type_guid: &str, name: &str) -> Result<Layout, String> {
    let n = disk_bytes / SECTOR;
    let part_sectors = part_bytes.div_ceil(SECTOR);
    if n < START_LBA + part_sectors + 34 {
        return Err("disk too small".into());
    }
    let last_usable = n - 34;
    // partition entry array: 128 entries x 128 bytes
    let mut entries = vec![0u8; 128 * 128];
    entries[0..16].copy_from_slice(&guid_bytes(type_guid));
    entries[16..32].copy_from_slice(&random_guid());
    entries[32..40].copy_from_slice(&START_LBA.to_le_bytes());
    entries[40..48].copy_from_slice(&(START_LBA + part_sectors - 1).to_le_bytes());
    for (i, u) in name.encode_utf16().take(36).enumerate() {
        entries[56 + i * 2..58 + i * 2].copy_from_slice(&u.to_le_bytes());
    }
    let entries_crc = crc32fast::hash(&entries);
    let disk_guid = random_guid();
    let header = |my: u64, alt: u64, entries_lba: u64| -> Vec<u8> {
        let mut h = vec![0u8; SECTOR as usize];
        h[0..8].copy_from_slice(b"EFI PART");
        h[8..12].copy_from_slice(&0x0001_0000u32.to_le_bytes());
        h[12..16].copy_from_slice(&92u32.to_le_bytes());
        h[24..32].copy_from_slice(&my.to_le_bytes());
        h[32..40].copy_from_slice(&alt.to_le_bytes());
        h[40..48].copy_from_slice(&34u64.to_le_bytes());
        h[48..56].copy_from_slice(&last_usable.to_le_bytes());
        h[56..72].copy_from_slice(&disk_guid);
        h[72..80].copy_from_slice(&entries_lba.to_le_bytes());
        h[80..84].copy_from_slice(&128u32.to_le_bytes());
        h[84..88].copy_from_slice(&128u32.to_le_bytes());
        h[88..92].copy_from_slice(&entries_crc.to_le_bytes());
        let crc = crc32fast::hash(&h[0..92]);
        h[16..20].copy_from_slice(&crc.to_le_bytes());
        h
    };
    let mut primary = vec![0u8; (START_LBA * SECTOR) as usize];
    // protective MBR
    let size = (n - 1).min(0xFFFF_FFFF) as u32;
    primary[446 + 1..446 + 4].copy_from_slice(&[0x00, 0x02, 0x00]);
    primary[446 + 4] = 0xEE;
    primary[446 + 5..446 + 8].copy_from_slice(&[0xFF, 0xFF, 0xFF]);
    primary[446 + 8..446 + 12].copy_from_slice(&1u32.to_le_bytes());
    primary[446 + 12..446 + 16].copy_from_slice(&size.to_le_bytes());
    primary[510] = 0x55;
    primary[511] = 0xAA;
    primary[512..1024].copy_from_slice(&header(1, n - 1, 2));
    primary[1024..1024 + entries.len()].copy_from_slice(&entries);
    let mut backup = entries.clone();
    backup.extend_from_slice(&header(n - 1, 1, n - 33));
    Ok(Layout { primary, backup, backup_offset: (n - 33) * SECTOR })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout() {
        assert_eq!(&guid_bytes(HFS_PLUS)[..4], &[0x00, 0x53, 0x46, 0x48]);
        assert_eq!(&guid_bytes(HFS_PLUS)[8..], &[0xAA, 0x11, 0x00, 0x30, 0x65, 0x43, 0xEC, 0xAC]);
        let l = build(16 << 30, 800 << 20, HFS_PLUS, "Install macOS").unwrap();
        assert_eq!(l.primary.len(), 1 << 20);
        assert_eq!(&l.primary[512..520], b"EFI PART");
        assert_eq!(l.backup.len(), 33 * 512);
        assert_eq!(&l.backup[l.backup.len() - 512..l.backup.len() - 504], b"EFI PART");
        // header CRC checks out
        let mut h = l.primary[512..604].to_vec();
        let crc = u32::from_le_bytes(h[16..20].try_into().unwrap());
        h[16..20].fill(0);
        assert_eq!(crc32fast::hash(&h), crc);
        assert!(build(1 << 20, 800 << 20, HFS_PLUS, "x").is_err());
    }
}
