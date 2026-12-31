//! Collects the numbers shown on the overlay on a background thread.
//!
//! * FPS: Windows Event Tracing (ETW) "Present" events from the DXGI (DirectX 10/11/12)
//!   and D3D9 providers, counted per process. Needs admin rights.
//! * GPU load / VRAM: the same "GPU Engine" performance counters Task Manager uses.
//! * GPU temperature / power: NVIDIA's nvml.dll when present.
//! * CPU / RAM: sysinfo.

use crate::model::{fps_stats, FpsState, Metrics};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub type Shared = Arc<Mutex<Metrics>>;
pub type Wake = Arc<dyn Fn() + Send + Sync>;

pub fn start(wake: Wake) -> Shared {
    let shared: Shared = Arc::new(Mutex::new(Metrics::default()));
    let out = shared.clone();
    std::thread::Builder::new()
        .name("sensors".into())
        .spawn(move || {
            let mut sys = sysinfo::System::new().ok();
            let mut plat = plat::Platform::new();
            let mut tick = 0u64;
            loop {
                let mut m = out.lock().map(|m| m.clone()).unwrap_or_default();
                // CPU / RAM every second (sysinfo needs time between CPU samples)
                if tick % 2 == 0 {
                    if let Some(sys) = &mut sys {
                        sys.refresh_cpu_usage();
                        sys.refresh_memory();
                        if tick > 0 {
                            m.cpu = Some(sys.global_cpu_usage());
                        }
                        m.ram_used = Some(sys.used_memory());
                        m.ram_total = Some(sys.total_memory());
                    }
                    plat.gpu(&mut m);
                    plat::keep_on_top();
                }
                plat.fps(&mut m);
                #[cfg(feature = "demo")]
                demo(&mut m, tick);
                if let Ok(mut g) = out.lock() {
                    *g = m;
                }
                wake();
                tick += 1;
                std::thread::sleep(Duration::from_millis(500));
            }
        })
        .ok();
    shared
}

pub fn shutdown() {
    plat::shutdown();
}

#[cfg(feature = "demo")]
fn demo(m: &mut Metrics, tick: u64) {
    let w = (tick as f32 * 0.7).sin();
    m.fps = Some(143.0 + 3.0 * w);
    m.frametime_ms = m.fps.map(|f| 1000.0 / f);
    m.low1 = Some(118.0);
    m.game = Some("Cyberpunk2077.exe".into());
    m.fps_state = FpsState::Running;
    m.cpu = Some(38.0 + 6.0 * w);
    m.ram_used = Some(11_400_000_000);
    m.ram_total = Some(16_000_000_000);
    m.gpu = Some(96.0 + 2.0 * w);
    m.vram_used = Some(6_300_000_000);
    m.vram_total = Some(8_000_000_000);
    m.gpu_temp = Some(71.0);
    m.gpu_power_w = Some(186.0);
    m.gpu_name = Some("NVIDIA GeForce RTX 4060".into());
}

#[cfg(not(windows))]
mod plat {
    use super::*;
    pub struct Platform;
    impl Platform {
        pub fn new() -> Self {
            Platform
        }
        pub fn gpu(&mut self, _m: &mut Metrics) {}
        pub fn fps(&mut self, m: &mut Metrics) {
            m.fps_state = FpsState::Failed(crate::i18n::t("วัด FPS ได้เฉพาะบน Windows").into());
            let _ = fps_stats(&[], 0.0);
        }
    }
    pub fn shutdown() {}
    pub fn keep_on_top() {}
}

#[cfg(windows)]
mod plat {
    use super::*;
    use std::collections::{HashMap, VecDeque};
    use std::sync::atomic::{AtomicU64, Ordering};
    use windows_sys::core::GUID;
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::System::Diagnostics::Etw::*;
    use windows_sys::Win32::System::Performance::*;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    // ------------------------------------------------------------------ ETW / FPS

    const SESSION: &str = "AditechFpsOverlay";
    // Microsoft-Windows-DXGI, event 42 = Present_Start (DirectX 10 / 11 / 12, most Vulkan games on Windows 11)
    const DXGI: GUID = GUID::from_u128(0xCA11C036_0102_4A2D_A6AD_F03CFED5D3C9);
    // Microsoft-Windows-D3D9, event 1 = Present_Start (DirectX 9 games)
    const D3D9: GUID = GUID::from_u128(0x783ACA0A_790E_4D7F_8451_AA850511C6B9);

