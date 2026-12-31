# Aditech ECU Studio 2026 — สถาปัตยกรรม (Architecture)

เอกสารนี้อธิบายสถาปัตยกรรมของ Aditech ECU Studio 2026 ซึ่งต่อยอดจากฐานเดิม
(เวอร์ชัน 2026.12.22: วิเคราะห์ไฟล์ + อ่าน OBD ผ่าน ELM327) ไปเป็นแพลตฟอร์ม
วินิจฉัย / วิเคราะห์ / คาลิเบรต / ซ่อม ที่ใช้งานได้จริง

หลักการ: **แกนกลางไม่มีความรู้เฉพาะยี่ห้อ** ความรู้เฉพาะรถ/กล่อง (นิยามแมป,
checksum, seed→key, routine ID, แผนที่หน่วยความจำ) อยู่ใน **plugin** ที่โหลดเข้ามา
ซอฟต์แวร์เป็นเครื่องมือ ส่วนข้อมูลเป็นของผู้ใช้/ผู้ผลิต

---

## 1. ภาพรวมชั้น (Layered architecture)

```
┌─────────────────────────────────────────────────────────────┐
│  UI (egui)   apps/desktop                                     │
│  หน้า: Dashboard · File Studio · Maps · DTC · Live · Repair · │
│       Reprogram · Immobilizer(diag) · Datalog · Dyno · Report │
├─────────────────────────────────────────────────────────────┤
│  Service layer                                                │
│  diagnostics · live-data · actuator/routine · repair-flows ·  │
│  reprogramming engine · file-analysis · backup/restore        │
├─────────────────────────────────────────────────────────────┤
│  Protocol stack (crates, ไม่มี logic เฉพาะยี่ห้อ)             │
│  ecu-uds (ISO 14229) · ecu-kwp (ISO 14230) · ecu-obd (มีแล้ว) │
│  ecu-isotp (ISO 15765-2)                                      │
├─────────────────────────────────────────────────────────────┤
│  HAL — ecu-transport                                          │
│  trait CanBus / KLine · adapters: SLCAN(USB-CAN) · J2534 ·    │
│  SocketCAN · ELM327(จำกัด) · MockCanBus(สำหรับเทส)            │
├─────────────────────────────────────────────────────────────┤
│  Plugin system — ecu-plugin                                   │
│  .ecuplugin (SQLite/JSON + ลายเซ็น): vehicle/ECU DB · map def │
│  DTC pack · UDS service map · seed→key provider · checksum    │
├─────────────────────────────────────────────────────────────┤
│  Core/Data — ecu-core · ecu-maps · ecu-dtc · ecu-library      │
│  (SQLite, ไฟล์, checksum, แมป — มีแล้ว)                        │
└─────────────────────────────────────────────────────────────┘
```

---

## 2. HAL — `ecu-transport`

หน้าที่: แยกโค้ดโปรโตคอลออกจากฮาร์ดแวร์จริง ทุก adapter ทำ trait เดียวกัน
สลับฮาร์ดแวร์ได้โดยไม่แตะชั้นบน

- `CanFrame { id: u32, ext: bool, data: SmallVec<[u8; 8]> }` — เฟรม CAN คลาสสิก (8 ไบต์)
- `trait CanBus` — `send(&CanFrame)`, `recv(timeout) -> Option<CanFrame>`, `set_filter`, `clear` สำหรับอินเทอร์เฟซ CAN ดิบ
- `trait KLine` — init (5-baud / fast init), `write_bytes`, `read_bytes` สำหรับ KWP2000/ISO 9141 บน K-Line
- adapters:
  - **MockCanBus** — คู่ loopback ในหน่วยความจำ ใช้เทสทั้ง ISO-TP และ UDS โดยไม่ต้องมีรถ (มีแล้วใน Stage 1)
  - **SlcanBus** — USB-CAN แบบ SLCAN (เช่น CANable) ผ่าน serial (framing เทสแล้ว; I/O จริงต้องมีอุปกรณ์)
  - **J2534** — เรียก DLL PassThru ของเครื่องมือระดับโปร (Windows เท่านั้น, FFI, Stage ถัดไป)
  - **SocketCAN** — Linux เท่านั้น ไว้พัฒนา/CI
  - **ELM327** — ย้ายจาก `ecu-obd` เข้ามาเป็น adapter ระดับ OBD (จำกัด: ทำ UDS reprogramming / actuator ส่วนใหญ่ / K-Line ดิบ ไม่ได้)

