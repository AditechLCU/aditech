//! Measurement engine: live ping to several targets, and an HTTP speed test
//! against Cloudflare's public speed endpoints (download, upload, idle and
//! loaded latency). Everything runs on plain threads and reports into a shared state.

use std::collections::VecDeque;
use std::io::Read;
use std::net::{Ipv4Addr, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const HISTORY: usize = 300; // samples kept per target (1 per second)

fn speed_base() -> String {
    std::env::var("ADITECH_SPEED_URL").unwrap_or_else(|_| "https://speed.cloudflare.com".to_string())
}

// ---------------------------------------------------------------------------
// Ping targets
// ---------------------------------------------------------------------------

/// Key of the built-in "home router" target (translated when shown).
pub const ROUTER: &str = "เราเตอร์บ้าน";

#[derive(Clone)]
pub struct Target {
    pub id: u64,
    pub name: String,
    pub host: String,
    pub builtin: bool,
    pub visible: bool,
    pub addr: Option<Ipv4Addr>,
    pub error: Option<String>,
    /// None = lost packet
    pub samples: VecDeque<Option<f32>>,
    /// true = taken while a speed test was loading the line (not counted in stats)
    pub busy: VecDeque<bool>,
}

#[derive(Default, Clone, Copy)]
pub struct Stats {
    pub now: Option<f32>,
    pub avg: Option<f32>,
    pub min: Option<f32>,
    pub max: Option<f32>,
    pub jitter: Option<f32>,
    pub loss: f32,
    pub count: usize,
}

impl Target {
    /// Name to show: the built-in router target is stored by its Thai key and translated here.
    pub fn label(&self) -> String {
        if self.builtin && self.name == ROUTER { crate::i18n::t(ROUTER).to_string() } else { self.name.clone() }
    }

    pub fn new(id: u64, name: &str, host: &str, builtin: bool) -> Self {
        Target { id, name: name.into(), host: host.into(), builtin, visible: true, addr: None, error: None, samples: VecDeque::new(), busy: VecDeque::new() }
    }

    /// Statistics over the last `window` samples.
    pub fn stats(&self, window: usize) -> Stats {
        let n = self.samples.len().min(window);
        if n == 0 {
            return Stats::default();
        }
        let skip = self.samples.len() - n;
        let busy_at = |i: usize| self.busy.get(i).copied().unwrap_or(false);
        // samples taken during our own speed test are left out: the test fills the line on purpose
        let recent: Vec<Option<f32>> = self.samples.iter().enumerate().skip(skip).filter(|(i, _)| !busy_at(*i)).map(|(_, v)| *v).collect();
        let now = *self.samples.back().unwrap();
        if recent.is_empty() {
            return Stats { now, ..Default::default() };
        }
        let n = recent.len();
        let ok: Vec<f32> = recent.iter().flatten().cloned().collect();
        let lost = recent.iter().filter(|s| s.is_none()).count();
        let mut s = Stats { count: n, loss: lost as f32 * 100.0 / n as f32, now, ..Default::default() };
        if !ok.is_empty() {
            s.avg = Some(ok.iter().sum::<f32>() / ok.len() as f32);
            s.min = ok.iter().cloned().reduce(f32::min);
            s.max = ok.iter().cloned().reduce(f32::max);
            if ok.len() >= 2 {
                let diffs: Vec<f32> = ok.windows(2).map(|w| (w[1] - w[0]).abs()).collect();
                s.jitter = Some(diffs.iter().sum::<f32>() / diffs.len() as f32);
            }
        }
        s
    }
}

// ---------------------------------------------------------------------------
// Speed test state
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Idle,
    Latency,
    Download,
    Upload,
    Done,
    Failed,
}

#[derive(Clone)]
pub struct Speed {
    pub phase: Phase,
    pub progress: f32,
    pub download_mbps: Option<f32>,
    pub upload_mbps: Option<f32>,
    pub idle_ms: Option<f32>,
    pub loaded_ms: Option<f32>,
    /// live throughput samples for the mini graph (Mbps)
    pub live: Vec<(f32, bool)>, // (mbps, is_upload)
    pub error: Option<String>,
    pub finished_at: Option<String>,
}

impl Default for Speed {
    fn default() -> Self {
        Speed { phase: Phase::Idle, progress: 0.0, download_mbps: None, upload_mbps: None, idle_ms: None, loaded_ms: None, live: vec![], error: None, finished_at: None }
    }
}

#[derive(Clone, Default)]
pub struct ServerInfo {
    pub isp: String,
    pub city: String,
    pub colo: String,
    pub ip: String,
}

pub struct State {
    pub targets: Vec<Target>,
    pub speed: Speed,
    pub server: Option<ServerInfo>,
    pub next_id: u64,
}