    fn same(a: &GUID, b: &GUID) -> bool {
        a.data1 == b.data1 && a.data2 == b.data2 && a.data3 == b.data3 && a.data4 == b.data4
    }

    // Microsoft-Windows-DxgKrnl: kernel graphics events, used for OpenGL / Vulkan games
    // that don't go through DXGI. Several event ids can mark a present; we take the
    // busiest one per process (never the sum) so nothing is counted twice.
    const DXGKRNL: GUID = GUID::from_u128(0x802EC45A_1E99_4B83_9920_87C98277BA9D);
    const KERNEL_PRESENT_IDS: [u16; 5] = [166, 168, 184, 252, 215];

    /// source 0 = DXGI / D3D9 Present_Start, otherwise the DxgKrnl event id
    type Key = (u32, u16);
    /// present timestamps per (process, source), ~5 s worth
    static PRESENTS: Mutex<Option<HashMap<Key, VecDeque<i64>>>> = Mutex::new(None);
    static SESSION_HANDLE: Mutex<u64> = Mutex::new(0);
    static N_DXGI: AtomicU64 = AtomicU64::new(0);
    static N_D3D9: AtomicU64 = AtomicU64::new(0);
    static N_KERNEL: AtomicU64 = AtomicU64::new(0);
    static N_ALL: AtomicU64 = AtomicU64::new(0);
    static ENABLE_RESULTS: Mutex<String> = Mutex::new(String::new());

    unsafe extern "system" fn on_event(rec: *mut EVENT_RECORD) {
        let h = &(*rec).EventHeader;
        N_ALL.fetch_add(1, Ordering::Relaxed);
        let id = h.EventDescriptor.Id;
        let source = if id == 42 && same(&h.ProviderId, &DXGI) {
            N_DXGI.fetch_add(1, Ordering::Relaxed);
            0
        } else if id == 1 && same(&h.ProviderId, &D3D9) {
            N_D3D9.fetch_add(1, Ordering::Relaxed);
            0
        } else if same(&h.ProviderId, &DXGKRNL) && KERNEL_PRESENT_IDS.contains(&id) {
            N_KERNEL.fetch_add(1, Ordering::Relaxed);
            id
        } else {
            return;
        };
        if h.ProcessId == 0 || h.ProcessId == 4 {
            return; // kernel / system context
        }
        if let Ok(mut g) = PRESENTS.lock() {
            let map = g.get_or_insert_with(HashMap::new);
            let q = map.entry((h.ProcessId, source)).or_default();
            q.push_back(h.TimeStamp);
            if q.len() > 4000 {
                q.pop_front();
            }
        }
    }

    fn props_buffer() -> Vec<u8> {
        let total = std::mem::size_of::<EVENT_TRACE_PROPERTIES>() + 1024 * 2;
        let mut buf = vec![0u8; total];
        let p = buf.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES;
        unsafe {
            (*p).Wnode.BufferSize = total as u32;
            (*p).Wnode.Flags = WNODE_FLAG_TRACED_GUID;
            (*p).Wnode.ClientContext = 1; // QueryPerformanceCounter timestamps
            (*p).LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
            (*p).LoggerNameOffset = std::mem::size_of::<EVENT_TRACE_PROPERTIES>() as u32;
            (*p).FlushTimer = 1;
        }
        buf
    }

    fn stop_session() {
        let name = wide(SESSION);
        let mut buf = props_buffer();
        unsafe {
            ControlTraceW(CONTROLTRACE_HANDLE { Value: 0 }, name.as_ptr(), buf.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES, EVENT_TRACE_CONTROL_STOP);
        }
    }

