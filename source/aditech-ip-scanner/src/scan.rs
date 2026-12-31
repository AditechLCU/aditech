#![cfg_attr(feature = "demo", allow(dead_code, unused_imports))]
//! Network scanning engine: detection (ARP asked several times + ping + TCP) and name lookup
//! (NetBIOS, mDNS, reverse DNS). Runs on its own tokio runtime and reports
//! progress through a shared `ScanState` that the GUI reads every frame.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures::future::join_all;
use tokio::net::{TcpStream, UdpSocket};
use tokio::process::Command;
use tokio::sync::Semaphore;
use tokio::time::timeout;

const TCP_PORTS: &[u16] = &[
    80, 443, 22, 445, 139, 135, 53, 8080, 8443, 554, 5000, 9100, 62078, 3389, 7000,
];
const TCP_TIMEOUT: Duration = Duration::from_millis(600);
const NAME_TIMEOUT: Duration = Duration::from_millis(1200);
const TCP_CONCURRENCY: usize = 48;
/// ARP and ping questions in flight; each one waits up to about 3 seconds.
const ASK_CONCURRENCY: usize = 128;
/// Phones and laptops on Wi-Fi sleep between beacons and miss a question asked once, so a
/// silent address is asked again: this many rounds before the scan says it is done...
const ROUNDS: u32 = 4;
/// ...and then every WATCH_EVERY for a while longer, taking addresses off the free list as devices wake up.
const WATCH_ROUNDS: u32 = 16;
const WATCH_EVERY: Duration = Duration::from_secs(15);
/// An address used within this time is not offered as free even if it is silent now.
const REMEMBER: u64 = 14 * 24 * 3600;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug)]
pub struct Host {
    pub ip: Ipv4Addr,
    pub mac: Option<String>,
    pub name: Option<String>,
    pub name_src: &'static str,
    pub found_by: Vec<&'static str>,
    pub rtt_ms: Option<u128>,
    pub is_self: bool,
    asked_name: bool,
}