pub type Shared = Arc<Mutex<State>>;

pub fn gateway_ip() -> Option<Ipv4Addr> {
    netdev::get_default_gateway().ok()?.ipv4.first().cloned()
}

pub fn new_state() -> Shared {
    let mut targets = Vec::new();
    let mut id = 1;
    if let Some(gw) = gateway_ip() {
        targets.push(Target::new(id, ROUTER, &gw.to_string(), true));
        id += 1;
    }
    for (name, host) in [("Cloudflare", "1.1.1.1"), ("Google", "8.8.8.8")] {
        targets.push(Target::new(id, name, host, true));
        id += 1;
    }
    for (name, host) in load_custom() {
        targets.push(Target::new(id, &name, &host, false));
        id += 1;
    }
    Arc::new(Mutex::new(State { targets, speed: Speed::default(), server: None, next_id: id }))
}

// ---------------------------------------------------------------------------
// Custom targets persistence (one "name|host" per line)
// ---------------------------------------------------------------------------

fn custom_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("Aditech").join("Net Test").join("targets.txt")
}

fn load_custom() -> Vec<(String, String)> {
    std::fs::read_to_string(custom_path())
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let (n, h) = l.split_once('|')?;
            let (n, h) = (n.trim(), h.trim());
            if h.is_empty() { None } else { Some((if n.is_empty() { h.to_string() } else { n.to_string() }, h.to_string())) }
        })
        .collect()
}

pub fn save_custom(targets: &[Target]) {
    let path = custom_path();
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let body: String = targets.iter().filter(|t| !t.builtin).map(|t| format!("{}|{}\n", t.name.replace('|', " "), t.host)).collect();
    let _ = std::fs::write(path, body);
}

// ---------------------------------------------------------------------------
// ICMP ping
// ---------------------------------------------------------------------------

fn resolve(host: &str) -> Result<Ipv4Addr, String> {
    if let Ok(ip) = host.parse::<Ipv4Addr>() {
        return Ok(ip);
    }
    (host, 0)
        .to_socket_addrs()
        .map_err(|e| crate::i18n::tf("หาที่อยู่ไม่เจอ ({0})", &[(e).to_string()]))?
        .find_map(|a| match a.ip() {
            std::net::IpAddr::V4(v4) => Some(v4),
            _ => None,
        })
        .ok_or_else(|| crate::i18n::t("ไม่มีที่อยู่ IPv4").to_string())
}

#[cfg(windows)]
mod icmp {
    use std::net::Ipv4Addr;
    use std::time::Instant;
    use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::NetworkManagement::IpHelper::{IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho, ICMP_ECHO_REPLY};

    /// Uses Windows' own ICMP API (no ping.exe processes).
    pub struct Pinger(HANDLE);
    unsafe impl Send for Pinger {}

    impl Pinger {
        pub fn new() -> Option<Self> {
            let h = unsafe { IcmpCreateFile() };
            if h == INVALID_HANDLE_VALUE || h.is_null() { None } else { Some(Pinger(h)) }
        }
        pub fn ping(&self, ip: Ipv4Addr, timeout_ms: u32) -> Option<f32> {
            let payload = [0x41u8; 32];
            let mut reply = vec![0u8; std::mem::size_of::<ICMP_ECHO_REPLY>() + payload.len() + 64];
            let dest = u32::from_ne_bytes(ip.octets());
            let start = Instant::now();
            let n = unsafe {
                IcmpSendEcho(self.0, dest, payload.as_ptr() as _, payload.len() as u16, std::ptr::null(), reply.as_mut_ptr() as _, reply.len() as u32, timeout_ms)
            };
            let elapsed = start.elapsed().as_secs_f32() * 1000.0;
            if n == 0 {
                return None;
            }
            let r: ICMP_ECHO_REPLY = unsafe { std::ptr::read_unaligned(reply.as_ptr() as *const ICMP_ECHO_REPLY) };
            if r.Status != 0 {
                return None; // unreachable, TTL expired, ...
            }
            // RoundTripTime is whole milliseconds; use our own timer below 1 ms
            Some(if r.RoundTripTime >= 1 { r.RoundTripTime as f32 } else { elapsed.min(1.0) })
        }
    }
    impl Drop for Pinger {
        fn drop(&mut self) {
            unsafe { IcmpCloseHandle(self.0) };
        }
    }
}

#[cfg(not(windows))]
mod icmp {
    use std::net::Ipv4Addr;
    pub struct Pinger;
    impl Pinger {
        pub fn new() -> Option<Self> { Some(Pinger) }
        pub fn ping(&self, ip: Ipv4Addr, timeout_ms: u32) -> Option<f32> {
            let out = std::process::Command::new("ping")
                .args(["-c", "1", "-W", &((timeout_ms / 1000).max(1)).to_string(), &ip.to_string()])
                .output()
                .ok()?;
            let text = String::from_utf8_lossy(&out.stdout);
            let t = text.split("time=").nth(1)?;
            t.split_whitespace().next()?.parse().ok()
        }
    }
}

