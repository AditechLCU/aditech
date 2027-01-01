# Aditech Texture

โปรแกรมลงสี ลายผิว รอยสึก และโลโก้บนโมเดล 3D ฟรีสำหรับ Windows 10/11 (64-bit) ทำงานในเครื่อง
A free offline program that puts colour, wear and logos on 3D models on Windows. Unzip and run `AditechTexture.exe`.

ต่อยอดจาก **TextureCraft** ของทีม ArtCraft (based on TextureCraft by the ArtCraft team), commit `b7ce09a0476635466e057dc75b9cc1540ddce437`
สัญญา MIT หรือ Apache-2.0 ตามที่คุณเลือก (MIT OR Apache-2.0). Aditech is not affiliated with or endorsed by the ArtCraft team.
ชื่อเอนจินและเกมที่กล่าวถึงเป็นเครื่องหมายการค้าของเจ้าของแต่ละราย ซึ่งไม่เกี่ยวข้องกับโปรแกรมนี้ (Names of engines and games are trademarks of their owners, who have no connection with this program.)

**รุ่นทดสอบ (beta)** โปรแกรมต้นฉบับยังอยู่ระหว่างพัฒนา เก็บไฟล์ต้นฉบับไว้เสมอ และบันทึกเป็นชื่อใหม่
Beta: the original program is still being developed. Always keep your original files and save under a new name.

## สิ่งที่ Aditech เพิ่ม (what Aditech added)

- หน้า "งานด่วน" (Quick Jobs, `crates/quick`, `crates/ui-egui/src/quickjobs.rs`) 7 งาน มีภาพตัวอย่างให้ดูก่อนสร้าง ไม่ต้องมีการ์ดจอ
  - ตกแต่งโมเดล เลือกวัสดุ สี รอยสึก คราบ และฝุ่น แล้วได้โมเดลพร้อมเท็กซ์เจอร์จัดตามเอนจิน (Unity, Unreal, Godot, Blender, Roblox, glTF)
  - หลายแบบในแผ่นเดียว โมเดลเดียวในหลายวัสดุหรือหลายสี มีชื่อกำกับ
  - โลโก้และข้อความบนโมเดล พิมพ์ไทยได้ สระและวรรณยุกต์อยู่ถูกที่
  - โมเดลหมุนได้ เป็น GIF วิดีโอ MP4 หรือหน้าเว็บไฟล์เดียวที่หมุนดูด้วยนิ้วได้
  - รูปเดียวสำหรับเกมเก่า วาดแสงเงาลงเท็กซ์เจอร์ใบเดียว สำหรับเกมอย่าง GTA San Andreas
  - เท็กซ์เจอร์สำหรับเอนจินอื่น แปลงทั้งโฟลเดอร์ และดูจากรูปว่านอร์มอลเป็นแบบ OpenGL หรือ DirectX
  - ตรวจโมเดล หารู หน้ากลับด้าน UV ทับกัน และรูปที่หายไป ได้รายงานพร้อมสำเนาที่ซ่อมแล้ว
- เปิดโมเดลแล้วเก็บสีและลายเดิมมาเป็นเลเยอร์ให้ (glTF, DAE, OBJ และอื่น ๆ)
- ข้อความไทยบนโมเดล และฟอนต์ไทย 6 แบบมากับโปรแกรม ใช้ทำงานขายได้ (SIL Open Font License)
- ภาษาไทยครบทั้งเมนู แผง และคำสั่ง ตัดบรรทัดตามคำไทย เปลี่ยนเป็นภาษาอื่นได้
- ปุ่มอัปเดตอยู่ในเมนูช่วยเหลือ โปรแกรมดูว่ามีรุ่นใหม่บนเว็บ Aditech วันละครั้ง (ปิดได้ในหน้าต่างอัปเดต) ไม่ส่งไฟล์หรือข้อมูลของคุณออกไป

ข้อจำกัดที่รู้ (limits)

- งานด่วนใช้ CPU อย่างเดียว เครื่องช้าอาจใช้เวลาหลายนาทีต่องาน
- สตูดิโอระบายสีควรมีการ์ดจอที่รองรับ Direct3D 12 หรือ Vulkan
- UV ที่ทำให้ใหม่อัตโนมัติเหมาะกับงานทั่วไป งานละเอียดควรคลี่ UV เอง
- โปรแกรมไม่เขียนไฟล์ DFF และ TXD ของ GTA ต้องนำ OBJ และรูปไปใส่ด้วยเครื่องมืออื่น
- เมนู "เปิดใน MaterialCraft" ใช้ได้เฉพาะเครื่องที่ติดตั้ง MaterialCraft ซึ่งเป็นอีกโปรแกรมหนึ่ง

## Build

    git clone https://github.com/storytold/texturecraft && cd texturecraft
    git checkout b7ce09a0476635466e057dc75b9cc1540ddce437
    git apply aditech-texture.patch         # from the source zip on https://aditech-free.pages.dev
    unzip aditech-i18n.zip -d ../craft-i18n # the interface languages, also in the source zip
    git clone https://github.com/storytold/craft-fonts ../craft-fonts    # other letters
    export CRAFT_FONTS_DIR=$(realpath ../craft-fonts) CRAFT_I18N_DIR=$(realpath ../craft-i18n)
    cargo build --release --target x86_64-pc-windows-gnu -p texturecraft
