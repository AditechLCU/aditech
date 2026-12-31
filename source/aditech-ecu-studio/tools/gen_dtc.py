# Generates crates/ecu-dtc/src/data.rs: generic (SAE J2012) codes with English and Thai text.
# Only codes whose standard meaning is well known are listed; others are decoded by structure.
codes = []
def add(c, en, th): codes.append((c, en, th))

def circuit5(start, en, th, letters=("Circuit", "Circuit Range/Performance", "Circuit Low", "Circuit High", "Circuit Intermittent")):
    th_s = ["วงจร", "วงจร ค่าอยู่นอกช่วง/ทำงานผิดปกติ", "วงจร สัญญาณต่ำ", "วงจร สัญญาณสูง", "วงจร สัญญาณขาด ๆ หาย ๆ"]
    for i, (e, t) in enumerate(zip(letters, th_s)):
        add(f"P{start + i:04X}" if False else f"P{start + i:04d}", f"{en} {e}", f"{th} {t}")

# cam timing
for base, bank in ((10, 1), (20, 2)):
    add(f"P{base:04d}", f'"A" Camshaft Position Actuator Circuit (Bank {bank})', f'วงจรตัวปรับตำแหน่งเพลาลูกเบี้ยว "A" (แถว {bank})')
    add(f"P{base+1:04d}", f'"A" Camshaft Position - Timing Over-Advanced or System Performance (Bank {bank})', f'เพลาลูกเบี้ยว "A" ไทมิ่งเดินหน้าเกิน/ระบบทำงานผิดปกติ (แถว {bank})')
    add(f"P{base+2:04d}", f'"A" Camshaft Position - Timing Over-Retarded (Bank {bank})', f'เพลาลูกเบี้ยว "A" ไทมิ่งถอยหลังเกิน (แถว {bank})')
    add(f"P{base+3:04d}", f'"B" Camshaft Position Actuator Circuit (Bank {bank})', f'วงจรตัวปรับตำแหน่งเพลาลูกเบี้ยว "B" (แถว {bank})')
    add(f"P{base+4:04d}", f'"B" Camshaft Position - Timing Over-Advanced or System Performance (Bank {bank})', f'เพลาลูกเบี้ยว "B" ไทมิ่งเดินหน้าเกิน/ระบบทำงานผิดปกติ (แถว {bank})')
    add(f"P{base+5:04d}", f'"B" Camshaft Position - Timing Over-Retarded (Bank {bank})', f'เพลาลูกเบี้ยว "B" ไทมิ่งถอยหลังเกิน (แถว {bank})')
for c, bank, s in ((16, 1, "A"), (17, 1, "B"), (18, 2, "A"), (19, 2, "B")):
    add(f"P{c:04d}", f"Crankshaft Position - Camshaft Position Correlation (Bank {bank} Sensor {s})", f"สัญญาณเพลาข้อเหวี่ยงกับเพลาลูกเบี้ยวไม่สัมพันธ์กัน (แถว {bank} เซนเซอร์ {s})")
# O2 heaters
for c, bs in ((30, (1, 1)), (36, (1, 2)), (50, (2, 1)), (56, (2, 2))):
    b, s = bs
    add(f"P{c:04d}", f"HO2S Heater Control Circuit (Bank {b} Sensor {s})", f"วงจรควบคุมฮีตเตอร์เซนเซอร์ออกซิเจน (แถว {b} ตัวที่ {s})")
    add(f"P{c+1:04d}", f"HO2S Heater Control Circuit Low (Bank {b} Sensor {s})", f"วงจรควบคุมฮีตเตอร์เซนเซอร์ออกซิเจน สัญญาณต่ำ (แถว {b} ตัวที่ {s})")
    add(f"P{c+2:04d}", f"HO2S Heater Control Circuit High (Bank {b} Sensor {s})", f"วงจรควบคุมฮีตเตอร์เซนเซอร์ออกซิเจน สัญญาณสูง (แถว {b} ตัวที่ {s})")