/// One thread per target; a target removed from the list ends its thread.
pub fn spawn_pinger(state: Shared, id: u64, wake: Arc<dyn Fn() + Send + Sync>) {
    std::thread::spawn(move || {
        let Some(p) = icmp::Pinger::new() else { return };
        let mut resolved_at = Instant::now() - Duration::from_secs(3600);
        let mut addr: Option<Ipv4Addr> = None;
        loop {
            let tick = Instant::now();
            let host = {
                let s = state.lock().unwrap();
                match s.targets.iter().find(|t| t.id == id) {
                    Some(t) => t.host.clone(),
                    None => return,
                }
            };
            if addr.is_none() || resolved_at.elapsed() > Duration::from_secs(120) {
                let r = resolve(&host);
                resolved_at = Instant::now();
                let mut s = state.lock().unwrap();
                if let Some(t) = s.targets.iter_mut().find(|t| t.id == id) {
                    match r {
                        Ok(a) => {
                            addr = Some(a);
                            t.addr = Some(a);
                            t.error = None;
                        }
                        Err(e) => {
                            addr = None;
                            t.error = Some(e);
                        }
                    }
                }
            }
            let sample = addr.and_then(|a| p.ping(a, 1000));
            {
                let mut s = state.lock().unwrap();
                let Some(t) = s.targets.iter_mut().find(|t| t.id == id) else { return };
                if addr.is_some() {
                    t.samples.push_back(sample);
                    while t.samples.len() > HISTORY {
                        t.samples.pop_front();
                    }
                }
                let _ = t;
                let busy = matches!(s.speed.phase, Phase::Latency | Phase::Download | Phase::Upload);
                let Some(t) = s.targets.iter_mut().find(|t| t.id == id) else { return };
                if addr.is_some() {
                    t.busy.push_back(busy);
                    while t.busy.len() > t.samples.len() {
                        t.busy.pop_front();
                    }
                }
            }
            wake();
            let spent = tick.elapsed();
            if spent < Duration::from_secs(1) {
                std::thread::sleep(Duration::from_secs(1) - spent);
            }
        }
    });
}

// ---------------------------------------------------------------------------
// Speed test
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum Roots {
    Windows,
    Mozilla,
}

#[derive(Clone, Debug)]
struct NetCfg {
    roots: Roots,
    proxy: Option<String>,
}

static NET_CFG: std::sync::Mutex<Option<NetCfg>> = std::sync::Mutex::new(None);

/// Proxy set in Windows "Internet Options" (same one browsers use), if any.
#[cfg(windows)]
fn system_proxy() -> Option<String> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RRF_RT_REG_SZ};
    let w = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let key = w("Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings");
    unsafe {
        let mut enabled: u32 = 0;
        let mut sz = 4u32;
        if RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), w("ProxyEnable").as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), &mut enabled as *mut u32 as *mut _, &mut sz) != 0 || enabled == 0 {
            return None;
        }
        let mut buf = vec![0u16; 1024];
        let mut sz = (buf.len() * 2) as u32;
        if RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), w("ProxyServer").as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut _, &mut sz) != 0 {
            return None;
        }
        let v = String::from_utf16_lossy(&buf[..(sz as usize / 2).saturating_sub(1)]);
        parse_proxy(&v)
    }
}

#[cfg(not(windows))]
fn system_proxy() -> Option<String> {
    std::env::var("HTTPS_PROXY").or_else(|_| std::env::var("https_proxy")).ok()
}

/// "host:port" or "http=a:1;https=b:2" -> "http://b:2"
#[allow(dead_code)]
fn parse_proxy(v: &str) -> Option<String> {
    let v = v.trim();
    if v.is_empty() {
        return None;
    }
    let pick = if v.contains('=') {
        let parts: Vec<&str> = v.split(';').collect();
        parts.iter().find_map(|p| p.strip_prefix("https=")).or_else(|| parts.iter().find_map(|p| p.strip_prefix("http="))).map(str::to_string)?
    } else {
        v.to_string()
    };
    Some(if pick.contains("://") { pick } else { format!("http://{pick}") })
}

fn build_agent(cfg: &NetCfg) -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let roots = match cfg.roots {
        Roots::Windows => RootCerts::PlatformVerifier,
        Roots::Mozilla => RootCerts::WebPki,
    };
    let proxy = cfg.proxy.as_deref().and_then(|p| ureq::Proxy::new(p).ok());
    ureq::Agent::config_builder()
        .tls_config(TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(roots).build())
        .proxy(proxy)
        .user_agent(concat!("AditechNetTest/", env!("ADITECH_VERSION")))
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .into()
}