impl Host {
    fn new(ip: Ipv4Addr) -> Self {
        Host { ip, mac: None, name: None, name_src: "", found_by: Vec::new(), rtt_ms: None, is_self: false, asked_name: false }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Idle,
    Probing,
    Arp,
    Names,
    Done,
}

#[derive(Clone)]
pub struct Net {
    pub base: u32,
    pub prefix: u8,
    pub local_ip: Option<Ipv4Addr>,
    pub iface: String,
}

impl Net {
    pub fn hosts(&self) -> Vec<Ipv4Addr> {
        let size: u32 = 1u32 << (32 - self.prefix as u32);
        if self.prefix >= 31 {
            return (0..size).map(|i| Ipv4Addr::from(self.base + i)).collect();
        }
        (1..size - 1).map(|i| Ipv4Addr::from(self.base + i)).collect()
    }
    pub fn contains(&self, ip: Ipv4Addr) -> bool {
        (u32::from(ip) & mask_of(self.prefix)) == self.base
    }
    /// This PC is on the range itself, so it can ask with ARP, which every device has to answer.
    pub fn direct(&self) -> bool {
        self.local_ip.is_some_and(|ip| self.contains(ip))
    }
    pub fn cidr(&self) -> String {
        format!("{}/{}", Ipv4Addr::from(self.base), self.prefix)
    }
    pub fn size(&self) -> u32 {
        1u32 << (32 - self.prefix as u32)
    }
}

pub struct ScanState {
    pub phase: Phase,
    pub done: usize,
    pub total: usize,
    pub hosts: BTreeMap<u32, Host>,
    pub net: Option<Net>,
    pub started: Option<Instant>,
    pub elapsed: Option<Duration>,
    /// silent now, but there is a reason not to call them free
    pub doubtful: BTreeMap<u32, Doubt>,
    /// how many times every silent address was asked
    pub rounds: u32,
    /// the scan is done, silent addresses are still being asked now and then
    pub watching: bool,
    /// when the silent addresses were last asked
    pub checked: Option<Instant>,
    /// goes up with every scan, so an older one stops
    pub run: u64,
}

impl Default for ScanState {
    fn default() -> Self {
        ScanState { phase: Phase::Idle, done: 0, total: 0, hosts: BTreeMap::new(), net: None, started: None, elapsed: None, doubtful: BTreeMap::new(), rounds: 0, watching: false, checked: None, run: 0 }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Doubt {
    /// a device used it lately: unix time, MAC, name
    Seen(u64, String, String),
    /// the router (or a repeater) answers for every address, so ARP proves nothing
    /// its MAC
    Proxy(String),
}

pub type Shared = Arc<Mutex<ScanState>>;

// ---------------------------------------------------------------------------
// Network range
// ---------------------------------------------------------------------------

pub fn mask_of(prefix: u8) -> u32 {
    if prefix == 0 { 0 } else { u32::MAX << (32 - prefix as u32) }
}

pub fn parse_cidr(s: &str) -> Option<(Ipv4Addr, u8)> {
    let s = s.trim();
    let (ip, p) = match s.split_once('/') {
        Some((ip, p)) => (ip.trim(), p.trim().parse::<u8>().ok()?),
        None => (s, 24),
    };
    let ip: Ipv4Addr = ip.parse().ok()?;
    if p > 32 { return None; }
    Some((ip, p))
}

fn is_private(ip: &Ipv4Addr) -> bool {
    ip.is_private() || (ip.octets()[0] == 100 && (ip.octets()[1] & 0xC0) == 64)
}

/// Every IPv4 network of this PC, the most likely one first (a PC can be on LAN and Wi-Fi at once).
fn scored_networks() -> Vec<(i32, Net)> {
    let mut all: Vec<(i32, Net)> = Vec::new();
    for iface in if_addrs::get_if_addrs().unwrap_or_default() {
        if iface.is_loopback() { continue; }
        if let if_addrs::IfAddr::V4(v4) = &iface.addr {
            let ip = v4.ip;
            if ip.is_link_local() || ip.is_unspecified() { continue; }
            let prefix = u32::from(v4.netmask).count_ones() as u8;
            let lname = iface.name.to_lowercase();
            let mut score = if is_private(&ip) { 10 } else { 0 };
            for bad in ["vbox", "vmware", "virtual", "docker", "veth", "br-", "tun", "tap", "wsl", "hyper-v", "zerotier", "tailscale", "utun", "vethernet"] {
                if lname.contains(bad) { score -= 8; }
            }
            if ip.octets()[0] == 192 && ip.octets()[1] == 168 { score += 2; }
            all.push((score, Net { base: u32::from(ip) & mask_of(prefix), prefix, local_ip: Some(ip), iface: iface.name.clone() }));
        }
    }
    all.sort_by_key(|(s, _)| -s);
    all
}

/// The networks worth offering: virtual cards are left out unless there is nothing else
/// (with a Hyper-V switch the real network is on a virtual card).
pub fn list_networks() -> Vec<Net> {
    let all = scored_networks();
    let real: Vec<Net> = all.iter().filter(|(s, _)| *s >= 0).map(|(_, n)| n.clone()).collect();
    if real.is_empty() { all.into_iter().map(|(_, n)| n).collect() } else { real }
}

pub fn detect_network() -> Option<Net> {
    list_networks().into_iter().next()
}

/// Turn a user range into a scannable Net (clamped to at most /22 = 1022 hosts).
pub fn make_net(range: &str) -> Result<Net, String> {
    let detected = detect_network();
    let mut net = if range.trim().is_empty() {
        detected.ok_or("Could not detect a network adapter")?
    } else {
        let (ip, p) = parse_cidr(range).ok_or("Invalid range (example: 192.168.1.0/24)")?;
        // the card that is on this range, not just the first card of the PC
        let on = scored_networks().into_iter().map(|(_, n)| n).find(|d| d.contains(ip));
        let iface = on.as_ref().map(|d| d.iface.clone()).unwrap_or_else(|| "-".into());
        Net { base: u32::from(ip) & mask_of(p), prefix: p, local_ip: on.or(detected).and_then(|d| d.local_ip), iface }
    };
    if net.prefix < 22 {
        let center = net.local_ip.filter(|ip| net.contains(*ip)).map(u32::from).unwrap_or(net.base);
        net.prefix = 24;
        net.base = center & mask_of(24);
    }
    Ok(net)
}

// ---------------------------------------------------------------------------
// Probing
// ---------------------------------------------------------------------------

#[cfg(target_os = "windows")]
mod win {
    use std::net::Ipv4Addr;
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::NetworkManagement::IpHelper::{IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho, SendARP, ICMP_ECHO_REPLY};

    /// Windows wants addresses as they are on the wire.
    fn raw(ip: Ipv4Addr) -> u32 {
        u32::from_ne_bytes(ip.octets())
    }

    /// Asks "who has this address?" on the network card that owns `from`. Blocks up to about 3 seconds.
    pub fn arp(ip: Ipv4Addr, from: Ipv4Addr) -> Option<[u8; 6]> {
        let (mut mac, mut len) = ([0u8; 8], 6u32);
        // SAFETY: the buffer holds 8 bytes and `len` says 6
        let r = unsafe { SendARP(raw(ip), raw(from), mac.as_mut_ptr().cast(), &mut len) };
        (r == 0 && len == 6).then(|| [mac[0], mac[1], mac[2], mac[3], mac[4], mac[5]])
    }

    /// Ok(Some(ms)) answered, Ok(None) silent, Err(()) this way of asking is not available.
    pub fn ping(ip: Ipv4Addr, wait_ms: u32) -> Result<Option<u128>, ()> {
        // SAFETY: the reply buffer is larger than one reply plus the data sent, and 8-byte aligned
        unsafe {
            let h = IcmpCreateFile();
            if h == INVALID_HANDLE_VALUE { return Err(()); }
            let data = *b"aditech-ip-scan!";
            let mut buf = [0u64; 32];
            let n = IcmpSendEcho(h, raw(ip), data.as_ptr().cast(), data.len() as u16, std::ptr::null(), buf.as_mut_ptr().cast(), std::mem::size_of_val(&buf) as u32, wait_ms);
            let reply = &*(buf.as_ptr() as *const ICMP_ECHO_REPLY);
            let ok = n > 0 && reply.Status == 0 && reply.Address == raw(ip);
            let ms = reply.RoundTripTime as u128;
            IcmpCloseHandle(h);
            Ok(ok.then_some(ms))
        }
    }
}

async fn ping(ip: Ipv4Addr) -> Option<u128> {
    #[cfg(target_os = "windows")]
    {
        // the second, longer wait is for devices that have to wake up first
        let r = tokio::task::spawn_blocking(move || match win::ping(ip, 800) {
            Ok(None) => win::ping(ip, 1500),
            r => r,
        });
        if let Ok(Ok(r)) = r.await { return r; }
    }
    ping_command(ip).await
}

async fn ping_command(ip: Ipv4Addr) -> Option<u128> {
    let ip_s = ip.to_string();
    let mut cmd = Command::new("ping");
    #[cfg(target_os = "windows")]
    {
        cmd.args(["-n", "1", "-w", "800", &ip_s]);
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(target_os = "macos")]
    cmd.args(["-c", "1", "-W", "800", &ip_s]);
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    cmd.args(["-c", "1", "-W", "1", &ip_s]);

    cmd.stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    let start = Instant::now();
    let out = timeout(Duration::from_secs(3), cmd.output()).await.ok()?.ok()?;
    let text = String::from_utf8_lossy(&out.stdout).to_lowercase();
    if text.contains("ttl=") { Some(start.elapsed().as_millis()) } else { None }
}

/// The MAC of the device that owns this address, if one answers. Works only on our own network.
#[cfg(target_os = "windows")]
async fn ask_arp(ip: Ipv4Addr, from: Ipv4Addr) -> Option<String> {
    let m = tokio::task::spawn_blocking(move || win::arp(ip, from)).await.ok()??;
    normalize_mac(&m.map(|b| format!("{b:02X}")).join(":"))
}

/// Elsewhere: any packet makes the system ask; then look in its table.
#[cfg(not(target_os = "windows"))]
async fn ask_arp(ip: Ipv4Addr, from: Ipv4Addr) -> Option<String> {
    let sock = UdpSocket::bind((from, 0)).await.ok()?;
    let _ = sock.send_to(&[0], (ip, 9)).await;
    for _ in 0..8 {
        tokio::time::sleep(Duration::from_millis(400)).await;
        if let Some(m) = read_arp_table().await.remove(&ip) { return Some(m); }
    }
    None
}

async fn tcp_probe(ip: Ipv4Addr) -> bool {
    let tries = TCP_PORTS.iter().map(|&port| async move {
        let addr = SocketAddr::new(IpAddr::V4(ip), port);
        match timeout(TCP_TIMEOUT, TcpStream::connect(addr)).await {
            Ok(Ok(_)) => true,
            Ok(Err(e)) => e.kind() == ErrorKind::ConnectionRefused,
            Err(_) => false,
        }
    });
    join_all(tries).await.into_iter().any(|b| b)
}

// ---------------------------------------------------------------------------
// ARP table
// ---------------------------------------------------------------------------

fn normalize_mac(s: &str) -> Option<String> {
    let parts: Vec<&str> = s.split(|c| c == ':' || c == '-').collect();
    if parts.len() != 6 { return None; }
    let mut out = Vec::with_capacity(6);
    for p in parts {
        out.push(format!("{:02X}", u8::from_str_radix(p, 16).ok()?));
    }
    let mac = out.join(":");
    if mac == "00:00:00:00:00:00" || mac == "FF:FF:FF:FF:FF:FF" || mac.starts_with("01:00:5E") || mac.starts_with("33:33") {
        return None;
    }
    Some(mac)
}

fn parse_arp_text(text: &str) -> HashMap<Ipv4Addr, String> {
    let mut map = HashMap::new();
    for line in text.lines() {
        let (mut ip, mut mac) = (None, None);
        for tok in line.split_whitespace() {
            let t = tok.trim_matches(|c| c == '(' || c == ')');
            if ip.is_none() {
                if let Ok(a) = t.parse::<Ipv4Addr>() { ip = Some(a); continue; }
            }
            if mac.is_none() {
                if let Some(m) = normalize_mac(t) { mac = Some(m); }
            }
        }
        if let (Some(i), Some(m)) = (ip, mac) { map.insert(i, m); }
    }
    map
}

async fn read_arp_table() -> HashMap<Ipv4Addr, String> {
    #[cfg(target_os = "linux")]
    {
        if let Ok(text) = tokio::fs::read_to_string("/proc/net/arp").await {
            let mut map = HashMap::new();
            for line in text.lines().skip(1) {
                let cols: Vec<&str> = line.split_whitespace().collect();
                if cols.len() >= 4 && cols[2] != "0x0" {
                    if let (Ok(ip), Some(mac)) = (cols[0].parse(), normalize_mac(cols[3])) {
                        map.insert(ip, mac);
                    }
                }
            }
            return map;
        }
    }
    let mut cmd = Command::new("arp");
    #[cfg(target_os = "windows")]
    {
        cmd.arg("-a");
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(target_os = "windows"))]
    cmd.arg("-an");
    match cmd.output().await {
        Ok(out) => parse_arp_text(&String::from_utf8_lossy(&out.stdout)),
        Err(_) => HashMap::new(),
    }
}

// ---------------------------------------------------------------------------
// Names
// ---------------------------------------------------------------------------

async fn netbios_name(ip: Ipv4Addr) -> Option<String> {
    let mut q = vec![0x13, 0x37, 0x00, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0, 0x20];
    q.extend_from_slice(b"CK");
    q.extend(std::iter::repeat(b'A').take(30));
    q.extend_from_slice(&[0x00, 0x00, 0x21, 0x00, 0x01]);

    let sock = UdpSocket::bind("0.0.0.0:0").await.ok()?;
    sock.send_to(&q, (ip, 137)).await.ok()?;
    let mut buf = [0u8; 1024];
    let (n, _) = timeout(NAME_TIMEOUT, sock.recv_from(&mut buf)).await.ok()?.ok()?;
    let b = &buf[..n];
    let mut off = skip_dns_name(b, 12)? + 10;
    let count = *b.get(off)? as usize;
    off += 1;
    for i in 0..count {
        let e = off + i * 18;
        let entry = b.get(e..e + 18)?;
        let flags = u16::from_be_bytes([entry[16], entry[17]]);
        if entry[15] == 0x00 && flags & 0x8000 == 0 {
            let name = String::from_utf8_lossy(&entry[..15]).trim().to_string();
            if !name.is_empty() { return Some(name); }
        }
    }
    None
}

async fn mdns_name(ip: Ipv4Addr) -> Option<String> {
    let o = ip.octets();
    let rev = format!("{}.{}.{}.{}.in-addr.arpa", o[3], o[2], o[1], o[0]);
    let mut q = vec![0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0];
    for label in rev.split('.') {
        q.push(label.len() as u8);
        q.extend_from_slice(label.as_bytes());
    }
    q.extend_from_slice(&[0x00, 0x00, 0x0C, 0x00, 0x01]);

    let sock = UdpSocket::bind("0.0.0.0:0").await.ok()?;
    sock.send_to(&q, (ip, 5353)).await.ok()?;
    let mut buf = [0u8; 2048];
    let (n, _) = timeout(NAME_TIMEOUT, sock.recv_from(&mut buf)).await.ok()?.ok()?;
    let b = &buf[..n];
    if b.len() < 12 { return None; }
    let qd = u16::from_be_bytes([b[4], b[5]]) as usize;
    let an = u16::from_be_bytes([b[6], b[7]]) as usize;
    let mut off = 12;
    for _ in 0..qd { off = skip_dns_name(b, off)? + 4; }
    for _ in 0..an {
        off = skip_dns_name(b, off)?;
        let rtype = u16::from_be_bytes([*b.get(off)?, *b.get(off + 1)?]);
        let rdlen = u16::from_be_bytes([*b.get(off + 8)?, *b.get(off + 9)?]) as usize;
        let rdata = off + 10;
        if rtype == 12 {
            let name = read_dns_name(b, rdata)?;
            let name = name.trim_end_matches('.').trim_end_matches(".local").to_string();
            if !name.is_empty() { return Some(name); }
        }
        off = rdata + rdlen;
    }
    None
}

fn skip_dns_name(b: &[u8], mut off: usize) -> Option<usize> {
    loop {
        let len = *b.get(off)?;
        if len == 0 { return Some(off + 1); }
        if len & 0xC0 == 0xC0 { return Some(off + 2); }
        off += 1 + len as usize;
    }
}

fn read_dns_name(b: &[u8], mut off: usize) -> Option<String> {
    let mut labels = Vec::new();
    let mut jumps = 0;
    loop {
        let len = *b.get(off)?;
        if len == 0 { break; }
        if len & 0xC0 == 0xC0 {
            jumps += 1;
            if jumps > 10 { return None; }
            off = (((len & 0x3F) as usize) << 8) | *b.get(off + 1)? as usize;
            continue;
        }
        let s = b.get(off + 1..off + 1 + len as usize)?;
        labels.push(String::from_utf8_lossy(s).to_string());
        off += 1 + len as usize;
    }
    Some(labels.join("."))
}

async fn reverse_dns(ip: Ipv4Addr) -> Option<String> {
    let task = tokio::task::spawn_blocking(move || dns_lookup::lookup_addr(&IpAddr::V4(ip)).ok());
    let name = timeout(Duration::from_secs(3), task).await.ok()?.ok()??;
    if name.parse::<Ipv4Addr>().is_ok() || name.is_empty() { None } else { Some(name) }
}

async fn resolve_name(ip: Ipv4Addr) -> (Option<String>, &'static str) {
    let (nb, md, rd) = tokio::join!(netbios_name(ip), mdns_name(ip), reverse_dns(ip));
    if let Some(n) = nb { return (Some(n), "NetBIOS"); }
    if let Some(n) = md { return (Some(n), "mDNS"); }
    if let Some(n) = rd { return (Some(n), "DNS"); }
    (None, "")
}

// ---------------------------------------------------------------------------
// Full scan
// ---------------------------------------------------------------------------

/// Run a whole scan in a background thread; `on_update` is called whenever state changes
/// (used to wake the GUI).
pub fn spawn_scan(net: Net, state: Shared, on_update: impl Fn() + Send + Sync + 'static) {
    std::thread::spawn(move || {
        // SendARP and IcmpSendEcho block a thread each
        let rt = tokio::runtime::Builder::new_multi_thread().max_blocking_threads(ASK_CONCURRENCY * 2 + 32).enable_all().build().expect("tokio runtime");
        rt.block_on(run_scan(net, state, Arc::new(on_update)));
    });
}

#[cfg(feature = "demo")]
async fn run_scan(_net: Net, state: Shared, wake: Arc<dyn Fn() + Send + Sync>) {
    // sample data for website screenshots only (never in release builds)
    let net = Net { base: u32::from(Ipv4Addr::new(192, 168, 1, 0)), prefix: 24, local_ip: Some(Ipv4Addr::new(192, 168, 1, 34)), iface: "Wi-Fi".into() };
    let demo: &[(u8, &str, &str, &'static str, Option<u128>)] = &[
        (1, "TP-Link Archer AX55", "98:DA:C4:12:7E:01", "DNS", Some(2)),
        (12, "LIVINGROOM-TV", "A8:23:FE:4B:90:1C", "mDNS", Some(8)),
        (21, "Nong-iPhone", "F2:41:8C:22:A7:5E", "mDNS", None),
        (34, "ADITECH-PC", "4C:CC:6A:90:12:3B", "local", Some(0)),
        (35, "MacBook-Air", "3C:22:FB:71:0D:9A", "mDNS", Some(4)),
        (48, "NAS-SYNOLOGY", "00:11:32:AF:4D:20", "NetBIOS", Some(1)),
        (52, "Galaxy-S24", "B6:9E:2D:51:C3:08", "DNS", Some(37)),
        (77, "EPSON-L3250", "64:EB:8C:3A:51:DD", "mDNS", Some(12)),
        (90, "", "D8:F1:5B:0C:66:A2", "", None),
        (101, "OFFICE-LAPTOP", "70:A6:CC:18:42:9F", "NetBIOS", Some(3)),
        (150, "Chromecast", "F4:F5:D8:2A:11:7B", "mDNS", Some(15)),
        (201, "CCTV-NVR", "BC:32:5F:99:A0:04", "DNS", Some(2)),
    ];
    {
        let mut s = state.lock().unwrap();
        *s = ScanState { rounds: ROUNDS, watching: true, checked: Some(Instant::now()), phase: Phase::Done, total: 254, done: 254, net: Some(net), started: Some(Instant::now()), elapsed: Some(Duration::from_millis(29400)), ..Default::default() };
        for (o, name, mac, src, rtt) in demo {
            let ip = Ipv4Addr::new(192, 168, 1, *o);
            let mut h = Host::new(ip);
            h.name = if name.is_empty() { None } else { Some(name.to_string()) };
            h.mac = Some(mac.to_string());
            h.name_src = src;
            h.rtt_ms = *rtt;
            h.is_self = *o == 34;
            h.found_by = vec!["ping", "arp"];
            s.hosts.insert(u32::from(ip), h);
        }
    }
    state.lock().unwrap().doubtful = [(60u32, "Mom-iPhone", "DE:41:8C:22:A7:11", 7200u64), (61, "", "8A:9E:2D:51:C3:42", 93600)].iter()
        .map(|(o, n, m, ago)| (u32::from(Ipv4Addr::new(192, 168, 1, 0)) + o, Doubt::Seen(now() - ago, m.to_string(), n.to_string()))).collect();
    wake();
}

#[cfg(not(feature = "demo"))]
async fn run_scan(net: Net, state: Shared, wake: Arc<dyn Fn() + Send + Sync>) {
    let my_name = dns_lookup::get_hostname().unwrap_or_default();
    let run = {
        let mut s = state.lock().unwrap();
        let run = s.run + 1;
        *s = ScanState { run, phase: Phase::Probing, total: net.hosts().len(), net: Some(net.clone()), started: Some(Instant::now()), ..Default::default() };
        if let Some(me) = net.local_ip.filter(|ip| net.contains(*ip)) {
            let mut h = Host::new(me);
            h.is_self = true;
            h.found_by.push("self");
            if !my_name.is_empty() { h.name = Some(my_name.clone()); h.name_src = "local"; }
            s.hosts.insert(u32::from(me), h);
        }
        run
    };
    wake();
    let job = Job { net, state, wake, run, old: Arc::new(load_seen()) };

    job.round(true).await;
    job.set_phase(Phase::Names);
    job.names().await;
    // The devices that were awake are on the screen with their names. Now look for the sleeping ones.
    for _ in 1..ROUNDS {
        if !job.set_phase(Phase::Arp) { return; }
        job.round(false).await;
        job.names().await;
    }
    {
        let mut s = job.state.lock().unwrap();
        if s.run != run { return; }
        s.phase = Phase::Done;
        s.watching = true;
        s.elapsed = s.started.map(|t| t.elapsed());
    }
    job.remember();
    (job.wake)();

    for _ in 0..WATCH_ROUNDS {
        tokio::time::sleep(WATCH_EVERY).await;
        if !job.current() { return; }
        job.round(false).await;
        job.names().await;
        job.remember();
    }
    let mut s = job.state.lock().unwrap();
    if s.run == run { s.watching = false; }
    drop(s);
    (job.wake)();
}

#[derive(Clone)]
struct Job {
    net: Net,
    state: Shared,
    wake: Arc<dyn Fn() + Send + Sync>,
    run: u64,
    old: Arc<Vec<Seen>>,
}

#[cfg_attr(feature = "demo", allow(dead_code))]
impl Job {
    fn current(&self) -> bool {
        self.state.lock().unwrap().run == self.run
    }

    /// false = a newer scan has started
    fn set_phase(&self, p: Phase) -> bool {
        let mut s = self.state.lock().unwrap();
        if s.run != self.run { return false; }
        s.phase = p;
        drop(s);
        (self.wake)();
        true
    }

    fn found(&self, ip: Ipv4Addr, by: &'static str, mac: Option<String>, rtt: Option<u128>) {
        let mut s = self.state.lock().unwrap();
        if s.run != self.run { return; }
        if by == "arp" && matches!(s.doubtful.get(&u32::from(ip)), Some(Doubt::Proxy(m)) if Some(m) == mac.as_ref()) { return; }
        s.doubtful.remove(&u32::from(ip));
        let h = s.hosts.entry(u32::from(ip)).or_insert_with(|| Host::new(ip));
        if !h.found_by.contains(&by) { h.found_by.push(by); }
        h.found_by.retain(|f| *f != "self");
        if mac.is_some() { h.mac = mac; }
        if rtt.is_some() { h.rtt_ms = rtt; }
        drop(s);
        (self.wake)();
    }

    /// Asks every address that has not answered yet, once.
    async fn round(&self, first: bool) {
        let silent: Vec<Ipv4Addr> = {
            let s = self.state.lock().unwrap();
            self.net.hosts().into_iter().filter(|ip| !s.hosts.get(&u32::from(*ip)).is_some_and(|h| !h.is_self || !first)).collect()
        };
        let from = self.net.local_ip.filter(|_| self.net.direct());
        let (ask, tcp) = (Arc::new(Semaphore::new(ASK_CONCURRENCY)), Arc::new(Semaphore::new(TCP_CONCURRENCY)));
        let tasks = silent.into_iter().map(|ip| {
            let (job, ask, tcp) = (self.clone(), ask.clone(), tcp.clone());
            tokio::spawn(async move {
                let mut hit = false;
                {
                    let Ok(_permit) = ask.acquire().await else { return };
                    if !job.current() { return; }
                    let arp = async {
                        let mac = match from { Some(me) if me != ip => ask_arp(ip, me).await, _ => None };
                        if mac.is_some() { job.found(ip, "arp", mac, None); return true; }
                        false
                    };
                    let png = async {
                        let rtt = ping(ip).await;
                        if rtt.is_some() { job.found(ip, "ping", None, rtt); }
                        rtt.is_some()
                    };
                    let (a, p) = tokio::join!(arp, png);
                    hit |= a | p;
                }
                // some devices answer neither, but refuse a connection
                if !hit && (first || from.is_none()) {
                    let Ok(_permit) = tcp.acquire().await else { return };
                    if job.current() && tcp_probe(ip).await { job.found(ip, "tcp", None, None); }
                }
                if first {
                    let mut s = job.state.lock().unwrap();
                    if s.run == job.run { s.done += 1; }
                    drop(s);
                    (job.wake)();
                }
            })
        });
        join_all(tasks).await;

        // late answers end up in the system's own table
        if from.is_some() {
            for (ip, mac) in read_arp_table().await {
                let edge = self.net.prefix < 31 && (u32::from(ip) == self.net.base || u32::from(ip) == self.net.base + self.net.size() - 1);
                if self.net.contains(ip) && !edge { self.found(ip, "arp", Some(mac), None); }
            }
        }
        let mut s = self.state.lock().unwrap();
        if s.run != self.run { return; }
        s.rounds += 1;
        s.checked = Some(Instant::now());
        sort_out(&mut s, &self.net, &self.old);
        drop(s);
        (self.wake)();
    }

    /// Looks up the devices that have no name yet.
    async fn names(&self) {
        let ips: Vec<Ipv4Addr> = self.state.lock().unwrap().hosts.values_mut().filter(|h| h.name.is_none() && !h.asked_name).map(|h| { h.asked_name = true; h.ip }).collect();
        let tasks = ips.into_iter().map(|ip| {
            let job = self.clone();
            tokio::spawn(async move {
                let (Some(n), src) = resolve_name(ip).await else { return };
                let mut s = job.state.lock().unwrap();
                if s.run != job.run { return; }
                if let Some(h) = s.hosts.get_mut(&u32::from(ip)) {
                    h.name = Some(n);
                    h.name_src = src;
                }
                drop(s);
                (job.wake)();
            })
        });
        join_all(tasks).await;
    }

    fn remember(&self) {
        let s = self.state.lock().unwrap();
        if s.run != self.run { return; }
        let key = net_key(&self.net, &s.hosts);
        let t = now();
        let fresh: Vec<Seen> = s.hosts.values().filter(|h| !h.is_self).map(|h| Seen { net: key.clone(), ip: h.ip, mac: h.mac.clone().unwrap_or_default(), name: h.name.clone().unwrap_or_default(), time: t }).collect();
        drop(s);
        save_seen(merge_seen(load_seen(), fresh, t));
    }
}

/// Decides which silent addresses must not be called free.
fn sort_out(s: &mut ScanState, net: &Net, old: &[Seen]) {
    // A router or repeater with proxy ARP answers for addresses nobody uses.
    let mut per_mac: HashMap<&str, usize> = HashMap::new();
    for m in s.hosts.values().filter_map(|h| h.mac.as_deref()) { *per_mac.entry(m).or_default() += 1; }
    let many = (net.hosts().len() / 4).max(16);
    let proxy: HashSet<String> = per_mac.into_iter().filter(|(_, n)| *n > many).map(|(m, _)| m.to_string()).collect();
    if !proxy.is_empty() {
        let only_arp: Vec<u32> = s.hosts.iter().filter(|(k, h)| **k != net.base + 1 && !h.is_self && h.found_by == ["arp"] && h.mac.as_ref().is_some_and(|m| proxy.contains(m))).map(|(k, _)| *k).collect();
        for k in only_arp {
            let mac = s.hosts.remove(&k).and_then(|h| h.mac).unwrap_or_default();
            s.doubtful.insert(k, Doubt::Proxy(mac));
        }
    }
    let (key, t) = (net_key(net, &s.hosts), now());
    for o in old.iter().filter(|o| o.net == key && net.contains(o.ip) && t.saturating_sub(o.time) < REMEMBER) {
        let k = u32::from(o.ip);
        if !s.hosts.contains_key(&k) { s.doubtful.insert(k, Doubt::Seen(o.time, o.mac.clone(), o.name.clone())); }
    }
}

// ---------------------------------------------------------------------------
// Addresses seen in earlier scans (kept on this PC only)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
struct Seen {
    net: String,
    ip: Ipv4Addr,
    mac: String,
    name: String,
    time: u64,
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// 192.168.1.0/24 is a different network at home and at work: the router's MAC tells them apart.
fn net_key(net: &Net, hosts: &BTreeMap<u32, Host>) -> String {
    let last = net.base + net.size() - 1;
    let router = [net.base + 1, last.saturating_sub(1)].iter().find_map(|k| hosts.get(k).filter(|h| !h.is_self).and_then(|h| h.mac.clone()));
    format!("{} {}", net.cidr(), router.unwrap_or("-".into()))
}

fn seen_file() -> Option<PathBuf> {
    let dir = std::env::var_os("APPDATA").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(dir.join("Aditech").join("IP Scanner").join("seen.tsv"))
}

fn parse_seen(text: &str) -> Vec<Seen> {
    text.lines().filter_map(|l| {
        let c: Vec<&str> = l.split('\t').collect();
        let [net, ip, mac, name, time] = c[..] else { return None };
        Some(Seen { net: net.into(), ip: ip.parse().ok()?, mac: mac.into(), name: name.into(), time: time.parse().ok()? })
    }).collect()
}

fn load_seen() -> Vec<Seen> {
    seen_file().and_then(|f| std::fs::read_to_string(f).ok()).map(|t| parse_seen(&t)).unwrap_or_default()
}

fn merge_seen(old: Vec<Seen>, fresh: Vec<Seen>, t: u64) -> Vec<Seen> {
    let have: HashSet<(String, Ipv4Addr)> = fresh.iter().map(|s| (s.net.clone(), s.ip)).collect();
    let mut all: Vec<Seen> = old.into_iter().filter(|s| t.saturating_sub(s.time) < REMEMBER && !have.contains(&(s.net.clone(), s.ip))).collect();
    all.extend(fresh);
    all
}

fn save_seen(all: Vec<Seen>) {
    let Some(f) = seen_file() else { return };
    let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ");
    let text: String = all.iter().map(|s| format!("{}\t{}\t{}\t{}\t{}\n", s.net, s.ip, s.mac, clean(&s.name), s.time)).collect();
    if let Some(d) = f.parent() { let _ = std::fs::create_dir_all(d); }
    let tmp = f.with_extension("tmp");
    if std::fs::write(&tmp, text).is_ok() { let _ = std::fs::rename(&tmp, &f); }
}

/// Forgets every address remembered from earlier scans.
pub fn forget(state: &Shared) {
    if let Some(f) = seen_file() { let _ = std::fs::remove_file(f); }
    state.lock().unwrap().doubtful.retain(|_, d| matches!(d, Doubt::Proxy(_)));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net() -> Net {
        Net { base: u32::from(Ipv4Addr::new(192, 168, 1, 0)), prefix: 24, local_ip: Some(Ipv4Addr::new(192, 168, 1, 5)), iface: "x".into() }
    }
    fn host(o: u8, mac: &str, by: &'static str) -> (u32, Host) {
        let ip = Ipv4Addr::new(192, 168, 1, o);
        let mut h = Host::new(ip);
        h.mac = Some(mac.into());
        h.found_by.push(by);
        (u32::from(ip), h)
    }

    #[test]
    fn a_router_that_answers_for_everyone_proves_nothing() {
        let mut s = ScanState::default();
        for o in 1..200 { let (k, h) = host(o, "AA:AA:AA:AA:AA:AA", if o == 1 { "ping" } else { "arp" }); s.hosts.insert(k, h); }
        let (k, h) = host(220, "BB:AA:AA:AA:AA:AA", "arp");
        s.hosts.insert(k, h);
        sort_out(&mut s, &net(), &[]);
        assert_eq!(s.hosts.len(), 2);
        assert_eq!(s.doubtful.len(), 198);
    }

    #[test]
    fn a_repeater_with_a_few_devices_behind_it_is_believed() {
        let mut s = ScanState::default();
        for o in 1..12 { let (k, h) = host(o, "AA:AA:AA:AA:AA:AA", "arp"); s.hosts.insert(k, h); }
        sort_out(&mut s, &net(), &[]);
        assert_eq!((s.hosts.len(), s.doubtful.len()), (11, 0));
    }

    #[test]
    fn an_address_used_lately_is_not_free() {
        let mut s = ScanState::default();
        let (k, h) = host(1, "AA:AA:AA:AA:AA:AA", "ping");
        s.hosts.insert(k, h);
        let key = net_key(&net(), &s.hosts);
        let seen = |o: u8, net: &str, ago: u64| Seen { net: net.into(), ip: Ipv4Addr::new(192, 168, 1, o), mac: "M".into(), name: "N".into(), time: now() - ago };
        let old = [seen(9, &key, 100), seen(10, "192.168.1.0/24 other router", 100), seen(11, &key, REMEMBER + 5), seen(1, &key, 5)];
        sort_out(&mut s, &net(), &old);
        assert_eq!(s.doubtful.keys().map(|k| Ipv4Addr::from(*k).octets()[3]).collect::<Vec<_>>(), [9]);
        // what is written can be read back, and a new sighting replaces the old one
        let all = merge_seen(old.to_vec(), vec![seen(9, &key, 0)], now());
        assert_eq!(all.iter().filter(|s| s.ip.octets()[3] == 9).count(), 1);
        assert!(!all.iter().any(|s| s.ip.octets()[3] == 11));
        let text = format!("{key}\t192.168.1.9\tM\tN\t5\nbroken line\n");
        assert_eq!(parse_seen(&text), [Seen { net: key, ip: Ipv4Addr::new(192, 168, 1, 9), mac: "M".into(), name: "N".into(), time: 5 }]);
    }
}
