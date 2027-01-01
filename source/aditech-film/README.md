# Aditech Film

โปรแกรมวิดีโอฟรีสำหรับ Windows 10/11 (64-bit) ทำงานในเครื่องทั้งหมด ไม่มีลายน้ำ
A free offline video editor for Windows with Quick Jobs and a multitrack timeline. No watermark. Unzip and run `AditechFilm.exe`.

ต่อยอดจาก **FilmCraft** ของทีม ArtCraft (based on FilmCraft by the ArtCraft team), commit `5a1dcee991cd920338c7fa9eb81d4581a9d2da61`
สัญญา MIT หรือ Apache-2.0 ตามที่คุณเลือก (MIT OR Apache-2.0). Aditech is not affiliated with or endorsed by the ArtCraft team.

**รุ่นทดสอบ (beta)** ทีมต้นฉบับยังถือว่า FilmCraft เป็นรุ่นอัลฟา ส่วน "งานด่วน" เป็นของที่ Aditech เขียนใหม่ เก็บไฟล์ต้นฉบับไว้เสมอ
Beta: the ArtCraft team still calls FilmCraft alpha. Quick Jobs are new code by Aditech. Keep a copy of your files.

## สิ่งที่ Aditech เพิ่ม (what Aditech added)

- หน้า "งานด่วน" (Quick Jobs) ทั้ง 10 งาน (crates/quick, crates/ui-egui/src/quick.rs)
  - ย่อวิดีโอให้ไม่เกินขนาดที่กำหนด
  - ตัดหัวตัดท้าย และต่อวิดีโอ โดยไม่บีบอัดภาพซ้ำเมื่อทำได้
  - ตัดช่วงเงียบ หรือส่งรอยตัดไปวางบนไทม์ไลน์
  - เปลี่ยนเป็น 9:16, 4:5, 1:1, 16:9
  - ฝังซับไตเติล ใส่โลโก้หรือชื่อร้าน
  - ทำเสียงพูดให้ชัดและใส่เพลงที่เบาลงตอนพูด โดยไม่แตะภาพ
  - ทำวิดีโอจากรูปถ่าย, แยกเสียงเป็น MP3/M4A, ทำ GIF, ดึงภาพนิ่ง
- อ่านวิดีโอจากเครื่องบันทึกกล้องวงจรปิดได้กว้างขึ้น โดยดูจากข้อมูลภาพจริงแทนชื่อชนิดที่เขียนไว้ในไฟล์ AVI และอ่าน DivX, Xvid, MPEG-2 ใน AVI, เสียง G.711 กับ AAC และไฟล์ Hikvision แบบ IMKH (2027.1.1)
- ซับและข้อความไทยขึ้นบรรทัดใหม่ระหว่างคำ และอ่านไฟล์ซับไทยแบบเก่า (TIS-620 / Windows-874)
- หน้าจอภาษาไทย และคำของกรอบโปรแกรมในภาษาอื่นอีก 17 ภาษาที่เดิมเป็นอังกฤษ
- ปุ่มอัปเดตอยู่ในเมนูช่วยเหลือ โปรแกรมดูว่ามีรุ่นใหม่บนเว็บ Aditech วันละครั้ง (ปิดได้ในหน้าต่างอัปเดต) ไม่ส่งไฟล์หรือข้อมูลของคุณออกไป
- การถอดเสียงเป็นข้อความจะดาวน์โหลดโมเดลเมื่อคุณสั่งเท่านั้น

ข้อจำกัดที่รู้: งานด่วนใช้ซีพียูล้วนและสร้างไฟล์ MP4 แบบ H.264, การส่งออก H.265 และ AV1 ทำได้ในหน้าตัดต่อเฉพาะเครื่องที่การ์ดจอรองรับ, ชื่อค่าของเอฟเฟกต์ลึก ๆ และหน้า Lined Script ยังเป็นภาษาอังกฤษ, GIF ยาวได้ไม่เกินหนึ่งนาที

## Build

    git clone https://github.com/storytold/filmcraft && cd filmcraft
    git checkout 5a1dcee991cd920338c7fa9eb81d4581a9d2da61
    git apply aditech-film.patch          # from the source zip on https://aditech-free.pages.dev
    git clone https://github.com/storytold/craft-fonts ../craft-fonts
    # our build leaves out the Mincho, WenKai and Noto Sans CJK faces and adds Kanit, Prompt, Sarabun and TH Sarabun PSK
    CRAFT_FONTS_DIR=$PWD/../craft-fonts cargo build --release --target x86_64-pc-windows-gnu -p filmcraft
