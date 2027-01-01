# Aditech Toon

โปรแกรมทำการ์ตูนเคลื่อนไหว 2D สติกเกอร์ และหนังการ์ตูนพูดได้ ฟรีสำหรับ Windows 10/11 (64-bit) ทำงานในเครื่อง
A free offline program for 2D cartoons, stickers and talking films on Windows. Unzip and run `AditechToon.exe`.

ต่อยอดจาก **AniCraft** ของทีม ArtCraft (based on AniCraft by the ArtCraft team), commit `a34e95a858b1365780ff57fd7f031753dc59c7b3`
สัญญา MIT หรือ Apache-2.0 ตามที่คุณเลือก (MIT OR Apache-2.0). Aditech is not affiliated with or endorsed by the ArtCraft team.
ชื่อแอปและโปรแกรมที่กล่าวถึงเป็นเครื่องหมายการค้าของเจ้าของแต่ละราย ซึ่งไม่เกี่ยวข้องกับโปรแกรมนี้ (Names of apps and programs are trademarks of their owners, who have no connection with this program.)

**รุ่นทดสอบ (beta)** โปรแกรมต้นฉบับยังอยู่ระหว่างพัฒนา เก็บไฟล์ต้นฉบับไว้เสมอ และบันทึกเป็นชื่อใหม่
Beta: the original program is still being developed. Always keep your original files and save under a new name.

## สิ่งที่ Aditech เพิ่ม (what Aditech added)

- หน้า "งานด่วน" (Quick Jobs, `crates/quick`, `src/quickjobs.rs`) 7 งาน มีตัวอย่างเล่นให้ดูก่อนทำไฟล์ ไม่ต้องมีการ์ดจอ
  - ตัวการ์ตูนขยับ ตัวละครที่ Aditech วาดเอง 16 ตัว 24 ท่า เปลี่ยนสี ใส่คำพูด และเลือกฉากหลังได้
  - เสียงพูดเป็นหนังการ์ตูน ปากขยับตามเสียง กะพริบตาและขยับมือเอง ใช้ตัวละครหรือรูปของตัวเองก็ได้
  - ทำรูปนิ่งให้มีชีวิต 12 แบบ เช่น หายใจ โยก กระโดด และพลิ้วเหมือนธง
  - ชุดสติกเกอร์ 8, 16 หรือ 24 ตัว ขนาดตรงตามที่ LINE, Telegram, Discord และ WhatsApp กำหนด
  - ภาพวาดบนกระดาษ ถ่ายรูปด้วยมือถือ แล้วโปรแกรมดัดตรง ล้างกระดาษ และเล่นเป็นการ์ตูน
  - แปลง GIF, WebP, APNG, MP4, WebM, แผ่นสไปรต์ และโฟลเดอร์รูปไปมา พร้อมกำหนดขนาดไฟล์สูงสุด
  - สมุดภาพพลิกบน A4 ตัดทีเดียวทั้งปึกแล้วเลขเรียงกันเลย
- เอาผลไปแก้ต่อในสตูดิโอได้ มีเลเยอร์และคีย์เฟรมครบ รวมเสียงพูด
- ภาษาไทยในเมนู แผง และคำแนะนำ ตัดบรรทัดตามคำไทย ข้อความทางเทคนิคบางส่วนและคู่มือยังเป็นภาษาอังกฤษ
- ปุ่มอัปเดตอยู่ในเมนูช่วยเหลือ โปรแกรมดูว่ามีรุ่นใหม่บนเว็บ Aditech วันละครั้ง (ปิดได้ในหน้าต่างอัปเดต) ไม่ส่งไฟล์หรือข้อมูลของคุณออกไป

ข้อจำกัดที่รู้ (limits)

- ปากขยับตามเสียงสระและความดัง ไม่ได้ฟังออกเป็นคำ เสียงที่มีเพลงประกอบดัง ๆ จะขยับไม่ตรง
- ขนาดสติกเกอร์ทำตามข้อกำหนดที่ค้นได้เมื่อธันวาคม 2026 ควรดูหน้าของแต่ละแอปอีกครั้งก่อนส่ง และการอนุมัติเป็นของแอปนั้น
- WhatsApp ต้องนำไฟล์เข้าแอปทำสติกเกอร์บนมือถือเอง
- รูปเดียวที่ทำให้ขยับถูกดัดทั้งรูป แขนขาไม่ได้ขยับแยกกัน
- สตูดิโอใช้ ffmpeg เมื่อส่งออกหรือนำเข้าวิดีโอ (ติดตั้งแยก) แต่งานด่วนทำ MP4 และ WebM ได้เอง

## Build

    git clone https://github.com/storytold/anicraft && cd anicraft
    git checkout a34e95a858b1365780ff57fd7f031753dc59c7b3
    git apply aditech-toon.patch        # from the source zip on https://aditech-free.pages.dev
    cargo build --release --target x86_64-pc-windows-gnu -p anicraft
