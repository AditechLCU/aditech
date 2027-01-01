# Aditech Material

โปรแกรมทำวัสดุและเท็กซ์เจอร์ที่เรียงต่อกันไม่เห็นรอย ฟรีสำหรับ Windows 10/11 (64-bit) ทำงานในเครื่อง
A free offline program for seamless textures and materials on Windows. Unzip and run `AditechMaterial.exe`.

ต่อยอดจาก **MaterialCraft** ของทีม ArtCraft (based on MaterialCraft by the ArtCraft team), commit `90845e4bcf67697fbc64daf4b9dc8d2371373ee8`
สัญญา MIT หรือ Apache-2.0 ตามที่คุณเลือก (MIT OR Apache-2.0). Aditech is not affiliated with or endorsed by the ArtCraft team.
ชื่อเอนจินและโปรแกรมที่กล่าวถึงเป็นเครื่องหมายการค้าของเจ้าของแต่ละราย ซึ่งไม่เกี่ยวข้องกับโปรแกรมนี้ (Names of engines and programs are trademarks of their owners, who have no connection with this program.)

**รุ่นทดสอบ (beta)** โปรแกรมต้นฉบับยังอยู่ระหว่างพัฒนา เก็บไฟล์ต้นฉบับไว้เสมอ และบันทึกเป็นชื่อใหม่
Beta: the original program is still being developed. Always keep your original files and save under a new name.

## สิ่งที่ Aditech เพิ่ม (what Aditech added)

- หน้า "งานด่วน" (Quick Jobs, `crates/quick`, `crates/ui-egui/src/quickjobs.rs`) 7 งาน มีภาพตัวอย่างให้ดูก่อนสร้าง ไม่ต้องมีการ์ดจอ
  - วัสดุจากรูปถ่าย ดึงมุมให้ตรง เกลี่ยแสง ทำขอบให้ต่อกัน และประเมินความลึกกับความเงาให้
  - พื้นผิวสำเร็จรูป 33 แบบ รวมของที่เห็นในไทย เช่น อิฐมอญ ศิลาแลง สังกะสี ผ้าขาวม้า และไม้ไผ่สาน เปลี่ยนสีและสุ่มแบบใหม่ได้
  - ลายที่เรียงซ้ำ จากโลโก้ รูปวาด หรือข้อความไทย พิมพ์ลงบนผ้า กระดาษ หรือกระเบื้องได้
  - ผสมวัสดุสองอย่าง เช่น หญ้าตามร่องอิฐ
  - หลายสีหลายสภาพ ใหม่ เก่า ฝุ่นจับ ตะไคร่ขึ้น เป็นสนิม เปียก หรือน้ำขัง รวมในแผ่นเดียวหรือเป็นชุดไฟล์
  - ลองวางในห้อง ดูพื้นและผนังในขนาดจริง และคำนวณจำนวนแผ่น กล่อง และราคา
  - ตรวจเท็กซ์เจอร์ หารอยต่อ แสงไม่เสมอ ขนาดผิด และไฟล์ที่ขาด ได้รายงานพร้อมสำเนาที่แก้แล้ว
- จัดไฟล์ตาม Unity, Unreal, Godot, Blender, SketchUp, Roblox และ glTF
- เอาผลไปทำต่อเป็นกราฟ .sbs ในสตูดิโอได้ และส่งวัสดุไป Aditech Texture ได้
- ภาษาไทยทั้งเมนู แผง และคำสั่ง ตัดบรรทัดตามคำไทย ชื่อโหนดในไลบรารีคงเป็นภาษาอังกฤษ
- ปุ่มอัปเดตอยู่ในเมนูช่วยเหลือ โปรแกรมดูว่ามีรุ่นใหม่บนเว็บ Aditech วันละครั้ง (ปิดได้ในหน้าต่างอัปเดต) ไม่ส่งไฟล์หรือข้อมูลของคุณออกไป

ข้อจำกัดที่รู้ (limits)

- ความลึก ความด้าน และโลหะจากรูปถ่ายเป็นการประเมินจากสีและเงา ไม่ใช่การวัดจริง
- งานด่วนใช้ CPU อย่างเดียว เครื่องช้าอาจใช้เวลาหลายนาทีเมื่อเลือกขนาด 4096 หรือคุณภาพดีที่สุด
- จำนวนกระเบื้องเป็นการประเมินจากพื้นที่ ไม่ได้หักประตูหน้าต่างหรือวางแนวตัดให้ ควรถามช่างก่อนซื้อ
- กราฟที่ส่งไปสตูดิโอเริ่มจากรูปที่ทำเสร็จแล้ว จึงแก้จำนวนก้อนอิฐในกราฟไม่ได้
- ไม่สร้างไฟล์ .sbsar และเปิดกราฟจากโปรแกรมอื่นได้ไม่ครบทุกโหนด

## Build

    git clone https://github.com/storytold/materialcraft && cd materialcraft
    git checkout 90845e4bcf67697fbc64daf4b9dc8d2371373ee8
    git apply aditech-material.patch        # from the source zip on https://aditech-free.pages.dev
    cargo build --release --target x86_64-pc-windows-gnu -p materialcraft
