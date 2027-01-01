# Aditech Sound

โปรแกรมตัดต่อเสียงฟรีสำหรับ Windows 10/11 (64-bit) ทำงานในเครื่องทั้งหมด
A free offline sound editor for Windows with Quick Jobs and a multitrack timeline. Unzip and run `AditechSound.exe`.

ต่อยอดจาก **SoundCraft** ของทีม ArtCraft (based on SoundCraft by the ArtCraft team), commit `d2468137f23223cc6d21c9055a291ce053b9747d`
สัญญา MIT หรือ Apache-2.0 ตามที่คุณเลือก (MIT OR Apache-2.0). Aditech is not affiliated with or endorsed by the ArtCraft team.

**รุ่นทดสอบ (beta)** ทีมต้นฉบับยังถือว่าหน้าตัดต่อหลายแทร็กของ SoundCraft เป็นรุ่นก่อนอัลฟา ส่วน "งานด่วน" เป็นของที่ Aditech เขียนใหม่ เก็บไฟล์ต้นฉบับไว้เสมอ
Beta: the ArtCraft team still calls SoundCraft pre-alpha. Quick Jobs are new code by Aditech. Keep a copy of your files.

## สิ่งที่ Aditech เพิ่ม (what Aditech added)

- หน้า "งานด่วน" (Quick Jobs) (crates/quick, crates/ui-egui/src/quick.rs)
  - ทำเสียงพูดให้ชัด: ลดเสียงรบกวน ดันเสียงคนพูดเบา ปรับความดังตามมาตรฐาน ทีละไฟล์หรือทั้งโฟลเดอร์
  - คาราโอเกะ: ลดเสียงร้องกลางเพลงสเตอริโอ เปลี่ยนคีย์และความเร็ว
  - เสียงประกาศพร้อมเพลง: เพลงเบาลงเองตอนพูด มีเสียงกริ่งนำ เล่นซ้ำได้
  - ตัดคลิปหรือริงโทน, แปลงไฟล์ (ดึงเสียงจากวิดีโอได้), รวมไฟล์, แบ่งไฟล์ยาวตามนาทีหรือช่วงเงียบ
- ส่งออกเสียงเป็น MP3 และ M4A (ของเดิมได้แค่ WAV, AIFF, FLAC)
- หน้าจอภาษาไทย และฟอนต์ Noto Sans Thai ในตัว (SIL OFL 1.1)
- ปุ่มอัปเดตอยู่ในเมนูช่วยเหลือ โปรแกรมดูว่ามีรุ่นใหม่บนเว็บ Aditech วันละครั้ง (ปิดได้ในหน้าต่างอัปเดต) ไม่ส่งไฟล์หรือข้อมูลของคุณออกไป

ข้อจำกัดที่รู้: การลดเสียงร้องใช้ได้กับเพลงสเตอริโอที่เสียงร้องอยู่ตรงกลาง อาจเหลือเสียงก้อง และเครื่องดนตรีที่อยู่ตรงกลางจะเบาลงด้วย, อ่านไฟล์ WMA ไม่ได้, บางเมนูของหน้าตัดต่อหลายแทร็กยังไม่ทำงาน

## Build

    git clone https://github.com/storytold/soundcraft && cd soundcraft
    git checkout d2468137f23223cc6d21c9055a291ce053b9747d
    git apply aditech-sound.patch         # from the source zip on https://aditech-free.pages.dev
    cargo build --release --target x86_64-pc-windows-gnu -p soundcraft