    /// Start the ETW session and a thread that consumes it.
    fn start_etw() -> Result<(), FpsState> {
        let name = wide(SESSION);
        let mut handle = CONTROLTRACE_HANDLE { Value: 0 };
        let mut buf = props_buffer();
        let mut err = unsafe { StartTraceW(&mut handle, name.as_ptr(), buf.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES) };
        if err == ERROR_ALREADY_EXISTS {
            // left over from a previous run that didn't close cleanly
            stop_session();
            let mut buf = props_buffer();
            err = unsafe { StartTraceW(&mut handle, name.as_ptr(), buf.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES) };
        }
        if err == ERROR_ACCESS_DENIED {
            return Err(FpsState::NeedAdmin);
        }
        if err != ERROR_SUCCESS {
            return Err(FpsState::Failed(crate::i18n::tf("เริ่มวัด FPS ไม่ได้ (รหัส {0})", &[(err).to_string()])));
        }
        *SESSION_HANDLE.lock().unwrap() = handle.Value;
        let mut results = Vec::new();
        // (provider, level, keywords). DxgKrnl: Base | Present keywords only, it is very chatty otherwise.
        for (name, g, level, kw) in [("DXGI", DXGI, 5u8, u64::MAX), ("D3D9", D3D9, 5, u64::MAX), ("DxgKrnl", DXGKRNL, 4, 0x1 | 0x800_0000)] {
            let r = unsafe { EnableTraceEx2(handle, &g, EVENT_CONTROL_CODE_ENABLE_PROVIDER, level, kw, 0, 0, std::ptr::null()) };
            results.push(format!("{name}={r}"));
        }
        *ENABLE_RESULTS.lock().unwrap() = results.join(" ");
        std::thread::Builder::new()
            .name("etw".into())
            .spawn(move || unsafe {
                let mut name = wide(SESSION);
                let mut log: EVENT_TRACE_LOGFILEW = std::mem::zeroed();
                log.LoggerName = name.as_mut_ptr();
                log.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD | PROCESS_TRACE_MODE_RAW_TIMESTAMP;
                log.Anonymous2.EventRecordCallback = Some(on_event);
                let h = OpenTraceW(&mut log);
                if h.Value == u64::MAX {
                    return;
                }
                // blocks until the session stops
                ProcessTrace(&h, 1, std::ptr::null(), std::ptr::null());
                CloseTrace(h);
            })
            .map_err(|e| FpsState::Failed(e.to_string()))?;
        Ok(())
    }

