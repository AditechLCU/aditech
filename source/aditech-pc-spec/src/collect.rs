//! Runs every collector and assembles the report. Called on a background thread.

use std::time::Instant;

use sysinfo::{DiskKind, Disks};

use crate::cpuid;
use crate::model::*;

pub fn collect_all() -> Report {
    let start = Instant::now();
    let cid = cpuid::read();
    let mut r = Report::default();

    #[cfg(feature = "demo")]
    crate::demo::fill(&mut r);
    #[cfg(all(windows, not(feature = "demo")))]
    crate::collect_windows::collect(&mut r, &cid);
    #[cfg(all(not(windows), not(feature = "demo")))]
    generic(&mut r, &cid);

    #[cfg(not(feature = "demo"))]
    add_volumes(&mut r);

    r.generated = chrono::Local::now().format("%d/%m/%Y %H:%M:%S").to_string();
    r.took_ms = start.elapsed().as_millis();
    let _ = &cid;
    r
}

/// Drive letters / mount points with a usage meter (all platforms, via sysinfo).
#[allow(dead_code)]
fn add_volumes(r: &mut Report) {
    let Ok(disks) = Disks::new_with_refreshed_list() else { return };
    let mut groups = Vec::new();
    for d in &disks {
        let total = d.total_space();
        if total == 0 {
            continue;
        }
        let free = d.available_space();
        let used = total.saturating_sub(free);
        let frac = used as f32 / total as f32;
        let lv = if frac > 0.95 { Level::Bad } else if frac > 0.85 { Level::Warn } else { Level::Good };
        let mount = d.mount_point().to_string_lossy().to_string();
        let label = d.name().to_string_lossy().to_string();
        let title = if label.is_empty() || label == mount { crate::i18n::tf("ไดรฟ์ {0}", &[(mount).to_string()]) } else { crate::i18n::tf("ไดรฟ์ {0}  {1}", &[(mount).to_string(), (label).to_string()]) };
        let mut g = Group::new(title).meter(frac, lv, crate::i18n::tf("ใช้ไป {0} จาก {1} · เหลือ {2}", &[(bytes(used)).to_string(), (bytes(total)).to_string(), (bytes(free)).to_string()]));
        g.row(crate::i18n::t("ความจุ"), bytes(total));
        g.row(crate::i18n::t("ใช้ไป"), format!("{} ({:.0}%)", bytes(used), frac * 100.0));
        g.row_lv(crate::i18n::t("พื้นที่ว่าง"), bytes(free), lv);
        g.row(crate::i18n::t("ระบบไฟล์"), d.file_system().to_string_lossy().to_string());
        g.row(crate::i18n::t("ชนิด"), match d.kind() { DiskKind::SSD => "SSD", DiskKind::HDD => "HDD", _ => "" });
        if d.is_removable() {
            g.row(crate::i18n::t("ถอดได้"), crate::i18n::t("ใช่ (USB / การ์ด)"));
        }
        if frac > 0.9 {
            g.row_lv(crate::i18n::t("คำแนะนำ"), crate::i18n::t("พื้นที่ใกล้เต็ม ควรลบไฟล์ที่ไม่ใช้ เครื่องอาจช้าลง"), lv);
        }
        groups.push(g);
    }
    if groups.is_empty() {
        return;
    }
    if let Some(s) = r.sections.iter_mut().find(|s| s.id == "storage") {
        s.groups.extend(groups);
    } else {
        let mut s = Section::new("storage", crate::i18n::t("ฮาร์ดดิสก์ / SSD"), "storage");
        s.groups = groups;
        let pos = r.sections.iter().position(|s| s.id == "network").unwrap_or(r.sections.len());
        r.sections.insert(pos, s);
    }
}

