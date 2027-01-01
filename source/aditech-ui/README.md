# Aditech UI

โปรแกรมทำหน้าจอแอป ภาพโพสต์ และไอคอนฟรีสำหรับ Windows 10/11 (64-bit) ทำงานในเครื่อง
A free offline program for app screens, posts and icons on Windows. Unzip and run `AditechUI.exe`.

ต่อยอดจาก **FigCraft** ของทีม ArtCraft (based on FigCraft by the ArtCraft team), commit `c728e39d7a57c876335f94334e0bd279ce1a8ba9`
สัญญา MIT หรือ Apache-2.0 ตามที่คุณเลือก (MIT OR Apache-2.0). Aditech is not affiliated with or endorsed by the ArtCraft team.
Figma เป็นเครื่องหมายการค้าของ Figma, Inc. ซึ่งไม่เกี่ยวข้องกับโปรแกรมนี้ (Figma is a trademark of Figma, Inc., which has no connection with this program.)

**รุ่นทดสอบ (beta)** โปรแกรมต้นฉบับยังอยู่ระหว่างพัฒนา เก็บไฟล์ต้นฉบับไว้เสมอ และบันทึกเป็นชื่อใหม่
Beta: the original program is still being developed. Always keep your original files and save under a new name.

## สิ่งที่ Aditech เพิ่ม (what Aditech added)

- หน้า "งานด่วน" (Quick Jobs, `crates/quick`, `crates/ui-egui/src/quickjobs.rs`) 6 งาน มีภาพตัวอย่างให้ดูก่อนสร้าง
  - หน้าจอแอปจากรายการ พิมพ์ทีละบรรทัด ได้หน้าจอที่กดไปมาได้ ทั้งโทนสว่างและมืด พร้อมหน้าเว็บให้ลองบนมือถือ
  - โพสต์ครบทุกขนาดจากการพิมพ์ครั้งเดียวหรือจาก Excel
  - ภาพสำหรับ App Store และ Google Play หลายภาษา
  - ชุดไอคอนแอปสำหรับ iPhone, Android, เว็บ และ Windows จัดโฟลเดอร์ให้พร้อมใช้
  - ดีไซน์หลายภาษา ส่งข้อความออกเป็น Excel แล้วนำคำแปลกลับมา ย่อตัวหนังสือให้พอดีกรอบ
  - ตรวจดีไซน์ ความชัดของสี ขนาดปุ่ม และระยะบรรทัดของวรรณยุกต์ไทย ได้รายงานและสำเนาที่ซ่อมแล้ว
- ฟอนต์ไทย 5 แบบมากับโปรแกรม (IBM Plex Sans Thai, Kanit, Prompt, Mitr, Sarabun) ใช้ทำงานขายได้ (SIL Open Font License)
- ภาษาไทยครบทั้งเมนู แผง และคำสั่ง เปลี่ยนเป็นภาษาอื่นได้
- "แก้ไขใน Aditech Photo" เปิดรูปในโปรแกรม Aditech Photo ถ้าวางไว้ในโฟลเดอร์ข้าง ๆ กัน
- ปุ่มอัปเดตอยู่ในเมนูช่วยเหลือ โปรแกรมดูว่ามีรุ่นใหม่บนเว็บ Aditech วันละครั้ง (ปิดได้ในหน้าต่างอัปเดต) ไม่ส่งไฟล์หรือข้อมูลของคุณออกไป
- ไม่ตั้งเซิร์ฟเวอร์สาธารณะสำหรับแชร์ไฟล์ไว้ให้

ข้อจำกัดที่รู้ (limits)

- ไม่มีการแปลภาษาอัตโนมัติ ต้องเติมคำแปลเองหรือให้คนแปลเติมใน Excel
- การเปิดไฟล์ .fig ของ Figma ได้เพียงบางส่วน โปรแกรมจะบอกว่าอะไรหายไป
- หน้าจอที่ได้เป็นดีไซน์และโปรโตไทป์ ไม่ใช่แอปที่ติดตั้งได้
- ผลตรวจดีไซน์บอกได้เฉพาะสิ่งที่วัดได้ ควรให้คนจริงลองใช้ด้วย

## Build

    git clone https://github.com/storytold/figcraft && cd figcraft
    git checkout c728e39d7a57c876335f94334e0bd279ce1a8ba9
    git apply aditech-ui.patch              # from the source zip on https://aditech-free.pages.dev
    git clone https://github.com/storytold/craft-fonts ../craft-fonts    # other letters
    export CRAFT_FONTS_DIR=$(realpath ../craft-fonts) FIGCRAFT_DEFAULT_SERVER=
    cargo build --release --target x86_64-pc-windows-gnu -p figcraft
