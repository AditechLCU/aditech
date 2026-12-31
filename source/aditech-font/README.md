# Aditech Font

โปรแกรมจัดการฟอนต์ฟรีสำหรับ Windows 10/11 (64-bit) มีงานด่วนสำหรับฟอนต์ไทย ทำงานในเครื่อง ไม่มีบัญชี
A free font manager for Windows with Quick Jobs made for Thai fonts. Unzip and run `AditechFont.exe`.

ต่อยอดจาก **FontCraft** ของทีม ArtCraft (based on FontCraft by the ArtCraft team), commit `891252d30ddc3a6481eddc82c81006ac56a7454e`
สัญญา MIT หรือ Apache-2.0 ตามที่คุณเลือก (MIT OR Apache-2.0). Aditech is not affiliated with or endorsed by the ArtCraft team.

**รุ่นทดสอบ (beta)** โปรแกรมต้นฉบับยังอยู่ระหว่างพัฒนา ส่วน "งานด่วน" เป็นของที่ Aditech เขียนใหม่ ไฟล์ต้นฉบับไม่ถูกแก้ ทุกงานบันทึกเป็นไฟล์ใหม่
Beta: the original program is still being developed. Quick Jobs are new code by Aditech. They never change your originals.

## สิ่งที่ Aditech เพิ่ม (what Aditech added)

- หน้า "งานด่วน" (Quick Jobs, crates/quick, apps/fontcraft/src/quick.rs) 7 งาน
  - ตรวจฟอนต์ไทย: พิมพ์คำที่ยากที่สุดจริง แล้ววัดว่าสระกับวรรณยุกต์ชนกัน ลอย หรือหลุดหรือไม่ พร้อมรายงานเป็นหน้าเว็บ
  - หาชื่อฟอนต์จากรูป: เทียบรูปกับฟอนต์ในเครื่องและในโฟลเดอร์ (ไทยและอังกฤษ รูปเอียงได้เล็กน้อย)
  - ฟอนต์ที่เอกสารต้องใช้: Word, PowerPoint, Excel, OpenDocument, PDF, InDesign (.idml) บอกตัวที่ขาด ตัวใกล้เคียง และรวมเอกสารกับฟอนต์ส่งไปพร้อมกัน
  - รวมฟอนต์ไทยกับอังกฤษเป็นฟอนต์เดียว ปรับขนาดให้เข้ากัน ครบน้ำหนักและตัวเอียง
  - ซ่อมฟอนต์ไทยรุ่นเก่า: เข้ารหัสแบบเก่าเป็นยูนิโคด จัดตำแหน่งสระและวรรณยุกต์ใหม่
  - แปลงไฟล์ฟอนต์: TTF, WOFF, WOFF2, แยกน้ำหนักจากฟอนต์แปรผัน
  - จัดระเบียบโฟลเดอร์ฟอนต์: แตก zip ตั้งชื่อตามจริง แยกตระกูล และตัดตัวซ้ำ
- หน้าจอภาษาไทยทั้งโปรแกรม และฟอนต์ที่มีภาษาไทยแสดงตัวอย่างเป็นภาษาไทย
- แก้ของเดิม: ฟอนต์ที่มีบิตแมปขนาดเล็กในไฟล์ (เช่น Calibri, Cambria, Consolas) แสดงเป็นสีขาวจนมองไม่เห็น

ข้อจำกัดที่รู้: หาฟอนต์จากรูปได้เฉพาะฟอนต์ที่มีในเครื่องหรือโฟลเดอร์ที่เลือก และตัวหนังสือที่ตกแต่งหรือรูปหยาบมากอาจหาไม่เจอ, รวมและซ่อมฟอนต์แบบ CFF ได้โดยแปลงเป็นเส้น TrueType, การแก้ฟอนต์ต้องเป็นไปตามสัญญาของฟอนต์นั้น, หน้าฟอนต์ออนไลน์ต้องใช้อินเทอร์เน็ต

## Build

    git clone https://github.com/storytold/fontcraft && cd fontcraft
    git checkout 891252d30ddc3a6481eddc82c81006ac56a7454e
    git apply aditech-font.patch          # from the source zip on https://aditech-free.pages.dev
    git clone https://github.com/storytold/craft-fonts ../craft-fonts
    # Thai words: put craft-i18n-th/*.tsv into locales/th of a checkout of storytold/craft-i18n and set CRAFT_I18N_DIR to it
    CRAFT_FONTS_DIR=$PWD/../craft-fonts cargo build --release --target x86_64-pc-windows-gnu -p fontcraft