fn agent() -> ureq::Agent {
    let cfg = NET_CFG.lock().unwrap().clone().unwrap_or(NetCfg { roots: Roots::Windows, proxy: system_proxy() });
    build_agent(&cfg)
}

/// Try the ways we know to reach the speed server; remember the first that works.
fn find_working_connection(base: &str) -> Result<(), String> {
    if NET_CFG.lock().unwrap().is_some() {
        return Ok(());
    }
    let sys = system_proxy();
    let mut tries = vec![NetCfg { roots: Roots::Windows, proxy: sys.clone() }, NetCfg { roots: Roots::Mozilla, proxy: sys.clone() }];
    if sys.is_some() {
        tries.push(NetCfg { roots: Roots::Windows, proxy: None });
    }
    let mut errors = Vec::new();
    for cfg in tries {
        let a = build_agent(&cfg);
        match a.get(&format!("{base}/__down?bytes=0")).config().timeout_global(Some(Duration::from_secs(10))).build().call() {
            Ok(mut r) => {
                let _ = r.body_mut().read_to_vec();
                *NET_CFG.lock().unwrap() = Some(cfg);
                return Ok(());
            }
            Err(e) => {
                let how = match (&cfg.roots, &cfg.proxy) {
                    (Roots::Windows, Some(p)) => crate::i18n::tf("ผ่าน proxy {0}", &[(p).to_string()]),
                    (Roots::Windows, None) => crate::i18n::t("ต่อตรง").to_string(),
                    (Roots::Mozilla, _) => crate::i18n::t("ใบรับรองสำรอง").to_string(),
                };
                errors.push(format!("{how}: {}", short_err(&e.to_string())));
            }
        }
    }
    Err(errors.join(" | "))
}

fn short_err(e: &str) -> String {
    let e = e.trim();
    let mut out: String = e.chars().take(140).collect();
    if e.chars().count() > 140 {
        out.push('…');
    }
    out
}

fn median(mut v: Vec<f32>) -> Option<f32> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    Some(v[v.len() / 2])
}

/// Round-trip time of a tiny HTTP request on an already-open connection.
fn http_rtt(a: &ureq::Agent, base: &str) -> Option<f32> {
    http_rtt_res(a, base).ok()
}

fn http_rtt_res(a: &ureq::Agent, base: &str) -> Result<f32, String> {
    let t = Instant::now();
    let mut r = a.get(&format!("{base}/__down?bytes=0")).call().map_err(|e| short_err(&e.to_string()))?;
    let _ = r.body_mut().read_to_vec();
    Ok(t.elapsed().as_secs_f32() * 1000.0)
}

#[allow(dead_code)]
fn http_rtt_old(a: &ureq::Agent, base: &str) -> Option<f32> {
    let t = Instant::now();
    let mut r = a.get(&format!("{base}/__down?bytes=0")).call().ok()?;
    let _ = r.body_mut().read_to_vec();
    Some(t.elapsed().as_secs_f32() * 1000.0)
}

fn fetch_server_info(base: &str) -> Option<ServerInfo> {
    let _ = find_working_connection(base);
    fetch_meta(base).or_else(|| {
        // fallback: /cdn-cgi/trace has the data centre code and IP but no ISP name
        let mut r = agent().get(&format!("{base}/cdn-cgi/trace")).call().ok()?;
        let body = r.body_mut().read_to_string().ok()?;
        let get = |k: &str| body.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).unwrap_or("").to_string();
        let colo = get("colo");
        if colo.is_empty() { return None; }
        Some(ServerInfo { isp: String::new(), city: String::new(), colo, ip: get("ip") })
    })
}

fn fetch_meta(base: &str) -> Option<ServerInfo> {
    let mut r = agent().get(&format!("{base}/meta")).call().ok()?;
    let body = r.body_mut().read_to_string().ok()?;
    let field = |k: &str| -> String {
        let key = format!("\"{k}\":");
        body.split(&key).nth(1).map(|rest| rest.trim_start().trim_start_matches('"').split(['"', ',', '}']).next().unwrap_or("").to_string()).unwrap_or_default()
    };
    Some(ServerInfo { isp: field("asOrganization"), city: field("city"), colo: field("colo"), ip: field("clientIp") })
}

pub fn fetch_server_info_async(state: Shared, wake: Arc<dyn Fn() + Send + Sync>) {
    std::thread::spawn(move || {
        if let Some(info) = fetch_server_info(&speed_base()) {
            state.lock().unwrap().server = Some(info);
            wake();
        }
    });
}

