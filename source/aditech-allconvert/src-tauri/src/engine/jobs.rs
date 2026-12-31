//! Job queue with a bounded worker pool, live progress, cancellation and automatic temp cleanup.
//!
//! Every tool submits a [`Task`]. The manager keeps at most `max_parallel` tasks running; the rest
//! wait in FIFO order. Status flow: waiting -> processing -> completed | failed | cancelled.

use parking_lot::Mutex;
use serde::Serialize;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Waiting,
    Processing,
    Completed,
    Failed,
    Cancelled,
}

impl Status {
    pub fn as_str(&self) -> &'static str {
        match self {
            Status::Waiting => "waiting",
            Status::Processing => "processing",
            Status::Completed => "completed",
            Status::Failed => "failed",
            Status::Cancelled => "cancelled",
        }
    }
    pub fn finished(&self) -> bool {
        matches!(self, Status::Completed | Status::Failed | Status::Cancelled)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct JobInfo {
    pub id: String,
    pub tool: String,
    pub title: String,
    pub input: String,
    pub output: String,
    pub status: Status,
    /// 0.0 ..= 1.0
    pub progress: f32,
    /// short machine-readable stage key, translated by the UI (e.g. "hashing")
    pub stage: String,
    pub error: String,
    pub result: serde_json::Value,
    pub bytes_in: u64,
    pub bytes_out: u64,
    pub created: i64,
    pub started: i64,
    pub finished: i64,
}

#[derive(Debug, Default)]
pub struct TaskOutput {
    pub output: String,
    pub bytes_out: u64,
    pub result: serde_json::Value,
}

pub const CANCELLED: &str = "cancelled";

/// Work a tool performs. Long loops must call `ctx.check()?` regularly so cancel is quick.
pub trait Task: Send + 'static {
    fn run(&mut self, ctx: &JobCtx) -> Result<TaskOutput, String>;
}

impl<F> Task for F
where
    F: FnMut(&JobCtx) -> Result<TaskOutput, String> + Send + 'static,
{
    fn run(&mut self, ctx: &JobCtx) -> Result<TaskOutput, String> {
        self(ctx)
    }
}

pub struct JobCtx {
    id: String,
    cancel: Arc<AtomicBool>,
    inner: Arc<Inner>,
    last_emit: Mutex<Instant>,
    temp_dir: PathBuf,
}

impl JobCtx {
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
    /// `Err("cancelled")` once the user pressed cancel.
    pub fn check(&self) -> Result<(), String> {
        if self.is_cancelled() {
            Err(CANCELLED.into())
        } else {
            Ok(())
        }
    }
    /// Reports progress (0..=1). Updates reach the UI at most ~12 times a second.
    pub fn progress(&self, p: f32, stage: &str) {
        let p = p.clamp(0.0, 1.0);
        let changed = self.inner.update(&self.id, |j| {
            let stage_changed = j.stage != stage;
            j.progress = j.progress.max(p);
            j.stage = stage.to_string();
            stage_changed
        });
        let mut last = self.last_emit.lock();
        if changed == Some(true) || last.elapsed() >= Duration::from_millis(80) || p >= 1.0 {
            *last = Instant::now();
            drop(last);
            self.inner.emit(&self.id);
        }
    }
    /// A private scratch folder for this job; deleted automatically when the job ends.
    pub fn temp_dir(&self) -> Result<PathBuf, String> {
        std::fs::create_dir_all(&self.temp_dir).map_err(|e| format!("temp folder: {e}"))?;
        Ok(self.temp_dir.clone())
    }
}

type Listener = Box<dyn Fn(&JobInfo) + Send + Sync>;

struct Inner {
    jobs: Mutex<Vec<JobInfo>>,
    queue: Mutex<VecDeque<(String, Box<dyn Task>, Arc<AtomicBool>)>>,
    cancels: Mutex<Vec<(String, Arc<AtomicBool>)>>,
    running: AtomicUsize,
    max_parallel: AtomicUsize,
    on_update: Mutex<Option<Listener>>,
    on_finish: Mutex<Option<Listener>>,
    temp_root: Mutex<PathBuf>,
    auto_cleanup: AtomicBool,
}

