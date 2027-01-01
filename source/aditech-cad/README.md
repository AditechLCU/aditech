# Aditech CAD

โปรแกรมเขียนแบบฟรีสำหรับ Windows 10/11 (64-bit) เปิดและบันทึก DWG / DXF ทำงานในเครื่อง
A free offline 2D CAD program for Windows that opens and saves DWG and DXF. Unzip and run `AditechCAD.exe`.

ต่อยอดจาก **CADCraft** ของทีม ArtCraft (based on CADCraft by the ArtCraft team), commit `ce49bdcd13078f8bf596525f4b277bbc67a7ea8a`
สัญญา MIT หรือ Apache-2.0 ตามที่คุณเลือก (MIT OR Apache-2.0). Aditech is not affiliated with or endorsed by the ArtCraft team.
AutoCAD และ DWG เป็นเครื่องหมายการค้าของ Autodesk, Inc. ซึ่งไม่เกี่ยวข้องกับโปรแกรมนี้ (AutoCAD and DWG are trademarks of Autodesk, Inc., which has no connection with this program.)

**รุ่นทดสอบ (beta)** โปรแกรมต้นฉบับยังอยู่ระหว่างพัฒนา เก็บไฟล์ต้นฉบับไว้เสมอ และบันทึกเป็นชื่อใหม่
Beta: the original program is still being developed. Always keep your original files and save under a new name.

## สิ่งที่ Aditech เพิ่ม (what Aditech added)

- หน้า "งานด่วน" (Quick Jobs, `crates/quick`, `crates/ui-egui/src/quickjobs.rs`) 6 งาน
  - แปลนจากรายการห้อง ผนัง ประตู หน้าต่าง เฟอร์นิเจอร์ เส้นบอกขนาด ตารางพื้นที่
  - ผังที่ดินจากพิกัดหมุดหรือความยาวด้าน เนื้อที่ไร่ งาน ตารางวา เทียบกับโฉนด ไฟล์ KML
  - แบ่งแปลงที่ดิน ถนนกลางหรือเลียบหน้า ราคาแต่ละแปลง
  - แบบบันได ผังพื้นและรูปตัด ตรวจตามกฎกระทรวง ฉบับที่ 55 (พ.ศ. 2543) ข้อ 23
  - ถอดปริมาณตามเลเยอร์และบล็อก เป็น CSV
  - พิมพ์และแปลงทั้งโฟลเดอร์ เป็น PDF PNG SVG DXF DWG และบอกให้รู้เมื่อมีวัตถุ 3 มิติหรือวัตถุพิเศษที่แสดงไม่ได้
- เมนู หน้าต่าง และคำถามของคำสั่งเป็นภาษาไทย เปลี่ยนเป็นภาษาอื่นได้
- ปุ่มอัปเดตอยู่ในเมนูช่วยเหลือ โปรแกรมดูว่ามีรุ่นใหม่บนเว็บ Aditech วันละครั้ง (ปิดได้ในหน้าต่างอัปเดต) ไม่ส่งไฟล์หรือข้อมูลของคุณออกไป

ข้อจำกัดที่รู้ (limits)

- **ไม่ใช่การรังวัด** เนื้อที่คำนวณจากตัวเลขที่ใส่ ใช้แทนงานของช่างรังวัดหรือสำนักงานที่ดินไม่ได้ (not a survey)
- **ไม่ใช่แบบขออนุญาตก่อสร้าง** ต้องให้สถาปนิกหรือวิศวกรตรวจและเซ็น ไม่มีการคำนวณโครงสร้าง (not a permit drawing, no structural design)
- ข้อบัญญัติท้องถิ่นอาจเข้มกว่ากฎกระทรวง เช่น กรุงเทพฯ
- งาน 3 มิติและวัตถุพิเศษบางชนิดไม่รองรับ โปรแกรมจะเตือนก่อนบันทึกถ้ามีอะไรจะหายไป
- ชื่อคำสั่งที่พิมพ์และข้อความตอบกลับบางส่วนยังเป็นอังกฤษ

## Build

    git clone https://github.com/storytold/cadcraft && cd cadcraft
    git checkout ce49bdcd13078f8bf596525f4b277bbc67a7ea8a
    git apply aditech-cad.patch          # from the source zip on https://aditech-free.pages.dev
    git clone https://github.com/storytold/craft-fonts ../craft-fonts    # Thai and other letters
    export CRAFT_FONTS_DIR=$(realpath ../craft-fonts)
    cargo build --release --target x86_64-pc-windows-gnu -p cadcraft
