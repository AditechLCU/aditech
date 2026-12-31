#![cfg_attr(feature = "demo", allow(dead_code, unused_imports))]
//! Background monitor: checks every host on an interval (ping, then TCP as a fallback
//! for machines that block ping), keeps history, logs up/down events, beeps on outages.

use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{DateTime, Local};
use futures::future::join_all;
use serde::{Deserialize, Serialize};
use tokio::net::TcpStream;
use tokio::process::Command;
use tokio::time::timeout;

pub const HISTORY_LEN: usize = 48;
/// Consecutive failed checks before a host is declared offline (avoids false alarms).
pub const FAILS_FOR_OFFLINE: u32 = 2;
/// Ports opened by the machine itself (file sharing, RDP, RPC, SSH, VNC).
/// Web ports are left out on purpose: proxies and firewalls often answer them for any IP.
const TCP_PORTS: &[u16] = &[445, 3389, 135, 139, 22, 5900];

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

// ---------------------------------------------------------------------------
// Config (saved to disk)
// ---------------------------------------------------------------------------

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct HostCfg {
    pub id: u64,
    pub name: String,
    pub ip: String,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Config {
    pub hosts: Vec<HostCfg>,
    pub interval_secs: u64,
    pub sound: bool,
}

impl Default for Config {
    /// First run starts with an empty list; the user adds their own machines.
    fn default() -> Self {
        Config { hosts: Vec::new(), interval_secs: 5, sound: true }
    }
}

pub fn config_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("Aditech").join("IP Monitor").join("config.json")
}

