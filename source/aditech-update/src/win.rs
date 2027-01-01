//! The update window and the work behind it. The window has a thread of its own and is drawn with GDI, so it
//! does not depend on how the program draws itself.
use crate::{app, core, core::New, net, text, text::*};
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE, VK_RETURN};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const WAIT: &str = "ADITECH_UPDATE_WAIT";

static WINDOW: AtomicIsize = AtomicIsize::new(0);
static STOPPED: AtomicBool = AtomicBool::new(false);
static HAVE: AtomicU64 = AtomicU64::new(0);
static ALL: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, PartialEq)]
enum Step { Asking, Latest, Found(New), Loading(New), Putting, Done(New), NoNet, Failed(&'static str, String) }
static STEP: Mutex<Step> = Mutex::new(Step::Asking);
fn step() -> Step { STEP.lock().unwrap_or_else(|e| e.into_inner()).clone() }
fn set(s: Step) {
    *STEP.lock().unwrap_or_else(|e| e.into_inner()) = s;
    let w = WINDOW.load(Relaxed);
    if w != 0 { unsafe { InvalidateRect(w as HWND, null(), 0); } }
}

fn notes() -> core::Notes { core::Notes(text::home().unwrap_or_default().join("update.txt")) }
fn now() -> u64 { SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs()) }
fn auto() -> bool { notes().get("auto").as_deref() != Some("off") }

pub fn begin() {
    if let Some(p) = std::env::var(WAIT).ok().and_then(|p| p.parse::<u32>().ok()) {
        std::env::remove_var(WAIT);
        // started by the old version: go on when it has closed, or not at all if the user kept it open
        unsafe {
            let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, p);
            if !h.is_null() { let r = WaitForSingleObject(h, 30 * 60_000); CloseHandle(h); if r != WAIT_OBJECT_0 { std::process::exit(0); } }
        }
    }
    let _ = std::thread::Builder::new().name("aditech-update".into()).spawn(|| {
        std::thread::sleep(Duration::from_secs(4));
        let n = notes();
        if let Some(old) = n.get("old") { if !old.is_empty() { n.set("old", &core::sweep(&old)); } }
        let key = format!("asked.{}", app().id);
        let asked = n.get(&key).and_then(|x| x.parse().ok()).unwrap_or(0u64);
        if crate::ASKED.load(Relaxed) || !auto() || now().saturating_sub(asked) < 20 * 3600 { return; }
        n.set(&key, &now().to_string());
        let Ok(Some(new)) = ask() else { return };
        // "later" is taken at its word for a week
        let said = n.get(&format!("later.{}", app().id)).unwrap_or_default();
        if said.split_once(' ').is_some_and(|(v, at)| v == new.version && now().saturating_sub(at.parse().unwrap_or(0)) < 7 * 86400) { return; }
        // not over a game, a film or a talk
        while busy() { std::thread::sleep(Duration::from_secs(60)); }
        if WINDOW.load(Relaxed) == 0 { set(Step::Found(new)); open(false); }
    });
}
fn busy() -> bool { let mut s = 0; unsafe { SHQueryUserNotificationState(&mut s) == 0 && matches!(s, QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE) } }

