//! What "locked" means, in Windows' own terms.
//!
//! Uses the same registry settings as Group Policy
//! (Computer Configuration › Administrative Templates › System › Removable Storage Access)
//! plus switching off the USB mass-storage drivers, so it works on Home editions and
//! offline PCs with nothing extra installed. Keyboards, mice, printers etc. are not touched.

pub const POLICY: &str = r"SOFTWARE\Policies\Microsoft\Windows\RemovableStorageDevices";
pub const SERVICES: &str = r"SYSTEM\CurrentControlSet\Services";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cat {
    /// USB flash drives, USB hard disks, SD / memory cards
    Disk,
    CdDvd,
    /// Android / iPhone over a USB cable (MTP / PTP "portable devices")
    Phone,
}

pub const ALL: [Cat; 3] = [Cat::Disk, Cat::CdDvd, Cat::Phone];

impl Cat {
    pub fn title(self) -> &'static str {
        match self {
            Cat::Disk => crate::i18n::t("แฟลชไดรฟ์ · ฮาร์ดดิสก์ USB · SD Card"),
            Cat::CdDvd => crate::i18n::t("แผ่น CD / DVD"),
            Cat::Phone => crate::i18n::t("มือถือที่เสียบสาย USB"),
        }
    }
    pub fn desc(self) -> &'static str {
        match self {
            Cat::Disk => crate::i18n::t("เสียบแล้วไม่ขึ้นไดรฟ์ ทั้งคัดลอกเข้าและออก"),
            Cat::CdDvd => crate::i18n::t("อ่านและเขียนแผ่นไม่ได้"),
            Cat::Phone => crate::i18n::t("Android / iPhone เปิดดูหรือคัดลอกไฟล์ไม่ได้ (ชาร์จไฟได้ปกติ)"),
        }
    }
    /// Device setup classes from the Removable Storage Access policy
    fn classes(self) -> &'static [&'static str] {
        match self {
            Cat::Disk => &["{53f5630d-b6bf-11d0-94f2-00a0c91efb8b}"],
            Cat::CdDvd => &["{53f56308-b6bf-11d0-94f2-00a0c91efb8b}"],
            // both WPD classes, as the "WPD Devices" policy does
            Cat::Phone => &["{6AC27878-A6FA-4155-BA85-F98F491D4F33}", "{F33FDC04-D1AC-4E8E-9A30-19BBD4B108AE}"],
        }
    }
    fn values(self) -> &'static [&'static str] {
        match self {
            Cat::Phone => &["Deny_Read", "Deny_Write"],
            _ => &["Deny_Read", "Deny_Write", "Deny_Execute"],
        }
    }
    /// Drivers to switch off as well (USB disks that report themselves as "fixed"
    /// slip past the removable-disk policy, the drivers catch them).
    fn services(self) -> &'static [&'static str] {
        match self {
            Cat::Disk => &["USBSTOR", "UASPStor"],
            _ => &[],
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Locked,
    Partial,
    Open,
}

/// Minimal registry access, so the logic can be tested without Windows.
pub trait Reg {
    fn get_dword(&self, key: &str, name: &str) -> Option<u32>;
    fn set_dword(&mut self, key: &str, name: &str, v: u32) -> Result<(), String>;
    fn delete_value(&mut self, key: &str, name: &str) -> Result<(), String>;
    fn key_exists(&self, key: &str) -> bool;
}

pub fn state(reg: &dyn Reg, c: Cat) -> State {
    let mut on = 0;
    let mut total = 0;
    for class in c.classes() {
        for v in c.values() {
            total += 1;
            if reg.get_dword(&format!(r"{POLICY}\{class}"), v) == Some(1) {
                on += 1;
            }
        }
    }
    for s in c.services() {
        let key = format!(r"{SERVICES}\{s}");
        if !reg.key_exists(&key) {
            continue; // driver not on this Windows
        }
        total += 1;
        if reg.get_dword(&key, "Start") == Some(4) {
            on += 1;
        }
    }
    match on {
        0 => State::Open,
        n if n == total => State::Locked,
        _ => State::Partial,
    }
}

pub fn lock(reg: &mut dyn Reg, c: Cat) -> Result<(), String> {
    for class in c.classes() {
        for v in c.values() {
            reg.set_dword(&format!(r"{POLICY}\{class}"), v, 1)?;
        }
    }
    for s in c.services() {
        let key = format!(r"{SERVICES}\{s}");
        if reg.key_exists(&key) {
            reg.set_dword(&key, "Start", 4)?; // 4 = disabled
        }
    }
    Ok(())
}

pub fn unlock(reg: &mut dyn Reg, c: Cat) -> Result<(), String> {
    for class in c.classes() {
        for v in c.values() {
            reg.delete_value(&format!(r"{POLICY}\{class}"), v)?;
        }
    }
    for s in c.services() {
        let key = format!(r"{SERVICES}\{s}");
        if reg.key_exists(&key) {
            reg.set_dword(&key, "Start", 3)?; // 3 = Windows default (start on demand)
        }
    }
    Ok(())
}

/// In-memory registry for Linux builds, the demo and tests.
#[cfg_attr(windows, allow(dead_code))]
#[derive(Default)]
pub struct MemReg {
    pub values: std::collections::HashMap<(String, String), u32>,
    pub keys: std::collections::HashSet<String>,
}

#[cfg_attr(windows, allow(dead_code))]
impl MemReg {
    pub fn fresh_windows() -> Self {
        let mut r = MemReg::default();
        for s in ["USBSTOR", "UASPStor"] {
            let k = format!(r"{SERVICES}\{s}");
            r.keys.insert(k.to_lowercase());
            r.values.insert((k.to_lowercase(), "start".into()), 3);
        }
        r
    }
}

impl Reg for MemReg {
    fn get_dword(&self, key: &str, name: &str) -> Option<u32> {
        self.values.get(&(key.to_lowercase(), name.to_lowercase())).cloned()
    }
    fn set_dword(&mut self, key: &str, name: &str, v: u32) -> Result<(), String> {
        self.keys.insert(key.to_lowercase());
        self.values.insert((key.to_lowercase(), name.to_lowercase()), v);
        Ok(())
    }
    fn delete_value(&mut self, key: &str, name: &str) -> Result<(), String> {
        self.values.remove(&(key.to_lowercase(), name.to_lowercase()));
        Ok(())
    }
    fn key_exists(&self, key: &str) -> bool {
        self.keys.contains(&key.to_lowercase())
    }
}

#[cfg(windows)]
pub mod win {
    use super::Reg;
    use windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows_sys::Win32::System::Registry::*;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// HKEY_LOCAL_MACHINE, 64-bit view
    pub struct WinReg;

    impl Reg for WinReg {
        fn get_dword(&self, key: &str, name: &str) -> Option<u32> {
            let mut v = 0u32;
            let mut size = 4u32;
            let r = unsafe {
                RegGetValueW(HKEY_LOCAL_MACHINE, wide(key).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_DWORD | RRF_SUBKEY_WOW6464KEY, std::ptr::null_mut(), &mut v as *mut u32 as *mut _, &mut size)
            };
            (r == 0).then_some(v)
        }

        fn set_dword(&mut self, key: &str, name: &str, v: u32) -> Result<(), String> {
            unsafe {
                let mut h: HKEY = std::ptr::null_mut();
                let r = RegCreateKeyExW(HKEY_LOCAL_MACHINE, wide(key).as_ptr(), 0, std::ptr::null(), REG_OPTION_NON_VOLATILE, KEY_SET_VALUE | KEY_WOW64_64KEY, std::ptr::null(), &mut h, std::ptr::null_mut());
                if r != 0 {
                    return Err(crate::i18n::tf("เปิด {0} ไม่ได้ (รหัส {1})", &[(key).to_string(), (r).to_string()]));
                }
                let r = RegSetValueExW(h, wide(name).as_ptr(), 0, REG_DWORD, &v as *const u32 as *const u8, 4);
                RegCloseKey(h);
                if r != 0 {
                    return Err(crate::i18n::tf("เขียน {0} ไม่ได้ (รหัส {1})", &[(name).to_string(), (r).to_string()]));
                }
            }
            Ok(())
        }

        fn delete_value(&mut self, key: &str, name: &str) -> Result<(), String> {
            unsafe {
                let mut h: HKEY = std::ptr::null_mut();
                let r = RegOpenKeyExW(HKEY_LOCAL_MACHINE, wide(key).as_ptr(), 0, KEY_SET_VALUE | KEY_WOW64_64KEY, &mut h);
                if r == ERROR_FILE_NOT_FOUND {
                    return Ok(());
                }
                if r != 0 {
                    return Err(crate::i18n::tf("เปิด {0} ไม่ได้ (รหัส {1})", &[(key).to_string(), (r).to_string()]));
                }
                let r = RegDeleteValueW(h, wide(name).as_ptr());
                RegCloseKey(h);
                if r != 0 && r != ERROR_FILE_NOT_FOUND {
                    return Err(crate::i18n::tf("ลบ {0} ไม่ได้ (รหัส {1})", &[(name).to_string(), (r).to_string()]));
                }
            }
            Ok(())
        }

        fn key_exists(&self, key: &str) -> bool {
            unsafe {
                let mut h: HKEY = std::ptr::null_mut();
                let r = RegOpenKeyExW(HKEY_LOCAL_MACHINE, wide(key).as_ptr(), 0, KEY_READ | KEY_WOW64_64KEY, &mut h);
                if r == 0 {
                    RegCloseKey(h);
                }
                r == 0
            }
        }
    }
}

/// Removable and CD/DVD drives plugged in right now: (letter, label, is_cd)
pub fn connected_drives() -> Vec<(char, String, bool)> {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
        const DRIVE_REMOVABLE: u32 = 2;
        const DRIVE_CDROM: u32 = 5;
        let mask = GetLogicalDrives();
        let mut out = Vec::new();
        for i in 0..26u32 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let letter = (b'A' + i as u8) as char;
            let root: Vec<u16> = format!("{letter}:\\").encode_utf16().chain(Some(0)).collect();
            let t = GetDriveTypeW(root.as_ptr());
            if t != DRIVE_REMOVABLE && t != DRIVE_CDROM {
                continue;
            }
            let mut name = [0u16; 128];
            let ok = GetVolumeInformationW(root.as_ptr(), name.as_mut_ptr(), name.len() as u32, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), 0);
            let label = if ok != 0 {
                let n = name.iter().position(|c| *c == 0).unwrap_or(0);
                String::from_utf16_lossy(&name[..n])
            } else {
                String::new()
            };
            out.push((letter, label, t == DRIVE_CDROM));
        }
        out
    }
    #[cfg(not(windows))]
    {
        if cfg!(feature = "demo") {
            vec![('E', "KINGSTON".into(), false)]
        } else {
            vec![]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_unlock_roundtrip() {
        let mut r = MemReg::fresh_windows();
        for c in ALL {
            assert_eq!(state(&r, c), State::Open);
        }
        lock(&mut r, Cat::Disk).unwrap();
        assert_eq!(state(&r, Cat::Disk), State::Locked);
        assert_eq!(r.get_dword(r"SYSTEM\CurrentControlSet\Services\USBSTOR", "Start"), Some(4));
        assert_eq!(state(&r, Cat::Phone), State::Open);
        lock(&mut r, Cat::Phone).unwrap();
        lock(&mut r, Cat::CdDvd).unwrap();
        for c in ALL {
            assert_eq!(state(&r, c), State::Locked);
        }
        unlock(&mut r, Cat::Disk).unwrap();
        assert_eq!(state(&r, Cat::Disk), State::Open);
        assert_eq!(r.get_dword(r"SYSTEM\CurrentControlSet\Services\USBSTOR", "Start"), Some(3));
        // someone flipped one value by hand -> partial
        r.set_dword(&format!(r"{POLICY}\{{53f5630d-b6bf-11d0-94f2-00a0c91efb8b}}"), "Deny_Write", 1).unwrap();
        assert_eq!(state(&r, Cat::Disk), State::Partial);
    }

    #[test]
    fn missing_uasp_driver_is_fine() {
        let mut r = MemReg::default();
        let k = format!(r"{SERVICES}\USBSTOR");
        r.set_dword(&k, "Start", 3).unwrap();
        lock(&mut r, Cat::Disk).unwrap();
        assert_eq!(state(&r, Cat::Disk), State::Locked);
        assert!(!r.key_exists(&format!(r"{SERVICES}\UASPStor")));
    }
}
