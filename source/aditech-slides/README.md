# Aditech Slides

โปรแกรมทำสไลด์และนำเสนอฟรีสำหรับ Windows 10/11 (64-bit) ทำงานในเครื่องทั้งหมด
A free offline presentation program for Windows that opens and saves PowerPoint files. Unzip and run `AditechSlides.exe`.

ต่อยอดจาก **DeckCraft** ของทีม ArtCraft (based on DeckCraft by the ArtCraft team), commit `e26adcac8c633d4c84476c1c86a93edc62b5c6d6`
สัญญา MIT หรือ Apache-2.0 ตามที่คุณเลือก (MIT OR Apache-2.0). Aditech is not affiliated with or endorsed by the ArtCraft team.

**รุ่นทดสอบ (beta)** ทีมต้นฉบับยังถือว่า DeckCraft เป็นรุ่นอัลฟา เก็บไฟล์ต้นฉบับไว้เสมอ
Beta: the ArtCraft team still calls DeckCraft alpha. Keep a copy of your files.

## สิ่งที่ Aditech เพิ่ม (what Aditech added)

- ตัดบรรทัดตามคำไทย ดับเบิลคลิกเลือกทีละคำ และ Ctrl+ลูกศรไปทีละคำ (crates/thai, crates/text, crates/model)
- ธีมออกแบบใหม่ 4 ชุดที่มีลวดลายบนหน้าปกและหน้าใน: Aditech Thai, Siam, Andaman, Aditech Neon (crates/model/src/aditech.rs)
- แม่แบบไทย 6 ชุด: นำเสนอโครงงาน, รายงานผลการดำเนินงาน, สื่อการสอน, แนะนำร้านและสินค้า, ขออนุมัติโครงการ, อบรมพนักงาน (crates/engine/src/templates.rs)
- หน้าเลือกแม่แบบแสดงภาพสไลด์จริง
- วันที่ไทยและ พ.ศ. ที่อัปเดตเอง ทั้งในสไลด์และท้ายกระดาษ
- ลำดับ ก. ข. ค. และ ๑. ๒. ๓. พิมพ์แล้วเริ่มรายการให้เอง และแปลงเลขอารบิก/เลขไทย
- ปุ่มกระจายแบบไทย และหน้าต่างย่อหน้าไม่ทำให้ข้อความที่กระจายแบบไทยกลับไปชิดซ้าย
- ฟอนต์ Kanit, Prompt, Sarabun, TH SarabunPSK และ Noto Sans Thai ตัวหนา ในตัว (SIL OFL 1.1)
- หน้าจอภาษาไทยกว่า 3,000 ข้อความ และเปิดใช้ภาษารัสเซีย
- ปุ่มอัปเดตอยู่ในเมนูช่วยเหลือ โปรแกรมดูว่ามีรุ่นใหม่บนเว็บ Aditech วันละครั้ง (ปิดได้ในหน้าต่างอัปเดต) ไม่ส่งไฟล์หรือข้อมูลของคุณออกไป

ถ้าจะเปิดไฟล์ใน PowerPoint ให้ตัวหนังสือตรงกัน ให้ติดตั้งฟอนต์ในโฟลเดอร์ `fonts`

ข้อจำกัดที่รู้: ไม่รันแมโคร VBA, บันทึกเสียงบรรยายไม่ได้, ส่งออกเป็นวิดีโอไม่ได้ (มี GIF), เปิดไฟล์ที่ใส่รหัสผ่านไม่ได้, ยังไม่ตรวจตัวสะกดภาษาไทย

## Build

    git clone https://github.com/storytold/deckcraft && cd deckcraft
    git checkout e26adcac8c633d4c84476c1c86a93edc62b5c6d6
    git apply aditech-slides.patch        # from the source zip on https://aditech-free.pages.dev
    # craft-i18n (https://github.com/storytold/craft-i18n) at e388c15f1b3a5f0c4b6a8f7a9f1a2024f7aca832 with aditech-slides-i18n.patch applied
    # craft-fonts (https://github.com/storytold/craft-fonts), plus the fonts folder and fonts/manifest-lines.txt added to its manifest
    CRAFT_I18N_DIR=<craft-i18n> CRAFT_FONTS_DIR=<craft-fonts> cargo build --release --target x86_64-pc-windows-gnu -p deckcraft
