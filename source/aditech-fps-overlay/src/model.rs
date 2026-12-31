//! Settings (saved to %APPDATA%\Aditech\FPS Overlay\settings.json) and the
//! snapshot of numbers the overlay shows.
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Corner {
    #[default]
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Layout {
    #[default]
    Vertical,
    Horizontal,
}

/// What to show. Every item can be switched on/off on its own.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(default)]
pub struct Show {
    pub fps: bool,
    pub frametime: bool,
    pub low1: bool,
    pub cpu: bool,
    pub ram: bool,
    pub gpu: bool,
    pub vram: bool,
    pub gpu_temp: bool,
    pub gpu_power: bool,
    pub game: bool,
    pub clock: bool,
}

impl Default for Show {
    fn default() -> Self {
        Show::preset(1)
    }
}

impl Show {
    pub const NONE: Show = Show { fps: false, frametime: false, low1: false, cpu: false, ram: false, gpu: false, vram: false, gpu_temp: false, gpu_power: false, game: false, clock: false };

    /// 0 = FPS only, 1 = FPS + CPU + RAM + GPU, 2 = everything
    pub fn preset(i: usize) -> Show {
        match i {
            0 => Show { fps: true, ..Show::NONE },
            1 => Show { fps: true, cpu: true, ram: true, gpu: true, ..Show::NONE },
            _ => Show { fps: true, frametime: true, low1: true, cpu: true, ram: true, gpu: true, vram: true, gpu_temp: true, gpu_power: true, game: true, clock: true },
        }
    }

    pub fn count(&self) -> usize {
        [self.fps, self.frametime, self.low1, self.cpu, self.ram, self.gpu, self.vram, self.gpu_temp, self.gpu_power, self.game, self.clock].iter().filter(|b| **b).count()
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    pub show: Show,
    pub corner: Corner,
    pub layout: Layout,
    pub scale: f32,
    /// background opacity 0..1
    pub bg: f32,
    pub color_values: bool,
    pub overlay_on: bool,
    /// virtual key of the show/hide hotkey (F1..F12 = 0x70..0x7B)
    pub hotkey: u16,
    pub margin: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            show: Show::default(),
            corner: Corner::TopLeft,
            layout: Layout::Vertical,
            scale: 1.0,
            bg: 0.55,
            color_values: true,
            overlay_on: true,
            hotkey: 0x79, // F10
            margin: 12.0,
        }
    }
}

pub fn fkey_name(vk: u16) -> String {
    if (0x70..=0x87).contains(&vk) {
        format!("F{}", vk - 0x6F)
    } else {
        format!("0x{vk:02X}")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum FpsState {
    /// Windows only lets admin programs watch frame presents
    NeedAdmin,
    Starting,
    Running,
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct Metrics {
    pub fps: Option<f32>,
    pub frametime_ms: Option<f32>,
    pub low1: Option<f32>,
    pub game: Option<String>,
    pub fps_state: FpsState,
    pub cpu: Option<f32>,
    pub ram_used: Option<u64>,
    pub ram_total: Option<u64>,
    pub gpu: Option<f32>,
    pub vram_used: Option<u64>,
    pub vram_total: Option<u64>,
    pub gpu_temp: Option<f32>,
    pub gpu_power_w: Option<f32>,
    pub gpu_name: Option<String>,
    /// troubleshooting line: what the FPS reader can see
    pub diag: String,
}

impl Default for Metrics {
    fn default() -> Self {
        Metrics {
            fps: None,
            frametime_ms: None,
            low1: None,
            game: None,
            fps_state: FpsState::Starting,
            cpu: None,
            ram_used: None,
            ram_total: None,
            gpu: None,
            vram_used: None,
            vram_total: None,
            gpu_temp: None,
            gpu_power_w: None,
            gpu_name: None,
            diag: String::new(),
        }
    }
}

fn config_dir() -> std::path::PathBuf {
    let base = std::env::var_os("APPDATA").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("Aditech").join("FPS Overlay")
}

#[allow(dead_code)]
pub fn load() -> Settings {
    std::fs::read_to_string(config_dir().join("settings.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn save(s: &Settings, last: &mut String) {
    let Ok(json) = serde_json::to_string_pretty(s) else { return };
    if &json == last {
        return;
    }
    let dir = config_dir();
    let _ = std::fs::create_dir_all(&dir);
    let tmp = dir.join("settings.json.tmp");
    if std::fs::write(&tmp, &json).is_ok() && std::fs::rename(&tmp, dir.join("settings.json")).is_ok() {
        *last = json;
    }
}

/// FPS, frame time (ms) and 1% low from present timestamps in seconds (oldest first).
pub fn fps_stats(ts: &[f64], now: f64) -> (Option<f32>, Option<f32>, Option<f32>) {
    let recent: Vec<f64> = ts.iter().cloned().filter(|t| *t > now - 1.0 && *t <= now).collect();
    if recent.len() < 2 {
        return (None, None, None);
    }
    // FPS over the last second, measured between the first and last present
    let span = recent.last().unwrap() - recent.first().unwrap();
    let fps = if span > 0.0 { (recent.len() - 1) as f64 / span } else { return (None, None, None) };
    // 1% low: the 99th-percentile slowest frame over the whole window kept (~5 s)
    let mut gaps: Vec<f64> = ts.windows(2).map(|w| w[1] - w[0]).filter(|g| *g > 0.0 && *g < 2.0).collect();
    let low = if gaps.len() >= 20 {
        gaps.sort_by(|a, b| b.partial_cmp(a).unwrap());
        let idx = (gaps.len() / 100).min(gaps.len() - 1);
        Some((1.0 / gaps[idx]) as f32)
    } else {
        None
    };
    (Some(fps as f32), Some((1000.0 / fps) as f32), low)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fps_math() {
        // 60 fps for 3 s with one 50 ms hitch
        let mut ts = Vec::new();
        let mut t = 0.0;
        for i in 0..180 {
            t += if i == 100 { 0.05 } else { 1.0 / 60.0 };
            ts.push(t);
        }
        let (fps, ft, low) = fps_stats(&ts, t);
        let fps = fps.unwrap();
        assert!((fps - 60.0).abs() < 0.5, "{fps}");
        assert!((ft.unwrap() - 16.67).abs() < 0.2);
        // 1% of 179 gaps -> index 1 -> second-slowest gap is a normal frame; hitch is the slowest
        assert!(low.unwrap() > 55.0);
        // with more hitches the 1% low drops
        let mut ts2 = Vec::new();
        let mut t = 0.0;
        for i in 0..300 {
            t += if i % 50 == 0 { 0.05 } else { 1.0 / 60.0 };
            ts2.push(t);
        }
        let (_, _, low2) = fps_stats(&ts2, t);
        assert!((low2.unwrap() - 20.0).abs() < 0.5, "{:?}", low2);
        assert_eq!(fps_stats(&[1.0], 1.0), (None, None, None));
        let s: Settings = serde_json::from_str(r#"{"scale":1.5}"#).unwrap();
        assert!(s.show.fps && s.scale == 1.5 && s.hotkey == 0x79);
    }
}