impl Inner {
    fn update<R>(&self, id: &str, f: impl FnOnce(&mut JobInfo) -> R) -> Option<R> {
        let mut jobs = self.jobs.lock();
        jobs.iter_mut().find(|j| j.id == id).map(f)
    }
    fn get(&self, id: &str) -> Option<JobInfo> {
        self.jobs.lock().iter().find(|j| j.id == id).cloned()
    }
    fn emit(&self, id: &str) {
        if let Some(j) = self.get(id) {
            if let Some(cb) = self.on_update.lock().as_ref() {
                cb(&j);
            }
        }
    }
}

#[derive(Clone)]
pub struct JobManager {
    inner: Arc<Inner>,
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

impl JobManager {
    pub fn new(max_parallel: usize, temp_root: PathBuf) -> Self {
        Self {
            inner: Arc::new(Inner {
                jobs: Mutex::new(Vec::new()),
                queue: Mutex::new(VecDeque::new()),
                cancels: Mutex::new(Vec::new()),
                running: AtomicUsize::new(0),
                max_parallel: AtomicUsize::new(max_parallel.max(1)),
                on_update: Mutex::new(None),
                on_finish: Mutex::new(None),
                temp_root: Mutex::new(temp_root),
                auto_cleanup: AtomicBool::new(true),
            }),
        }
    }

    pub fn on_update(&self, f: impl Fn(&JobInfo) + Send + Sync + 'static) {
        *self.inner.on_update.lock() = Some(Box::new(f));
    }
    /// Called once when a job reaches completed / failed / cancelled (used for history).
    pub fn on_finish(&self, f: impl Fn(&JobInfo) + Send + Sync + 'static) {
        *self.inner.on_finish.lock() = Some(Box::new(f));
    }

    pub fn set_max_parallel(&self, n: usize) {
        self.inner.max_parallel.store(n.clamp(1, 64), Ordering::Relaxed);
        self.pump();
    }
    pub fn max_parallel(&self) -> usize {
        self.inner.max_parallel.load(Ordering::Relaxed)
    }
    pub fn set_temp_root(&self, p: PathBuf) {
        *self.inner.temp_root.lock() = p;
    }
    pub fn temp_root(&self) -> PathBuf {
        self.inner.temp_root.lock().clone()
    }
    pub fn set_auto_cleanup(&self, on: bool) {
        self.inner.auto_cleanup.store(on, Ordering::Relaxed);
    }

    /// Queues a task; returns its id at once.
    pub fn submit(&self, tool: &str, title: &str, input: &str, bytes_in: u64, task: impl Task) -> String {
        let id = uuid::Uuid::new_v4().to_string();
        let info = JobInfo {
            id: id.clone(),
            tool: tool.into(),
            title: title.into(),
            input: input.into(),
            output: String::new(),
            status: Status::Waiting,
            progress: 0.0,
            stage: String::new(),
            error: String::new(),
            result: serde_json::Value::Null,
            bytes_in,
            bytes_out: 0,
            created: now_ms(),
            started: 0,
            finished: 0,
        };
        let cancel = Arc::new(AtomicBool::new(false));
        self.inner.jobs.lock().push(info);
        self.inner.cancels.lock().push((id.clone(), cancel.clone()));
        self.inner.queue.lock().push_back((id.clone(), Box::new(task), cancel));
        self.inner.emit(&id);
        self.pump();
        id
    }

    /// Cancels a waiting job immediately, or asks a running one to stop.
    pub fn cancel(&self, id: &str) -> bool {
        let flag = self.inner.cancels.lock().iter().find(|(i, _)| i == id).map(|(_, c)| c.clone());
        let Some(flag) = flag else { return false };
        flag.store(true, Ordering::Relaxed);
        // still waiting: drop it from the queue now
        let removed = {
            let mut q = self.inner.queue.lock();
            let before = q.len();
            q.retain(|(i, _, _)| i != id);
            before != q.len()
        };
        if removed {
            self.finish(id, Status::Cancelled, String::new(), TaskOutput::default());
        }
        true
    }

    pub fn cancel_all(&self) {
        let ids: Vec<String> = self.list().into_iter().filter(|j| !j.status.finished()).map(|j| j.id).collect();
        for id in ids {
            self.cancel(&id);
        }
    }

