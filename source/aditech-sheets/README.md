# Aditech Sheets

โปรแกรมตารางคำนวณฟรีสำหรับ Windows 10/11 (64-bit) ทำงานในเครื่องทั้งหมด
A free offline spreadsheet for Windows that opens and saves Excel files. Unzip and run `AditechSheets.exe`.

ต่อยอดจาก **GridCraft** ของทีม ArtCraft (based on GridCraft by the ArtCraft team), commit `9d1b49a5773fcba1ecaa170127b81a2bbbef01a8`
สัญญา MIT หรือ Apache-2.0 ตามที่คุณเลือก (MIT OR Apache-2.0). Aditech is not affiliated with or endorsed by the ArtCraft team.

## สิ่งที่ Aditech เพิ่ม (what Aditech added)

- ภูมิภาคไทย: พิมพ์และแสดงวันที่ พ.ศ. เลขไทย ชื่อเดือนไทย และการพิมพ์ที่ทำตามภูมิภาค (crates/core/src/region.rs, parse.rs, crates/numfmt, crates/engine/src/display.rs)
- เปิด CSV แบบ Windows-874 / TIS-620 และวันที่ พ.ศ. ในไฟล์; CSV ที่บันทึกมี BOM ให้ Excel อ่านไทยได้ (crates/xlsx/src/csv.rs, crates/engine/src/io.rs)
- เรียงลำดับ ก–ฮ แบบพจนานุกรม (crates/core/src/value.rs)
- ตัดบรรทัดตามคำไทย บนจอ ตอนพิมพ์ และความสูงแถว (crates/engine/src/thai.rs)
- ภาษาไทยใน PDF (crates/pdf/src/arabic.rs)
- ฟังก์ชัน THAIYEAR, THAIMONTHOFYEAR, THAIDAYOFWEEK, THAIDIGIT, ISTHAIDIGIT, THAINUMSOUND, THAISTRINGLENGTH, ROUNDBAHTUP, ROUNDBAHTDOWN
- เห็นและใช้ฟอนต์ที่ติดตั้งในเครื่องได้ทุกตัว (ตัวเดิมไม่ได้เริ่มค้นหาฟอนต์ ช่องที่ตั้งเป็น TH Sarabun จึงขึ้นเป็นฟอนต์อื่น) (crates/ui-egui/src/fonts.rs)
- แบบเอกสารไทย 4 แบบ (crates/engine/src/sample/thai.rs)
- หน้าจอภาษาไทยกว่า 1,500 ข้อความ และคำอธิบายฟังก์ชัน 252 รายการ
- ปุ่มอัปเดตอยู่ในเมนูช่วยเหลือ โปรแกรมดูว่ามีรุ่นใหม่บนเว็บ Aditech วันละครั้ง (ปิดได้ในหน้าต่างอัปเดต) ไม่ส่งไฟล์หรือข้อมูลของคุณออกไป

ข้อจำกัดที่รู้: Excel ไม่คำนวณฟังก์ชัน THAI… (สงวนชื่อไว้เฉย ๆ) ถ้าจะส่งไฟล์ต่อให้ใช้ YEAR()+543 และ TEXT() แทน

## Build

    git clone https://github.com/storytold/gridcraft && cd gridcraft
    git checkout 9d1b49a5773fcba1ecaa170127b81a2bbbef01a8
    git apply aditech-sheets.patch         # from the source zip on https://aditech-free.pages.dev
    CRAFT_FONTS_DIR=<craft-fonts checkout> cargo build --release --target x86_64-pc-windows-gnu -p gridcraft
