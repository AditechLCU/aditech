# ฐานข้อมูล ECU (`crates/ecu-db`)

| โมดูล | หน้าที่ |
| --- | --- |
| `db.rs` | SQLite (`ecudb/ecudb.sqlite`), migration ด้วย `PRAGMA user_version`, ค้นหา, ไฟล์ซ้ำ, เวอร์ชัน, ไฟล์ที่เก็บ, แพ็ก |
| `license.rs` | 7 สถานะ + หลักฐาน และด่านดาวน์โหลด/แจกต่อ |
| `discover.rs` | เอนจินค้นหา ทำงานกับ trait `Backend` |
| `github.rs` / `checkout.rs` | Backend: GitHub API + raw (async) / โฟลเดอร์ git ในเครื่อง |
| `parsers/` | trait `FormatParser` หนึ่งตัวต่อรูปแบบไฟล์ |
| `rules.rs`, `rules/builtin.json` | ความรู้เรื่องผู้ผลิต/เลขกล่อง เป็นข้อมูล ไม่ใช่โค้ด |
| `seed.rs`, `seed/index.json.gz` | ดัชนีที่มากับโปรแกรม |

## ตาราง
`sources` → `resources` → `licenses` (มีเสมอด้วย trigger), `idents` (เลขทุกตัว), `versions`, `events` (บันทึกสิทธิ์) และ `blobs` (ไฟล์ที่เก็บจริง ชื่อเป็น SHA-256)

## กติกา license (ลำดับการตัดสิน)
1. เฟิร์มแวร์ (BIN/ORI/HEX/SREC) → ต้องขออนุญาต ไม่ว่า repo จะเขียนอะไร
2. ข้อความในตัวไฟล์
3. ประโยคใน README ที่พูดถึงไฟล์ข้อมูลโดยตรง (เช่น "all tunes ... released under CC BY-NC 4.0")
4. README บอกว่าไฟล์ใช้ license ของแหล่งเดิม → ต้องดูที่ต้นทาง
5. repo มี license แบบเนื้อหา (Creative Commons) → ตามนั้น
6. repo มี license ซอฟต์แวร์ → ต้องดูที่ต้นทาง
7. ไม่มีอะไรเลย → ไม่ทราบ

| สถานะ | ดาวน์โหลด | แพ็กแจกต่อ |
| --- | --- | --- |
| แจกต่อได้ | ได้ | ได้ |
| ห้ามเชิงพาณิชย์ | หลังยอมรับ | ได้ (ไม่เชิงพาณิชย์) |
| ส่วนตัว / ต้องดูต้นทาง | หลังยอมรับ | ไม่ได้ |
| ต้องขออนุญาต / ไม่ทราบ / ห้ามเผยแพร่ | ไม่ได้ | ไม่ได้ |

ผู้ใช้เปลี่ยนสถานะเองได้เมื่อใส่หลักฐาน การตรวจแหล่งครั้งต่อไปไม่ทับค่านั้น

## ปลั๊กอิน
วาง `*.json` ใน `ecudb/plugins` ในโฟลเดอร์ข้อมูลของโปรแกรม (หน้าแหล่งข้อมูลบอกที่อยู่เต็ม) มีแต่ regex ไม่มีโค้ด ตัวอย่าง:

```json
{
  "format": "aditech-ecudb-plugin", "version": 1, "name": "My maker",
  "rules": [
    { "on": "path", "regex": "(?i)/acme_(x\\d)/", "set": { "ecu_maker": "Acme", "ecu_family": "$1" } },
    { "on": "strings", "regex": "\\b(AC\\d{6})\\b", "ident": "hw" }
  ],
  "formats": [
    { "id": "aml", "name": "Acme map list", "category": "definition", "extensions": ["aml"],
      "signature": "^ACME-MAPLIST", "fields": { "title": "(?m)^title=(.*)$" }, "idents": { "sw": "(?m)^sw=(\\S+)" } }
  ]
}
```

`on`: `path` | `strings` (ข้อความในเฟิร์มแวร์) | `meta` · `ident`: `ecu_id` | `hw` | `sw` | `cal` · `class`: `stock` | `modified`

## เพิ่ม parser ในโค้ด
เขียน `impl FormatParser` แล้วใส่ใน `Registry::builtin()`

## สร้างดัชนีใหม่
`cargo run --release -p ecu-db --example build_seed -- crates/ecu-db/seed/index.json.gz owner/repo=<โฟลเดอร์ clone> ...`

ทดสอบกับ GitHub จริง: `cargo run -p ecu-db --example live -- miata`
