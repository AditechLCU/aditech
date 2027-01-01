# Aditech Vector

โปรแกรมวาดภาพเวกเตอร์ฟรีสำหรับ Windows 10/11 (64-bit) ทำงานในเครื่องทั้งหมด ไม่มีลายน้ำ
A free offline drawing program for Windows with Quick Jobs for logos, stickers, signs, QR codes and labels. Unzip and run `AditechVector.exe`.

ต่อยอดจาก **VectorCraft** ของทีม ArtCraft (based on VectorCraft by the ArtCraft team), commit `a12ab85c05c863a093fd5d123ced00d52bffaa21`
สัญญา MIT หรือ Apache-2.0 ตามที่คุณเลือก (MIT OR Apache-2.0). Aditech is not affiliated with or endorsed by the ArtCraft team.

**รุ่นทดสอบ (beta)** ทีมต้นฉบับยังถือว่า VectorCraft เป็นรุ่นอัลฟา ส่วน "งานด่วน" เป็นของที่ Aditech เขียนใหม่ เก็บไฟล์ต้นฉบับไว้เสมอ
Beta: the ArtCraft team still calls VectorCraft alpha. Quick Jobs are new code by Aditech. Keep a copy of your files.

## สิ่งที่ Aditech เพิ่ม (what Aditech added)

- หน้า "งานด่วน" (Quick Jobs) ทั้ง 9 งาน (crates/quick, crates/ui-egui/src/quick.rs)
  - แปลงโลโก้ที่เล็กหรือไม่ชัด ลายเซ็น และภาพถ่ายเป็นเวกเตอร์ โดยล้างรอยบีบอัด JPEG และหาสีจริงของโลโก้ก่อนลอกเส้น
  - สติกเกอร์พร้อมเส้นตัด (สีพิเศษ CutContour) เรียงเต็มแผ่น พร้อมไฟล์เส้นตัด SVG และ DXF
  - ชุดไฟล์โลโก้ครบ: พิมพ์ รูปพื้นใส แบบสีเดียว ไอคอนเว็บ แผ่นรหัสสี
  - ป้ายร้านและป้ายไวนิลตามขนาดจริง
  - คิวอาร์โค้ด โดยลองอ่านทุกโค้ดก่อนบันทึก
  - ป้ายชื่อ ป้ายราคาพร้อมบาร์โค้ด ป้ายที่อยู่ เกียรติบัตร จากไฟล์ Excel หรือ CSV (รวม CSV ไทยแบบเก่า TIS-620)
  - โปสเตอร์ใหญ่จากกระดาษ A4 หลายแผ่น, ไฟล์พร้อมส่งโรงพิมพ์ (PDF/X), แปลงชนิดไฟล์ทีละมาก ๆ
- หน้าจอภาษาไทย
- ปุ่มอัปเดตอยู่ในเมนูช่วยเหลือ โปรแกรมดูว่ามีรุ่นใหม่บนเว็บ Aditech วันละครั้ง (ปิดได้ในหน้าต่างอัปเดต) ไม่ส่งไฟล์หรือข้อมูลของคุณออกไป
- ไม่เปิดให้โปรแกรมอื่นควบคุมหน้าต่างนี้

ข้อจำกัดที่รู้: ชื่อเอฟเฟกต์ แปรง และคำสั่งลึก ๆ บางส่วนยังเป็นภาษาอังกฤษ, ไฟล์ .ai และ .cdr เปิดได้แต่บางส่วนอาจไม่ตรงทั้งหมด, เครื่องหมายสำหรับเครื่องตัด Silhouette และ Roland ยังไม่เคยลองกับเครื่องจริง

## Build

    git clone https://github.com/storytold/vectorcraft && cd vectorcraft
    git checkout a12ab85c05c863a093fd5d123ced00d52bffaa21
    git apply aditech-vector.patch        # from the source zip on https://aditech-free.pages.dev
    git clone https://github.com/storytold/craft-fonts ../craft-fonts
    # our build leaves out the Mincho, WenKai and Noto Sans CJK faces and adds Kanit, Prompt, Sarabun and TH Sarabun PSK
    CRAFT_FONTS_DIR=$PWD/../craft-fonts cargo build --release --target x86_64-pc-windows-gnu -p vectorcraft
