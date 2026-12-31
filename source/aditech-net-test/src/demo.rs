//! Sample data for website screenshots only (built with `--features demo`, never shipped).
use std::sync::{Arc, Mutex};

use crate::net::{Phase, ServerInfo, Speed, State, Target};

fn wave(n: usize, base: f32, amp: f32, seed: u32, loss_every: usize) -> Vec<Option<f32>> {
    let mut x = seed;
    (0..n)
        .map(|i| {
            x = x.wrapping_mul(1103515245).wrapping_add(12345);
            let r = (x >> 16) as f32 / 65535.0;
            if loss_every > 0 && i % loss_every == loss_every - 1 { None } else { Some(base + amp * r + if i % 37 < 3 { amp * 2.5 } else { 0.0 }) }
        })
        .collect()
}

pub fn state() -> Arc<Mutex<State>> {
    let mk = |id, name: &str, host: &str, builtin, samples: Vec<Option<f32>>| {
        let mut t = Target::new(id, name, host, builtin);
        t.addr = host.parse().ok();
        t.busy = std::iter::repeat(false).take(samples.len()).collect();
        t.samples = samples.into();
        t
    };
    let targets = vec![
        mk(1, crate::net::ROUTER, "192.168.1.1", true, wave(300, 1.2, 1.5, 7, 0)),
        mk(2, "Cloudflare", "1.1.1.1", true, wave(300, 6.0, 4.0, 11, 0)),
        mk(3, "Google", "8.8.8.8", true, wave(300, 9.0, 5.0, 23, 0)),
        mk(4, crate::i18n::t("เซิร์ฟเกม SG"), "203.0.113.10", false, wave(300, 34.0, 8.0, 41, 97)),
    ];
    let mut live = Vec::new();
    for i in 0..50 { live.push((420.0 + 60.0 * ((i as f32) * 0.4).sin() + if i < 6 { -(6 - i) as f32 * 60.0 } else { 0.0 }, false)); }
    for i in 0..40 { live.push((92.0 + 10.0 * ((i as f32) * 0.5).cos() + if i < 5 { -(5 - i) as f32 * 15.0 } else { 0.0 }, true)); }
    let speed = Speed {
        phase: Phase::Done,
        progress: 1.0,
        download_mbps: Some(436.2),
        upload_mbps: Some(94.8),
        idle_ms: Some(7.0),
        loaded_ms: Some(19.0),
        live,
        error: None,
        finished_at: Some("15/12/2026 14:05".into()),
    };
    Arc::new(Mutex::new(State {
        targets,
        speed,
        server: Some(ServerInfo { isp: "True Internet".into(), city: "Bangkok".into(), colo: "BKK".into(), ip: String::new() }),
        next_id: 5,
    }))
}
