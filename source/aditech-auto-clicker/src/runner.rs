//! Runs a job (repeat click, multi-point sequence or macro playback) on a
//! background thread so the window stays responsive.
use crate::model::{ActKind, Btn, Ev, Macro, Sequence, Simple};
use crate::platform as p;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub enum Job {
    Simple(Simple),
    Sequence(Sequence),
    Macro { mac: Macro, speed: f32, forever: bool, loops: u64 },
}

#[derive(Default)]
pub struct Status {
    pub running: AtomicBool,
    pub stop: AtomicBool,
    /// clicks / presses done, or macro loops done
    pub count: AtomicU64,
    /// sequence step or macro event index in progress
    pub step: AtomicUsize,
    /// milliseconds left before the first action (start delay)
    pub countdown_ms: AtomicU64,
}

pub fn start(job: Job, start_delay: Duration, status: Arc<Status>, wake: p::Wake) {
    status.stop.store(false, Ordering::SeqCst);
    status.count.store(0, Ordering::SeqCst);
    status.step.store(0, Ordering::SeqCst);
    status.running.store(true, Ordering::SeqCst);
    wake();
    std::thread::spawn(move || {
        let _hires = p::HiRes::new();
        let mut held = Held::default();
        let st = status.clone();
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            // count down so the user can move the mouse away from our window
            let until = Instant::now() + start_delay;
            while Instant::now() < until && !st.stop.load(Ordering::Relaxed) {
                st.countdown_ms.store(until.saturating_duration_since(Instant::now()).as_millis() as u64, Ordering::Relaxed);
                wake();
                std::thread::sleep(Duration::from_millis(50));
            }
            st.countdown_ms.store(0, Ordering::Relaxed);
            if st.stop.load(Ordering::Relaxed) {
                return;
            }
            match job {
                Job::Simple(s) => run_simple(&s, &st, &wake, &mut held),
                Job::Sequence(s) => run_sequence(&s, &st, &wake),
                Job::Macro { mac, speed, forever, loops } => run_macro(&mac, speed, forever, loops, &st, &wake, &mut held),
            }
        }));
        let _ = res;
        // never leave a button or key stuck down
        held.release_all();
        status.countdown_ms.store(0, Ordering::Relaxed);
        status.running.store(false, Ordering::SeqCst);
        wake();
    });
}

/// Buttons and keys currently pressed by us, so a stop never leaves them down.
#[derive(Default)]
struct Held {
    btns: Vec<Btn>,
    keys: Vec<(u16, u16, bool)>,
}

impl Held {
    fn button(&mut self, b: Btn, down: bool) {
        p::button(b, down);
        if down {
            if !self.btns.contains(&b) {
                self.btns.push(b);
            }
        } else {
            self.btns.retain(|x| *x != b);
        }
    }
    fn key(&mut self, vk: u16, scan: u16, ext: bool, down: bool) {
        p::key(vk, scan, ext, down);
        if down {
            if !self.keys.iter().any(|k| k.0 == vk) {
                self.keys.push((vk, scan, ext));
            }
        } else {
            self.keys.retain(|k| k.0 != vk);
        }
    }
    fn key_vk(&mut self, vk: u16, down: bool) {
        #[cfg(windows)]
        let (scan, ext) = p::scan_of(vk);
        #[cfg(not(windows))]
        let (scan, ext) = (0u16, false);
        self.key(vk, scan, ext, down);
    }
    fn release_all(&mut self) {
        for b in std::mem::take(&mut self.btns) {
            p::button(b, false);
        }
        for (vk, scan, ext) in std::mem::take(&mut self.keys).into_iter().rev() {
            p::key(vk, scan, ext, false);
        }
    }
}

/// Sleep until `deadline`, waking often enough to notice a stop request.
/// Returns false if stopped.
fn wait_until(deadline: Instant, st: &Status) -> bool {
    loop {
        if st.stop.load(Ordering::Relaxed) {
            return false;
        }
        let now = Instant::now();
        if now >= deadline {
            return true;
        }
        let left = deadline - now;
        if left > Duration::from_millis(2) {
            std::thread::sleep((left - Duration::from_millis(1)).min(Duration::from_millis(20)));
        } else {
            std::thread::yield_now();
        }
    }
}

fn jitter(base: u64, j: u64, seed: &mut u64) -> u64 {
    if j == 0 {
        return base;
    }
    // xorshift: good enough for human-like timing noise
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    let r = (*seed % (2 * j + 1)) as i64 - j as i64;
    (base as i64 + r).max(1) as u64
}

fn click(held: &mut Held, b: Btn, double: bool, hold_ms: u64) {
    for i in 0..if double { 2 } else { 1 } {
        if i == 1 {
            std::thread::sleep(Duration::from_millis(40));
        }
        held.button(b, true);
        if hold_ms > 0 {
            std::thread::sleep(Duration::from_millis(hold_ms));
        }
        held.button(b, false);
    }
}

