# Aditech Light

โปรแกรมจัดการและแต่งรูปถ่ายฟรีสำหรับ Windows 10/11 (64-bit) ทำงานในเครื่อง ไม่มีลายน้ำของเรา
A free offline photo library and RAW developer for Windows with Quick Jobs that work on whole folders. Unzip and run `AditechLight.exe`.

ต่อยอดจาก **LightCraft** ของทีม ArtCraft (based on LightCraft by the ArtCraft team), commit `5d42c68594d8c072158739690787f6b080d1787b`
สัญญา MIT หรือ Apache-2.0 ตามที่คุณเลือก (MIT OR Apache-2.0). Aditech is not affiliated with or endorsed by the ArtCraft team.

**รุ่นทดสอบ (beta)** ทีมต้นฉบับยังถือว่า LightCraft เป็นรุ่นอัลฟา ส่วน "งานด่วน" เป็นของที่ Aditech เขียนใหม่ เก็บรูปต้นฉบับและสำรองคลังไว้เสมอ
Beta: the ArtCraft team still calls LightCraft alpha. Quick Jobs are new code by Aditech. Keep a copy of your photos.

## สิ่งที่ Aditech เพิ่ม (what Aditech added)

- หน้า "งานด่วน" (Quick Jobs) ทั้ง 9 งาน (crates/quick, crates/ui-egui/src/quick.rs)
  - แต่งรูปทั้งโฟลเดอร์: วัดแสงและสีของแต่ละรูปก่อนแก้ ปรับเส้นขอบฟ้า ลดนอยส์ตามค่า ISO มี 8 สไตล์
  - โทนเดียวกันทุกรูปจากรูปต้นแบบหนึ่งรูป
  - ย่อ จำกัดขนาดไฟล์ ลายน้ำข้อความหรือโลโก้ ตั้งชื่อใหม่ ลบ GPS
  - คัดรูปเบลอและรูปจังหวะเดียวกัน (วิธีวัดความคมเขียนใหม่) ไฟล์ RAW, JPEG และ XMP ของรูปเดียวกันอยู่ด้วยกัน
  - แผ่นรวมรูปพร้อมเลข (PDF, รูป, CSV) และรวมไฟล์ต้นฉบับจากเลขที่ลูกค้าส่งมา อ่านเลขไทยได้
  - จัดโฟลเดอร์ตามวันที่ถ่าย ตรวจไฟล์ที่คัดลอกทุกไฟล์
  - HDR, พาโนรามา, ฟิล์มเนกาทีฟ
- หน้าจอภาษาไทย วันที่แบบไทย และลายน้ำภาษาไทยที่วรรณยุกต์ไม่ซ้อนกัน
- "แต่งต่อใน Aditech Photo" หาโปรแกรมให้เองถ้าวางโฟลเดอร์ไว้ข้างกัน
- ปุ่มอัปเดตอยู่ในเมนูช่วยเหลือ โปรแกรมดูว่ามีรุ่นใหม่บนเว็บ Aditech วันละครั้ง (ปิดได้ในหน้าต่างอัปเดต) ไม่ส่งไฟล์หรือข้อมูลของคุณออกไป
- ไม่เปิดให้โปรแกรมอื่นควบคุมหน้าต่างนี้

ข้อจำกัดที่รู้: ข้อความลึก ๆ บางส่วนยังเป็นภาษาอังกฤษ, Nikon NEF แบบ High Efficiency และไฟล์ RAW บีบอัดบางแบบเปิดได้แค่ภาพตัวอย่าง

โปรแกรมต่ออินเทอร์เน็ตเมื่อคุณเปิดดูแผนที่ หรือกดดาวน์โหลดฐานข้อมูลเลนส์ ชื่อสถานที่ หรือโมเดล AI เท่านั้น
It goes online only when you open a map or press Download for lens data, place names or AI models.

## Build

    git clone https://github.com/storytold/lightcraft && cd lightcraft
    git checkout 5d42c68594d8c072158739690787f6b080d1787b
    git apply aditech-light.patch        # from the source zip on https://aditech-free.pages.dev
    git clone https://github.com/storytold/craft-fonts ../craft-fonts
    # our build leaves out the Mincho, WenKai and Noto Sans CJK faces and adds Kanit, Prompt, Sarabun and TH Sarabun PSK
    CRAFT_FONTS_DIR=$PWD/../craft-fonts cargo build --release --target x86_64-pc-windows-gnu -p lightcraft --features heif
