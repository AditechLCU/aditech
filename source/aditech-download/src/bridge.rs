//! The door for the browser extension and for a second start of the program: a tiny HTTP server that
//! only this computer can reach. It answers our extension (its `Origin` cannot be faked by a web page)
//! and callers that know the secret kept in the user's own settings folder.

use crate::core::New;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::mpsc::Sender;
use std::time::Duration;

pub const PORTS: [u16; 3] = [47811, 47812, 47813];
/// Follows from the "key" in extension/manifest.json.
pub const EXTENSION: &str = include_str!("../extension-id.txt");

pub enum Call { Add(Vec<New>), Show(Vec<String>), Seen }

#[derive(Serialize, Deserialize)]
struct Where { port: u16, token: String }

/// Takes the port at the very start, so a second start finds this one even while its window is opening.
pub fn listen(home: &Path, token: &str, patient: bool) -> Option<TcpListener> {
    let take = || PORTS.iter().find_map(|p| Some((TcpListener::bind((Ipv4Addr::LOCALHOST, *p)).ok()?, *p)));
    // the program that started this one may still be ending
    if patient { std::thread::sleep(Duration::from_millis(700)); }
    let (l, port) = take()?;
    let _ = std::fs::write(home.join("bridge.json"), serde_json::to_vec(&Where { port, token: token.into() }).ok()?);
    Some(l)
}

pub fn serve(l: TcpListener, token: String, tx: Sender<Call>, wake: impl Fn() + Send + Sync + Clone + 'static) {
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let (tx, token, wake) = (tx.clone(), token.clone(), wake.clone());
            std::thread::spawn(move || { if answer(s, &token, &tx).is_some() { wake(); } });
        }
    });
}

fn answer(mut s: TcpStream, token: &str, tx: &Sender<Call>) -> Option<()> {
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(5)));
    let (head, body) = read(&mut s)?;
    let mut lines = head.lines();
    let first = lines.next()?.to_string();
    let get = |k: &str| head.lines().skip(1).find_map(|l| { let (a, b) = l.split_once(':')?; a.eq_ignore_ascii_case(k).then(|| b.trim().to_string()) });
    let origin = get("origin").unwrap_or_default();
    let ext = origin == format!("chrome-extension://{}", EXTENSION.trim());
    let own = get("x-aditech-token").is_some_and(|t| t == token);
    let mut say = |code: &str, text: &str| {
        let cors = if ext { format!("Access-Control-Allow-Origin: {origin}\r\nAccess-Control-Allow-Headers: content-type\r\nAccess-Control-Allow-Private-Network: true\r\n") } else { String::new() };
        let _ = write!(s, "HTTP/1.1 {code}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{cors}Connection: close\r\n\r\n{text}", text.len());
    };
    if !ext && !own { say("403 Forbidden", "{}"); return None; }
    let ok = format!("{{\"app\":\"aditech-download\",\"version\":\"{}\"}}", env!("ADITECH_VERSION"));
    let path = first.split(' ').nth(1)?;
    let call = match (first.split(' ').next()?, path) {
        ("OPTIONS", _) => { say("204 No Content", ""); return None; }
        ("POST", "/ping") => Call::Seen,
        ("POST", "/add") => match serde_json::from_slice::<Vec<New>>(&body) {
            Ok(v) if !v.is_empty() && v.len() <= 2000 => Call::Add(v),
            _ => { say("400 Bad Request", "{}"); return None; }
        },
        ("POST", "/show") if own => Call::Show(serde_json::from_slice(&body).unwrap_or_default()),
        _ => { say("404 Not Found", "{}"); return None; }
    };
    let sent = tx.send(call).is_ok();
    say(if sent { "200 OK" } else { "503 Service Unavailable" }, &ok);
    sent.then_some(())
}

fn read(s: &mut TcpStream) -> Option<(String, Vec<u8>)> {
    let mut b = Vec::new();
    let mut buf = [0u8; 8192];
    let end = loop {
        if let Some(i) = b.windows(4).position(|w| w == b"\r\n\r\n") { break i; }
        if b.len() > 64 * 1024 { return None; }
        let n = s.read(&mut buf).ok()?;
        if n == 0 { return None; }
        b.extend_from_slice(&buf[..n]);
    };
    let head = String::from_utf8_lossy(&b[..end]).into_owned();
    let n: usize = head.lines().find_map(|l| { let (k, v) = l.split_once(':')?; k.eq_ignore_ascii_case("content-length").then(|| v.trim().parse().ok())? }).unwrap_or(0);
    if n > 8 << 20 { return None; }
    let mut body = b[end + 4..].to_vec();
    while body.len() < n { let k = s.read(&mut buf).ok()?; if k == 0 { return None; } body.extend_from_slice(&buf[..k]); }
    body.truncate(n);
    Some((head, body))
}

/// Hands the addresses to the program that is open already. True = this one can end.
pub fn hand_over(home: &Path, args: &[String]) -> bool {
    (|| {
        let w: Where = serde_json::from_slice(&std::fs::read(home.join("bridge.json")).ok()?).ok()?;
        let mut s = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, w.port).into(), Duration::from_millis(400)).ok()?;
        let _ = s.set_read_timeout(Some(Duration::from_secs(20)));
        let body = serde_json::to_string(args).ok()?;
        write!(s, "POST /show HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Aditech-Token: {}\r\nContent-Length: {}\r\n\r\n{body}", w.token, body.len()).ok()?;
        let mut a = String::new();
        let _ = s.read_to_string(&mut a);
        (a.starts_with("HTTP/1.1 200") && a.contains("aditech-download")).then_some(())
    })().is_some()
}
