# Aditech Photo

โปรแกรมแต่งภาพฟรีสำหรับ Windows 10/11 (64-bit) ทำงานในเครื่องทั้งหมด
A free offline image editor for Windows with layers, masks and PSD files. Unzip and run `AditechPhoto.exe`.

ต่อยอดจาก **PhotoCraft** ของทีม ArtCraft (based on PhotoCraft by the ArtCraft team), commit `2c3091609ba292f083e3814ddc6f851ef76bbf15`
สัญญา MIT หรือ Apache-2.0 ตามที่คุณเลือก (MIT OR Apache-2.0). Aditech is not affiliated with or endorsed by the ArtCraft team.

**รุ่นทดสอบ (beta)** ทีมต้นฉบับยังถือว่า PhotoCraft เป็นรุ่นอัลฟาช่วงต้น เก็บไฟล์ต้นฉบับไว้เสมอ และบันทึกบ่อย ๆ
Beta: the ArtCraft team still calls PhotoCraft early alpha. Keep a copy of your files and save often.

## สิ่งที่ Aditech เพิ่ม (what Aditech added)

- เมนู "งานด่วน" (Quick Jobs) (crates/engine-core/src/cmd/quick_cmds.rs, crates/ui-egui/src/dialogs/quick_ui.rs)
  - รูปติดบัตร: หาใบหน้าและจัดกรอบให้ (ใช้ตัวหาใบหน้า libfacedetection ที่มากับโปรแกรมเดิม ทำงานในเครื่อง) เปลี่ยนสีพื้นหลัง แล้วเรียงเต็มกระดาษ 4×6 นิ้ว, 5×7 นิ้ว หรือ A4 พร้อมเส้นตัด
  - ประทับข้อความบนสำเนาเอกสาร พร้อมวันที่ไทย
  - ปิดข้อมูลที่เลือกไว้ โดยไม่เหลือข้อมูลเดิมข้างใต้
  - ภาพสินค้าพื้นขาว ทีละภาพหรือทั้งโฟลเดอร์
  - JPEG ไม่เกินขนาดที่กำหนด (KB) ทีละภาพหรือทั้งโฟลเดอร์
- ตรวจและแก้คำแปลไทยทั้งโปรแกรม แก้ราว 2,400 ข้อความ เพิ่มอีกราว 1,250 ข้อความ
- ตัดบรรทัดตามคำไทยในกล่องข้อความ และดับเบิลคลิกเลือกทีละคำ (crates/thai, crates/text)
- ฟอนต์ Kanit, Prompt, Sarabun, TH SarabunPSK และ Noto Sans Thai ตัวหนา ในตัว (SIL OFL 1.1)
- ปุ่มอัปเดตอยู่ในเมนูช่วยเหลือ โปรแกรมดูว่ามีรุ่นใหม่บนเว็บ Aditech วันละครั้ง (ปิดได้ในหน้าต่างอัปเดต) ไม่ส่งไฟล์หรือข้อมูลของคุณออกไป

ข้อจำกัดที่รู้: ฟังก์ชัน Generative AI ยังไม่ทำงาน, ปลั๊กอินของ Photoshop ใช้ไม่ได้, การแยกคนหรือสินค้าออกจากพื้นหลังได้ผลดีเมื่อพื้นหลังเรียบ, ไฟล์ PSD ที่ซับซ้อนอาจแสดงไม่ตรงทุกจุด

## Build

    git clone https://github.com/storytold/photocraft && cd photocraft
    git checkout 2c3091609ba292f083e3814ddc6f851ef76bbf15
    git apply aditech-photo.patch         # from the source zip on https://aditech-free.pages.dev
    # craft-i18n (https://github.com/storytold/craft-i18n) at e56d26244bbac099bfd42e23fb12f78a4be418a7 with aditech-photo-i18n.patch applied
    # craft-fonts (https://github.com/storytold/craft-fonts), plus the fonts folder and fonts/manifest-lines.txt added to its manifest
    CRAFT_I18N_DIR=<craft-i18n> CRAFT_FONTS_DIR=<craft-fonts> cargo build --release --target x86_64-pc-windows-gnu -p photocraft
