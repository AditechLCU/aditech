# Aditech Cleaner — ล้างขยะแบบจัดเต็ม แต่ปลอดภัย (ฟรี)

ดับเบิลคลิก `AditechCleaner.exe` (Windows จะถามสิทธิ์ Admin ให้กด Yes) โปรแกรมจะสแกนให้เอง แล้วกด **"ล้างที่เลือก"**

## 🟢 ปลอดภัย (ติ๊กไว้ให้แล้ว)
- ไฟล์ชั่วคราว Temp ของผู้ใช้และ Windows (เฉพาะที่เก่ากว่า 1 วัน)
- แคชเบราว์เซอร์ Chrome · Edge · Brave · Vivaldi · Firefox (รหัสผ่าน บุ๊กมาร์ก ประวัติไม่โดน)
- แคชอินเทอร์เน็ตของ Windows (INetCache)
- Crash Dump: MEMORY.DMP · Minidump · CrashDumps · LiveKernelReports
- รายงานข้อผิดพลาด (WER)
- Log ของ Windows: Logs · WindowsUpdate · CBS · Panther · setupapi · Diagnosis
- ไฟล์ดาวน์โหลดอัปเดต Windows และ Delivery Optimization
- แคชรูปตัวอย่าง (thumbcache)
- แคชของแอป: Discord · Spotify · Steam · VS Code · Teams · Zoom
- แคช Shader ของเกม/การ์ดจอ: DirectX · NVIDIA · AMD · Intel (ไม่ได้ติ๊กไว้ เกมอาจกระตุกครั้งแรก)
- ถังขยะ (ไม่ได้ติ๊กไว้ เพราะลบถาวร)

## 🟡 ขั้นสูง (ไม่ได้ติ๊กไว้ อ่านผลข้างเคียงก่อน)
- Prefetch — เครื่องจะเปิดโปรแกรมช้าลงช่วงแรก
- Event Logs — ดูประวัติปัญหาย้อนหลังไม่ได้
- ล้าง WinSxS ด้วย DISM ของ Microsoft (และแบบ ResetBase ซึ่งถอนอัปเดตไม่ได้อีก)
- Windows.old / $Windows.~BT / $Windows.~WS ด้วยตัวล้างของ Windows — ย้อนกลับ Windows รุ่นก่อนไม่ได้

## 🔴 ไม่ลบเด็ดขาด
WinSxS (ลบไฟล์เอง), Windows\Installer, DriverStore, SoftwareDistribution ทั้งโฟลเดอร์, AppData\Roaming,
Packages, Programs, ProgramData, User Data ของเบราว์เซอร์ทั้งโฟลเดอร์ และไฟล์งานของคุณ
(Downloads · Desktop · Documents · Pictures · Videos ดูไฟล์ใหญ่แล้วเลือกย้ายลงถังขยะเองได้ในแท็บ "ไฟล์ใหญ่")

## ระบบป้องกัน
- ลบเฉพาะในโฟลเดอร์ที่กำหนด มีตัวกันไม่ให้ลบ C:\, C:\Windows, System32 หรือโฟลเดอร์ผู้ใช้ทั้งก้อน
- ไม่ตามทางลัดของโฟลเดอร์ (symlink / junction)
- ไฟล์ที่เปิดใช้อยู่จะข้ามไป
- บันทึกประวัติการล้างไว้ที่ `%LOCALAPPDATA%\Aditech\Cleaner\history.txt`

## ถ้าเปิดไม่ขึ้น
ดูไฟล์ `%TEMP%\aditech-cleaner-error.txt` หรือเติม `--dx` ต่อท้ายใน shortcut

MIT License · https://aditech-free.pages.dev/