add("P0068", "MAP/MAF - Throttle Position Correlation", "ค่าแรงดันท่อร่วมไอดี/แอร์โฟลว์ ไม่สัมพันธ์กับตำแหน่งลิ้นปีกผีเสื้อ")
add("P0087", "Fuel Rail/System Pressure - Too Low", "แรงดันน้ำมันในรางหัวฉีด/ระบบ ต่ำเกินไป")
add("P0088", "Fuel Rail/System Pressure - Too High", "แรงดันน้ำมันในรางหัวฉีด/ระบบ สูงเกินไป")
add("P0093", "Fuel System Leak Detected - Large Leak", "ตรวจพบระบบน้ำมันเชื้อเพลิงรั่วมาก")
circuit5(100, 'Mass or Volume Air Flow "A"', 'เซนเซอร์วัดปริมาณอากาศ (แอร์โฟลว์/MAF) "A"', ("Circuit", "Circuit Range/Performance", "Circuit Low", "Circuit High", "Circuit Intermittent/Erratic"))
circuit5(105, "Manifold Absolute Pressure/Barometric Pressure", "เซนเซอร์แรงดันท่อร่วมไอดี/บรรยากาศ (MAP)")
circuit5(110, "Intake Air Temperature Sensor 1", "เซนเซอร์อุณหภูมิอากาศเข้า (IAT) ตัวที่ 1")
circuit5(115, "Engine Coolant Temperature Sensor 1", "เซนเซอร์อุณหภูมิน้ำหล่อเย็น (ECT) ตัวที่ 1")
circuit5(120, 'Throttle/Pedal Position Sensor/Switch "A"', 'เซนเซอร์ตำแหน่งลิ้นปีกผีเสื้อ/คันเร่ง "A"')
add("P0125", "Insufficient Coolant Temperature for Closed Loop Fuel Control", "อุณหภูมิน้ำหล่อเย็นต่ำเกินกว่าจะคุมส่วนผสมแบบวงปิด")
add("P0128", "Coolant Thermostat (Coolant Temperature Below Thermostat Regulating Temperature)", "วาล์วน้ำ (อุณหภูมิน้ำหล่อเย็นต่ำกว่าที่วาล์วน้ำควรคุมไว้)")
# O2 sensors 130-167
for start, b, s in ((130, 1, 1), (136, 1, 2), (142, 1, 3), (150, 2, 1), (156, 2, 2), (162, 2, 3)):
    names = [("O2 Sensor Circuit", "วงจรเซนเซอร์ออกซิเจน"), ("O2 Sensor Circuit Low Voltage", "เซนเซอร์ออกซิเจน แรงดันต่ำ"), ("O2 Sensor Circuit High Voltage", "เซนเซอร์ออกซิเจน แรงดันสูง"), ("O2 Sensor Circuit Slow Response", "เซนเซอร์ออกซิเจน ตอบสนองช้า"), ("O2 Sensor Circuit No Activity Detected", "เซนเซอร์ออกซิเจน ไม่มีสัญญาณ"), ("O2 Sensor Heater Circuit", "วงจรฮีตเตอร์เซนเซอร์ออกซิเจน")]
    for i, (e, t) in enumerate(names):
        add(f"P{start+i:04d}", f"{e} (Bank {b} Sensor {s})", f"{t} (แถว {b} ตัวที่ {s})")
add("P0170", "Fuel Trim (Bank 1)", "การชดเชยน้ำมันผิดปกติ (แถว 1)")
add("P0171", "System Too Lean (Bank 1)", "ส่วนผสมบางเกินไป (แถว 1)")
add("P0172", "System Too Rich (Bank 1)", "ส่วนผสมหนาเกินไป (แถว 1)")
add("P0173", "Fuel Trim (Bank 2)", "การชดเชยน้ำมันผิดปกติ (แถว 2)")
add("P0174", "System Too Lean (Bank 2)", "ส่วนผสมบางเกินไป (แถว 2)")
add("P0175", "System Too Rich (Bank 2)", "ส่วนผสมหนาเกินไป (แถว 2)")
circuit5(190, 'Fuel Rail Pressure Sensor "A"', 'เซนเซอร์แรงดันรางหัวฉีด "A"')
add("P0200", "Injector Circuit/Open", "วงจรหัวฉีด/วงจรขาด")
for n in range(1, 13):
    add(f"P{200+n:04d}", f"Injector Circuit/Open - Cylinder {n}", f"วงจรหัวฉีดสูบ {n} / วงจรขาด")
