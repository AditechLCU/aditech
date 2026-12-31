# Aditech Software Update All — อัปเดตแอป ไดรเวอร์ และ Windows ในที่เดียว (ฟรี)

ดับเบิลคลิก `AditechSoftwareUpdateAll.exe` (Windows จะถามสิทธิ์ Admin ให้กด Yes) โปรแกรมจะตรวจทั้งเครื่องให้เอง (1–3 นาที)

## ตรวจอะไรบ้าง
- **โปรแกรม Aditech** (แท็บ "แอป Aditech") — หาโปรแกรม Aditech ในเครื่อง เทียบรุ่นกับเว็บ Aditech แล้วอัปเดตให้ (ตรวจ SHA-256 ก่อนทุกครั้ง)
  ตัวที่ยังไม่มีกดติดตั้งได้เลย พร้อมทางลัดในเมนู Start
- **แอป** — ทุกแอปที่ winget ของ Microsoft รู้จัก (Chrome, Discord, 7-Zip, VLC, Steam, Zoom, Python, Visual C++ ฯลฯ)
  โหลดจากผู้พัฒนาโดยตรงและตรวจความถูกต้องของไฟล์ เลือก "ข้ามตัวนี้" สำหรับแอปที่ต้องใช้รุ่นเก่าได้
- **ไดรเวอร์** — จาก Windows Update (ผ่านการรับรองจาก Microsoft) รวมไดรเวอร์ "ทางเลือก" ที่ปกติซ่อนอยู่
  เมาส์ คีย์บอร์ด ปริ้นเตอร์ การ์ดเสียง Wi-Fi บลูทูธ ชิปเซ็ต การ์ดจอ
- **อุปกรณ์ทั้งหมดในเครื่อง** — รุ่นและวันที่ของไดรเวอร์ และอุปกรณ์ที่ยังไม่มีไดรเวอร์ (เครื่องหมายตกใจใน Device Manager)
  ถ้าไม่มีไดรเวอร์ใน Windows Update มีปุ่มค้นใน Microsoft Update Catalog ด้วยรหัสอุปกรณ์
- **โปรแกรมของผู้ผลิต** — ดูว่ามีอุปกรณ์ยี่ห้ออะไร แล้วแนะนำโปรแกรมของยี่ห้อนั้น
  Logitech G HUB / Options+, Razer Synapse, Corsair iCUE, SteelSeries GG, Intel Driver & Support Assistant,
  Dell Command Update, Lenovo System Update, HP Support Assistant, และเว็บไดรเวอร์ทางการของ NVIDIA, AMD,
  HP, Canon, Epson, Brother, ASUS, Acer, MSI, GIGABYTE
- **BIOS / เฟิร์มแวร์** — แสดงรุ่นและอายุ BIOS, อัปเดตจาก Windows Update (Dell, HP, Lenovo, Surface ฯลฯ)
  หรือผ่านโปรแกรมของผู้ผลิตเครื่อง, คอมประกอบเอง (ASUS, MSI, GIGABYTE, ASRock) พาไปหน้า BIOS ของรุ่นนั้น
  เช็กก่อนอัปเดต: ต้องเสียบสายชาร์จ แบต 30% ขึ้นไป และเตือน/พัก BitLocker ให้ 1 รีสตาร์ท
  โปรแกรมไม่แฟลช BIOS เอง ใช้ตัวแฟลชของ Windows หรือของผู้ผลิตเท่านั้น
- **Windows Update** — อัปเดตความปลอดภัย Defender และ .NET

## ระบบกันพัง
- สร้างจุดคืนค่า (Restore Point) ก่อนอัปเดตไดรเวอร์ ถ้าสร้างไม่ได้จะไม่อัปเดตให้
- ไดรเวอร์การ์ดจอ BIOS และอัปเดต "ทางเลือก" ไม่ได้ติ๊กไว้ให้
- ไม่ใช้ฐานข้อมูลไดรเวอร์ที่ไม่รู้ที่มา ใช้แหล่งจาก Microsoft และผู้ผลิตเท่านั้น

## ต้องมี
- อินเทอร์เน็ต
- winget (มากับ Windows 11 / Windows 10 ติดตั้ง "App Installer" จาก Microsoft Store — โปรแกรมมีปุ่มพาไป)

## ถ้าเปิดไม่ขึ้น
ดูไฟล์ `%TEMP%\aditech-software-update-all-error.txt` หรือเติม `--dx` ต่อท้ายใน shortcut

MIT License · https://aditech-free.pages.dev/
