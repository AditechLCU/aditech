//! Several ISOs on one USB drive. Each ISO gets its own FAT32 partition; a small first partition holds a
//! GRUB 2 menu (UEFI) that hands over to the chosen partition's own boot loader. Works for Windows setup
//! and for Linux ISOs that boot from FAT32 (Ubuntu, Mint, Debian, Fedora...). UEFI only; Secure Boot off.

use std::path::PathBuf;

use crate::disk::{self, human, Disk, Job};
use crate::i18n::{t, tf};
use crate::image::Kind;

/// GRUB 2.12 for x86-64 UEFI with the modules the menu needs (GPL-3.0, see THIRD-PARTY.md).
pub const GRUB_EFI: &[u8] = include_bytes!("../assets/grub/BOOTX64.EFI");
pub const MAX_ISOS: usize = 8;
const MENU_MB: u64 = 128;

#[derive(Clone)]
pub struct Entry {
    pub path: PathBuf,
    pub kind: Kind,
}

/// Menu titles: GRUB here has no Thai font, so plain ASCII.
pub fn title(p: &std::path::Path) -> String {
    let s: String = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default().chars().map(|c| if c.is_ascii_graphic() || c == ' ' { c } else { '_' }).filter(|c| *c != '"' && *c != '\\' && *c != '$').collect();
    if s.trim().is_empty() {
        "ISO".into()
    } else {
        s
    }
}

pub fn menu_cfg(titles: &[String]) -> String {
    let mut c = String::from("# Aditech BootMaker multi-boot menu\nset timeout=15\nset default=0\nset menu_color_normal=white/black\nset menu_color_highlight=black/light-cyan\n");
    for (i, title) in titles.iter().enumerate() {
        c.push_str(&format!(
            "menuentry \"{title}\" {{\n  search --no-floppy --label --set=root ABM{}\n  chainloader /EFI/BOOT/BOOTX64.EFI\n}}\n",
            i + 1
        ));
    }
    c.push_str("menuentry \"Firmware setup (BIOS / UEFI)\" {\n  fwsetup\n}\nmenuentry \"Restart\" {\n  reboot\n}\nmenuentry \"Shut down\" {\n  halt\n}\n");
    c
}

/// Room for one ISO: its files plus 5 % and 128 MB, rounded up to 1 MB.
pub fn part_size(total: u64) -> u64 {
    let s = total + total / 20 + 128 * 1024 * 1024;
    s.div_ceil(1 << 20) << 20
}

pub fn run(disk: &Disk, entries: &[Entry], job: &Job) -> Result<(), String> {
    if entries.is_empty() {
        return Err(t("ยังไม่ได้เพิ่มไฟล์ ISO").to_string());
    }
    // 1. look at every ISO before touching the drive
    let mut sizes = vec![];
    for (i, e) in entries.iter().enumerate() {
        job.set_stage(tf("ตรวจไฟล์ ISO {0}/{1}", &[(i + 1).to_string(), entries.len().to_string()]));
        let letter = disk::mount(&e.path)?;
        let r = disk::scan_source(letter, e.kind).and_then(|s| {
            if !s.root.join("EFI").join("BOOT").join("BOOTX64.EFI").exists() {
                return Err(tf("{0} บูตแบบ UEFI ไม่ได้ (ไม่มี EFI\\BOOT\\BOOTX64.EFI) ใส่รวมกับไฟล์อื่นไม่ได้", &[title(&e.path)]));
            }
            Ok(s.total)
        });
        disk::dismount(&e.path);
        let total = r?;
        let size = part_size(total);
        if size > 32 << 30 {
            return Err(tf("{0} ใหญ่เกิน 32 GB", &[title(&e.path)]));
        }
        sizes.push(size);
    }
    let need: u64 = sizes.iter().sum::<u64>() + (MENU_MB << 20) + (16 << 20);
    if need > disk.size {
        return Err(tf("ไฟล์ทั้งหมดต้องใช้พื้นที่ {0} แต่แฟลชไดรฟ์มี {1}", &[human(need), human(disk.size)]));
    }
    // 2. partitions
    job.set_stage(t("ล้างและสร้างพาร์ทิชันใหม่ (FAT32)"));
    disk::init_disk(disk.number, true)?;
    let menu = disk::new_fat_partition(disk.number, true, &format!("{MENU_MB}MB"), "ABMMENU", false)?;
    let mroot = PathBuf::from(format!("{menu}:\\"));
    std::fs::create_dir_all(mroot.join("EFI").join("BOOT")).map_err(|e| e.to_string())?;
    std::fs::write(mroot.join("EFI").join("BOOT").join("BOOTX64.EFI"), GRUB_EFI).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(mroot.join("aditech")).map_err(|e| e.to_string())?;
    let titles: Vec<String> = entries.iter().map(|e| title(&e.path)).collect();
    std::fs::write(mroot.join("aditech").join("menu.cfg"), menu_cfg(&titles)).map_err(|e| e.to_string())?;
    // 3. one partition per ISO
    for (i, (e, size)) in entries.iter().zip(&sizes).enumerate() {
        job.cancelled_pub()?;
        job.set_stage(tf("เตรียมพาร์ทิชันสำหรับ {0}", &[titles[i].clone()]));
        let dst = disk::new_fat_partition(disk.number, true, &size.to_string(), &format!("ABM{}", i + 1), false)?;
        let letter = disk::mount(&e.path)?;
        let r = disk::scan_source(letter, e.kind).and_then(|s| disk::copy_source(&s, dst, job));
        disk::dismount(&e.path);
        r.map_err(|err| format!("{}: {err}", titles[i]))?;
    }
    job.set_stage(t("เสร็จแล้ว"));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu() {
        let c = menu_cfg(&["Win11_24H2".into(), "ubuntu-24.04".into()]);
        assert!(c.contains("--set=root ABM1") && c.contains("--set=root ABM2"));
        assert_eq!(c.matches("menuentry").count(), 5);
        assert_eq!(title(std::path::Path::new("iso/ลินุกซ์ \"x\".iso")), "_______ x");
        assert_eq!(part_size(1 << 30) % (1 << 20), 0);
        assert!(GRUB_EFI.starts_with(b"MZ"));
    }
}