add("P0217", "Engine Coolant Over Temperature Condition", "เครื่องยนต์ร้อนเกิน (น้ำหล่อเย็นร้อนเกิน)")
add("P0218", "Transmission Fluid Over Temperature Condition", "น้ำมันเกียร์ร้อนเกิน")
add("P0219", "Engine Overspeed Condition", "รอบเครื่องยนต์สูงเกินกำหนด")
circuit5(220, 'Throttle/Pedal Position Sensor/Switch "B"', 'เซนเซอร์ตำแหน่งลิ้นปีกผีเสื้อ/คันเร่ง "B"')
add("P0230", "Fuel Pump Primary Circuit", "วงจรหลักปั๊มน้ำมันเชื้อเพลิง")
add("P0234", 'Turbocharger/Supercharger "A" Overboost Condition', 'แรงดันบูสต์เทอร์โบ/ซูเปอร์ชาร์จ "A" สูงเกิน')
add("P0235", 'Turbocharger/Supercharger Boost Sensor "A" Circuit', 'วงจรเซนเซอร์แรงดันบูสต์ "A"')
add("P0236", 'Turbocharger/Supercharger Boost Sensor "A" Circuit Range/Performance', 'เซนเซอร์แรงดันบูสต์ "A" ค่าอยู่นอกช่วง/ทำงานผิดปกติ')
add("P0237", 'Turbocharger/Supercharger Boost Sensor "A" Circuit Low', 'เซนเซอร์แรงดันบูสต์ "A" สัญญาณต่ำ')
add("P0238", 'Turbocharger/Supercharger Boost Sensor "A" Circuit High', 'เซนเซอร์แรงดันบูสต์ "A" สัญญาณสูง')
for n in range(1, 13):
    b = 261 + 3 * (n - 1)
    add(f"P{b:04d}", f"Cylinder {n} Injector \"A\" Circuit Low", f"วงจรหัวฉีดสูบ {n} สัญญาณต่ำ")
    add(f"P{b+1:04d}", f"Cylinder {n} Injector \"A\" Circuit High", f"วงจรหัวฉีดสูบ {n} สัญญาณสูง")
    add(f"P{b+2:04d}", f"Cylinder {n} Contribution/Balance", f"สูบ {n} ให้กำลังไม่เท่าสูบอื่น")
add("P0299", 'Turbocharger/Supercharger "A" Underboost Condition', 'แรงดันบูสต์เทอร์โบ/ซูเปอร์ชาร์จ "A" ต่ำกว่าที่ควร')
add("P0300", "Random/Multiple Cylinder Misfire Detected", "ตรวจพบการจุดระเบิดผิดพลาด (มิสไฟร์) หลายสูบ/ไม่แน่นอน")
for n in range(1, 13):
    add(f"P{300+n:04d}", f"Cylinder {n} Misfire Detected", f"ตรวจพบการจุดระเบิดผิดพลาด (มิสไฟร์) สูบ {n}")
add("P0313", "Misfire Detected with Low Fuel", "ตรวจพบมิสไฟร์ขณะน้ำมันในถังเหลือน้อย")
add("P0314", "Single Cylinder Misfire (Cylinder not Specified)", "มิสไฟร์สูบเดียว (ไม่ระบุสูบ)")
circuit5(325, "Knock Sensor 1 (Bank 1 or Single Sensor)", "เซนเซอร์น็อก ตัวที่ 1 (แถว 1 หรือตัวเดียว)")
for i, (e, t) in enumerate([("Circuit", "วงจร"), ("Circuit Range/Performance", "วงจร ค่าอยู่นอกช่วง/ทำงานผิดปกติ"), ("Circuit Low", "วงจร สัญญาณต่ำ"), ("Circuit High", "วงจร สัญญาณสูง"), ("Circuit Intermittent", "วงจร สัญญาณขาด ๆ หาย ๆ")]):
    add(f"P{330+i:04d}", f"Knock Sensor 2 {e} (Bank 2)", f"เซนเซอร์น็อก ตัวที่ 2 {t} (แถว 2)")
circuit5(335, 'Crankshaft Position Sensor "A"', 'เซนเซอร์ตำแหน่งเพลาข้อเหวี่ยง "A"')
for i, (e, t) in enumerate([("Circuit", "วงจร"), ("Circuit Range/Performance", "วงจร ค่าอยู่นอกช่วง/ทำงานผิดปกติ"), ("Circuit Low", "วงจร สัญญาณต่ำ"), ("Circuit High", "วงจร สัญญาณสูง"), ("Circuit Intermittent", "วงจร สัญญาณขาด ๆ หาย ๆ")]):
    add(f"P{340+i:04d}", f'Camshaft Position Sensor "A" {e} (Bank 1 or Single Sensor)', f'เซนเซอร์ตำแหน่งเพลาลูกเบี้ยว "A" {t} (แถว 1 หรือตัวเดียว)')
    add(f"P{345+i:04d}", f'Camshaft Position Sensor "A" {e} (Bank 2)', f'เซนเซอร์ตำแหน่งเพลาลูกเบี้ยว "A" {t} (แถว 2)')