/// Non-Windows fallback (used for development on Linux; the shipped build is Windows).
#[cfg(all(not(windows), not(feature = "demo")))]
fn generic(r: &mut Report, cid: &cpuid::CpuIdInfo) {
    use sysinfo::System;
    let Ok(mut sys) = System::new_all() else { return };
    sys.refresh_all();
    let mut sm = Summary::default();

    let mut cpu = Section::new("cpu", crate::i18n::t("ซีพียู"), "cpu");
    let brand = if cid.brand.is_empty() { sys.cpus().first().map(|c| c.brand().to_string()).unwrap_or_default() } else { cid.brand.clone() };
    let cores = System::physical_core_count().unwrap_or(0);
    let threads = sys.cpus().len();
    let freq = sys.cpus().first().map(|c| c.frequency()).unwrap_or(0);
    let mut g = Group::new(crate::i18n::t("ซีพียู")).sub(brand.clone());
    g.row(crate::i18n::t("ชื่อรุ่น"), brand.clone());
    g.opt(crate::i18n::t("รุ่น / สถาปัตยกรรม"), cpuid::generation_hint(&brand));
    g.row(crate::i18n::t("คอร์ / เธรด"), crate::i18n::tf("{0} คอร์ / {1} เธรด", &[(cores).to_string(), (threads).to_string()]));
    if freq > 0 {
        g.row(crate::i18n::t("ความเร็ว"), mhz(freq));
    }
    g.row(crate::i18n::t("สถาปัตยกรรม"), System::cpu_arch());
    cpu.groups.push(g);
    let mut g = Group::new(crate::i18n::t("รายละเอียดจาก CPUID"));
    g.row("Vendor", cid.vendor.clone());
    if cid.family > 0 {
        g.row("Family / Model / Stepping", format!("{:X}h / {:X}h / {}", cid.family, cid.model, cid.stepping));
    }
    g.opt(crate::i18n::t("Hypervisor ที่ตรวจพบ"), cid.hypervisor.clone());
    g.opt(crate::i18n::t("Virtualization (CPU รองรับ)"), cid.virtualization.map(|v| v.to_string()));
    cpu.groups.push(g);
    let mut cache = Group::new(crate::i18n::t("แคช"));
    if cid.l1d_kb > 0 { cache.row("L1 Data", crate::i18n::tf("{0} KB ต่อคอร์", &[(cid.l1d_kb).to_string()])); }
    if cid.l1i_kb > 0 { cache.row("L1 Instruction", crate::i18n::tf("{0} KB ต่อคอร์", &[(cid.l1i_kb).to_string()])); }
    if cid.l2_kb > 0 { cache.row("L2", format!("{} KB", cid.l2_kb)); }
    if cid.l3_kb > 0 { cache.row("L3", if cid.l3_kb >= 1024 { format!("{} MB", cid.l3_kb / 1024) } else { format!("{} KB", cid.l3_kb) }); }
    cpu.groups.push(cache);
    if !cid.features.is_empty() {
        let mut f = Group::new(crate::i18n::t("ชุดคำสั่งที่รองรับ"));
        f.row(crate::i18n::t("ชุดคำสั่ง"), cid.features.join("  ·  "));
        cpu.groups.push(f);
    }
    sm.cpu = brand;
    sm.cpu_detail = crate::i18n::tf("{0} คอร์ / {1} เธรด", &[(cores).to_string(), (threads).to_string()]);

    let mut mem = Section::new("ram", crate::i18n::t("แรม"), "ram");
    let mut g = Group::new(crate::i18n::t("ภาพรวม"));
    g.row(crate::i18n::t("ติดตั้งทั้งหมด"), bytes(sys.total_memory()));
    g.row("Swap", bytes(sys.total_swap()));
    mem.groups.push(g);
    sm.ram = bytes(sys.total_memory());

    let mut os = Section::new("os", crate::i18n::t("ระบบปฏิบัติการ"), "os");
    let mut g = Group::new(crate::i18n::t("ระบบ"));
    g.row(crate::i18n::t("ระบบปฏิบัติการ"), System::long_os_version().unwrap_or_default());
    g.opt("Kernel", System::kernel_long_version().ok());
    g.row(crate::i18n::t("ชื่อเครื่อง"), System::host_name().unwrap_or_default());
    g.row(crate::i18n::t("เปิดเครื่องมาแล้ว"), duration(System::uptime().unwrap_or(0)));
    os.groups.push(g);
    sm.os = System::long_os_version().unwrap_or_default();
    sm.computer = System::host_name().unwrap_or_default();

    r.summary = sm;
    r.sections = vec![cpu, mem, os];
}