    /// Some games push themselves to the top; put the overlay back above them.
    /// SWP_NOACTIVATE keeps keyboard/mouse focus on the game.
    pub fn keep_on_top() {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        unsafe {
            let hwnd = FindWindowW(std::ptr::null(), wide("Aditech FPS Overlay (overlay)").as_ptr());
            if !hwnd.is_null() && IsWindowVisible(hwnd) != 0 {
                SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOSENDCHANGING);
            }
        }
    }

    pub fn shutdown() {
        if *SESSION_HANDLE.lock().unwrap() != 0 {
            stop_session();
        }
    }

    fn qpc() -> (i64, i64) {
        let (mut now, mut freq) = (0i64, 0i64);
        unsafe {
            QueryPerformanceCounter(&mut now);
            QueryPerformanceFrequency(&mut freq);
        }
        (now, freq.max(1))
    }

    fn foreground_pid() -> u32 {
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
        unsafe {
            let w = GetForegroundWindow();
            if w.is_null() {
                return 0;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(w, &mut pid);
            pid
        }
    }

    fn process_name(pid: u32) -> Option<String> {
        use windows_sys::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION};
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return None;
            }
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len);
            CloseHandle(h);
            if ok == 0 {
                return None;
            }
            let path = String::from_utf16_lossy(&buf[..len as usize]);
            path.rsplit('\\').next().map(|s| s.to_string())
        }
    }

    // ------------------------------------------------------------------ PDH (GPU load, VRAM)

    struct Pdh {
        q: PDH_HQUERY,
        engine: PDH_HCOUNTER,
        mem: PDH_HCOUNTER,
        primed: bool,
    }

    impl Pdh {
        fn new() -> Option<Pdh> {
            unsafe {
                let mut q: PDH_HQUERY = std::ptr::null_mut();
                if PdhOpenQueryW(std::ptr::null(), 0, &mut q) != 0 {
                    return None;
                }
                let mut engine: PDH_HCOUNTER = std::ptr::null_mut();
                let mut mem: PDH_HCOUNTER = std::ptr::null_mut();
                // English names work on any Windows language
                let e = PdhAddEnglishCounterW(q, wide("\\GPU Engine(*)\\Utilization Percentage").as_ptr(), 0, &mut engine);
                let m = PdhAddEnglishCounterW(q, wide("\\GPU Adapter Memory(*)\\Dedicated Usage").as_ptr(), 0, &mut mem);
                if e != 0 && m != 0 {
                    PdhCloseQuery(q);
                    return None;
                }
                Some(Pdh { q, engine: if e == 0 { engine } else { std::ptr::null_mut() }, mem: if m == 0 { mem } else { std::ptr::null_mut() }, primed: false })
            }
        }

        fn items(c: PDH_HCOUNTER) -> Vec<(String, f64)> {
            if c.is_null() {
                return vec![];
            }
            unsafe {
                let (mut size, mut count) = (0u32, 0u32);
                let r = PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut size, &mut count, std::ptr::null_mut());
                if r != PDH_MORE_DATA || size == 0 {
                    return vec![];
                }
                // buffer holds the item array followed by the name strings
                let mut buf = vec![0u64; (size as usize + 7) / 8];
                let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
                if PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut size, &mut count, items) != 0 {
                    return vec![];
                }
                let mut out = Vec::with_capacity(count as usize);
                for i in 0..count as usize {
                    let it = &*items.add(i);
                    if it.FmtValue.CStatus != 0 {
                        continue;
                    }
                    let mut n = 0;
                    while *it.szName.add(n) != 0 {
                        n += 1;
                    }
                    let name = String::from_utf16_lossy(std::slice::from_raw_parts(it.szName, n));
                    out.push((name, it.FmtValue.Anonymous.doubleValue));
                }
                out
            }
        }

        /// (GPU load %, dedicated VRAM used bytes)
        fn sample(&mut self) -> (Option<f32>, Option<u64>) {
            unsafe {
                if PdhCollectQueryData(self.q) != 0 {
                    return (None, None);
                }
            }
            if !self.primed {
                // rate counters need two samples
                self.primed = true;
                return (None, None);
            }
            // Same as Task Manager: add up every process per engine, report the busiest engine.
            // Instance names look like "pid_1234_luid_0x0_0xD1C2_phys_0_eng_3_engtype_3D".
            let mut per_engine: HashMap<String, f64> = HashMap::new();
            for (name, v) in Self::items(self.engine) {
                let key = name.find("luid_").map(|i| name[i..].to_string()).unwrap_or(name);
                *per_engine.entry(key).or_default() += v;
            }
            let load = per_engine.values().cloned().fold(None, |a: Option<f64>, v| Some(a.map_or(v, |a| a.max(v)))).map(|v| v.min(100.0) as f32);
            let vram: f64 = Self::items(self.mem).iter().map(|x| x.1).sum();
            (load, if vram > 0.0 { Some(vram as u64) } else { None })
        }
    }

    // ------------------------------------------------------------------ NVML (NVIDIA temperature / power)

    #[repr(C)]
    #[derive(Default)]
    struct NvMem {
        total: u64,
        free: u64,
        used: u64,
    }
    #[repr(C)]
    #[derive(Default)]
    struct NvUtil {
        gpu: u32,
        memory: u32,
    }

    type Dev = *mut core::ffi::c_void;
    struct Nvml {
        dev: Dev,
        temp: unsafe extern "C" fn(Dev, u32, *mut u32) -> i32,
        power: unsafe extern "C" fn(Dev, *mut u32) -> i32,
        mem: unsafe extern "C" fn(Dev, *mut NvMem) -> i32,
        util: unsafe extern "C" fn(Dev, *mut NvUtil) -> i32,
        name: String,
    }

    impl Nvml {
        fn load() -> Option<Nvml> {
            use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
            unsafe {
                let mut lib = LoadLibraryW(wide("nvml.dll").as_ptr());
                if lib.is_null() {
                    lib = LoadLibraryW(wide("C:\\Program Files\\NVIDIA Corporation\\NVSMI\\nvml.dll").as_ptr());
                }
                if lib.is_null() {
                    return None;
                }
                macro_rules! sym {
                    ($n:literal) => {
                        GetProcAddress(lib, concat!($n, "\0").as_ptr())?
                    };
                }
                let init: unsafe extern "C" fn() -> i32 = std::mem::transmute(sym!("nvmlInit_v2"));
                let by_index: unsafe extern "C" fn(u32, *mut Dev) -> i32 = std::mem::transmute(sym!("nvmlDeviceGetHandleByIndex_v2"));
                let get_name: unsafe extern "C" fn(Dev, *mut u8, u32) -> i32 = std::mem::transmute(sym!("nvmlDeviceGetName"));
                if init() != 0 {
                    return None;
                }
                let mut dev: Dev = std::ptr::null_mut();
                if by_index(0, &mut dev) != 0 {
                    return None;
                }
                let mut nb = [0u8; 96];
                let name = if get_name(dev, nb.as_mut_ptr(), nb.len() as u32) == 0 {
                    let n = nb.iter().position(|b| *b == 0).unwrap_or(nb.len());
                    String::from_utf8_lossy(&nb[..n]).to_string()
                } else {
                    "NVIDIA GPU".into()
                };
                Some(Nvml {
                    dev,
                    temp: std::mem::transmute(sym!("nvmlDeviceGetTemperature")),
                    power: std::mem::transmute(sym!("nvmlDeviceGetPowerUsage")),
                    mem: std::mem::transmute(sym!("nvmlDeviceGetMemoryInfo")),
                    util: std::mem::transmute(sym!("nvmlDeviceGetUtilizationRates")),
                    name,
                })
            }
        }

        fn sample(&self, m: &mut Metrics) {
            unsafe {
                let mut t = 0u32;
                if (self.temp)(self.dev, 0, &mut t) == 0 {
                    m.gpu_temp = Some(t as f32);
                }
                let mut mw = 0u32;
                if (self.power)(self.dev, &mut mw) == 0 {
                    m.gpu_power_w = Some(mw as f32 / 1000.0);
                }
                let mut mem = NvMem::default();
                if (self.mem)(self.dev, &mut mem) == 0 && mem.total > 0 {
                    m.vram_used = Some(mem.used);
                    m.vram_total = Some(mem.total);
                }
                let mut u = NvUtil::default();
                if (self.util)(self.dev, &mut u) == 0 {
                    m.gpu = Some(u.gpu as f32);
                }
            }
        }
    }

    // ------------------------------------------------------------------

    pub struct Platform {
        pdh: Option<Pdh>,
        nvml: Option<Nvml>,
        fps_state: FpsState,
        own_pid: u32,
        target: u32,
        names: HashMap<u32, Option<String>>,
        time_unit: &'static str,
    }

    impl Platform {
        pub fn new() -> Self {
            let fps_state = match start_etw() {
                Ok(()) => FpsState::Running,
                Err(s) => s,
            };
            Platform { pdh: Pdh::new(), nvml: Nvml::load(), fps_state, own_pid: std::process::id(), target: 0, names: HashMap::new(), time_unit: "-" }
        }

        pub fn gpu(&mut self, m: &mut Metrics) {
            if let Some(p) = self.pdh.as_mut() {
                let (load, vram) = p.sample();
                m.gpu = load;
                m.vram_used = vram;
            }
            if let Some(n) = &self.nvml {
                n.sample(m); // more accurate when available
                m.gpu_name = Some(n.name.clone());
            }
        }

        pub fn fps(&mut self, m: &mut Metrics) {
            m.fps_state = self.fps_state.clone();
            if self.fps_state != FpsState::Running {
                return;
            }
            let (qpc_now, freq) = qpc();
            // Event timestamps should be QPC ticks (we ask for that), but detect FILETIME
            // (100 ns since 1601) just in case, by checking which clock they're close to.
            let ft_now = {
                let d = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
                (d.as_nanos() / 100) as i64 + 116_444_736_000_000_000
            };
            let fg = foreground_pid();
            let Ok(mut g) = PRESENTS.lock() else { return };
            let map = g.get_or_insert_with(HashMap::new);
            let newest = map.values().filter_map(|q| q.back().cloned()).max();
            let (now, tick) = match newest {
                Some(t) if (t - ft_now).abs() < (t - qpc_now).abs() => (ft_now, 10_000_000i64),
                _ => (qpc_now, freq),
            };
            self.time_unit = if tick == freq { "QPC" } else { "FILETIME" };
            let keep = now - 6 * tick;
            for q in map.values_mut() {
                while q.front().map_or(false, |t| *t < keep) {
                    q.pop_front();
                }
            }
            map.retain(|_, q| !q.is_empty());

            // One series per process: DXGI/D3D9 when it has any, else the busiest kernel event id.
            let active = now - 3 * tick;
            let mut best: HashMap<u32, (u16, usize)> = HashMap::new();
            for ((pid, src), q) in map.iter() {
                if q.back().map_or(true, |t| *t < active) {
                    continue;
                }
                let n = q.len();
                let e = best.entry(*pid).or_insert((*src, n));
                let better = if *src == 0 { e.0 != 0 || n > e.1 } else { e.0 != 0 && n > e.1 };
                if better {
                    *e = (*src, n);
                }
            }
            let own = self.own_pid;
            // never pick Windows' own compositor as "the game"
            let names = &mut self.names;
            let skip: Vec<u32> = best.keys().cloned().filter(|p| names.entry(*p).or_insert_with(|| process_name(*p)).as_deref().map_or(false, |n| n.eq_ignore_ascii_case("dwm.exe"))).collect();
            best.retain(|p, _| !skip.contains(p));
            // the game in front; otherwise the busiest other program (keeps the last game while
            // our own settings window is in front)
            self.target = if fg != 0 && fg != own && best.contains_key(&fg) {
                fg
            } else if best.contains_key(&self.target) && self.target != own {
                self.target
            } else {
                best.iter().filter(|(p, _)| **p != own).max_by_key(|(_, v)| v.1).map(|(p, _)| *p).unwrap_or(0)
            };
            let series = |pid: u32| -> Vec<f64> {
                best.get(&pid).and_then(|(src, _)| map.get(&(pid, *src))).map(|q| q.iter().map(|t| *t as f64 / tick as f64).collect()).unwrap_or_default()
            };
            let ts = series(self.target);
            // measure up to the newest event we have (events arrive in ~1 s batches)
            let end = ts.last().cloned().unwrap_or(0.0);
            let (fps, ft, low) = fps_stats(&ts, end);
            m.fps = fps;
            m.frametime_ms = ft;
            m.low1 = low;
            let pid = self.target;
            m.game = if pid == 0 { None } else { self.names.entry(pid).or_insert_with(|| process_name(pid)).clone() };

            // what we can see, for troubleshooting
            let mut top: Vec<(u32, u16, f32)> = best
                .iter()
                .map(|(p, (src, _))| {
                    let s = series(*p);
                    (*p, *src, fps_stats(&s, s.last().cloned().unwrap_or(0.0)).0.unwrap_or(0.0))
                })
                .collect();
            top.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
            drop(g);
            let list: Vec<String> = top
                .iter()
                .take(5)
                .map(|(p, src, f)| {
                    let n = self.names.entry(*p).or_insert_with(|| process_name(*p)).clone().unwrap_or_else(|| format!("pid {p}"));
                    format!("{n} {f:.0}{}", if *src == 0 { "" } else { "k" })
                })
                .collect();
            let fg_name = if fg == 0 { "-".to_string() } else { self.names.entry(fg).or_insert_with(|| process_name(fg)).clone().unwrap_or_else(|| format!("pid {fg}")) };
            m.diag = format!(
                "events {} (DXGI {}, D3D9 {}, kernel {}) · time {} · enable {} · front {} · seen: {}",
                N_ALL.load(Ordering::Relaxed),
                N_DXGI.load(Ordering::Relaxed),
                N_D3D9.load(Ordering::Relaxed),
                N_KERNEL.load(Ordering::Relaxed),
                self.time_unit,
                ENABLE_RESULTS.lock().map(|s| s.clone()).unwrap_or_default(),
                fg_name,
                if list.is_empty() { "-".to_string() } else { list.join(", ") }
            );
            if self.names.len() > 200 {
                self.names.clear();
            }
        }
    }
}