for n in range(1, 13):
    L = "ABCDEFGHIJKL"[n - 1]
    add(f"P{350+n:04d}", f'Ignition Coil "{L}" Primary/Secondary Circuit', f'วงจรคอยล์จุดระเบิด "{L}" (ส่วนใหญ่คือสูบ {n})')
add("P0380", 'Glow Plug/Heater Circuit "A"', 'วงจรหัวเผา "A" (เครื่องดีเซล)')
add("P0381", "Glow Plug/Heater Indicator Circuit", "วงจรไฟเตือนหัวเผา")
add("P0400", 'Exhaust Gas Recirculation "A" Flow', 'การไหลของระบบหมุนเวียนไอเสีย (EGR) "A"')
add("P0401", 'Exhaust Gas Recirculation "A" Flow Insufficient Detected', 'ระบบ EGR "A" ไหลน้อยเกินไป')
add("P0402", 'Exhaust Gas Recirculation "A" Flow Excessive Detected', 'ระบบ EGR "A" ไหลมากเกินไป')
add("P0403", 'Exhaust Gas Recirculation "A" Control Circuit', 'วงจรควบคุมวาล์ว EGR "A"')
add("P0404", 'Exhaust Gas Recirculation "A" Control Circuit Range/Performance', 'วงจรควบคุมวาล์ว EGR "A" ค่าอยู่นอกช่วง/ทำงานผิดปกติ')
add("P0405", 'Exhaust Gas Recirculation Sensor "A" Circuit Low', 'เซนเซอร์ EGR "A" สัญญาณต่ำ')
add("P0406", 'Exhaust Gas Recirculation Sensor "A" Circuit High', 'เซนเซอร์ EGR "A" สัญญาณสูง')
add("P0410", "Secondary Air Injection System", "ระบบฉีดอากาศเสริม (Secondary Air)")
add("P0411", "Secondary Air Injection System Incorrect Flow Detected", "ระบบฉีดอากาศเสริม การไหลไม่ถูกต้อง")
add("P0420", "Catalyst System Efficiency Below Threshold (Bank 1)", "ประสิทธิภาพแคตาไลติกคอนเวอร์เตอร์ต่ำกว่าเกณฑ์ (แถว 1)")
add("P0421", "Warm Up Catalyst Efficiency Below Threshold (Bank 1)", "ประสิทธิภาพแคตตัวอุ่นเครื่องต่ำกว่าเกณฑ์ (แถว 1)")
add("P0430", "Catalyst System Efficiency Below Threshold (Bank 2)", "ประสิทธิภาพแคตาไลติกคอนเวอร์เตอร์ต่ำกว่าเกณฑ์ (แถว 2)")
add("P0431", "Warm Up Catalyst Efficiency Below Threshold (Bank 2)", "ประสิทธิภาพแคตตัวอุ่นเครื่องต่ำกว่าเกณฑ์ (แถว 2)")
add("P0440", "Evaporative Emission System", "ระบบควบคุมไอระเหยน้ำมัน (EVAP)")
add("P0441", "Evaporative Emission System Incorrect Purge Flow", "ระบบ EVAP การไล่ไอน้ำมัน (purge) ไม่ถูกต้อง")
add("P0442", "Evaporative Emission System Leak Detected (Small Leak)", "ระบบ EVAP รั่วเล็กน้อย")
add("P0443", "Evaporative Emission System Purge Control Valve Circuit", "วงจรวาล์วไล่ไอน้ำมัน (purge) ระบบ EVAP")
add("P0446", "Evaporative Emission System Vent Control Circuit", "วงจรควบคุมช่องระบาย (vent) ระบบ EVAP")
add("P0455", "Evaporative Emission System Leak Detected (Large Leak)", "ระบบ EVAP รั่วมาก")
add("P0456", "Evaporative Emission System Leak Detected (Very Small Leak)", "ระบบ EVAP รั่วเล็กมาก")
add("P0457", "Evaporative Emission System Leak Detected (Fuel Cap Loose/Off)", "ระบบ EVAP รั่ว (ฝาถังน้ำมันหลวม/ไม่ได้ปิด)")
circuit5(460, 'Fuel Level Sensor "A"', 'เซนเซอร์ระดับน้ำมันเชื้อเพลิง "A"')
add("P0480", "Fan 1 Control Circuit", "วงจรควบคุมพัดลมระบายความร้อนตัวที่ 1")
add("P0481", "Fan 2 Control Circuit", "วงจรควบคุมพัดลมระบายความร้อนตัวที่ 2")
add("P0500", 'Vehicle Speed Sensor "A"', 'เซนเซอร์ความเร็วรถ "A"')
add("P0501", 'Vehicle Speed Sensor "A" Range/Performance', 'เซนเซอร์ความเร็วรถ "A" ค่าอยู่นอกช่วง/ทำงานผิดปกติ')
add("P0505", "Idle Air Control System", "ระบบควบคุมรอบเดินเบา")
add("P0506", "Idle Air Control System RPM Lower Than Expected", "รอบเดินเบาต่ำกว่าที่ควร")
add("P0507", "Idle Air Control System RPM Higher Than Expected", "รอบเดินเบาสูงกว่าที่ควร")
add("P0520", 'Engine Oil Pressure Sensor/Switch "A" Circuit', 'วงจรเซนเซอร์/สวิตช์แรงดันน้ำมันเครื่อง "A"')
add("P0524", "Engine Oil Pressure Too Low", "แรงดันน้ำมันเครื่องต่ำเกินไป")
add("P0560", "System Voltage", "แรงดันไฟระบบผิดปกติ")
add("P0562", "System Voltage Low", "แรงดันไฟระบบต่ำ")
add("P0563", "System Voltage High", "แรงดันไฟระบบสูง")
add("P0600", "Serial Communication Link", "การสื่อสารภายในกล่อง (serial link) ผิดปกติ")
add("P0601", "Internal Control Module Memory Checksum Error", "หน่วยความจำกล่องควบคุมผิดพลาด (checksum ไม่ตรง)")
add("P0602", "Control Module Programming Error", "กล่องควบคุมโปรแกรมไม่สมบูรณ์/ผิดพลาด")
add("P0603", "Internal Control Module Keep Alive Memory (KAM) Error", "หน่วยความจำค้างค่า (KAM) ของกล่องผิดพลาด")
add("P0604", "Internal Control Module Random Access Memory (RAM) Error", "หน่วยความจำ RAM ของกล่องผิดพลาด")
add("P0605", "Internal Control Module Read Only Memory (ROM) Error", "หน่วยความจำ ROM ของกล่องผิดพลาด")
add("P0606", "Control Module Processor", "หน่วยประมวลผลของกล่องควบคุมผิดปกติ")
add("P0627", 'Fuel Pump "A" Control Circuit/Open', 'วงจรควบคุมปั๊มน้ำมัน "A" / วงจรขาด')
add("P0641", 'Sensor Reference Voltage "A" Circuit/Open', 'วงจรไฟเลี้ยงเซนเซอร์ "A" (5V อ้างอิง) / วงจรขาด')
add("P0650", "Malfunction Indicator Lamp (MIL) Control Circuit", "วงจรไฟเตือนเครื่องยนต์ (Check Engine)")
add("P0700", "Transmission Control System (MIL Request)", "ระบบควบคุมเกียร์แจ้งปัญหา (ให้อ่านรหัสในกล่องเกียร์ต่อ)")
add("P0705", 'Transmission Range Sensor "A" Circuit (PRNDL Input)', 'วงจรเซนเซอร์ตำแหน่งคันเกียร์ "A" (P R N D)')
add("P0710", 'Transmission Fluid Temperature Sensor "A" Circuit', 'วงจรเซนเซอร์อุณหภูมิน้ำมันเกียร์ "A"')
add("P0715", 'Input/Turbine Speed Sensor "A" Circuit', 'วงจรเซนเซอร์ความเร็วเพลาเข้าเกียร์/เทอร์ไบน์ "A"')
add("P0720", "Output Shaft Speed Sensor Circuit", "วงจรเซนเซอร์ความเร็วเพลาออกเกียร์")
add("P0730", "Incorrect Gear Ratio", "อัตราทดเกียร์ไม่ถูกต้อง")
for n, (e, t) in enumerate([("Gear 1", "เกียร์ 1"), ("Gear 2", "เกียร์ 2"), ("Gear 3", "เกียร์ 3"), ("Gear 4", "เกียร์ 4"), ("Gear 5", "เกียร์ 5"), ("Reverse", "เกียร์ถอย")]):
    add(f"P{731+n:04d}", f"{e} Incorrect Ratio", f"อัตราทด{t}ไม่ถูกต้อง")
