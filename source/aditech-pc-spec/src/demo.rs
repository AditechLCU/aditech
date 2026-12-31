//! Sample data for website screenshots only (built with `--features demo`, never shipped).

use crate::model::*;

pub fn fill(r: &mut Report) {
    r.summary = Summary {
        computer: "ADITECH-PC".into(),
        cpu: "12th Gen Intel(R) Core(TM) i7-12700K".into(),
        cpu_detail: crate::i18n::t("12 คอร์ / 20 เธรด · 3.60 GHz").into(),
        ram: "32.0 GB".into(),
        ram_detail: crate::i18n::t("DDR4 · 3200 MT/s · 2/4 สล็อต").into(),
        gpu: "NVIDIA GeForce RTX 4070".into(),
        gpu_detail: "VRAM 12.0 GB".into(),
        board: "ASUS PRIME Z690-P D4".into(),
        board_detail: "BIOS 2803 · 15/03/2024".into(),
        storage: "3.00 TB".into(),
        storage_detail: crate::i18n::t("1.00 TB NVMe SSD + 2.00 TB HDD (จานหมุน) SATA").into(),
        os: "Windows 11 Pro 24H2".into(),
        os_detail: "Build 26100.2605 · 64-bit".into(),
        display: "2560 × 1440 @ 165 Hz".into(),
        display_detail: "LG 27GP850".into(),
        is_admin: false,
    };
    let mut cpu = Section::new("cpu", crate::i18n::t("ซีพียู"), "cpu");
    let mut g = Group::new(crate::i18n::t("ซีพียู")).sub("12th Gen Intel(R) Core(TM) i7-12700K");
    g.row(crate::i18n::t("ชื่อรุ่น"), "12th Gen Intel(R) Core(TM) i7-12700K");
    g.row(crate::i18n::t("รุ่น / สถาปัตยกรรม"), crate::i18n::t("Intel Core รุ่นที่ 12"));
    g.row(crate::i18n::t("คอร์ / เธรด"), crate::i18n::t("12 คอร์ / 20 เธรด"));
    g.row(crate::i18n::t("ความเร็วพื้นฐาน"), "3.60 GHz");
    g.row(crate::i18n::t("ซ็อกเก็ต"), "LGA1700");
    g.row(crate::i18n::t("สถาปัตยกรรม"), "x64 (64-bit)");
    g.row_lv(crate::i18n::t("Virtualization ใน BIOS"), crate::i18n::t("เปิดอยู่"), Level::Good);
    cpu.groups.push(g);
    let mut g = Group::new(crate::i18n::t("แคช"));
    g.row("L1 Data", crate::i18n::t("48 KB ต่อคอร์"));
    g.row("L1 Instruction", crate::i18n::t("32 KB ต่อคอร์"));
    g.row("L2", crate::i18n::t("1280 KB ต่อคอร์"));
    g.row("L3", "25 MB");
    cpu.groups.push(g);
    let mut g = Group::new(crate::i18n::t("รายละเอียดจาก CPUID"));
    g.row("Vendor", "GenuineIntel");
    g.row("Family / Model / Stepping", crate::i18n::t("6h / 97h / 2  (ฐานสิบ 6 / 151 / 2)"));
    g.row(crate::i18n::t("Virtualization (CPU รองรับ)"), "Intel VT-x");
    cpu.groups.push(g);
    let mut g = Group::new(crate::i18n::t("ชุดคำสั่งที่รองรับ"));
    g.row(crate::i18n::t("ชุดคำสั่ง"), "x86-64  ·  MMX  ·  SSE  ·  SSE2  ·  SSE3  ·  SSSE3  ·  SSE4.1  ·  SSE4.2  ·  AVX  ·  FMA3  ·  AES-NI  ·  AVX2  ·  BMI1  ·  BMI2  ·  SHA  ·  VAES  ·  GFNI  ·  AVX-VNNI");
    cpu.groups.push(g);

    let mut ram = Section::new("ram", crate::i18n::t("แรม"), "ram");
    let mut g = Group::new(crate::i18n::t("ภาพรวม"));
    g.row(crate::i18n::t("ติดตั้งทั้งหมด"), "32.0 GB");
    g.row(crate::i18n::t("ชนิด"), "DDR4");
    g.row(crate::i18n::t("ความเร็วที่ใช้งานอยู่"), "3200 MT/s");
    g.row(crate::i18n::t("สล็อตที่ใช้"), crate::i18n::t("2 / 4 สล็อต"));
    g.row(crate::i18n::t("รองรับสูงสุด (ตาม BIOS)"), "128 GB");
    g.row(crate::i18n::t("ช่องสัญญาณ"), crate::i18n::t("น่าจะเป็น Dual channel"));
    ram.groups.push(g);
    for slot in ["DIMM_A2", "DIMM_B2"] {
        let mut g = Group::new(crate::i18n::tf("แผง {0}", &[(slot).to_string()])).sub("16.0 GB DDR4 Kingston");
        g.row(crate::i18n::t("ความจุ"), "16.0 GB");
        g.row(crate::i18n::t("ชนิด"), "DDR4");
        g.row(crate::i18n::t("รูปแบบ"), crate::i18n::t("DIMM (เดสก์ท็อป)"));
        g.row(crate::i18n::t("ความเร็วตามสเปก"), "3200 MT/s");
        g.row(crate::i18n::t("ผู้ผลิต"), "Kingston");
        g.row("Part Number", "KF432C16BB/16");
        g.row(crate::i18n::t("แรงดันไฟ"), "1.35 V");
        ram.groups.push(g);
    }

    let mut gpu = Section::new("gpu", crate::i18n::t("การ์ดจอ"), "gpu");
    let mut g = Group::new("NVIDIA GeForce RTX 4070");
    g.row(crate::i18n::t("ชื่อรุ่น"), "NVIDIA GeForce RTX 4070");
    g.row(crate::i18n::t("ผู้ผลิตชิป"), "NVIDIA");
    g.row(crate::i18n::t("หน่วยความจำการ์ดจอ (VRAM)"), "12.0 GB");
    g.row(crate::i18n::t("ไดรเวอร์"), "32.0.15.6614");
    g.row(crate::i18n::t("วันที่ไดรเวอร์"), "12/11/2024");
    g.row(crate::i18n::t("ความละเอียดปัจจุบัน"), "2560 × 1440 @ 165 Hz");
    g.row(crate::i18n::t("ประเภท"), crate::i18n::t("การ์ดจอแยก"));
    gpu.groups.push(g);
    let mut g = Group::new("Intel(R) UHD Graphics 770");
    g.row(crate::i18n::t("ผู้ผลิตชิป"), "Intel Corporation");
    g.row(crate::i18n::t("ไดรเวอร์"), "31.0.101.5186");
    g.row(crate::i18n::t("ประเภท"), crate::i18n::t("การ์ดจอออนบอร์ด (ในซีพียู)"));
    gpu.groups.push(g);

    let mut st = Section::new("storage", crate::i18n::t("ฮาร์ดดิสก์ / SSD"), "storage");
    let mut g = Group::new("Samsung SSD 980 PRO 1TB").sub("1.00 TB · NVMe SSD").badge(crate::i18n::t("สุขภาพดี"), Level::Good).meter(0.96, Level::Good, crate::i18n::t("อายุที่เหลือ 96%"));
    g.row(crate::i18n::t("ประเภท"), "NVMe SSD");
    g.row_lv(crate::i18n::t("สถานะ"), crate::i18n::t("ปกติ (Healthy)"), Level::Good);
    g.row_lv(crate::i18n::t("อุณหภูมิ"), "41 °C", Level::Good);
    g.row_lv(crate::i18n::t("อายุการใช้งานที่เหลือ"), crate::i18n::t("96% (ใช้ไป 4%)"), Level::Good);
    g.row(crate::i18n::t("ชั่วโมงที่เปิดใช้งาน"), crate::i18n::t("6120 ชม. (≈ 0.7 ปี)"));
    g.row(crate::i18n::t("ตารางพาร์ทิชัน"), "GPT");
    st.groups.push(g);
    let mut g = Group::new("WDC WD20EZBX-00AYRA0").sub(crate::i18n::t("2.00 TB · HDD (จานหมุน) SATA")).badge(crate::i18n::t("สุขภาพดี"), Level::Good);
    g.row(crate::i18n::t("ประเภท"), crate::i18n::t("HDD (จานหมุน) SATA"));
    g.row(crate::i18n::t("ความเร็วรอบ"), "7200 RPM");
    g.row_lv(crate::i18n::t("สถานะ"), crate::i18n::t("ปกติ (Healthy)"), Level::Good);
    st.groups.push(g);
    let mut g = Group::new(crate::i18n::t("ไดรฟ์ C:\\")).meter(0.91, Level::Warn, crate::i18n::t("ใช้ไป 846 GB จาก 931 GB · เหลือ 85 GB"));
    g.row(crate::i18n::t("ระบบไฟล์"), "NTFS");
    g.row_lv(crate::i18n::t("พื้นที่ว่าง"), "85 GB", Level::Warn);
    g.row_lv(crate::i18n::t("คำแนะนำ"), crate::i18n::t("พื้นที่ใกล้เต็ม ควรลบไฟล์ที่ไม่ใช้ เครื่องอาจช้าลง"), Level::Warn);
    st.groups.push(g);

    let mut sec = Section::new("security", crate::i18n::t("ความปลอดภัย / Windows 11"), "security");
    let mut g = Group::new(crate::i18n::t("พร้อมสำหรับ Windows 11 ไหม")).badge(crate::i18n::t("พร้อม"), Level::Good);
    g.row_lv(crate::i18n::t("ซีพียู 64-bit, 2 คอร์, 1 GHz ขึ้นไป"), crate::i18n::t("✔ ผ่าน · 12 คอร์ · 3.60 GHz"), Level::Good);
    g.row_lv(crate::i18n::t("แรม 4 GB ขึ้นไป"), crate::i18n::t("✔ ผ่าน · 32.0 GB"), Level::Good);
    g.row_lv(crate::i18n::t("บูตแบบ UEFI"), crate::i18n::t("✔ ผ่าน · UEFI"), Level::Good);
    g.row_lv("TPM 2.0", crate::i18n::t("✔ ผ่าน · TPM 2.0"), Level::Good);
    sec.groups.push(g);

    let mut bat = Section::new("battery", crate::i18n::t("แบตเตอรี่"), "battery");
    let _ = &mut bat;

    let mut dev = Section::new("devices", crate::i18n::t("เสียง / อุปกรณ์"), "devices");
    let mut g = Group::new(crate::i18n::t("อุปกรณ์ที่มีปัญหา / ยังไม่มีไดรเวอร์")).badge(crate::i18n::t("1 รายการ"), Level::Warn);
    g.row_lv("PCI Simple Communications Controller", crate::i18n::t("ยังไม่ได้ลงไดรเวอร์ (code 28)"), Level::Warn);
    dev.groups.push(g);

    r.sections = vec![cpu, ram, gpu, st, sec, dev];
}
