# Aditech AllConvert — แปลงไฟล์ได้แทบทุกอย่างในโปรแกรมเดียว (ฟรี)

ดับเบิลคลิก `AditechAllConvert.exe` แล้วลากไฟล์มาวาง ทุกอย่างทำในเครื่องนี้ ไม่มีการอัปโหลดไฟล์ไปไหน
**อย่าแยกไฟล์ออกจากโฟลเดอร์** — `WebView2Loader.dll` และ `pdfium.dll` ต้องอยู่ข้าง exe

## ทำอะไรได้บ้าง
- **รูปภาพ** JPG PNG WEBP AVIF GIF BMP TIFF ICO TGA DDS EXR HDR QOI SVG · ย่อ/ครอบ/หมุน/DPI · ลายน้ำ (ไทยได้) · ลบ EXIF · เทียบก่อน/หลัง (PSNR/SSIM)
- **PDF** เป็นรูป · รวม · แยก · ดึงหน้า · หมุน · ลดขนาด · รูปเป็น PDF · ดึงข้อความ · OCR (ไทย+อังกฤษ ฯลฯ)
- **เอกสาร** Word/Excel/PowerPoint/ODF/RTF ↔ PDF/DOCX/XLSX/… · CSV↔JSON↔XML · Markdown/HTML/TXT · EPUB
- **เสียง/วิดีโอ** แปลง · ตัด · รวม · ดึงเสียง · GIF · ซับไตเติล · ปรับเสียง · ลดเสียงรบกวน · ใช้การ์ดจอเร่งความเร็ว
- **บีบอัด** สร้าง ZIP 7Z TAR GZ BZ2 XZ (รหัสผ่าน AES-256, แบ่งไฟล์) · แตก RAR CAB ISO ด้วย
- **3D** OBJ STL PLY glTF/GLB 3MF (+ FBX DAE BLEND ผ่าน Blender) · ดูโมเดล 3 มิติ · สเกล/จัดกึ่งกลาง/แกน
- **เครื่องมือนักพัฒนา** JSON YAML Base64 URL Hash UUID QR Regex Unix time สี JWT Diff
- **จัดการไฟล์** วิเคราะห์ไฟล์ · ขนาดโฟลเดอร์ · ไฟล์ซ้ำ · ตรวจแฮช · เปลี่ยนชื่อหลายไฟล์ · Metadata · แบ่ง/รวมไฟล์ · เทียบไฟล์ · ล้าง Temp · โฟลเดอร์ว่าง

## โปรแกรมเสริม (ติดตั้งให้อัตโนมัติด้วยปุ่มเดียวเมื่อจำเป็น ผ่าน winget)
| ใช้กับ | โปรแกรม (ฟรี) |
|---|---|
| เสียง/วิดีโอ | FFmpeg |
| Word/Excel/PowerPoint | LibreOffice |
| OCR | Tesseract |
| HEIC / AVIF / RAW | ImageMagick |
| FBX / DAE / BLEND | Blender |

## ข้อจำกัดที่บอกตรง ๆ
- สร้างไฟล์ RAR ไม่ได้ (รูปแบบปิด) — แตกไฟล์ได้
- MIDI แปลงเป็นเสียงไม่ได้ (เป็นโน้ต ไม่ใช่เสียง)
- ยังไม่มีการถอดเสียงพูดเป็นข้อความ
- ต้องมี Microsoft Edge WebView2 (มีใน Windows 10/11 อยู่แล้ว)

ข้อมูลและประวัติอยู่ที่ `%APPDATA%\Aditech\AllConvert` · ไฟล์ชั่วคราวอยู่ที่ `%TEMP%\Aditech-AllConvert` (ล้างเองอัตโนมัติ)

---

# Aditech AllConvert — convert almost anything, in one free program

Double-click `AditechAllConvert.exe` and drop files in. Everything runs on this PC; nothing is uploaded.
Keep `WebView2Loader.dll` and `pdfium.dll` next to the exe.
Images, PDF (incl. OCR), Office documents, data/text formats, audio & video, archives (RAR/CAB/ISO extract),
3D models with a viewer, developer tools and file management. Extra free engines (FFmpeg, LibreOffice,
Tesseract, ImageMagick, Blender) are installed with one click via winget only when a format needs them.
12 languages, chosen from Windows automatically.

MIT License · https://aditech-free.pages.dev/allconvert.html