fn run_simple(s: &Simple, st: &Status, wake: &p::Wake, held: &mut Held) {
    let interval = s.interval_ms().max(1);
    let mut seed = Instant::now().elapsed().as_nanos() as u64 ^ 0x9E37_79B9_7F4A_7C15;
    let mut next = Instant::now();
    let mut last_wake = Instant::now();
    let mut n = 0u64;
    while s.forever || n < s.times {
        if st.stop.load(Ordering::Relaxed) {
            return;
        }
        match s.kind {
            ActKind::Mouse => {
                if s.fixed {
                    p::move_to(s.x, s.y);
                }
                click(held, s.btn, s.double, s.hold_ms.min(interval / 2).min(30));
            }
            ActKind::Key => {
                if let Some(k) = &s.key {
                    let mods: Vec<u16> = [(s.ctrl, 0x11u16), (s.shift, 0x10), (s.alt, 0x12)].iter().filter(|m| m.0).map(|m| m.1).collect();
                    for m in &mods {
                        held.key_vk(*m, true);
                    }
                    held.key_vk(k.vk, true);
                    if s.hold_ms > 0 {
                        std::thread::sleep(Duration::from_millis(s.hold_ms));
                    }
                    held.key_vk(k.vk, false);
                    for m in mods.iter().rev() {
                        held.key_vk(*m, false);
                    }
                }
            }
        }
        n += 1;
        st.count.store(n, Ordering::Relaxed);
        if last_wake.elapsed() > Duration::from_millis(100) {
            wake();
            last_wake = Instant::now();
        }
        if !s.forever && n >= s.times {
            break;
        }
        // schedule from the previous deadline so fast rates don't drift
        next += Duration::from_millis(jitter(interval, s.jitter_ms, &mut seed));
        if next < Instant::now() {
            next = Instant::now();
        }
        if !wait_until(next, st) {
            return;
        }
    }
}

fn run_sequence(s: &Sequence, st: &Status, wake: &p::Wake) {
    let mut held = Held::default();
    let mut loop_no = 0u64;
    let mut clicks = 0u64;
    while s.forever || loop_no < s.loops.max(1) {
        for (i, pt) in s.points.iter().enumerate() {
            if st.stop.load(Ordering::Relaxed) {
                held.release_all();
                return;
            }
            st.step.store(i, Ordering::Relaxed);
            p::move_to(pt.x, pt.y);
            std::thread::sleep(Duration::from_millis(15)); // let the target see the hover first
            click(&mut held, pt.btn, pt.double, 15);
            clicks += 1;
            st.count.store(clicks, Ordering::Relaxed);
            wake();
            if !wait_until(Instant::now() + Duration::from_millis(pt.delay_ms), st) {
                held.release_all();
                return;
            }
        }
        loop_no += 1;
    }
}

fn run_macro(m: &Macro, speed: f32, forever: bool, loops: u64, st: &Status, wake: &p::Wake, held: &mut Held) {
    let speed = speed.clamp(0.1, 10.0) as f64;
    let mut done = 0u64;
    while forever || done < loops.max(1) {
        let t0 = Instant::now();
        for (i, (t, ev)) in m.events.iter().enumerate() {
            let at = t0 + Duration::from_micros((*t as f64 * 1000.0 / speed) as u64);
            if !wait_until(at, st) {
                return;
            }
            st.step.store(i, Ordering::Relaxed);
            match ev {
                Ev::Move { x, y } => p::move_to(*x, *y),
                Ev::Button { btn, down, x, y } => {
                    p::move_to(*x, *y);
                    held.button(*btn, *down);
                }
                Ev::Wheel { delta, horiz, x, y } => {
                    p::move_to(*x, *y);
                    p::wheel(*delta, *horiz);
                }
                Ev::Key { vk, scan, ext, down } => held.key(*vk, *scan, *ext, *down),
            }
        }
        // a recording can end with something still pressed (e.g. stopped mid-drag)
        held.release_all();
        done += 1;
        st.count.store(done, Ordering::Relaxed);
        wake();
        if !wait_until(Instant::now() + Duration::from_millis(300), st) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Point;

    fn run(job: Job) -> Arc<Status> {
        let st = Arc::new(Status::default());
        start(job, Duration::ZERO, st.clone(), Arc::new(|| {}));
        let t = Instant::now();
        while st.running.load(Ordering::SeqCst) && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5));
        }
        st
    }

    #[test]
    fn simple_counts_and_timing() {
        let s = Simple { forever: false, times: 20, ms: 10, ..Default::default() };
        let t = Instant::now();
        let st = run(Job::Simple(s));
        assert_eq!(st.count.load(Ordering::SeqCst), 20);
        let el = t.elapsed().as_millis();
        assert!((150..600).contains(&el), "took {el} ms");
    }

    #[test]
    fn stop_works() {
        let st = Arc::new(Status::default());
        start(Job::Simple(Simple { forever: true, ms: 5, ..Default::default() }), Duration::ZERO, st.clone(), Arc::new(|| {}));
        std::thread::sleep(Duration::from_millis(100));
        st.stop.store(true, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(100));
        assert!(!st.running.load(Ordering::SeqCst));
        assert!(st.count.load(Ordering::SeqCst) > 5);
    }

    #[test]
    fn sequence_and_macro() {
        let pts = (0..3).map(|i| Point { x: i, y: i, btn: Btn::Left, double: false, delay_ms: 10 }).collect();
        let st = run(Job::Sequence(Sequence { points: pts, forever: false, loops: 2 }));
        assert_eq!(st.count.load(Ordering::SeqCst), 6);
        let mac = Macro { events: vec![(0, Ev::Move { x: 1, y: 1 }), (50, Ev::Button { btn: Btn::Left, down: true, x: 1, y: 1 }), (100, Ev::Button { btn: Btn::Left, down: false, x: 1, y: 1 })] };
        let t = Instant::now();
        let st = run(Job::Macro { mac, speed: 2.0, forever: false, loops: 3 });
        assert_eq!(st.count.load(Ordering::SeqCst), 3);
        // 3 loops of 50 ms (100 ms at 2x) + 300 ms gaps
        let el = t.elapsed().as_millis();
        assert!((900..1600).contains(&el), "took {el} ms");
    }

    #[test]
    fn jitter_stays_in_range() {
        let mut seed = 12345u64;
        for _ in 0..1000 {
            let v = jitter(100, 20, &mut seed);
            assert!((80..=120).contains(&v));
        }
    }
}