    pub fn list(&self) -> Vec<JobInfo> {
        self.inner.jobs.lock().clone()
    }
    pub fn get(&self, id: &str) -> Option<JobInfo> {
        self.inner.get(id)
    }

    /// Removes finished jobs from the live list (they stay in history).
    pub fn clear_finished(&self) {
        self.inner.jobs.lock().retain(|j| !j.status.finished());
        let live: Vec<String> = self.list().into_iter().map(|j| j.id).collect();
        self.inner.cancels.lock().retain(|(i, _)| live.contains(i));
    }

    pub fn running(&self) -> usize {
        self.inner.running.load(Ordering::Relaxed)
    }

    fn pump(&self) {
        loop {
            let max = self.inner.max_parallel.load(Ordering::Relaxed);
            // reserve a slot first so two pumps cannot overshoot `max`
            let cur = self.inner.running.load(Ordering::Acquire);
            if cur >= max {
                return;
            }
            if self.inner.running.compare_exchange(cur, cur + 1, Ordering::AcqRel, Ordering::Acquire).is_err() {
                continue;
            }
            let next = self.inner.queue.lock().pop_front();
            let Some((id, mut task, cancel)) = next else {
                self.inner.running.fetch_sub(1, Ordering::AcqRel);
                return;
            };
            self.inner.update(&id, |j| {
                j.status = Status::Processing;
                j.started = now_ms();
            });
            self.inner.emit(&id);
            let me = self.clone();
            let temp_dir = self.inner.temp_root.lock().join(format!("job-{id}"));
            std::thread::Builder::new()
                .name(format!("job-{}", &id[..8]))
                .spawn(move || {
                    let ctx = JobCtx { id: id.clone(), cancel: cancel.clone(), inner: me.inner.clone(), last_emit: Mutex::new(Instant::now()), temp_dir: temp_dir.clone() };
                    // a panicking converter must not take the app down
                    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| task.run(&ctx)));
                    if me.inner.auto_cleanup.load(Ordering::Relaxed) && temp_dir.exists() {
                        let _ = std::fs::remove_dir_all(&temp_dir);
                    }
                    let cancelled = cancel.load(Ordering::Relaxed);
                    match res {
                        Ok(Ok(out)) if !cancelled => me.finish(&id, Status::Completed, String::new(), out),
                        Ok(Err(e)) if cancelled || e == CANCELLED => me.finish(&id, Status::Cancelled, String::new(), TaskOutput::default()),
                        Ok(Ok(_)) => me.finish(&id, Status::Cancelled, String::new(), TaskOutput::default()),
                        Ok(Err(e)) => me.finish(&id, Status::Failed, e, TaskOutput::default()),
                        Err(p) => {
                            let msg = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "unexpected error".into());
                            me.finish(&id, Status::Failed, format!("internal error: {msg}"), TaskOutput::default())
                        }
                    }
                    me.inner.running.fetch_sub(1, Ordering::AcqRel);
                    me.pump();
                })
                .expect("spawn worker");
        }
    }

    fn finish(&self, id: &str, status: Status, error: String, out: TaskOutput) {
        self.inner.update(id, |j| {
            j.status = status;
            j.error = error;
            j.finished = now_ms();
            if status == Status::Completed {
                j.progress = 1.0;
                j.output = out.output;
                j.bytes_out = out.bytes_out;
                j.result = out.result;
            }
        });
        self.inner.emit(id);
        if let Some(j) = self.inner.get(id) {
            if let Some(cb) = self.inner.on_finish.lock().as_ref() {
                cb(&j);
            }
        }
    }

    /// Blocks until every job is finished (tests / shutdown).
    pub fn wait_idle(&self, timeout: Duration) -> bool {
        let t = Instant::now();
        while t.elapsed() < timeout {
            if self.list().iter().all(|j| j.status.finished()) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }
}

