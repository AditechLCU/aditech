# aditech-update

หน้าต่างอัปเดตที่ทุกโปรแกรม Aditech ใช้ร่วมกัน (Windows, Rust, MIT)

- `start(id, name, version)` ไว้บรรทัดแรกของ `main`: จบงานอัปเดตที่เพิ่งทำ และดูรุ่นใหม่วันละครั้ง ผู้ใช้ปิดได้
- `open()` คือปุ่มอัปเดต: อ่าน `versions.json` จากเว็บ Aditech โหลด zip ตรวจ SHA-256 เปลี่ยนไฟล์ แล้วเปิดโปรแกรมใหม่ ถ้าพลาดกลางทางจะคืนไฟล์เดิม
- ส่งแค่คำขอไฟล์สองไฟล์นี้ ไม่ส่งข้อมูลของผู้ใช้
- รับไฟล์จาก `aditech-free.pages.dev` และ `github.com/AditechLCU/aditech` เท่านั้น

โปรแกรมเล็กใช้โฟลเดอร์นี้ผ่าน `path = "../aditech-update"` โปรแกรมใหญ่มีสำเนาอยู่ใน `crates/aditech-update` ของตัวเอง

ทดสอบ: `cargo test` และตัวอย่าง `examples/demo.rs` (ตั้ง `ADITECH_UPDATE_URL` ตอนคอมไพล์เพื่อใช้เซิร์ฟเวอร์ทดสอบ)