struct Counting<'a> {
    left: u64,
    counter: &'a AtomicU64,
    stop: &'a AtomicBool,
    buf: &'a [u8],
}
impl Read for Counting<'_> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if self.left == 0 || self.stop.load(Ordering::Relaxed) {
            return Ok(0);
        }
        let n = out.len().min(self.buf.len()).min(self.left as usize);
        out[..n].copy_from_slice(&self.buf[..n]);
        self.left -= n as u64;
        self.counter.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

/// Runs `workers` parallel transfers for `secs` seconds and returns Mbps.
fn transfer(state: &Shared, wake: &Arc<dyn Fn() + Send + Sync>, upload: bool, secs: f32, workers: usize, phase_start: f32, phase_span: f32) -> Result<f32, String> {
    let base = speed_base();
    let counter = Arc::new(AtomicU64::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let errors = Arc::new(Mutex::new(Vec::<String>::new()));
    let mut handles = Vec::new();
    for _ in 0..workers {
        let (counter, stop, errors, base) = (counter.clone(), stop.clone(), errors.clone(), base.clone());
        handles.push(std::thread::spawn(move || {
            let a = agent();
            let buf = vec![0u8; 64 * 1024];
            while !stop.load(Ordering::Relaxed) {
                let res = if upload {
                    let mut src = Counting { left: 8 * 1024 * 1024, counter: &counter, stop: &stop, buf: &buf };
                    a.post(&format!("{base}/__up")).header("Content-Type", "application/octet-stream").send(ureq::SendBody::from_reader(&mut src)).map(|_| ())
                } else {
                    a.get(&format!("{base}/__down?bytes=25000000")).call().map(|mut r| {
                        let mut rd = r.body_mut().with_config().limit(u64::MAX).reader();
                        let mut chunk = vec![0u8; 64 * 1024];
                        while let Ok(n) = rd.read(&mut chunk) {
                            if n == 0 || stop.load(Ordering::Relaxed) {
                                break;
                            }
                            counter.fetch_add(n as u64, Ordering::Relaxed);
                        }
                    })
                };
                if let Err(e) = res {
                    if !stop.load(Ordering::Relaxed) {
                        errors.lock().unwrap().push(e.to_string());
                        std::thread::sleep(Duration::from_millis(300));
                    }
                    if errors.lock().unwrap().len() > 12 {
                        break;
                    }
                }
            }
        }));
    }

    // loaded latency is measured while downloading
    let loaded = Arc::new(Mutex::new(Vec::<f32>::new()));
    let lat_handle = if !upload {
        let (stop, loaded, base) = (stop.clone(), loaded.clone(), base.clone());
        Some(std::thread::spawn(move || {
            let a = agent();
            let _ = http_rtt(&a, &base); // open the connection first
            while !stop.load(Ordering::Relaxed) {
                if let Some(ms) = http_rtt(&a, &base) {
                    loaded.lock().unwrap().push(ms);
                }
                std::thread::sleep(Duration::from_millis(400));
            }
        }))
    } else {
        None
    };

    let start = Instant::now();
    let warmup = 1.5f32;
    let mut warm_bytes = 0u64;
    let mut last = (start, 0u64);
    let mut window: VecDeque<(Instant, u64)> = VecDeque::new();
    loop {
        std::thread::sleep(Duration::from_millis(200));
        let t = start.elapsed().as_secs_f32();
        let now_bytes = counter.load(Ordering::Relaxed);
        if t >= warmup && warm_bytes == 0 {
            warm_bytes = now_bytes.max(1);
        }
        window.push_back((Instant::now(), now_bytes));
        while window.len() > 10 {
            window.pop_front();
        }
        let live = if let (Some(a), Some(b)) = (window.front(), window.back()) {
            let dt = b.0.duration_since(a.0).as_secs_f32();
            if dt > 0.0 { (b.1 - a.1) as f32 * 8.0 / dt / 1e6 } else { 0.0 }
        } else {
            0.0
        };
        last = (Instant::now(), now_bytes);
        {
            let mut s = state.lock().unwrap();
            s.speed.progress = (phase_start + phase_span * (t / secs)).min(1.0);
            s.speed.live.push((live, upload));
            if upload { s.speed.upload_mbps = Some(live); } else { s.speed.download_mbps = Some(live); }
            if !upload {
                s.speed.loaded_ms = median(loaded.lock().unwrap().clone());
            }
        }
        wake();
        let failed = errors.lock().unwrap().len() > 12;
        if t >= secs || failed {
            break;
        }
    }
    stop.store(true, Ordering::Relaxed);
    let total = counter.load(Ordering::Relaxed);
    let elapsed = last.0.duration_since(start).as_secs_f32();
    for h in handles {
        let _ = h.join();
    }
    if let Some(h) = lat_handle {
        let _ = h.join();
    }
    if total == 0 {
        let e = errors.lock().unwrap().first().cloned().unwrap_or_else(|| crate::i18n::t("ไม่มีข้อมูลผ่านเลย").into());
        return Err(e);
    }
    let measured_bytes = total.saturating_sub(warm_bytes.min(total));
    let measured_secs = (elapsed - warmup).max(0.5);
    let mbps = if warm_bytes > 0 && measured_bytes > 0 { measured_bytes as f32 * 8.0 / measured_secs / 1e6 } else { total as f32 * 8.0 / elapsed.max(0.5) / 1e6 };
    if !upload {
        state.lock().unwrap().speed.loaded_ms = median(loaded.lock().unwrap().clone());
    }
    Ok(mbps)
}

pub fn start_speed_test(state: Shared, wake: Arc<dyn Fn() + Send + Sync>) {
    {
        let mut s = state.lock().unwrap();
        if matches!(s.speed.phase, Phase::Latency | Phase::Download | Phase::Upload) {
            return;
        }
        s.speed = Speed { phase: Phase::Latency, ..Default::default() };
    }
    wake();
    std::thread::spawn(move || {
        let (st2, wk2) = (state.clone(), wake.clone());
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || run_speed_test(state, wake)));
        if let Err(e) = res {
            let msg = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
            let mut s = st2.lock().unwrap_or_else(|p| p.into_inner());
            s.speed.phase = Phase::Failed;
            s.speed.error = Some(crate::i18n::tf("โปรแกรมขัดข้องระหว่างวัด: {0}", &[(msg).to_string()]));
            drop(s);
            wk2();
        }
    });
}