/// Is there something newer?
fn ask() -> Result<Option<New>, String> {
    let mut b = vec![];
    net::get(core::LIST, &mut |x, _| { b.extend_from_slice(x); b.len() < 4 << 20 })?;
    Ok(core::find(&String::from_utf8_lossy(&b), app().id).filter(|n| core::newer(&n.version, app().version)))
}
fn look() {
    set(Step::Asking);
    std::thread::spawn(|| set(match ask() { Ok(Some(n)) => Step::Found(n), Ok(None) => { notes().set(&format!("asked.{}", app().id), &now().to_string()); Step::Latest } Err(_) => Step::NoNet }));
}
fn fetch(n: New) {
    STOPPED.store(false, Relaxed); HAVE.store(0, Relaxed); ALL.store(0, Relaxed);
    set(Step::Loading(n.clone()));
    std::thread::spawn(move || {
        let zip = std::env::temp_dir().join(format!("aditech-update-{}-{}.zip", app().id, std::process::id()));
        let r = work(&n, &zip);
        let _ = std::fs::remove_file(&zip);
        set(match r { Ok(()) => Step::Done(n), Err(_) if STOPPED.load(Relaxed) => Step::Found(n), Err(s) => s });
    });
}
fn work(n: &New, zip: &PathBuf) -> Result<(), Step> {
    use std::io::Write;
    let disk = |e: std::io::Error| Step::Failed(t(NOWRITE), e.to_string());
    let exe = std::env::current_exe().map_err(disk)?;
    // better to know before a long download
    let probe = exe.with_extension("aditech-new");
    std::fs::write(&probe, b"").map_err(disk)?;
    let _ = std::fs::remove_file(&probe);
    let mut f = std::fs::File::create(zip).map_err(disk)?;
    let (mut sha, mut full, mut seen) = (net::Sha::new(), None, Instant::now());
    net::get(&n.zip, &mut |b, all| {
        if let Err(e) = f.write_all(b) { full = Some(e); return false; }
        sha.add(b);
        ALL.store(all, Relaxed); HAVE.fetch_add(b.len() as u64, Relaxed);
        if seen.elapsed() > Duration::from_millis(80) { seen = Instant::now(); let w = WINDOW.load(Relaxed); if w != 0 { unsafe { InvalidateRect(w as HWND, null(), 0); } } }
        !STOPPED.load(Relaxed)
    }).map_err(|_| Step::NoNet)?;
    if let Some(e) = full { return Err(disk(e)); }
    drop(f);
    set(Step::Putting);
    if sha.end().as_deref() != Some(&n.sha256) { return Err(Step::Failed(t(BADFILE), String::new())); }
    let old = core::put(zip, &n.exe, &exe).map_err(|e| if e.kind() == std::io::ErrorKind::InvalidData { Step::Failed(t(BADFILE), e.to_string()) } else { disk(e) })?;
    let l = notes();
    let mut all: Vec<String> = l.get("old").into_iter().filter(|x| !x.is_empty()).collect();
    all.extend(old.iter().map(|p| p.to_string_lossy().into_owned()));
    l.set("old", &all.join("|"));
    Ok(())
}

/// Starts the new version, which waits, and asks this one to close as if the user had pressed X.
fn restart() {
    std::thread::spawn(|| {
        let Ok(exe) = std::env::current_exe() else { return };
        let me = std::process::id();
        let mut c = std::process::Command::new(&exe);
        if let Some(d) = exe.parent() { c.current_dir(d); }
        if c.env(WAIT, me.to_string()).spawn().is_err() { return; }
        for w in windows() { unsafe { PostMessageW(w, WM_CLOSE, 0, 0); } }
        // a program that asks "save?" stays until it is answered; one that only hides next to the clock is ended here
        let mut gone = 0;
        for _ in 0..30 * 60 * 4 {
            std::thread::sleep(Duration::from_millis(250));
            gone = if windows().is_empty() { gone + 1 } else { 0 };
            if gone > 12 { std::process::exit(0); }
        }
    });
}
/// The program's own visible windows.
fn windows() -> Vec<HWND> {
    unsafe extern "system" fn each(w: HWND, l: LPARAM) -> windows_sys::core::BOOL {
        let mut p = 0;
        GetWindowThreadProcessId(w, &mut p);
        if p == GetCurrentProcessId() && IsWindowVisible(w) != 0 && w as isize != WINDOW.load(Relaxed) { (*(l as *mut Vec<HWND>)).push(w); }
        1
    }
    let mut v: Vec<HWND> = vec![];
    unsafe { EnumWindows(Some(each), &mut v as *mut _ as LPARAM); }
    v
}

// ---- the window

const W: i32 = 460;
const H: i32 = 216;
const BACK: u32 = rgb(16, 19, 31);
const LINE: u32 = rgb(52, 60, 88);
const INK: u32 = rgb(238, 241, 250);
const DIM: u32 = rgb(160, 168, 192);
const PINK: u32 = rgb(255, 46, 99);
const CYAN: u32 = rgb(8, 217, 214);
const fn rgb(r: u32, g: u32, b: u32) -> u32 { r | g << 8 | b << 16 }

#[derive(Clone, Copy, PartialEq)]
enum Do { Update, Later, Close, Stop, Restart, Retry, Web, Auto }
static HOT: AtomicIsize = AtomicIsize::new(-1);

pub fn open(asked: bool) {
    let w = WINDOW.load(Relaxed);
    if w != 0 { unsafe { ShowWindow(w as HWND, SW_SHOW); SetForegroundWindow(w as HWND); } return; }
    if asked && !matches!(step(), Step::Done(_) | Step::Putting | Step::Loading(_)) { look(); }
    let _ = std::thread::Builder::new().name("aditech-update-window".into()).spawn(move || unsafe { run(asked) });
}