add("P0740", "Torque Converter Clutch Solenoid Circuit/Open", "วงจรโซลินอยด์คลัตช์ทอร์กคอนเวอร์เตอร์ / วงจรขาด")
add("P0741", "Torque Converter Clutch Solenoid Circuit Performance/Stuck Off", "คลัตช์ทอร์กคอนเวอร์เตอร์ทำงานผิดปกติ/ไม่จับ")
add("P0742", "Torque Converter Clutch Solenoid Circuit Stuck On", "คลัตช์ทอร์กคอนเวอร์เตอร์ค้างจับ")
for i, L in enumerate("ABCD"):
    add(f"P{750+5*i:04d}", f'Shift Solenoid "{L}"', f'โซลินอยด์เปลี่ยนเกียร์ "{L}"')
add("P0850", "Park/Neutral Switch Input Circuit", "วงจรสวิตช์ตำแหน่งเกียร์ P/N")
add("P2002", "Diesel Particulate Filter Efficiency Below Threshold (Bank 1)", "ประสิทธิภาพตัวกรองเขม่าดีเซล (DPF) ต่ำกว่าเกณฑ์ (แถว 1)")
add("P2003", "Diesel Particulate Filter Efficiency Below Threshold (Bank 2)", "ประสิทธิภาพตัวกรองเขม่าดีเซล (DPF) ต่ำกว่าเกณฑ์ (แถว 2)")
add("P2096", "Post Catalyst Fuel Trim System Too Lean (Bank 1)", "การชดเชยน้ำมันหลังแคต ส่วนผสมบางเกิน (แถว 1)")
add("P2097", "Post Catalyst Fuel Trim System Too Rich (Bank 1)", "การชดเชยน้ำมันหลังแคต ส่วนผสมหนาเกิน (แถว 1)")
add("P2101", 'Throttle Actuator "A" Control Motor Circuit Range/Performance', 'มอเตอร์ลิ้นปีกผีเสื้อไฟฟ้า "A" ทำงานผิดปกติ')
add("P2111", "Throttle Actuator Control System - Stuck Open", "ลิ้นปีกผีเสื้อไฟฟ้าค้างเปิด")
add("P2112", "Throttle Actuator Control System - Stuck Closed", "ลิ้นปีกผีเสื้อไฟฟ้าค้างปิด")
add("P2135", 'Throttle/Pedal Position Sensor/Switch "A" / "B" Voltage Correlation', 'สัญญาณเซนเซอร์ลิ้นปีกผีเสื้อ/คันเร่ง "A" กับ "B" ไม่ตรงกัน')
add("P2138", 'Throttle/Pedal Position Sensor/Switch "D" / "E" Voltage Correlation', 'สัญญาณเซนเซอร์คันเร่ง "D" กับ "E" ไม่ตรงกัน')
add("P2187", "System Too Lean at Idle (Bank 1)", "ส่วนผสมบางเกินตอนเดินเบา (แถว 1)")
add("P2188", "System Too Rich at Idle (Bank 1)", "ส่วนผสมหนาเกินตอนเดินเบา (แถว 1)")
add("P2195", "O2 Sensor Signal Biased/Stuck Lean (Bank 1 Sensor 1)", "สัญญาณเซนเซอร์ออกซิเจนค้างบาง (แถว 1 ตัวที่ 1)")
add("P2196", "O2 Sensor Signal Biased/Stuck Rich (Bank 1 Sensor 1)", "สัญญาณเซนเซอร์ออกซิเจนค้างหนา (แถว 1 ตัวที่ 1)")
add("P2263", "Turbocharger/Supercharger Boost System Performance", "ระบบบูสต์เทอร์โบ/ซูเปอร์ชาร์จทำงานผิดปกติ")
add("P2279", "Intake Air System Leak", "ระบบไอดีรั่ว")
add("P242F", "Diesel Particulate Filter Restriction - Ash Accumulation", "ตัวกรองเขม่าดีเซล (DPF) อุดตันจากขี้เถ้าสะสม")
add("P2463", "Diesel Particulate Filter Restriction - Soot Accumulation", "ตัวกรองเขม่าดีเซล (DPF) อุดตันจากเขม่าสะสม")
add("P20EE", "SCR NOx Catalyst Efficiency Below Threshold (Bank 1)", "ประสิทธิภาพแคต SCR (ลด NOx) ต่ำกว่าเกณฑ์ (แถว 1)")
add("U0001", "High Speed CAN Communication Bus", "ระบบสื่อสาร CAN ความเร็วสูงผิดปกติ")
add("U0073", 'Control Module Communication Bus "A" Off', 'บัสสื่อสารของกล่องควบคุม "A" ไม่ทำงาน')
add("U0100", 'Lost Communication With ECM/PCM "A"', 'ขาดการติดต่อกับกล่องควบคุมเครื่องยนต์ (ECM/PCM) "A"')
add("U0101", "Lost Communication With TCM", "ขาดการติดต่อกับกล่องควบคุมเกียร์ (TCM)")
add("U0121", "Lost Communication With Anti-Lock Brake System (ABS) Control Module", "ขาดการติดต่อกับกล่อง ABS")
add("U0140", "Lost Communication With Body Control Module", "ขาดการติดต่อกับกล่องควบคุมตัวถัง (BCM)")
add("U0151", "Lost Communication With Restraints Control Module", "ขาดการติดต่อกับกล่องควบคุมถุงลมนิรภัย")
add("U0155", "Lost Communication With Instrument Panel Cluster (IPC) Control Module", "ขาดการติดต่อกับหน้าปัดเรือนไมล์")
add("U0401", 'Invalid Data Received From ECM/PCM "A"', 'ได้รับข้อมูลผิดพลาดจากกล่องควบคุมเครื่องยนต์ "A"')

