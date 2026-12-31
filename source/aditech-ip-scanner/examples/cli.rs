//! Scans without a window and prints what is used, uncertain and free (for tests-lan/fake_lan.py).
#[allow(dead_code)]
#[path = "../src/scan.rs"]
mod scan;
use std::{sync::{Arc, Mutex}, time::{Duration, Instant}};
fn main() {
    let mut net = scan::make_net(&std::env::args().nth(1).unwrap_or_default()).unwrap();
    if let Some(ip) = std::env::args().nth(3).and_then(|s| s.parse().ok()) { net.local_ip = Some(ip); }
    println!("cards {:?}", if_addrs::get_if_addrs().map(|v| v.iter().map(|i| format!("{} {}", i.name, i.ip())).collect::<Vec<_>>()));
    for n in scan::list_networks() { println!("card {} {} {:?} direct {}", n.iface, n.cidr(), n.local_ip, n.direct()); }
    let st: scan::Shared = Arc::new(Mutex::new(scan::ScanState::default()));
    let t = Instant::now();
    scan::spawn_scan(net, st.clone(), || {});
    let mut last = String::new();
    let end: u64 = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(20);
    while t.elapsed() < Duration::from_secs(end) {
        std::thread::sleep(Duration::from_millis(200));
        let s = st.lock().unwrap();
        let l = format!("{:?} used: {:?}", s.phase, s.hosts.values().map(|h| h.ip.octets()[3]).collect::<Vec<_>>());
        let l = format!("{l} doubtful {}", s.doubtful.len());
        if l != last { println!("{:5.1}s {l}", t.elapsed().as_secs_f32()); last = l; }
    }
}