unsafe fn run(asked: bool) {
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let class = net::wide("AditechUpdate");
    let me = GetModuleHandleW(null());
    let c = WNDCLASSW { style: CS_HREDRAW | CS_VREDRAW | CS_DROPSHADOW, lpfnWndProc: Some(proc), hInstance: me, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
    RegisterClassW(&c);
    let title = net::wide(&format!("{} - {}", app().name, t(BUTTON)));
    let front = GetForegroundWindow();
    let w = CreateWindowExW(WS_EX_TOPMOST | if asked { WS_EX_APPWINDOW } else { WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW }, class.as_ptr(), title.as_ptr(), WS_POPUP, 0, 0, 10, 10, null_mut(), null_mut(), me, null());
    if w.is_null() { return; }
    if WINDOW.compare_exchange(0, w as isize, Relaxed, Relaxed).is_err() { SetWindowLongPtrW(w, GWLP_WNDPROC, DefWindowProcW as *const () as isize); DestroyWindow(w); return; }
    // in the middle of the program when asked for, in the corner when it comes by itself
    let m = MonitorFromWindow(if front.is_null() { w } else { front }, MONITOR_DEFAULTTOPRIMARY);
    let mut i: MONITORINFO = std::mem::zeroed();
    i.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(m, &mut i);
    SetWindowPos(w, null_mut(), i.rcWork.left, i.rcWork.top, 10, 10, SWP_NOZORDER | SWP_NOACTIVATE);
    let k = |v: i32| v * GetDpiForWindow(w).max(96) as i32 / 96;
    let (cw, ch) = (k(W), k(H));
    let (x, y) = if asked {
        let mut r = i.rcWork;
        if !front.is_null() { let mut p = 0; GetWindowThreadProcessId(front, &mut p); if p == GetCurrentProcessId() { GetWindowRect(front, &mut r); } }
        ((r.left + r.right - cw) / 2, (r.top + r.bottom - ch) / 2)
    } else { (i.rcWork.right - cw - k(16), i.rcWork.bottom - ch - k(16)) };
    let (x, y) = (x.clamp(i.rcWork.left, (i.rcWork.right - cw).max(i.rcWork.left)), y.clamp(i.rcWork.top, (i.rcWork.bottom - ch).max(i.rcWork.top)));
    SetWindowPos(w, null_mut(), x, y, cw, ch, SWP_NOZORDER | SWP_NOACTIVATE);
    ShowWindow(w, if asked { SW_SHOW } else { SW_SHOWNOACTIVATE });
    if asked { SetForegroundWindow(w); }
    let mut m: MSG = std::mem::zeroed();
    while GetMessageW(&mut m, null_mut(), 0, 0) > 0 { TranslateMessage(&m); DispatchMessageW(&m); }
}

fn buttons(s: &Step) -> Vec<(Do, &'static str)> {
    match s {
        Step::Asking => vec![(Do::Close, t(CLOSE))],
        Step::Latest => vec![(Do::Close, t(CLOSE))],
        Step::Found(_) => vec![(Do::Update, t(DO)), (Do::Later, t(LATER))],
        Step::Loading(_) => vec![(Do::Stop, t(STOP))],
        Step::Putting => vec![],
        Step::Done(_) => vec![(Do::Restart, t(RESTART)), (Do::Close, t(LATER))],
        Step::NoNet => vec![(Do::Retry, t(RETRY)), (Do::Close, t(CLOSE))],
        Step::Failed(..) => vec![(Do::Web, t(WEB)), (Do::Close, t(CLOSE))],
    }
}
fn act(w: HWND, d: Do) {
    match (d, step()) {
        (Do::Update, Step::Found(n)) => fetch(n),
        (Do::Later, Step::Found(n)) => { notes().set(&format!("later.{}", app().id), &format!("{} {}", n.version, now())); unsafe { DestroyWindow(w); } }
        (Do::Stop, _) => STOPPED.store(true, Relaxed),
        (Do::Restart, _) => { restart(); unsafe { DestroyWindow(w); } }
        (Do::Retry, _) => look(),
        (Do::Web, _) => { unsafe { ShellExecuteW(null_mut(), net::wide("open").as_ptr(), net::wide("https://aditech-free.pages.dev/").as_ptr(), null(), null(), SW_SHOWNORMAL); DestroyWindow(w); } }
        (Do::Auto, _) => { notes().set("auto", if auto() { "off" } else { "on" }); unsafe { InvalidateRect(w, null(), 0); } }
        (Do::Close, s) if s != Step::Putting => unsafe { DestroyWindow(w); },
        _ => {}
    }
}

/// Places of what can be pressed, right to left with the main button at the right end.
unsafe fn spots(w: HWND, dc: HDC) -> Vec<(Do, RECT, &'static str)> {
    let k = |v: i32| v * GetDpiForWindow(w).max(96) as i32 / 96;
    let (mut x, mut out) = (k(W - 20), vec![]);
    let f = font(k(15), true);
    let was = SelectObject(dc, f as _);
    for (d, s) in buttons(&step()) {
        let (t, mut z) = (net::wide(s), std::mem::zeroed::<SIZE>());
        GetTextExtentPoint32W(dc, t.as_ptr(), t.len() as i32 - 1, &mut z);
        let wide = (z.cx + k(32)).max(k(92));
        out.push((d, RECT { left: x - wide, top: k(128), right: x, bottom: k(162) }, s));
        x -= wide + k(10);
    }
    SelectObject(dc, was); DeleteObject(f as _);
    if !crate::ASKED.load(Relaxed) { out.push((Do::Auto, RECT { left: k(20), top: k(178), right: k(W - 20), bottom: k(204) }, t(AUTO))); }
    out
}
unsafe fn font(px: i32, bold: bool) -> HFONT {
    CreateFontW(-px, 0, 0, 0, if bold { 600 } else { 400 }, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, net::wide(if text::thai() { "Leelawadee UI" } else { "Segoe UI" }).as_ptr())
}
unsafe fn write(dc: HDC, s: &str, mut r: RECT, px: i32, bold: bool, ink: u32, how: u32) {
    let f = font(px, bold);
    let was = SelectObject(dc, f as _);
    SetTextColor(dc, ink);
    let t = net::wide(s);
    DrawTextW(dc, t.as_ptr(), -1, &mut r, how | DT_NOPREFIX | if how & DT_WORDBREAK == 0 { DT_NOCLIP } else { 0 });
    SelectObject(dc, was); DeleteObject(f as _);
}
unsafe fn fill(dc: HDC, r: RECT, c: u32) { let b = CreateSolidBrush(c); FillRect(dc, &r, b); DeleteObject(b as _); }
unsafe fn round(dc: HDC, r: RECT, c: u32, edge: u32, q: i32) {
    let (b, p) = (CreateSolidBrush(c), CreatePen(PS_SOLID, 1, edge));
    let (x, y) = (SelectObject(dc, b as _), SelectObject(dc, p as _));
    RoundRect(dc, r.left, r.top, r.right, r.bottom, q, q);
    SelectObject(dc, x); SelectObject(dc, y); DeleteObject(b as _); DeleteObject(p as _);
}

unsafe fn paint(w: HWND, dc: HDC, all: RECT) {
    let k = |v: i32| v * GetDpiForWindow(w).max(96) as i32 / 96;
    let at = |l: i32, t: i32, r: i32, b: i32| RECT { left: k(l), top: k(t), right: k(r), bottom: k(b) };
    SetBkMode(dc, TRANSPARENT as i32);
    round(dc, all, BACK, LINE, 0);
    fill(dc, at(0, 0, W, 3), PINK);
    let a = app();
    write(dc, a.name, at(20, 16, W - 50, 36), k(13), false, CYAN, DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
    let s = step();
    let (head, more) = match &s {
        Step::Asking => (t(ASKING).to_string(), text::f(NOW, a.version)),
        Step::Latest => (t(LATEST).to_string(), text::f(NOW, a.version)),
        Step::Found(n) => (text::f(FOUND, &n.version), text::f(YOURS, a.version)),
        Step::Loading(n) => (text::f(LOADING, &n.version), String::new()),
        Step::Putting => (t(PUTTING).to_string(), String::new()),
        Step::Done(n) => (t(DONE).to_string(), text::f(REOPEN, &n.version)),
        Step::NoNet => (t(NONET).to_string(), t(NETWHY).to_string()),
        Step::Failed(x, y) => (t(FAILED).to_string(), if y.is_empty() { x.to_string() } else { format!("{x} ({y})") }),
    };
    write(dc, &head, at(20, 38, W - 20, 68), k(20), true, INK, DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
    write(dc, &more, at(20, 72, W - 20, 124), k(14), false, DIM, DT_WORDBREAK | DT_END_ELLIPSIS);
    if let Step::Loading(_) | Step::Putting = s {
        let (have, total) = (HAVE.load(Relaxed), ALL.load(Relaxed));
        let bar = at(20, 82, W - 20, 90);
        round(dc, bar, LINE, LINE, k(8));
        if total > 0 { let full = bar.right - bar.left; let x = (full as u64 * have.min(total) / total) as i32; if x > k(8) { round(dc, RECT { right: bar.left + x, ..bar }, PINK, PINK, k(8)); } }
        let mb = |x: u64| format!("{:.1}", x as f64 / 1048576.0);
        if have > 0 { write(dc, &if total > 0 { format!("{} / {} MB", mb(have), mb(total)) } else { format!("{} MB", mb(have)) }, at(20, 96, W - 20, 118), k(13), false, DIM, DT_SINGLELINE | DT_VCENTER); }
    }
    for (i, (d, r, s)) in spots(w, dc).into_iter().enumerate() {
        let hot = HOT.load(Relaxed) == i as isize;
        if d == Do::Auto {
            let b = RECT { left: r.left, top: r.top + k(5), right: r.left + k(16), bottom: r.top + k(21) };
            let on = auto();
            round(dc, b, if on { CYAN } else { BACK }, if on { CYAN } else { DIM }, k(4));
            if on {
                let p = CreatePen(PS_SOLID, k(2), BACK);
                let was = SelectObject(dc, p as _);
                MoveToEx(dc, b.left + k(4), b.top + k(8), null_mut()); LineTo(dc, b.left + k(7), b.top + k(11)); LineTo(dc, b.left + k(12), b.top + k(5));
                SelectObject(dc, was); DeleteObject(p as _);
            }
            write(dc, s, RECT { left: r.left + k(24), ..r }, k(12), false, if hot { INK } else { DIM }, DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
            continue;
        }
        let main = i == 0 && !matches!(d, Do::Close | Do::Stop);
        round(dc, r, if main { if hot { rgb(255, 84, 128) } else { PINK } } else if hot { rgb(44, 51, 76) } else { rgb(30, 35, 54) }, if main { PINK } else { LINE }, k(8));
        write(dc, s, r, k(15), true, if main { rgb(255, 255, 255) } else { INK }, DT_SINGLELINE | DT_VCENTER | DT_CENTER);
    }
}

unsafe extern "system" fn proc(w: HWND, m: u32, a: WPARAM, l: LPARAM) -> LRESULT {
    let hit = || {
        let (x, y) = ((l & 0xffff) as i16 as i32, (l >> 16 & 0xffff) as i16 as i32);
        let dc = GetDC(w);
        let v = spots(w, dc);
        ReleaseDC(w, dc);
        v.iter().position(|(_, r, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom).map(|i| (i, v[i].0))
    };
    match m {
        WM_PAINT => {
            let mut p: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(w, &mut p);
            let mut r: RECT = std::mem::zeroed();
            GetClientRect(w, &mut r);
            let (mem, pic) = (CreateCompatibleDC(dc), CreateCompatibleBitmap(dc, r.right, r.bottom));
            let was = SelectObject(mem, pic as _);
            paint(w, mem, r);
            BitBlt(dc, 0, 0, r.right, r.bottom, mem, 0, 0, SRCCOPY);
            SelectObject(mem, was); DeleteObject(pic as _); DeleteDC(mem);
            EndPaint(w, &p);
            0
        }
        WM_ERASEBKGND => 1,
        WM_MOUSEMOVE => {
            let h = hit().map_or(-1, |h| h.0 as isize);
            if HOT.swap(h, Relaxed) != h {
                InvalidateRect(w, null(), 0);
                TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: w, dwHoverTime: 0 });
            }
            SetCursor(LoadCursorW(null_mut(), if h >= 0 { IDC_HAND } else { IDC_ARROW }));
            0
        }
        0x02A3 => { HOT.store(-1, Relaxed); InvalidateRect(w, null(), 0); 0 } // WM_MOUSELEAVE
        WM_LBUTTONDOWN => { if hit().is_none() { SendMessageW(w, WM_NCLBUTTONDOWN, HTCAPTION as usize, 0); } 0 }
        WM_LBUTTONUP => { if let Some((_, d)) = hit() { act(w, d); } 0 }
        WM_KEYDOWN => {
            let b = buttons(&step());
            if a == VK_ESCAPE as usize { if !matches!(step(), Step::Loading(_) | Step::Putting) { DestroyWindow(w); } } else if a == VK_RETURN as usize { if let Some(x) = b.first() { act(w, x.0); } }
            0
        }
        WM_CLOSE => { act(w, Do::Close); 0 }
        WM_DESTROY => { WINDOW.store(0, Relaxed); HOT.store(-1, Relaxed); PostQuitMessage(0); 0 }
        _ => DefWindowProcW(w, m, a, l),
    }
}
