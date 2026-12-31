# Aditech Cut

โปรแกรมเตรียมไฟล์ตัดฟรีสำหรับ Windows 10/11 (64-bit) ใช้กับเครื่องเลเซอร์ เครื่องตัดสติกเกอร์ และเครื่องตัดใบมีด ทำงานในเครื่อง
A free offline program for Windows that prepares files for laser, vinyl and blade cutters. Unzip and run `AditechCut.exe`.

ต่อยอดจาก **StencilCraft** ของทีม ArtCraft (based on StencilCraft by the ArtCraft team), commit `11e40181ab2faeaa18e273d09d1e03c352664a2e`
สัญญา MIT หรือ Apache-2.0 ตามที่คุณเลือก (MIT OR Apache-2.0). Aditech is not affiliated with or endorsed by the ArtCraft team.

**รุ่นทดสอบ (beta)** โปรแกรมต้นฉบับยังอยู่ระหว่างพัฒนา ส่วน "งานด่วน" เป็นของที่ Aditech เขียนใหม่ เรายังไม่ได้ลองกับเครื่องตัดจริง ลองกับเศษวัสดุก่อนทุกครั้ง
Beta: the original program is still being developed. Quick Jobs are new code by Aditech. We have not tried it on a real machine: cut a scrap first.

**ความปลอดภัย** อย่าทิ้งเลเซอร์ไว้โดยไม่มีคนเฝ้า ใส่แว่นที่ตรงกับเลเซอร์ ระบายอากาศ และห้ามตัด PVC หรือไวนิลด้วยเลเซอร์ เพราะเกิดควันกรดที่เป็นพิษ
Never leave a laser running alone, wear glasses made for its light, let the smoke out, and never cut PVC or vinyl with a laser: it gives off poisonous, corrosive fumes.

## สิ่งที่ Aditech เพิ่ม (what Aditech added)

- หน้า "งานด่วน" (Quick Jobs, crates/quick, apps/stencilcraft/src/quick.rs) 6 งาน
  - ลายฉลุพ่นสี จากข้อความหรือรูป ใส่สะพานยึดไส้ตัวอักษรให้เอง
  - ตัวอักษรติดกันชิ้นเดียว สำหรับป้ายปักเค้กและป้ายตั้ง เชื่อมสระและวรรณยุกต์ให้
  - ป้ายชื่อและพวงกุญแจจากรายชื่อหรือ Excel เรียงชิดกันเต็มแผ่น
  - กล่องประกอบลิ้น มีฝาและช่องแบ่ง ชดเชยรอยตัด
  - รูปแยกเลเยอร์ตามสี พร้อมจุดจัดแนว
  - เรียงเต็มแผ่นและซ่อมไฟล์: ปิดเส้นขาด เอาเส้นซ้อนออก
- เขียนไฟล์ SVG, DXF, PDF, PLT (HPGL) และ G-code (GRBL) ตัดเส้นด้านในก่อนด้านนอก
- ฟอนต์ไทยในตัว 7 แบบ (OFL) และใช้ฟอนต์ในเครื่องได้
- หน้าจอภาษาไทย ตัดเมนูที่ต้นฉบับยังไม่ได้ทำออก

ข้อจำกัดที่รู้: การส่งงานตรงไปเครื่องตัดเป็นของต้นฉบับและยังไม่ได้ลอง ให้ใช้ไฟล์ที่ส่งออกกับโปรแกรมของเครื่อง, ไฟล์ .rd และ .lbrn ยังเปิดหรือบันทึกไม่ได้, ข้อความใน SVG ต้องแปลงเป็นเส้นก่อน

## Build

    git clone https://github.com/storytold/stencilcraft && cd stencilcraft
    git checkout 11e40181ab2faeaa18e273d09d1e03c352664a2e
    git apply aditech-cut.patch           # from the source zip on https://aditech-free.pages.dev
    # Thai words: put craft-i18n-th/*.tsv into locales/th of a checkout of storytold/craft-i18n and set CRAFT_I18N_DIR to it
    cargo build --release --target x86_64-pc-windows-gnu -p stencilcraft