causes = {
 "P0300": "หัวเทียนเสื่อม; คอยล์จุดระเบิดเสีย; หัวฉีดตัน/รั่ว; ลมรั่วในระบบไอดี; กำลังอัดต่ำ; น้ำมันคุณภาพไม่ดี",
 "P0171": "ลมรั่วหลังแอร์โฟลว์ (ท่อยาง, ปะเก็นท่อร่วม); แอร์โฟลว์สกปรก; แรงดันปั๊มน้ำมันต่ำ; กรองเบนซินตัน; หัวฉีดตัน",
 "P0174": "ลมรั่วหลังแอร์โฟลว์; แอร์โฟลว์สกปรก; แรงดันปั๊มน้ำมันต่ำ; หัวฉีดฝั่งแถว 2 ตัน",
 "P0172": "หัวฉีดรั่ว/ฉีดเยอะ; แรงดันน้ำมันสูง; แอร์โฟลว์อ่านค่าผิด; เซนเซอร์ออกซิเจนเสีย; ไส้กรองอากาศตันมาก",
 "P0175": "หัวฉีดรั่ว; แรงดันน้ำมันสูง; แอร์โฟลว์อ่านค่าผิด; เซนเซอร์ออกซิเจนแถว 2 เสีย",
 "P0420": "แคตาไลติกเสื่อม; เซนเซอร์ออกซิเจนตัวหลังแคตเสีย; ท่อไอเสียรั่วก่อนเซนเซอร์; เคยมีมิสไฟร์หรือส่วนผสมหนานาน ๆ",
 "P0430": "แคตาไลติกแถว 2 เสื่อม; เซนเซอร์ออกซิเจนตัวหลังแคตแถว 2 เสีย; ท่อไอเสียรั่ว",
 "P0101": "แอร์โฟลว์สกปรก; ไส้กรองอากาศตัน; ลมรั่วในท่อไอดี; ปลั๊ก/สายไฟแอร์โฟลว์หลวม",
 "P0128": "วาล์วน้ำค้างเปิด; เซนเซอร์อุณหภูมิน้ำเสีย; น้ำหล่อเย็นน้อย",
 "P0335": "เซนเซอร์ข้อเหวี่ยงเสีย; สายไฟ/ปลั๊กขาดหรือหลวม; ฟันเฟือง (reluctor) เสียหาย",
 "P0340": "เซนเซอร์เพลาลูกเบี้ยวเสีย; สายไฟ/ปลั๊ก; สายพาน/โซ่ราวลิ้นยืดหรือข้ามฟัน",
 "P0016": "โซ่/สายพานราวลิ้นยืดหรือข้ามฟัน; วาล์วควบคุมแคม (VVT/OCV) ติด; น้ำมันเครื่องสกปรกหรือน้อย",
 "P0442": "ฝาถังน้ำมันปิดไม่สนิท; สายยาง EVAP รั่ว; วาล์วไล่ไอ (purge) รั่ว",
 "P0455": "ฝาถังน้ำมันหลวม/ไม่ได้ปิด; สายยาง EVAP หลุด; กระป๋องถ่าน (canister) รั่ว",
 "P0457": "ฝาถังน้ำมันหลวม ไม่ได้ปิด หรือซีลยางเสื่อม",
 "P0401": "ทางเดิน EGR ตันเขม่า; วาล์ว EGR ติด; สายสุญญากาศรั่ว (รุ่นที่ใช้สุญญากาศ)",
 "P0087": "กรองน้ำมัน (โซล่า/เบนซิน) ตัน; ปั๊มน้ำมันอ่อน; วาล์วคุมแรงดันผิดปกติ; ระบบน้ำมันรั่ว",
 "P0299": "ท่อแอร์เทอร์โบรั่ว/หลุด; วาล์ว wastegate หรือครีบแปรผัน (VNT) ติด; เทอร์โบเสื่อม; อินเตอร์คูลเลอร์รั่ว",
 "P0234": "wastegate หรือครีบแปรผัน (VNT) ค้าง; โซลินอยด์คุมบูสต์เสีย; เซนเซอร์บูสต์อ่านค่าผิด",
 "P0562": "แบตเตอรี่เสื่อม; ไดชาร์จชาร์จไม่เข้า; ขั้วแบต/สายกราวด์หลวมหรือสกปรก",
 "P0500": "เซนเซอร์ความเร็วรถเสีย; สายไฟ/ปลั๊ก; ในบางรุ่นมาจากเซนเซอร์ความเร็วล้อของ ABS",
 "P0700": "เป็นโค้ดแจ้งว่ากล่องเกียร์มีปัญหา ต้องอ่านโค้ดในกล่องเกียร์ (TCM) ต่อเพื่อดูสาเหตุจริง",
 "P0113": "ปลั๊กเซนเซอร์อุณหภูมิอากาศหลุด; สายไฟขาด; เซนเซอร์เสีย",
 "P0118": "ปลั๊กเซนเซอร์อุณหภูมิน้ำหลุด; สายไฟขาด; เซนเซอร์เสีย",
 "P0606": "กล่องควบคุมเสีย; ไฟเลี้ยงหรือกราวด์กล่องไม่ดี; ซอฟต์แวร์ในกล่องเสียหาย (ควรเช็คไฟเลี้ยงก่อนสรุป)",
 "U0100": "สายสื่อสาร CAN ขาด/ช็อต; ฟิวส์ไฟเลี้ยงกล่อง ECM ขาด; กราวด์กล่องไม่ดี; กล่อง ECM เสีย",
 "P2002": "ยังไม่ได้เผา DPF (ขับแต่ระยะสั้น); เซนเซอร์แรงดัน DPF หรือท่อเซนเซอร์อุดตัน; DPF เสื่อม",
 "P2463": "เขม่าสะสมจากการขับระยะสั้น; การเผา (regeneration) ไม่สำเร็จ; หัวฉีดหรือ EGR ทำให้ควันมาก",
 "P0217": "น้ำหล่อเย็นน้อย/รั่ว; พัดลมไม่ทำงาน; วาล์วน้ำค้างปิด; ปั๊มน้ำเสีย; หม้อน้ำตัน",
 "P0524": "น้ำมันเครื่องน้อย; น้ำมันเครื่องใสเกิน/ผิดเบอร์; สวิตช์แรงดันน้ำมันเสีย; ปั๊มน้ำมันเครื่องสึก (ควรดับเครื่องตรวจทันที)",
 "P0506": "ลิ้นปีกผีเสื้อสกปรก; วาล์วควบคุมรอบเดินเบาตัน; ลมรั่ว",
 "P0507": "ลมรั่วในระบบไอดี; ลิ้นปีกผีเสื้อสกปรกหรือค้าง; วาล์วควบคุมรอบเดินเบาค้าง",
}
for n in range(1, 13):
    causes[f"P{300+n:04d}"] = f"หัวเทียนสูบ {n}; คอยล์สูบ {n}; หัวฉีดสูบ {n}; ลองสลับคอยล์/หัวเทียนกับสูบอื่นแล้วดูว่าอาการย้ายตามไหม; กำลังอัดสูบ {n}"

seen = set()
for c, _, _ in codes:
    assert c not in seen, c
    seen.add(c)
for c in causes:
    assert c in seen, c
codes.sort()
def q(s): return '"' + s.replace('\\', '\\\\').replace('"', '\\"') + '"'
out = ["// Generated by tools/gen_dtc.py - do not edit by hand.", "", "/// (code, English, Thai)", "pub static CODES: &[(&str, &str, &str)] = &["]
out += [f"    ({q(c)}, {q(e)}, {q(t)})," for c, e, t in codes]
out += ["];", "", "/// Common causes in Thai, separated by ';'", "pub static CAUSES: &[(&str, &str)] = &["]
out += [f"    ({q(c)}, {q(t)})," for c, t in sorted(causes.items())]
out += ["];", ""]
open("crates/ecu-dtc/src/data.rs", "w").write("\n".join(out))
print(len(codes), "codes,", len(causes), "with causes")