fn run_speed_test(state: Shared, wake: Arc<dyn Fn() + Send + Sync>) {
    {
        let base = speed_base();
        let fail = |msg: String| {
            let mut s = state.lock().unwrap();
            s.speed.phase = Phase::Failed;
            s.speed.error = Some(msg);
            drop(s);
            wake();
        };
        // 1. idle latency
        if let Err(e) = find_working_connection(&base) {
            return fail(crate::i18n::tf("ต่อเซิร์ฟเวอร์วัดความเร็ว (speed.cloudflare.com) ไม่ได้ ถ้าเป็นเน็ตที่ทำงาน ไฟร์วอลล์อาจบล็อกเว็บวัดความเร็วไว้\nรายละเอียด: {0}", &[(e).to_string()]));
        }
        let a = agent();
        let mut rtts = Vec::new();
        let mut fails = 0;
        let mut last_err = String::new();
        for i in 0..8 {
            if fails >= 2 && rtts.is_empty() {
                break;
            }
            let r = http_rtt_res(&a, &base);
            if let Err(e) = &r {
                fails += 1;
                last_err = e.clone();
            }
            if let Ok(ms) = r {
                if i > 0 {
                    rtts.push(ms); // first request includes the TLS handshake
                }
            }
            state.lock().unwrap().speed.progress = 0.05 * (i as f32 + 1.0) / 8.0;
            wake();
        }
        if rtts.is_empty() {
            return fail(crate::i18n::tf("ต่อเซิร์ฟเวอร์ทดสอบความเร็วไม่ได้ ตรวจว่าเชื่อมต่ออินเทอร์เน็ตอยู่ หรือไฟร์วอลล์บล็อกโปรแกรมไหม\nรายละเอียด: {0}", &[(last_err).to_string()]));
        }
        {
            let mut s = state.lock().unwrap();
            s.speed.idle_ms = median(rtts);
            s.speed.phase = Phase::Download;
        }
        wake();
        // 2. download
        match transfer(&state, &wake, false, 10.0, 4, 0.05, 0.5) {
            Ok(m) => state.lock().unwrap().speed.download_mbps = Some(m),
            Err(e) => return fail(crate::i18n::tf("วัด Download ไม่สำเร็จ: {0}", &[(e).to_string()])),
        }
        state.lock().unwrap().speed.phase = Phase::Upload;
        wake();
        // 3. upload
        match transfer(&state, &wake, true, 8.0, 4, 0.55, 0.45) {
            Ok(m) => state.lock().unwrap().speed.upload_mbps = Some(m),
            Err(e) => return fail(crate::i18n::tf("วัด Upload ไม่สำเร็จ: {0}", &[(e).to_string()])),
        }
        {
            let mut s = state.lock().unwrap();
            s.speed.phase = Phase::Done;
            s.speed.progress = 1.0;
            s.speed.finished_at = Some(chrono::Local::now().format("%d/%m/%Y %H:%M").to_string());
        }
        wake();
    }
}