**ความสามารถตามฮาร์ดแวร์ (สำคัญ):** ELM327 ใช้ได้เฉพาะงานอ่าน OBD/วินิจฉัยพื้นฐาน;
UDS reprogramming, actuator test หลายตัว, และ K-Line ดิบ ต้องใช้ SLCAN/J2534

---

## 3. Protocol stack

### 3.1 `ecu-isotp` — ISO 15765-2 (บน CAN)
Single Frame / First Frame / Consecutive Frame / Flow Control, segmentation + reassembly,
เคารพ Block Size (BS) และ STmin, padding ปรับได้ — เทสผ่าน MockCanBus loopback

### 3.2 `ecu-uds` — ISO 14229 (client)
- 0x10 DiagnosticSessionControl, 0x11 ECUReset, 0x3E TesterPresent
- 0x27 SecurityAccess — seed→key คำนวณผ่าน `trait SecurityAlgorithm` ที่ **plugin เป็นผู้ให้** (แกนไม่มี key)
- 0x22 ReadDataByIdentifier, 0x2E WriteDataByIdentifier
- 0x19 ReadDTCInformation, 0x14 ClearDiagnosticInformation
- 0x31 RoutineControl (DPF regen ฯลฯ ผ่าน routine ID จาก plugin)
- 0x2F InputOutputControlByIdentifier (actuator test)
- 0x34 RequestDownload / 0x36 TransferData / 0x37 RequestTransferExit (primitive สำหรับ reprogramming)
- จัดการ Negative Response (0x7F) ทุก NRC และรอเมื่อเจอ 0x78 (responsePending)

### 3.3 `ecu-kwp` — ISO 14230 (KWP2000)
รูปแบบข้อความ + checksum (encode/decode เทส round-trip), service พื้นฐาน; ใช้คู่กับ `KLine` HAL

### 3.4 `ecu-obd` (มีแล้ว)
OBD-II mode 01–0A ผ่าน ELM327 — คงไว้สำหรับงานวินิจฉัยพื้นฐาน

---

## 4. Plugin system — `ecu-plugin`

ไฟล์ `.ecuplugin` (โฟลเดอร์ซิป: `manifest.json` + SQLite/JSON) โหลดตอนรันไทม์ บรรจุ:
- นิยามรถ/ECU (ยี่ห้อ รุ่น ปี โปรโตคอล can id tx/rx)
- UDS service map (DID ที่อ่านได้, routine ID, actuator ID พร้อมชื่อ/หน่วย)
- DTC pack เฉพาะยี่ห้อ
- นิยามแมป (XDF/ของเราเอง)
- **seed→key provider** (WASM sandbox หรือสูตรแบบ declarative) — ผู้ใช้/ผู้ผลิตเป็นผู้ให้
- **checksum provider** (ช่วงที่อยู่ + อัลกอริทึม)

ตรวจลายเซ็นก่อนโหลด; plugin ที่ไม่รู้จักขึ้นคำเตือน แกนกลางไม่เดาค่าเหล่านี้เอง

---

## 5. Reprogramming engine (เขียนลงกล่อง — แบบมีกรอบ)

เอนจินกลางทำ **ลำดับ UDS มาตรฐาน** เท่านั้น ข้อมูลเฉพาะกล่องมาจาก plugin:

1. ก่อนส่งอะไรออกบัส: `check_file` คำนวณ checksum ของข้อมูลที่จะเขียนตาม spec ใน plugin และตรวจที่อยู่/ความต่อเนื่องของไฟล์ แล้วจึงดูคำยืนยันของผู้ใช้ (ไฟล์สำรอง, แรงดัน — โปรแกรมไม่ได้วัดเอง)
2. เข้า session โปรแกรม (0x10 0x02) → security access (0x27, key จาก plugin)
3. ลบ (routine 0x31) → 0x34 request download → 0x36 transfer → 0x37 exit
4. ถ้า plugin มี `checksum_routine`: สั่งรูทีนแล้วเทียบ routineStatusRecord กับ `checksum_routine_ok` แบบตรงทุกไบต์ ไม่ตรง = ล้มเหลว และไม่รีเซ็ตกล่อง
5. รีเซ็ต (0x11) แล้วคืน `Report` ว่าตรวจอะไรไปจริงบ้าง UI แสดงได้ไม่เกินนั้น

