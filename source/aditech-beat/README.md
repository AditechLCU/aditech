# Aditech Beat

โปรแกรมทำเพลงฟรีสำหรับ Windows 10/11 (64-bit) มีเครื่องดนตรีไทยในตัว ทำงานในเครื่อง
A free offline music studio for Windows with Thai instruments inside. Unzip and run `AditechBeat.exe`.

ต่อยอดจาก **LoopCraft** ของทีม ArtCraft (based on LoopCraft by the ArtCraft team), commit `33dd785c56f71a264fd15bbd47c1eef0641ff131`
สัญญา MIT หรือ Apache-2.0 ตามที่คุณเลือก (MIT OR Apache-2.0). Aditech is not affiliated with or endorsed by the ArtCraft team.

**รุ่นทดสอบ (beta)** โปรแกรมต้นฉบับยังอยู่ระหว่างพัฒนา บันทึกงานบ่อย ๆ และเก็บสำเนาไว้
Beta: the original program is still being developed. Save often and keep copies.

## สิ่งที่ Aditech เพิ่ม (what Aditech added)

- หน้า "งานด่วน" (Quick Jobs, `crates/quick`, `crates/ui-egui/src/quick.rs`) 6 งาน
  - แต่งเพลงให้ทั้งเพลง 18 สไตล์ แยกแทร็ก เลขแบบเดิมได้เพลงเดิม
  - ดนตรีจากคอร์ด อ่านแผ่นคอร์ดไทย เลื่อนคีย์ เคาะนับ ได้แผ่นคอร์ดคีย์ใหม่
  - เพลงประกอบคลิป ยาวพอดีคลิป หรือวนไม่มีรอยต่อ เบาลงตอนมีคนพูด
  - ฮัมเป็นโน้ต หาทำนอง คีย์ ความเร็ว และคอร์ดที่เข้ากัน
  - หาความเร็วและคีย์เพลงทีละหลายไฟล์ ปรับให้เท่ากันได้
  - แทร็กฝึกซ้อม เร็วขึ้นเอง มีห้องเงียบ
- เครื่องดนตรีไทยสังเคราะห์ 9 ชิ้น และเครื่องประกอบจังหวะ 16 เสียง (`crates/thai`) ไม่ได้ใช้เสียงอัด ใช้ในงานได้ด้วยชื่อไฟล์ `aditech:ranat-ek.wav` เป็นต้น
- เมนูและหน้าจอภาษาไทย เปลี่ยนเป็นอังกฤษได้ที่หน้างานด่วน

เพลงที่คุณทำเป็นของคุณ Aditech ไม่อ้างสิทธิ์ (you own what you make). คอร์ดหรือทำนองจากเพลงคนอื่นยังมีลิขสิทธิ์ของเจ้าของ

ข้อจำกัดที่รู้: เสียงเครื่องดนตรีเป็นเสียงสังเคราะห์, เพลงที่ความเร็วไม่คงที่หาความเร็วได้ไม่แม่น, การฮัมต้องเป็นเสียงเดียวไม่มีเพลงคลอ, คำอธิบายบางส่วนในห้องทำเพลงยังเป็นอังกฤษ, ไฟล์งานที่ใช้เสียงไทยเปิดใน LoopCraft เดิมจะไม่มีเสียงนั้น

## Build

    git clone https://github.com/storytold/loopcraft && cd loopcraft
    git checkout 33dd785c56f71a264fd15bbd47c1eef0641ff131
    git apply aditech-beat.patch          # from the source zip on https://aditech-free.pages.dev
    git clone https://github.com/storytold/craft-fonts ../craft-fonts    # Thai and other letters
    export CRAFT_FONTS_DIR=$(realpath ../craft-fonts)
    cargo build --release --target x86_64-pc-windows-gnu -p loopcraft
