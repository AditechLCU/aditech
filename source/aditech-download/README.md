# Aditech Download

ตัวช่วยดาวน์โหลดสำหรับ Windows ฟรีและเปิดซอร์ส: หลายการเชื่อมต่อ หยุดแล้วโหลดต่อได้ คิว ตั้งเวลา รับไฟล์จากเบราว์เซอร์
เลือกไฟล์ข้างใน ZIP ก่อนโหลด หาไฟล์ในหน้าเว็บ และเปลี่ยนลิงก์ที่หมดอายุโดยไม่ต้องเริ่มใหม่

A free download manager for Windows, in 12 languages.

## วิธีใช้
1. เปิด AditechDownload.exe ไม่ต้องติดตั้ง
2. คัดลอกลิงก์แล้วกด Ctrl+V
3. อยากให้รับไฟล์จาก Chrome, Edge, Brave, Opera, Vivaldi: ตั้งค่า > ต่อกับเบราว์เซอร์

## ข้อมูลส่วนตัว
โปรแกรมไม่ส่งข้อมูลไปที่ Aditech ส่วนเสริมคุยกับโปรแกรมภายในเครื่องเท่านั้น (127.0.0.1)
คุกกี้ที่ใช้ล็อกอินส่งไปเฉพาะเว็บของไฟล์นั้น และไม่ถูกเขียนลงดิสก์
รายการดาวน์โหลดและการตั้งค่าอยู่ใน %APPDATA%\Aditech\Download

## Build
Rust 1.98 or newer: `cargo build --release`. From Linux for Windows (mingw-w64, cmake):
`. build-support/win-env.sh; cargo build --release --target x86_64-pc-windows-gnu`

## Licence and credits
GNU General Public License version 3 or later, see LICENSE.
The download engine in `vendor/mdm-engine` is from [Mister Download Manager](https://github.com/anefzaoui/misterdownloadmanager)
by Ahmed Nefzaoui and contributors (GPL-3.0-or-later); see `vendor/mdm-engine/CHANGES-ADITECH.txt`.
The window, the list, the browser extension and the translations are by Aditech.
