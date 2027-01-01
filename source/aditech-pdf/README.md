# Aditech PDF

โปรแกรม PDF ฟรีสำหรับ Windows 10/11 (64-bit) ทำงานในเครื่องทั้งหมด
A free offline PDF program for Windows. Unzip and run `AditechPDF.exe`; keep the `tesseract` folder beside it.

ต่อยอดจาก **PdfCraft** ของทีม ArtCraft (based on PdfCraft by the ArtCraft team), commit `e455e2ec44bd88a88f2f172ff14c5a8235022f72`
สัญญา MIT หรือ Apache-2.0 ตามที่คุณเลือก (MIT OR Apache-2.0). Aditech is not affiliated with or endorsed by the ArtCraft team.

## สิ่งที่ Aditech เพิ่ม (what Aditech added)

- หน้าแรกแบบเลือกงาน 12 งาน เลือกไฟล์แล้วเครื่องมือเปิดให้เลย
- ย่อให้ไม่เกินขนาดที่กำหนด โดยหาคุณภาพดีที่สุดที่ยังไม่เกิน (`run_to_fit`, crates/engine/src/optimizer.rs)
- ค้นหาและคัดลอกภาษาไทย: สระอำที่แตก วรรณยุกต์สลับลำดับ รหัส U+F700–F71A ของฟอนต์เก่า คำที่ตัดข้ามบรรทัด เลขไทยกับเลขอารบิก (crates/render/src/text/thai.rs)
- อ่านข้อความในไฟล์สแกน 15 ภาษา รวมไทย ด้วย Tesseract ที่มาพร้อมโปรแกรม และรวมตัวอักษรไทยที่ Tesseract แยกมาให้เป็นคำ (crates/ocr/src/tesseract.rs)
- คำแปลภาษาไทยเพิ่มอีกกว่า 850 ข้อความ
- ปุ่มอัปเดตอยู่ในเมนูช่วยเหลือ โปรแกรมดูว่ามีรุ่นใหม่บนเว็บ Aditech วันละครั้ง (ปิดได้ในหน้าต่างอัปเดต) ไม่ส่งไฟล์หรือข้อมูลของคุณออกไป

## Build

    git clone https://github.com/storytold/pdfcraft && cd pdfcraft
    git checkout e455e2ec44bd88a88f2f172ff14c5a8235022f72
    git apply aditech-pdf.patch            # from the source zip on https://aditech-free.pages.dev
    CRAFT_I18N_DIR=<i18n folder from the source zip> CRAFT_FONTS_DIR=<craft-fonts checkout> \
      cargo build --release --target x86_64-pc-windows-gnu -p pdfcraft

`tesseract/` is Tesseract 5.5.6 with Leptonica 1.87.0, libpng 1.6.59 and zlib, built with MinGW (`ocr-build.sh`).
