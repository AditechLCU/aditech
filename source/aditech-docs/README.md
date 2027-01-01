# Aditech Docs

โปรแกรมพิมพ์เอกสารฟรีสำหรับ Windows 10/11 (64-bit) ทำงานในเครื่องทั้งหมด
A free offline word processor for Windows that opens and saves Word files. Unzip and run `AditechDocs.exe`.

ต่อยอดจาก **WordCraft** ของทีม ArtCraft (based on WordCraft by the ArtCraft team), commit `faea2c66f412ed771c3b44062ddca8788f5b3de1`
สัญญา MIT หรือ Apache-2.0 ตามที่คุณเลือก (MIT OR Apache-2.0). Aditech is not affiliated with or endorsed by the ArtCraft team.

## สิ่งที่ Aditech เพิ่ม (what Aditech added)

- ตัดบรรทัดตามคำไทย ดับเบิลคลิกเลือกทีละคำ Ctrl+ลูกศรไปทีละคำ และนับคำไทย (crates/thai, crates/layout, crates/doc)
- วันที่ พ.ศ. ในหน้าต่างวันที่และเวลา (`bbbb` = ปี พ.ศ.)
- รายการ ก. ข. ค. และ ๑. ๒. ๓. เลขหน้าและเชิงอรรถแบบไทย
- จำนวนเงินเป็นตัวอักษร (แทรก › จำนวนเงินเป็นตัวอักษร) และแปลงเลขอารบิก/เลขไทย
- แบบเอกสารไทย: หนังสือภายนอก บันทึกข้อความ แบบใบลา รายงานการประชุม (crates/engine/src/sample/thai.rs)
- ฟอนต์ TH SarabunPSK 2.0 ในตัว (SIL OFL 1.1, DIP และ SIPA) และใช้แทน TH SarabunIT๙ / TH Sarabun New เมื่อเครื่องไม่มี
- เอกสารใหม่เป็น A4 TH Sarabun 16 เมื่อเครื่องตั้งภูมิภาคไทย
- หน้าจอภาษาไทยกว่า 3,000 ข้อความ และเพิ่มภาษาอินโดนีเซีย
- ปุ่มอัปเดตอยู่ในเมนูช่วยเหลือ โปรแกรมดูว่ามีรุ่นใหม่บนเว็บ Aditech วันละครั้ง (ปิดได้ในหน้าต่างอัปเดต) ไม่ส่งไฟล์หรือข้อมูลของคุณออกไป
- ชุดภาษาเพิ่มเติมจะดาวน์โหลดเมื่อกดเองเท่านั้น

ข้อจำกัดที่รู้: ไม่รันแมโคร VBA, ยังไม่ตรวจตัวสะกดภาษาไทย, เอกสาร Word ที่จัดหน้าซับซ้อนมากอาจแสดงไม่ตรงทุกจุด

## Build

    git clone https://github.com/storytold/wordcraft && cd wordcraft
    git checkout faea2c66f412ed771c3b44062ddca8788f5b3de1
    git apply aditech-docs.patch          # from the source zip on https://aditech-free.pages.dev
    # craft-i18n (https://github.com/storytold/craft-i18n) at 02f5956811881daad9ea25c87501671b1e140a97 with aditech-docs-i18n.patch applied
    # craft-fonts (https://github.com/storytold/craft-fonts), plus fonts/th-sarabun-psk
    CRAFT_I18N_DIR=<craft-i18n> CRAFT_FONTS_DIR=<craft-fonts> cargo build --release --target x86_64-pc-windows-gnu -p wordcraft