// ---------------------------------------------------------------------------
// Verdict
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Grade {
    Great,
    Ok,
    Poor,
    Unknown,
}

pub struct Verdict {
    pub items: Vec<(&'static str, Grade, String)>,
    pub diagnosis: Vec<(Grade, String)>,
}

pub fn verdict(st: &State) -> Verdict {
    let gw = st.targets.iter().find(|t| t.builtin && t.name == ROUTER).map(|t| t.stats(60));
    let net: Vec<Stats> = st.targets.iter().filter(|t| t.builtin && t.name != ROUTER).map(|t| t.stats(60)).filter(|s| s.count >= 5).collect();
    // best internet target represents the connection
    let inet = net.iter().filter(|s| s.avg.is_some()).min_by(|a, b| a.avg.partial_cmp(&b.avg).unwrap()).cloned();
    let sp = &st.speed;
    let mut items = Vec::new();

    let bloat = match (sp.idle_ms, sp.loaded_ms) {
        (Some(i), Some(l)) if sp.phase == Phase::Done => (l - i).max(0.0),
        _ => 0.0,
    };
    let game = match inet {
        Some(s) if s.count >= 5 => {
            let (p, j, l) = (s.avg.unwrap_or(999.0), s.jitter.unwrap_or(0.0), s.loss);
            if p < 40.0 && j < 10.0 && l < 1.0 {
                if bloat > 100.0 { (Grade::Ok, crate::i18n::tf("ping {0} ms นิ่ง แต่จะแลคถ้ามีคนโหลดไฟล์/ดูหนังพร้อมกัน", &[format!("{:.0}", p)])) }
                else { (Grade::Great, crate::i18n::tf("ping {0} ms, นิ่ง", &[format!("{:.0}", p)])) }
            }
            else if p < 80.0 && j < 25.0 && l < 3.0 { (Grade::Ok, format!("ping {:.0} ms, jitter {:.0} ms", p, j)) }
            else { (Grade::Poor, crate::i18n::tf("ping {0} ms, jitter {1} ms, หลุด {2}%", &[format!("{:.0}", p), format!("{:.0}", j), format!("{:.0}", l)])) }
        }
        _ => (Grade::Unknown, crate::i18n::t("รอข้อมูล ping สักครู่").into()),
    };
    items.push((crate::i18n::t("เล่นเกมออนไลน์"), game.0, game.1));

    let call = match (sp.download_mbps.filter(|_| sp.phase == Phase::Done), sp.upload_mbps.filter(|_| sp.phase == Phase::Done)) {
        (Some(d), Some(u)) => {
            let loss = inet.map(|s| s.loss).unwrap_or(0.0);
            let speed = format!("↓{} ↑{} Mbps", fmt_num(d), fmt_num(u));
            if d < 3.0 || u < 1.5 { (Grade::Poor, crate::i18n::tf("{0} ความเร็วไม่พอ ภาพจะแตกหรือค้าง", &[(speed).to_string()])) }
            else if loss >= 3.0 { (Grade::Poor, crate::i18n::tf("ความเร็วพอ แต่ ping หลุด {0}% เสียงอาจขาดเป็นช่วง", &[format!("{:.0}", loss)])) }
            else if bloat > 300.0 { (Grade::Ok, crate::i18n::tf("{0} พอ แต่ถ้ามีคนโหลดไฟล์ระหว่างคอล เสียงอาจดีเลย์", &[(speed).to_string()])) }
            else if d >= 10.0 && u >= 5.0 && loss < 1.0 { (Grade::Great, speed) }
            else { (Grade::Ok, crate::i18n::tf("{0} (ภาพอาจไม่คมสุด)", &[(speed).to_string()])) }
        }
        _ => (Grade::Unknown, crate::i18n::t("กดวัดความเร็วก่อน").into()),
    };
    items.push((crate::i18n::t("วิดีโอคอล / ประชุมออนไลน์"), call.0, call.1));

    let stream = match sp.download_mbps.filter(|_| sp.phase == Phase::Done) {
        Some(d) if d >= 25.0 => (Grade::Great, crate::i18n::t("ดู 4K ได้สบาย").into()),
        Some(d) if d >= 8.0 => (Grade::Ok, crate::i18n::t("Full HD ได้ 4K อาจกระตุก").into()),
        Some(_) => (Grade::Poor, crate::i18n::t("อาจต้องลดความชัดเหลือ 720p").into()),
        None => (Grade::Unknown, crate::i18n::t("กดวัดความเร็วก่อน").into()),
    };
    items.push((crate::i18n::t("ดูหนัง / สตรีม 4K"), stream.0, stream.1));

    let up = match sp.upload_mbps.filter(|_| sp.phase == Phase::Done) {
        Some(u) if u >= 20.0 => (Grade::Great, crate::i18n::t("ไลฟ์สด / อัปไฟล์ใหญ่ได้สบาย").into()),
        Some(u) if u >= 6.0 => (Grade::Ok, crate::i18n::t("ไลฟ์ 1080p ได้").into()),
        Some(_) => (Grade::Poor, crate::i18n::t("อัปโหลดช้า ไลฟ์สดอาจกระตุก").into()),
        None => (Grade::Unknown, crate::i18n::t("กดวัดความเร็วก่อน").into()),
    };
    items.push((crate::i18n::t("ไลฟ์สด / อัปโหลดไฟล์"), up.0, up.1));

    // where is the problem?
    let mut diagnosis = Vec::new();
    if let Some(g) = gw.filter(|g| g.count >= 5) {
        if g.avg.is_none() {
            diagnosis.push((Grade::Unknown, crate::i18n::t("เราเตอร์ไม่ตอบ ping (เราเตอร์บางรุ่นปิดไว้ ไม่ใช่ปัญหาถ้าเน็ตใช้ได้ปกติ) จึงแยกไม่ได้ว่าปัญหาอยู่ในบ้านหรือที่ผู้ให้บริการ").into()));
        } else if g.loss >= 2.0 || g.avg.unwrap_or(0.0) > 20.0 || g.jitter.unwrap_or(0.0) > 10.0 {
            diagnosis.push((Grade::Poor, crate::i18n::tf("เครือข่ายในบ้านมีปัญหา: ping ถึงเราเตอร์ {0} ms หลุด {1}% ถ้าใช้ Wi-Fi ลองเข้าใกล้เราเตอร์ หรือเสียบสาย LAN", &[format!("{:.0}", g.avg.unwrap_or(0.0)), format!("{:.0}", g.loss)])));
        } else if let Some(i) = inet {
            if i.loss >= 2.0 || i.jitter.unwrap_or(0.0) > 25.0 {
                diagnosis.push((Grade::Poor, crate::i18n::t("ในบ้านปกติ แต่เส้นทางออกอินเทอร์เน็ตไม่นิ่ง ปัญหาน่าจะอยู่ที่ผู้ให้บริการเน็ต").into()));
            } else {
                diagnosis.push((Grade::Great, crate::i18n::t("ทั้งในบ้านและเส้นทางออกอินเทอร์เน็ตปกติดี").into()));
            }
        }
    }
    if let (Some(idle), Some(loaded)) = (sp.idle_ms, sp.loaded_ms) {
        let extra = loaded - idle;
        if extra > 100.0 {
            diagnosis.push((Grade::Poor, crate::i18n::tf("ตอนเน็ตใช้งานหนัก ping พุ่งขึ้น {0} ms (bufferbloat) ทำให้เกมแลคเวลามีคนโหลดไฟล์หรือดูหนัง ลองเปิด SQM / QoS ในเราเตอร์", &[format!("{:.0}", extra)])));
        } else if extra > 30.0 {
            diagnosis.push((Grade::Ok, crate::i18n::tf("ตอนเน็ตใช้งานหนัก ping เพิ่มขึ้น {0} ms ยังพอรับได้", &[format!("{:.0}", extra)])));
        } else {
            diagnosis.push((Grade::Great, crate::i18n::tf("ตอนเน็ตใช้งานหนัก ping แทบไม่เพิ่ม (+{0} ms) เราเตอร์จัดการคิวได้ดี", &[format!("{:.0}", extra.max(0.0))])));
        }
    }
    Verdict { items, diagnosis }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Needs the mock server: python3 mock_speed.py, ADITECH_SPEED_URL=http://127.0.0.1:8765
    #[test]
    #[ignore]
    fn speed_against_mock() {
        let s = new_state();
        let w: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
        fetch_server_info_async(s.clone(), w.clone());
        start_speed_test(s.clone(), w);
        for _ in 0..400 {
            std::thread::sleep(Duration::from_millis(100));
            if matches!(s.lock().unwrap().speed.phase, Phase::Done | Phase::Failed) { break; }
        }
        let st = s.lock().unwrap();
        println!("phase={:?} idle={:?} loaded={:?} down={:?} up={:?} err={:?} live={} server={:?}", st.speed.phase, st.speed.idle_ms, st.speed.loaded_ms, st.speed.download_mbps, st.speed.upload_mbps, st.speed.error, st.speed.live.len(), st.server.as_ref().map(|x| x.isp.clone()));
        assert_eq!(st.speed.phase, Phase::Done);
    }
}

fn fmt_num(v: f32) -> String {
    if v >= 10.0 { format!("{v:.0}") } else { format!("{v:.1}") }
}