**กรอบความปลอดภัย (บังคับ ปิดไม่ได้):**
- ผู้ใช้ต้องยืนยันว่ามีไฟล์สำรองต้นฉบับ (โปรแกรมยังอ่านข้อมูลเดิมจากกล่องมาสำรองเองไม่ได้)
- ต้องมีสูตร checksum ของไฟล์ หรือรูทีนตรวจพร้อมค่าผลที่ถูกต้อง อย่างน้อยหนึ่งอย่างจาก plugin — ไม่มี "ผ่านแบบเดา"
- ยืนยันทุกขั้นตอน แสดงความเสี่ยง (brick) ชัดเจน
- ถ้าไม่มี plugin ที่ให้ seed→key + checksum ของกล่องนั้น เอนจินจะเขียนไม่ได้ (โดยตั้งใจ)
- แกนกลางไม่แถม key algorithm / แผนที่หน่วยความจำ / นิยามแมปให้

---

## 6. ขอบเขตที่ "ไม่ทำ" (โดยเจตนา)

- **ไม่ปิด/ข้ามระบบควบคุมมลพิษ** (DPF/EGR/AdBlue off, O2/cat defeat) — ทำเฉพาะ *วินิจฉัย* และ *forced regeneration ตามขั้นตอนผู้ผลิต* (routine ID จาก plugin)
- **ไม่ทำ immobilizer key reading / key programming / pairing** — เพราะโค้ดที่อ่าน secret/PIN แล้วเพิ่มกุญแจคือเครื่องมือขโมยรถ ไม่ว่ากรอบจะเป็นอย่างไร
  - ทำแทน: **immobilizer diagnostics** — อ่านสถานะ immo, เช็กการสื่อสาร, DTC ที่เกี่ยวข้อง, ECU ID ที่ไม่ใช่ข้อมูลลับ
- ทุกข้อมูลจำลอง/ไฟล์ฝึกหัด มีป้ายกำกับชัดเจน

---

## 7. ความปลอดภัยของ ECU จริง (หลักที่ยึดตลอด)

- การอ่านไม่เปลี่ยนสภาพรถ; การเขียน/ลบ ยืนยันก่อนเสมอ
- ไม่มีการเขียนอัตโนมัติ
- ไม่รายงาน checksum/ผลว่า "ถูกต้อง" ถ้าไม่ได้คำนวณจริงจนตรง
- สำรองก่อนแก้เสมอ; คลังไฟล์ต้นฉบับ (มีแล้ว) เป็นตาข่ายนิรภัย

---

## 8. Roadmap (พัฒนาเป็น stage)

- **Stage 1 (เสร็จ):** `ecu-transport` (HAL + MockCanBus + SLCAN framing), `ecu-isotp`, `ecu-uds` client, `ecu-kwp` — crate ล้วน + unit tests, เทสได้ไม่ต้องมีฮาร์ดแวร์
- **Stage 2 (เสร็จ):** `ecu-plugin` (รูปแบบไฟล์ + loader + ตรวจความสมบูรณ์ + declarative seed→key), `ecu-reprog` (reprogramming engine + กรอบความปลอดภัย), `ecu-diag` (UDS simulator + OwnedIsoTp + link builder), SLCAN serial adapter
- **Stage 3–4 (เสร็จ):** หน้า "วินิจฉัยขั้นสูง (UDS)" ในแอป ต่อ UDS จริง: ECU identification, อ่าน/ลบ DTC, routine control (รวม DPF regen), actuator test, immobilizer diagnostics, และ reprogramming แบบมีกรอบพร้อม UI ยืนยัน — ทำงานกับโหมดจำลองและ SLCAN
- **ถัดไป:** SLCAN/J2534 + K-Line/KWP2000 ทดสอบกับฮาร์ดแวร์จริง, นำเข้า XDF จาก plugin, ตาราง DTC เฉพาะยี่ห้อ, J1939
- **ตลอด:** integration tests กับ plugin ตัวอย่าง, คู่มือ, Windows release build

> ทุก stage: ฟังก์ชันต้องมี implementation จริง หรือระบุชัดว่า "ยังไม่รองรับ" — ไม่มีปุ่มกดแล้วไม่ทำงาน
