# Aditech BootMaker — PC เครื่องเดียว ทำแฟลชไดรฟ์บูตให้ได้ทุกอุปกรณ์ (ฟรี)

ดับเบิลคลิก `AditechBootMaker.exe` แล้วกด Yes เมื่อ Windows ถามสิทธิ์ Admin (ต้องใช้เพื่อเขียนแฟลชไดรฟ์)

## หน้าต่าง ๆ
- **สร้างแฟลชไดรฟ์บูต** — เลือกแฟลชไดรฟ์ (เลือกหลายลูกเพื่อเขียนพร้อมกันได้) และไฟล์ ISO / IMG
  - ISO ของ Windows: คัดลอกลง FAT32 บูตได้ทั้ง BIOS และ UEFI แบ่ง install.wim ที่เกิน 4 GB ให้
  - ตัวเลือก Windows: ข้าม TPM / Secure Boot / RAM, บัญชีในเครื่อง, ข้ามคำถามความเป็นส่วนตัว, ไม่เปิด BitLocker เอง, รูปแบบไทยและเขตเวลากรุงเทพฯ, ลบแอปที่ติดมา
  - ไดรเวอร์: เลือกโฟลเดอร์ไดรเวอร์ (.inf) หรือนำไดรเวอร์จากเครื่องนี้ไปด้วย (แก้หน้าติดตั้งมองไม่เห็น SSD)
  - ISO ของ Linux และไฟล์ .img: เขียนทีละเซกเตอร์ แล้วอ่านกลับมาตรวจทุกไบต์
  - ไฟล์บีบอัด .img.xz / .gz / .bz2 / .zip: แตกไฟล์ไปพร้อมกับเขียน ไม่ต้องแตกเอง
  - macOS Recovery (.dmg): ทำแฟลชไดรฟ์บูตสำหรับ Mac ชิป Intel
- **หลาย ISO ในลูกเดียว** — สูงสุด 8 ISO มีเมนูให้เลือกตอนบูต (เครื่อง UEFI และต้องปิด Secure Boot)
- **ดาวน์โหลด OS** — เลือกอุปกรณ์ก่อน (PC for All):
  - PC / โน้ตบุ๊ก: Windows, Linux และ OS อื่น ๆ กว่า 80 ตัว ตรวจ SHA-256 อัตโนมัติ
  - Mac ชิป Intel: macOS Recovery ตั้งแต่ High Sierra ถึงรุ่นล่าสุด จากเซิร์ฟเวอร์ของ Apple ตรวจกับรายการของ Apple
  - Raspberry Pi: รายการทางการของ Raspberry Pi Imager แยกตามรุ่นบอร์ด
  - Steam Deck / เครื่องเกมพกพา: SteamOS Recovery จาก Valve, Bazzite, CachyOS
  - Chromebook: ไฟล์กู้คืนของ Google ทุกรุ่น ตรวจ SHA-1
  - อุปกรณ์อื่น ๆ: ลิงก์วิธีทางการของ iPhone/iPad, Pixel, PlayStation, Xbox, Armbian, LibreELEC, Home Assistant, OpenWrt
  - ตรวจ SHA-256 ของไฟล์ที่มีอยู่
- **ตรวจแฟลชไดรฟ์** — จับแฟลชไดรฟ์ปลอมที่โกงความจุ และวัดความเร็วอ่าน/เขียนจริง (ไม่ลบไฟล์เดิม)
- **สำรอง / ซ่อม** — สำรองทั้งลูกเป็น .img, กู้คืน, ซ่อมให้กลับเป็นแฟลชไดรฟ์ปกติ (exFAT / FAT32 / NTFS)
- **CD / DVD** — เขียน ISO ลงแผ่นด้วยตัวเขียนแผ่นของ Windows และอ่านแผ่นเก็บเป็นไฟล์ ISO

## ความปลอดภัย
แสดงเฉพาะแฟลชไดรฟ์และ SD Card เท่านั้น ดิสก์ที่มี Windows จะไม่แสดง ตรวจซ้ำก่อนเริ่ม และถามยืนยันทุกครั้งก่อนลบ

## ถ้าเปิดไม่ขึ้น
ดูไฟล์ `%TEMP%\aditech-bootmaker-error.txt` หรือเติม `--dx` ต่อท้ายใน shortcut

MIT License · https://aditech-free.pages.dev/bootmaker.html
เมนูหลาย ISO ใช้ GNU GRUB 2 (GPL-3.0) ดู THIRD-PARTY.md
