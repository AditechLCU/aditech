# Aditech Design

โปรแกรมจัดหน้าสิ่งพิมพ์ฟรีสำหรับ Windows 10/11 (64-bit) ทำงานในเครื่อง ไม่มีลายน้ำ
A free offline desktop publishing program for Windows with Quick Jobs that lay out menus, catalogues, books, leaflets, calendars and certificates from files you already have. Unzip and run `AditechDesign.exe`.

ต่อยอดจาก **DesignCraft** ของทีม ArtCraft (based on DesignCraft by the ArtCraft team), commit `9d5e73fc563ee43ed9db31c3d8a4c9e69ae44316`
สัญญา MIT หรือ Apache-2.0 ตามที่คุณเลือก (MIT OR Apache-2.0). Aditech is not affiliated with or endorsed by the ArtCraft team.

**รุ่นทดสอบ (beta)** โปรแกรมต้นฉบับยังอยู่ระหว่างพัฒนา ส่วน "งานด่วน" เป็นของที่ Aditech เขียนใหม่ เปิด PDF ดูให้ครบทุกหน้าก่อนส่งโรงพิมพ์
Beta: the original program is still being developed. Quick Jobs are new code by Aditech. Look through the PDF before you send it to a printer.

## สิ่งที่ Aditech เพิ่ม (what Aditech added)

- หน้า "งานด่วน" (Quick Jobs) ทั้ง 10 งาน (crates/quick, crates/ui-egui/src/quick.rs)
  - เมนูอาหารและใบราคาจาก Excel/CSV: หาขนาดตัวหนังสือที่ใหญ่ที่สุดที่ลงกระดาษได้ คอลัมน์จบใกล้กัน ราคาได้หลายช่อง
  - แคตตาล็อกสินค้า: จับคู่รูปจากชื่อหรือรหัส มีปก หมวด เลขหน้า และ QR
  - หนังสือจาก Word: หน้าชื่อเรื่อง สารบัญ บท หัวกระดาษ เลขหน้า และ EPUB
  - แผ่นพับสองพับสามพับตามลำดับการพับจริง มีรอยพับในไฟล์โรงพิมพ์
  - โฟโต้บุ๊ก ปฏิทิน (พ.ศ. และวันหยุดไทย) เกียรติบัตรจากรายชื่อ
  - พิมพ์ PDF เป็นเล่ม (เย็บมุงหลังคา ยก 16 หน้า) ชดเชยความหนากระดาษ
  - ตรวจก่อนส่งโรงพิมพ์แล้วทำ PDF/X-4, แปลง .idml/.indd ทีละหลายไฟล์
- ภาษาไทยในตัวจัดหน้า: ตัดบรรทัดตรงคำ จัดเต็มบรรทัดด้วยช่องไฟระหว่างคำ และระยะบรรทัดของเอกสารใหม่เผื่อวรรณยุกต์ (crates/thai, crates/compose/src/thai.rs)
- ฟอนต์ไทยในตัว: Sarabun, TH Sarabun PSK, Trirong, Pridi, Mitr, Prompt, Kanit, Charm, Chonburi
- หน้าจอภาษาไทย หน่วยมิลลิเมตร และกระดาษ A4 เป็นค่าเริ่มต้น
- ปุ่มอัปเดตอยู่ในเมนูช่วยเหลือ โปรแกรมดูว่ามีรุ่นใหม่บนเว็บ Aditech วันละครั้ง (ปิดได้ในหน้าต่างอัปเดต) ไม่ส่งไฟล์หรือข้อมูลของคุณออกไป
- ไม่เปิดให้โปรแกรมอื่นควบคุมหน้าต่างนี้

ข้อจำกัดที่รู้: ปฏิทินยังไม่มีวันพระและวันหยุดชดเชย (ใส่เองได้ด้วยไฟล์รายการ), .indd บางไฟล์นำเข้าได้ไม่ครบ, สมการและกล่องข้อความใน Word อาจไม่ตามมา, คัดลอกข้อความไทยจาก PDF อาจสลับตำแหน่งสระในบางโปรแกรม, เมนูลึก ๆ บางส่วนยังเป็นภาษาอังกฤษ

## Build

    git clone https://github.com/storytold/designcraft && cd designcraft
    git checkout 9d5e73fc563ee43ed9db31c3d8a4c9e69ae44316
    git apply aditech-design.patch        # from the source zip on https://aditech-free.pages.dev
    git clone https://github.com/storytold/craft-fonts ../craft-fonts
    # our build leaves out the Mincho, WenKai and Noto Sans CJK faces and adds Thai faces from Google Fonts and SIPA (thai-fonts.py)
    CRAFT_FONTS_DIR=$PWD/../craft-fonts cargo build --release --target x86_64-pc-windows-gnu -p designcraft
