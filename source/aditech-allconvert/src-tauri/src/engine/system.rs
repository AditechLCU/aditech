//! Storage and resource information for the dashboard.

use serde::Serialize;
use sysinfo::{Disks, Pid, ProcessRefreshKind, ProcessesToUpdate, System};

#[derive(Debug, Clone, Serialize)]
pub struct DiskInfo {
    pub name: String,
    pub mount: String,
    pub fs: String,
    pub total: u64,
    pub available: u64,
    pub removable: bool,
}

pub fn disks() -> Vec<DiskInfo> {
    let Ok(disks) = Disks::new_with_refreshed_list() else { return vec![] };
    let mut v: Vec<DiskInfo> = disks
        .iter()
        .filter(|d| d.total_space() > 0)
        .map(|d| DiskInfo {
            name: d.name().to_string_lossy().to_string(),
            mount: d.mount_point().display().to_string(),
            fs: d.file_system().to_string_lossy().to_string(),
            total: d.total_space(),
            available: d.available_space(),
            removable: d.is_removable(),
        })
        .collect();
    v.sort_by(|a, b| a.mount.cmp(&b.mount));
    v.dedup_by(|a, b| a.mount == b.mount);
    v
}

#[derive(Debug, Clone, Serialize)]
pub struct Resources {
    pub cpu_count: usize,
    pub total_memory: u64,
    pub used_memory: u64,
    /// this app's own memory use (bytes)
    pub app_memory: u64,
    /// this app's CPU use (% of one core, since last call)
    pub app_cpu: f32,
}

pub struct Monitor {
    sys: Option<System>,
    pid: Pid,
}

impl Monitor {
    pub fn new() -> Self {
        let mut sys = System::new().ok();
        if let Some(s) = &mut sys {
            s.refresh_memory();
        }
        Self { sys, pid: Pid::from_u32(std::process::id()) }
    }
    pub fn sample(&mut self) -> Resources {
        let cpu_count = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
        let Some(sys) = &mut self.sys else { return Resources { cpu_count, total_memory: 0, used_memory: 0, app_memory: 0, app_cpu: 0.0 } };
        sys.refresh_memory();
        sys.refresh_processes_specifics(ProcessesToUpdate::Some(&[self.pid]), true, ProcessRefreshKind::nothing().with_memory().with_cpu());
        let (mem, cpu) = sys.process(self.pid).map(|p| (p.memory(), p.cpu_usage())).unwrap_or((0, 0.0));
        Resources {
            cpu_count,
            total_memory: sys.total_memory(),
            used_memory: sys.used_memory(),
            app_memory: mem,
            app_cpu: cpu,
        }
    }
}

impl Default for Monitor {
    fn default() -> Self {
        Self::new()
    }
}
