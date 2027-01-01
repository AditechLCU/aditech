# Aditech Effect

โปรแกรมทำเอฟเฟกต์วิดีโอและตัวหนังสือเคลื่อนไหวฟรีสำหรับ Windows 10/11 (64-bit) ทำงานในเครื่อง
A free offline program for moving titles and video effects on Windows. Unzip and run `AditechEffect.exe`.

ต่อยอดจาก **EffectCraft** ของทีม ArtCraft (based on EffectCraft by the ArtCraft team), commit `d3dd5078077862b84962283253b19c19791f6148`
สัญญา MIT หรือ Apache-2.0 ตามที่คุณเลือก (MIT OR Apache-2.0). Aditech is not affiliated with or endorsed by the ArtCraft team.
After Effects และ Premiere เป็นเครื่องหมายการค้าของ Adobe ซึ่งไม่เกี่ยวข้องกับโปรแกรมนี้ (After Effects and Premiere are trademarks of Adobe, which has no connection with this program.)

**รุ่นทดสอบ (beta)** โปรแกรมต้นฉบับยังอยู่ระหว่างพัฒนา เก็บไฟล์ต้นฉบับไว้เสมอ และบันทึกเป็นชื่อใหม่
Beta: the original program is still being developed. Always keep your original files and save under a new name.

## สิ่งที่ Aditech เพิ่ม (what Aditech added)

- หน้า "งานสำเร็จรูป" (Quick Jobs, `crates/quick`, `crates/ui-egui/src/quickjobs.rs`) 6 งาน มีตัวอย่างเคลื่อนไหวให้ดูก่อนสร้าง
  - คำบรรยายเคลื่อนไหว สว่างทีละคำ จากไฟล์ SRT VTT LRC หรือพิมพ์เอง แยกคำไทยให้
  - ป้ายชื่อผู้พูดทีเดียวทั้งรายชื่อ จากการพิมพ์หรือ Excel
  - เปิดตัวโลโก้พร้อมเสียง
  - วิดีโอเพลงจากปก เพลง และเนื้อเพลง
  - กราฟเคลื่อนไหว และกราฟแข่งกันตามปี
  - ลบฉากเขียวหรือน้ำเงินหลายวิดีโอพร้อมกัน
- บันทึกเป็น MP4, MOV และ WebM แบบโปร่งใส, GIF, PNG หรือเปิดเป็นโปรเจกต์แก้ต่อในสตูดิโอ
- ข้อความไทยตัดบรรทัดตามคำ และทำแอนิเมชันทีละคำไทยได้ทั้งโปรแกรม วรรณยุกต์ไม่หลุดจากตัวอักษร (`crates/text`, `crates/thai`)
- ฟอนต์ไทย 8 แบบมากับโปรแกรม ใช้ทำงานขายได้ (SIL Open Font License)
- เอฟเฟกต์แท่งเสียงมีแบบแบ่งย่านตามที่หูได้ยิน และแบบสมมาตร (`crates/effects/src/generate3`)
- เมนู แผง และชื่อเอฟเฟกต์เป็นภาษาไทย เปลี่ยนเป็นภาษาอื่นได้
- ปุ่มอัปเดตอยู่ในเมนูช่วยเหลือ โปรแกรมดูว่ามีรุ่นใหม่บนเว็บ Aditech วันละครั้ง (ปิดได้ในหน้าต่างอัปเดต) ไม่ส่งไฟล์หรือข้อมูลของคุณออกไป

ข้อจำกัดที่รู้ (limits)

- เรนเดอร์ภาพเคลื่อนไหวใช้เวลา เครื่องช้าหรือวิดีโอยาวต้องรอนาน
- คำบรรยายไม่ได้ถอดจากเสียงเอง ต้องพิมพ์หรือมีไฟล์คำบรรยาย
- การเปิดโปรเจกต์ After Effects ได้เพียงบางส่วน โปรแกรมจะบอกว่าอะไรหายไป
- ข้อความแจ้งเตือนและคำอธิบายบางส่วนในสตูดิโอยังเป็นอังกฤษ

## Build

    git clone https://github.com/storytold/effectcraft && cd effectcraft
    git checkout d3dd5078077862b84962283253b19c19791f6148
    git apply aditech-effect.patch          # from the source zip on https://aditech-free.pages.dev
    git clone https://github.com/storytold/craft-fonts ../craft-fonts    # Thai and other letters
    export CRAFT_FONTS_DIR=$(realpath ../craft-fonts)
    cargo build --release --target x86_64-pc-windows-gnu -p effectcraft