/// Deletes leftover job folders from an earlier run (e.g. after a crash).
pub fn sweep_temp(root: &std::path::Path) -> usize {
    let mut n = 0;
    if let Ok(rd) = std::fs::read_dir(root) {
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().starts_with("job-") && std::fs::remove_dir_all(e.path()).is_ok() {
                n += 1;
            }
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    fn mgr(n: usize) -> (JobManager, tempfile::TempDir) {
        let d = tempfile::tempdir().unwrap();
        (JobManager::new(n, d.path().to_path_buf()), d)
    }

    #[test]
    fn runs_and_completes() {
        let (m, _d) = mgr(2);
        let id = m.submit("t", "x", "in", 1, |ctx: &JobCtx| {
            ctx.progress(0.5, "half");
            Ok(TaskOutput { output: "out".into(), bytes_out: 3, result: serde_json::json!({"ok": true}) })
        });
        assert!(m.wait_idle(Duration::from_secs(5)));
        let j = m.get(&id).unwrap();
        assert_eq!(j.status, Status::Completed);
        assert_eq!(j.progress, 1.0);
        assert_eq!(j.output, "out");
        assert_eq!(j.result["ok"], true);
    }

    #[test]
    fn never_exceeds_max_parallel() {
        let (m, _d) = mgr(2);
        let now = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        for _ in 0..8 {
            let (now, peak) = (now.clone(), peak.clone());
            m.submit("t", "x", "in", 0, move |_: &JobCtx| {
                let c = now.fetch_add(1, Ordering::SeqCst) + 1;
                peak.fetch_max(c, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(30));
                now.fetch_sub(1, Ordering::SeqCst);
                Ok(TaskOutput::default())
            });
        }
        assert!(m.wait_idle(Duration::from_secs(10)));
        assert!(peak.load(Ordering::SeqCst) <= 2, "peak {}", peak.load(Ordering::SeqCst));
        assert!(m.list().iter().all(|j| j.status == Status::Completed));
    }

    #[test]
    fn cancel_running_and_waiting() {
        let (m, _d) = mgr(1);
        let a = m.submit("t", "a", "in", 0, |ctx: &JobCtx| loop {
            ctx.check()?;
            std::thread::sleep(Duration::from_millis(5));
        });
        let b = m.submit("t", "b", "in", 0, |_: &JobCtx| Ok(TaskOutput::default()));
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(m.get(&b).unwrap().status, Status::Waiting);
        assert!(m.cancel(&b));
        assert_eq!(m.get(&b).unwrap().status, Status::Cancelled);
        assert!(m.cancel(&a));
        assert!(m.wait_idle(Duration::from_secs(5)));
        assert_eq!(m.get(&a).unwrap().status, Status::Cancelled);
    }

    #[test]
    fn failure_and_panic_are_reported() {
        let (m, _d) = mgr(2);
        let f = m.submit("t", "f", "in", 0, |_: &JobCtx| Err("bad input".to_string()));
        let p = m.submit("t", "p", "in", 0, |_: &JobCtx| -> Result<TaskOutput, String> { panic!("boom") });
        assert!(m.wait_idle(Duration::from_secs(5)));
        assert_eq!(m.get(&f).unwrap().error, "bad input");
        let pj = m.get(&p).unwrap();
        assert_eq!(pj.status, Status::Failed);
        assert!(pj.error.contains("boom"));
    }

    #[test]
    fn temp_dir_is_cleaned_and_history_hook_fires() {
        let (m, d) = mgr(1);
        let seen = Arc::new(Mutex::new(Vec::<String>::new()));
        let s2 = seen.clone();
        m.on_finish(move |j| s2.lock().push(j.status.as_str().to_string()));
        let made = Arc::new(Mutex::new(PathBuf::new()));
        let m2 = made.clone();
        m.submit("t", "x", "in", 0, move |ctx: &JobCtx| {
            let t = ctx.temp_dir()?;
            std::fs::write(t.join("scratch.bin"), b"123").unwrap();
            *m2.lock() = t;
            Ok(TaskOutput::default())
        });
        assert!(m.wait_idle(Duration::from_secs(5)));
        std::thread::sleep(Duration::from_millis(20));
        assert!(!made.lock().exists());
        assert_eq!(seen.lock().as_slice(), ["completed"]);
        std::fs::create_dir_all(d.path().join("job-old")).unwrap();
        assert_eq!(sweep_temp(d.path()), 1);
    }
}