pub fn load_config() -> Config {
    std::fs::read_to_string(config_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_config(cfg: &Config) {
    let path = config_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(json) = serde_json::to_string_pretty(cfg) {
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

// ---------------------------------------------------------------------------
// Live state
// ---------------------------------------------------------------------------

#[derive(Clone, Default)]
pub struct HostStatus {
    /// None = not decided yet (first checks running)
    pub online: Option<bool>,
    pub rtt_ms: Option<u128>,
    pub via: &'static str,
    pub fails: u32,
    /// one entry per check: true = answered
    pub history: VecDeque<bool>,
    pub since: Option<DateTime<Local>>,
    pub last_check: Option<DateTime<Local>>,
    pub checking: bool,
}

#[derive(Clone)]
pub struct Event {
    pub time: DateTime<Local>,
    pub name: String,
    pub ip: String,
    pub online: bool,
}

pub struct State {
    pub cfg: Config,
    pub status: HashMap<u64, HostStatus>,
    pub events: VecDeque<Event>,
    pub check_now: bool,
    pub next_check: Option<Instant>,
}

pub type Shared = Arc<Mutex<State>>;

pub fn new_state(cfg: Config) -> Shared {
    Arc::new(Mutex::new(State { cfg, status: HashMap::new(), events: VecDeque::new(), check_now: true, next_check: None }))
}

// ---------------------------------------------------------------------------
// Checks
// ---------------------------------------------------------------------------

async fn ping(ip: Ipv4Addr) -> Option<u128> {
    let ip_s = ip.to_string();
    let mut cmd = Command::new("ping");
    #[cfg(target_os = "windows")]
    {
        cmd.args(["-n", "1", "-w", "1000", &ip_s]);
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(target_os = "macos")]
    cmd.args(["-c", "1", "-W", "1000", &ip_s]);
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    cmd.args(["-c", "1", "-W", "1", &ip_s]);
    cmd.stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).kill_on_drop(true);
    let start = Instant::now();
    let out = timeout(Duration::from_secs(4), cmd.output()).await.ok()?.ok()?;
    // "TTL=" only appears in a real echo reply (also on Thai-language Windows)
    if String::from_utf8_lossy(&out.stdout).to_lowercase().contains("ttl=") {
        Some(start.elapsed().as_millis())
    } else {
        None
    }
}

/// Only a completed connection counts. A refusal is NOT treated as "alive": a router or
/// firewall can send that on behalf of a machine that is switched off.
async fn tcp_alive(ip: Ipv4Addr) -> Option<u16> {
    let tries = TCP_PORTS.iter().map(|&port| async move {
        match timeout(Duration::from_millis(900), TcpStream::connect(SocketAddr::new(IpAddr::V4(ip), port))).await {
            Ok(Ok(_)) => Some(port),
            _ => None,
        }
    });
    join_all(tries).await.into_iter().flatten().next()
}

async fn check(ip: Ipv4Addr) -> (bool, Option<u128>, &'static str) {
    if let Some(ms) = ping(ip).await {
        return (true, Some(ms), "ping");
    }
    match tcp_alive(ip).await {
        Some(445) => (true, None, "445"),
        Some(3389) => (true, None, "3389"),
        Some(135) => (true, None, "135"),
        Some(139) => (true, None, "139"),
        Some(22) => (true, None, "22"),
        Some(_) => (true, None, "5900"),
        None => (false, None, ""),
    }
}

fn beep() {
    #[cfg(target_os = "windows")]
    unsafe {
        use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
        use windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONEXCLAMATION;
        MessageBeep(MB_ICONEXCLAMATION);
    }
}

// ---------------------------------------------------------------------------
// Loop
// ---------------------------------------------------------------------------

pub fn spawn(state: Shared, wake: impl Fn() + Send + Sync + 'static) {
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("tokio runtime");
        rt.block_on(run(state, Arc::new(wake)));
    });
}

/// Sample data for website screenshots only (never in release builds).
#[cfg(feature = "demo")]
async fn run(state: Shared, wake: Arc<dyn Fn() + Send + Sync>) {
    let now = Local::now();
    let mins = |m: i64| now - chrono::Duration::minutes(m);
    let demo: &[(&str, &str, Option<u128>, i64, &[usize])] = &[
        (crate::i18n::t("จอตารางเรือ ท่า 1"), "192.168.10.21", Some(2), 60 * 26, &[]),
        (crate::i18n::t("จอตารางเรือ ท่า 2"), "192.168.10.22", Some(3), 60 * 26, &[]),
        (crate::i18n::t("จอตารางเรือ ท่า 3"), "192.168.10.23", None, 4, &[40, 41, 42, 43, 44, 45, 46, 47]),
        (crate::i18n::t("เครื่องขายตั๋ว 1"), "192.168.20.11", Some(1), 60 * 5 + 12, &[]),
        (crate::i18n::t("เครื่องขายตั๋ว 2"), "192.168.20.12", Some(4), 37, &[30, 31, 32]),
        (crate::i18n::t("เซิร์ฟเวอร์ฐานข้อมูล"), "192.168.30.5", Some(1), 60 * 24 * 9, &[]),
    ];
    {
        let mut s = state.lock().unwrap();
        s.cfg.hosts.clear();
        s.status.clear();
        for (i, (name, ip, rtt, since_min, fails)) in demo.iter().enumerate() {
            let id = i as u64 + 1;
            s.cfg.hosts.push(HostCfg { id, name: name.to_string(), ip: ip.to_string() });
            let offline = rtt.is_none();
            let history = (0..HISTORY_LEN).map(|k| !fails.contains(&k)).collect();
            s.status.insert(id, HostStatus {
                online: Some(!offline),
                rtt_ms: *rtt,
                via: if offline { "" } else { "ping" },
                fails: if offline { 8 } else { 0 },
                history,
                since: Some(mins(*since_min)),
                last_check: Some(now),
                checking: false,
            });
        }
        s.events.clear();
        for (m, name, ip, online) in [
            (4, crate::i18n::t("จอตารางเรือ ท่า 3"), "192.168.10.23", false),
            (37, crate::i18n::t("เครื่องขายตั๋ว 2"), "192.168.20.12", true),
            (39, crate::i18n::t("เครื่องขายตั๋ว 2"), "192.168.20.12", false),
            (60 * 5 + 12, crate::i18n::t("เครื่องขายตั๋ว 1"), "192.168.20.11", true),
        ] {
            s.events.push_back(Event { time: mins(m), name: name.into(), ip: ip.into(), online });
        }
    }
    wake();
    loop {
        state.lock().unwrap().next_check = Some(Instant::now() + Duration::from_millis(3600));
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

#[cfg(not(feature = "demo"))]
async fn run(state: Shared, wake: Arc<dyn Fn() + Send + Sync>) {
    loop {
        let (hosts, interval) = {
            let mut s = state.lock().unwrap();
            s.check_now = false;
            let hosts = s.cfg.hosts.clone();
            for h in &hosts {
                s.status.entry(h.id).or_default().checking = true;
            }
            // forget status of removed hosts
            let ids: Vec<u64> = hosts.iter().map(|h| h.id).collect();
            s.status.retain(|id, _| ids.contains(id));
            (hosts, Duration::from_secs(s.cfg.interval_secs.max(1)))
        };
        wake();

        let results = join_all(hosts.iter().map(|h| {
            let ip = h.ip.parse::<Ipv4Addr>().ok();
            async move {
                match ip {
                    Some(ip) => check(ip).await,
                    None => (false, None, ""),
                }
            }
        }))
        .await;

        let mut alert = false;
        {
            let mut s = state.lock().unwrap();
            let now = Local::now();
            for (h, (ok, rtt, via)) in hosts.iter().zip(results) {
                // host may have been edited or deleted while we were checking
                let Some(cur) = s.cfg.hosts.iter().find(|c| c.id == h.id).cloned() else { continue };
                if cur.ip != h.ip { continue; }
                let st = s.status.entry(h.id).or_default();
                st.checking = false;
                st.last_check = Some(now);
                st.history.push_back(ok);
                while st.history.len() > HISTORY_LEN { st.history.pop_front(); }
                let mut event = None;
                if ok {
                    st.fails = 0;
                    st.rtt_ms = rtt;
                    st.via = via;
                    if st.online != Some(true) {
                        if st.online == Some(false) { event = Some(true); }
                        st.online = Some(true);
                        st.since = Some(now);
                    }
                } else {
                    st.fails += 1;
                    st.rtt_ms = None;
                    if st.fails >= FAILS_FOR_OFFLINE && st.online != Some(false) {
                        let was_known = st.online.is_some();
                        st.online = Some(false);
                        st.since = Some(now);
                        if was_known { alert = true; }
                        event = Some(false);
                    }
                }
                if let Some(online) = event {
                    s.events.push_front(Event { time: now, name: cur.name.clone(), ip: cur.ip.clone(), online });
                    s.events.truncate(300);
                }
            }
            s.next_check = Some(Instant::now() + interval);
            if alert && s.cfg.sound { beep(); }
        }
        wake();

        // sleep until the next round, waking early for "check now" or config changes
        let until = Instant::now() + interval;
        while Instant::now() < until {
            tokio::time::sleep(Duration::from_millis(150)).await;
            if state.lock().unwrap().check_now { break; }
        }
    }
}
