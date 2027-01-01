# Aditech

โปรแกรมฟรีสำหรับ Windows 10/11 จาก Aditech รวม 35 โปรแกรม ไม่มีโฆษณา ไม่ต้องสมัครสมาชิก
Free Windows 10/11 programs by Aditech (35 programs): source code.

- ดาวน์โหลดโปรแกรมพร้อมใช้ (ready-to-run downloads): https://aditech-free.pages.dev
- รายชื่อ รุ่น และค่า SHA-256 ของไฟล์ดาวน์โหลด (versions and checksums): [versions.json](versions.json)
- ซอร์สโค้ดของแต่ละโปรแกรม (source code): [source/](source)

ข้อมูล ณ 2027-01-01

## สัญญาอนุญาต (licences)

**แต่ละโปรแกรมใช้สัญญาไม่เหมือนกัน** ให้ยึดไฟล์ LICENSE ในโฟลเดอร์ของโปรแกรมนั้น รวมถึง NOTICE และ THIRD-PARTY ถ้ามี
Each program has its own licence. The licence files inside its folder apply, not one licence for the whole repository.

- Aditech Download: GPL-3.0-or-later
- โปรแกรมที่ต่อยอดจากทีม ArtCraft 19 ตัว: MIT OR Apache-2.0
- โปรแกรมอื่น 15 ตัว: MIT

## โปรแกรมที่มีซอร์สเต็ม (full source) 16 ตัว

วิธี build อยู่ใน README ของแต่ละโฟลเดอร์

| โปรแกรม | โฟลเดอร์ | รุ่น | สัญญา | รายละเอียด |
|---|---|---|---|---|
| [Aditech Virus Check](https://aditech-free.pages.dev/virus-check.html) | [aditech-virus-check](source/aditech-virus-check) | 2026.12.31.2 | MIT | ตรวจไวรัสในแฟลชไดรฟ์และไฟล์ด้วยเครื่องสแกน ClamAV กักไฟล์แล้วกู้คืนได้ |
| [Aditech Download](https://aditech-free.pages.dev/download-manager.html) | [aditech-download](source/aditech-download) | 2026.12.31.2 | **GPL-3.0-or-later** | ช่วยดาวน์โหลดไฟล์ใหญ่ หยุดแล้วโหลดต่อได้ รับไฟล์จากเบราว์เซอร์ ตั้งเวลา และเลือกโหลดเฉพาะบางไฟล์ใน ZIP |
| [Aditech Archiver](https://aditech-free.pages.dev/archiver.html) | [aditech-archiver](source/aditech-archiver) | 2026.12.31.2 | MIT | เปิด แตก และบีบไฟล์ 7z, ZIP, RAR, TAR, ISO ชื่อไฟล์ไทยไม่เพี้ยน แบ่งไฟล์ให้พอดีอีเมล เตือนไฟล์อันตราย และกู้ ZIP ที่เสีย |
| [Aditech ECU Studio](https://aditech-free.pages.dev/ecu-studio.html) | [aditech-ecu-studio](source/aditech-ecu-studio) | 2026.12.31 | MIT | เครื่องมือวิเคราะห์ยานยนต์ฟรี: เปิด เทียบ แก้ไฟล์กล่อง ECU ดูแมปแบบ 2D/3D คลังไฟล์ต้นฉบับไว้จูนกลับ อธิบายรหัสปัญหาเป็นภาษาไทย อ่านรถผ่าน ELM327 และวิเคราะห์ Datalog/Dyno |
| [Aditech BootMaker](https://aditech-free.pages.dev/bootmaker.html) | [aditech-bootmaker](source/aditech-bootmaker) | 2026.12.31 | MIT | PC เครื่องเดียว ทำแฟลชไดรฟ์บูตให้ได้ทุกอุปกรณ์: Windows, Linux, Mac, Raspberry Pi, Steam Deck, Chromebook ข้าม TPM ใส่ไดรเวอร์ หลาย ISO ในลูกเดียว ตรวจแฟลชไดรฟ์ปลอม และเขียนแผ่น CD/DVD |
| [Aditech Cipher](https://aditech-free.pages.dev/cipher.html) | [aditech-cipher](source/aditech-cipher) | 2026.12.31 | MIT | ล็อกข้อความและไฟล์ด้วยรหัสผ่านแบบเข้ารหัสจริง เล่นรหัสสนุก ๆ อย่างมอร์สไทย ทำ QR ซ่อนข้อความในรูป และกด Ctrl+Alt+E เข้ารหัสได้ในทุกโปรแกรม |
| [Aditech AllConvert](https://aditech-free.pages.dev/allconvert.html) | [aditech-allconvert](source/aditech-allconvert) | 2026.12.31 | MIT | แปลงไฟล์ได้แทบทุกอย่างในโปรแกรมเดียว รูปภาพ PDF เอกสาร เสียง วิดีโอ ไฟล์บีบอัด โมเดล 3D พร้อมเครื่องมือนักพัฒนาและจัดการไฟล์ ทำในเครื่อง ไม่อัปโหลด |
| [Aditech IP Scanner](https://aditech-free.pages.dev/ip-scanner.html) | [aditech-ip-scanner](source/aditech-ip-scanner) | 2026.12.31.2 | MIT | สแกนวงแลนในไม่กี่วินาที ดูว่าเครื่องไหนออนไลน์ ชื่ออะไร และ IP ไหนยังว่าง |
| [Aditech IP Monitor](https://aditech-free.pages.dev/ip-monitor.html) | [aditech-ip-monitor](source/aditech-ip-monitor) | 2026.12.31 | MIT | เฝ้าดูเครื่องที่ต้องเปิดตลอดเวลา เช่น จอแสดงผล เครื่องขายตั๋ว เซิร์ฟเวอร์ หลุดเมื่อไรเตือนทันที |
| [Aditech PC Spec](https://aditech-free.pages.dev/pc-spec.html) | [aditech-pc-spec](source/aditech-pc-spec) | 2026.12.31 | MIT | ดูสเปกเครื่องแบบละเอียดทุกชิ้น ซีพียู แรมทีละแผง การ์ดจอ สุขภาพ SSD แบตเตอรี่ และเช็คความพร้อม Windows 11 |
| [Aditech Net Test](https://aditech-free.pages.dev/net-test.html) | [aditech-net-test](source/aditech-net-test) | 2026.12.31 | MIT | วัดความเร็วเน็ต Download Upload และ ping ตอนใช้งานหนัก พร้อม ping แบบสด และบอกว่าปัญหาอยู่ในบ้านหรือที่ผู้ให้บริการ |
| [Aditech Auto Clicker](https://aditech-free.pages.dev/auto-clicker.html) | [aditech-auto-clicker](source/aditech-auto-clicker) | 2026.12.31 | MIT | คลิกเมาส์หรือกดคีย์ซ้ำอัตโนมัติ คลิกหลายจุดตามลำดับ และอัดมาโครแล้วเล่นซ้ำ สั่งเริ่ม/หยุดด้วยปุ่ม F6 จากที่ไหนก็ได้ |
| [Aditech FPS Overlay](https://aditech-free.pages.dev/fps-overlay.html) | [aditech-fps-overlay](source/aditech-fps-overlay) | 2026.12.31 | MIT | แสดง FPS, CPU, RAM, GPU ลอยทับบนเกม เลือกได้ว่าจะโชว์แค่ FPS หรือละเอียดทุกค่า คลิกทะลุได้ กด F10 ซ่อน/แสดง |
| [Aditech USB Lock](https://aditech-free.pages.dev/usb-lock.html) | [aditech-usb-lock](source/aditech-usb-lock) | 2026.12.31 | MIT | ล็อกแฟลชไดรฟ์ SD Card แผ่น CD/DVD และมือถือ กันข้อมูลรั่วออกจากคอมองค์กร ใช้ได้กับเครื่องออฟไลน์ กดครั้งเดียวจบ |
| [Aditech Cleaner](https://aditech-free.pages.dev/cleaner.html) | [aditech-cleaner](source/aditech-cleaner) | 2026.12.31 | MIT | ล้างขยะแบบจัดเต็ม Temp แคชเบราว์เซอร์ อัปเดต Windows crash dump แคชเกม WinSxS แต่ไม่แตะไฟล์ระบบและไฟล์งานของคุณ |
| [Aditech Software Update All](https://aditech-free.pages.dev/software-update-all.html) | [aditech-software-update-all](source/aditech-software-update-all) | 2026.12.31 | MIT | อัปเดตทุกอย่างในเครื่องที่เดียว แอป ไดรเวอร์ เมาส์ ปริ้นเตอร์ BIOS Windows และโปรแกรม Aditech เอง จากแหล่งทางการเท่านั้น |

ส่วนกลางที่ทุกโปรแกรมใช้ร่วมกัน: [aditech-update](source/aditech-update) ปุ่มอัปเดต (MIT)

## โปรแกรมที่ต่อยอดจาก ArtCraft (patches) 19 ตัว

โฟลเดอร์เหล่านี้เก็บเฉพาะส่วนที่ Aditech แก้ไข เป็นไฟล์ `.patch` ต้องโหลดโค้ดต้นฉบับตาม commit ที่ระบุแล้วใช้คำสั่ง `git apply` ตามขั้นตอนใน README ของแต่ละโฟลเดอร์
These folders hold Aditech's changes as `.patch` files, to apply on the original project at the listed commit. Aditech is not affiliated with or endorsed by the ArtCraft team.

| โปรแกรม | โฟลเดอร์ | รุ่น | สัญญา | ต้นฉบับ | รายละเอียด |
|---|---|---|---|---|---|
| [Aditech Toon](https://aditech-free.pages.dev/aditech-toon.html) | [aditech-toon](source/aditech-toon) | 2026.12.31 | MIT OR Apache-2.0 | [anicraft](https://github.com/storytold/anicraft) `a34e95a858` | โปรแกรมทำการ์ตูนเคลื่อนไหว ใส่เสียงพูดแล้วตัวการ์ตูนพูดตาม ทำสติกเกอร์ LINE ทั้งชุด ทำรูปนิ่งให้ขยับ และแปลง GIF กับวิดีโอ (รุ่นทดสอบ) |
| [Aditech Material](https://aditech-free.pages.dev/aditech-material.html) | [aditech-material](source/aditech-material) | 2026.12.31 | MIT OR Apache-2.0 | [materialcraft](https://github.com/storytold/materialcraft) `90845e4bcf` | โปรแกรมทำเท็กซ์เจอร์ไร้รอยต่อ ถ่ายรูปผนังหรือผ้ามาทำวัสดุ เลือกพื้นผิวสำเร็จรูป 33 แบบ ทำลายผ้าจากโลโก้ และลองปูกระเบื้องในห้อง (รุ่นทดสอบ) |
| [Aditech Texture](https://aditech-free.pages.dev/aditech-texture.html) | [aditech-texture](source/aditech-texture) | 2026.12.30 | MIT OR Apache-2.0 | [texturecraft](https://github.com/storytold/texturecraft) `b7ce09a047` | โปรแกรมลงสีโมเดล 3D เลือกวัสดุ สี และรอยสึก ใส่โลโก้กับข้อความไทย ทำโมเดลหมุนได้ แปลงเท็กซ์เจอร์ข้ามเอนจิน และตรวจโมเดล (รุ่นทดสอบ) |
| [Aditech UI](https://aditech-free.pages.dev/aditech-ui.html) | [aditech-ui](source/aditech-ui) | 2026.12.29 | MIT OR Apache-2.0 | [figcraft](https://github.com/storytold/figcraft) `c728e39d7a` | โปรแกรมออกแบบหน้าจอแอป พิมพ์รายการแล้วได้หน้าจอที่กดได้จริง ทำโพสต์ครบทุกขนาด ภาพลงสโตร์ ชุดไอคอนแอป และตรวจดีไซน์ (รุ่นทดสอบ) |
| [Aditech Effect](https://aditech-free.pages.dev/aditech-effect.html) | [aditech-effect](source/aditech-effect) | 2026.12.28 | MIT OR Apache-2.0 | [effectcraft](https://github.com/storytold/effectcraft) `d3dd507807` | โปรแกรมทำเอฟเฟกต์วิดีโอ คำบรรยายสว่างทีละคำ ป้ายชื่อผู้พูด เปิดตัวโลโก้ วิดีโอเพลง กราฟเคลื่อนไหว และลบฉากเขียว (รุ่นทดสอบ) |
| [Aditech CAD](https://aditech-free.pages.dev/aditech-cad.html) | [aditech-cad](source/aditech-cad) | 2026.12.27 | MIT OR Apache-2.0 | [cadcraft](https://github.com/storytold/cadcraft) `ce49bdcd13` | โปรแกรมเขียนแบบ เปิดไฟล์ DWG และ DXF ทำแปลนบ้านจากรายการห้อง ผังที่ดินจากโฉนด แบ่งแปลงขาย แบบบันได และถอดปริมาณ (รุ่นทดสอบ) |
| [Aditech Beat](https://aditech-free.pages.dev/aditech-beat.html) | [aditech-beat](source/aditech-beat) | 2026.12.26 | MIT OR Apache-2.0 | [loopcraft](https://github.com/storytold/loopcraft) `33dd785c56` | โปรแกรมทำเพลงที่มีเครื่องดนตรีไทยในตัว แต่งเพลงทั้งเพลงให้ตามสไตล์ ทำดนตรีจากคอร์ด เพลงประกอบคลิป และเปลี่ยนเสียงฮัมเป็นโน้ต (รุ่นทดสอบ) |
| [Aditech Cut](https://aditech-free.pages.dev/aditech-cut.html) | [aditech-cut](source/aditech-cut) | 2026.12.25 | MIT OR Apache-2.0 | [stencilcraft](https://github.com/storytold/stencilcraft) `11e40181ab` | เตรียมไฟล์สำหรับเครื่องเลเซอร์และเครื่องตัดสติกเกอร์ ทำลายฉลุที่ไส้ตัวอักษรไม่หลุด ป้ายปักเค้ก พวงกุญแจชื่อ กล่องประกอบลิ้น และรูปแยกสี (รุ่นทดสอบ) |
| [Aditech Font](https://aditech-free.pages.dev/aditech-font.html) | [aditech-font](source/aditech-font) | 2026.12.25 | MIT OR Apache-2.0 | [fontcraft](https://github.com/storytold/fontcraft) `891252d30d` | โปรแกรมจัดการฟอนต์ที่เข้าใจภาษาไทย ตรวจสระลอย หาชื่อฟอนต์จากรูป บอกฟอนต์ที่เอกสารขาด รวมฟอนต์ไทยกับอังกฤษ และซ่อมฟอนต์รุ่นเก่า (รุ่นทดสอบ) |
| [Aditech Design](https://aditech-free.pages.dev/aditech-design.html) | [aditech-design](source/aditech-design) | 2026.12.25 | MIT OR Apache-2.0 | [designcraft](https://github.com/storytold/designcraft) `9d5e73fc56` | โปรแกรมจัดหน้าสิ่งพิมพ์ ทำเมนูอาหาร แคตตาล็อก แผ่นพับ หนังสือ ปฏิทิน และเกียรติบัตรจากไฟล์ Excel หรือ Word ที่มีอยู่แล้ว ตัดบรรทัดไทยตรงคำ ส่งโรงพิมพ์ได้ (รุ่นทดสอบ) |
| [Aditech Light](https://aditech-free.pages.dev/aditech-light.html) | [aditech-light](source/aditech-light) | 2026.12.25 | MIT OR Apache-2.0 | [lightcraft](https://github.com/storytold/lightcraft) `5d42c68594` | โปรแกรมจัดการและแต่งรูปถ่ายทีละโฟลเดอร์ แต่งแสงสีให้พอดีทีละรูป คัดรูปเบลอและรูปซ้ำ ทำแผ่นเลขให้ลูกค้าเลือก ใส่ลายน้ำ จัดตามวันที่ เปิด RAW ได้ (รุ่นทดสอบ) |
| [Aditech Vector](https://aditech-free.pages.dev/aditech-vector.html) | [aditech-vector](source/aditech-vector) | 2026.12.24 | MIT OR Apache-2.0 | [vectorcraft](https://github.com/storytold/vectorcraft) `a12ab85c05` | โปรแกรมงานโลโก้และงานพิมพ์ เปลี่ยนรูปโลโก้ให้คมทุกขนาด ทำสติกเกอร์พร้อมเส้นตัด ป้ายไวนิล คิวอาร์โค้ด และป้ายราคาจาก Excel มีหน้าวาดภาพเวกเตอร์เต็มรูปแบบ (รุ่นทดสอบ) |
| [Aditech Film](https://aditech-free.pages.dev/aditech-film.html) | [aditech-film](source/aditech-film) | 2026.12.30 | MIT OR Apache-2.0 | [filmcraft](https://github.com/storytold/filmcraft) `5a1dcee991` | โปรแกรมวิดีโอที่ย่อไฟล์ให้พอส่ง ตัดช่วงเงียบ ทำแนวตั้ง ฝังซับไทย ใส่โลโก้ และทำวิดีโอจากรูปได้ในปุ่มเดียว มีหน้าตัดต่อหลายแทร็ก (รุ่นทดสอบ) |
| [Aditech Sound](https://aditech-free.pages.dev/aditech-sound.html) | [aditech-sound](source/aditech-sound) | 2026.12.24 | MIT OR Apache-2.0 | [soundcraft](https://github.com/storytold/soundcraft) `d2468137f2` | โปรแกรมเสียงที่ทำเสียงพูดให้ชัด ทำคาราโอเกะและเปลี่ยนคีย์ ทำเสียงประกาศพร้อมเพลง ตัด แปลง รวม และแบ่งไฟล์เสียง มีหน้าตัดต่อหลายแทร็ก (รุ่นทดสอบ) |
| [Aditech Photo](https://aditech-free.pages.dev/aditech-photo.html) | [aditech-photo](source/aditech-photo) | 2026.12.23 | MIT OR Apache-2.0 | [photocraft](https://github.com/storytold/photocraft) `2c3091609b` | โปรแกรมแต่งภาพแบบมีเลเยอร์ เปิดไฟล์ PSD ได้ ทำรูปติดบัตรเรียงเต็มกระดาษ ประทับข้อความบนสำเนาเอกสาร และทำภาพสินค้าพื้นขาว (รุ่นทดสอบ) |
| [Aditech Slides](https://aditech-free.pages.dev/aditech-slides.html) | [aditech-slides](source/aditech-slides) | 2026.12.23 | MIT OR Apache-2.0 | [deckcraft](https://github.com/storytold/deckcraft) `e26adcac8c` | โปรแกรมทำสไลด์ที่มีแม่แบบไทยออกแบบพร้อมใช้ ตัดคำไทยไม่ขาดกลางคำ ใส่วันที่ พ.ศ. ได้ เปิดและบันทึกไฟล์ PowerPoint ได้ (รุ่นทดสอบ) |
| [Aditech Docs](https://aditech-free.pages.dev/aditech-docs.html) | [aditech-docs](source/aditech-docs) | 2026.12.23 | MIT OR Apache-2.0 | [wordcraft](https://github.com/storytold/wordcraft) `faea2c66f4` | โปรแกรมพิมพ์เอกสารที่ตัดบรรทัดตามคำไทย ใส่วันที่ พ.ศ. และเลขไทยได้ มีหนังสือราชการ บันทึกข้อความ และใบลาพร้อมใช้ เปิดและบันทึกไฟล์ Word ได้ |
| [Aditech Sheets](https://aditech-free.pages.dev/aditech-sheets.html) | [aditech-sheets](source/aditech-sheets) | 2026.12.25 | MIT OR Apache-2.0 | [gridcraft](https://github.com/storytold/gridcraft) `9d1b49a577` | ตารางคำนวณที่เข้าใจงานไทย: พิมพ์วันที่ พ.ศ. ได้เลย เปิดไฟล์ CSV ไทยรุ่นเก่าไม่เป็นภาษาต่างดาว มีใบกำกับภาษีและบัญชีรายรับ-รายจ่ายพร้อมใช้ เปิดและบันทึกไฟล์ Excel ได้ |
| [Aditech PDF](https://aditech-free.pages.dev/aditech-pdf.html) | [aditech-pdf](source/aditech-pdf) | 2026.12.23 | MIT OR Apache-2.0 | [pdfcraft](https://github.com/storytold/pdfcraft) `e455e2ec44` | ทำงาน PDF ให้จบในโปรแกรมเดียว: รวม แยก ย่อให้ไม่เกินขนาดที่เว็บกำหนด เซ็นชื่อ กรอกฟอร์ม แปลงเป็น Word และอ่านตัวหนังสือไทยในไฟล์สแกน ทำงานในเครื่องทั้งหมด |
