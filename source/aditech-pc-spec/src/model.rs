//! Generic report model: sections → groups → key/value rows.
//! Collectors fill it; the UI and the exporters only read it.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Good,
    Warn,
    Bad,
    Info,
}

#[derive(Clone, Debug)]
pub struct Row {
    pub key: String,
    pub value: String,
    pub level: Option<Level>,
}

#[derive(Clone, Debug, Default)]
pub struct Group {
    pub title: String,
    pub subtitle: String,
    pub badge: Option<(String, Level)>,
    pub rows: Vec<Row>,
    /// a bar shown under the title, 0.0..=1.0 (e.g. disk usage, battery wear)
    pub meter: Option<(f32, Level, String)>,
}

impl Group {
    pub fn new(title: impl Into<String>) -> Self {
        Group { title: title.into(), ..Default::default() }
    }
    pub fn sub(mut self, s: impl Into<String>) -> Self {
        self.subtitle = s.into();
        self
    }
    pub fn badge(mut self, text: impl Into<String>, level: Level) -> Self {
        self.badge = Some((text.into(), level));
        self
    }
    pub fn meter(mut self, frac: f32, level: Level, label: impl Into<String>) -> Self {
        self.meter = Some((frac.clamp(0.0, 1.0), level, label.into()));
        self
    }
    /// Adds a row; empty / placeholder values are skipped so reports stay clean.
    pub fn row(&mut self, key: impl Into<String>, value: impl Into<String>) -> &mut Self {
        let v: String = value.into();
        let t = v.trim();
        if !t.is_empty() && !is_junk(t) {
            self.rows.push(Row { key: key.into(), value: t.to_string(), level: None });
        }
        self
    }
    pub fn row_lv(&mut self, key: impl Into<String>, value: impl Into<String>, level: Level) -> &mut Self {
        let v: String = value.into();
        if !v.trim().is_empty() {
            self.rows.push(Row { key: key.into(), value: v.trim().to_string(), level: Some(level) });
        }
        self
    }
    pub fn opt(&mut self, key: &str, value: Option<impl Into<String>>) -> &mut Self {
        if let Some(v) = value {
            self.row(key, v);
        }
        self
    }
}

/// OEM placeholder strings that carry no information.
pub fn is_junk(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    matches!(
        l.as_str(),
        "to be filled by o.e.m." | "to be filled by oem" | "default string" | "system serial number" | "not applicable"
            | "none" | "n/a" | "unknown" | "0" | "o.e.m." | "oem" | "123456789" | "base board serial number"
            | "system product name" | "system manufacturer" | "system version" | "chassis serial number"
    ) || l.chars().all(|c| c == '0' || c == ' ' || c == '-' || c == '.' || c == ':')
}

#[derive(Clone, Debug)]
pub struct Section {
    pub id: &'static str,
    pub title: &'static str,
    #[allow(dead_code)]
    pub icon: &'static str,
    pub groups: Vec<Group>,
}

impl Section {
    pub fn new(id: &'static str, title: &'static str, icon: &'static str) -> Self {
        Section { id, title, icon, groups: Vec::new() }
    }
}

/// Short facts for the summary dashboard.
#[derive(Clone, Debug, Default)]
pub struct Summary {
    pub computer: String,
    pub cpu: String,
    pub cpu_detail: String,
    pub ram: String,
    pub ram_detail: String,
    pub gpu: String,
    pub gpu_detail: String,
    pub board: String,
    pub board_detail: String,
    pub storage: String,
    pub storage_detail: String,
    pub os: String,
    pub os_detail: String,
    pub display: String,
    pub display_detail: String,
    pub is_admin: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub summary: Summary,
    pub sections: Vec<Section>,
    pub generated: String,
    pub took_ms: u128,
}

// ---------------------------------------------------------------------------
// formatting helpers
// ---------------------------------------------------------------------------

pub fn bytes(b: u64) -> String {
    const K: f64 = 1024.0;
    let f = b as f64;
    if f >= K * K * K * K {
        format!("{:.2} TB", f / (K * K * K * K))
    } else if f >= K * K * K {
        let g = f / (K * K * K);
        if g >= 100.0 { format!("{:.0} GB", g) } else { format!("{:.1} GB", g) }
    } else if f >= K * K {
        format!("{:.0} MB", f / (K * K))
    } else if f >= K {
        format!("{:.0} KB", f / K)
    } else {
        format!("{b} B")
    }
}

/// Disk sizes are sold in decimal units (1 TB = 10^12 bytes).
pub fn bytes_decimal(b: u64) -> String {
    let f = b as f64;
    if f >= 1e12 {
        format!("{:.2} TB", f / 1e12)
    } else if f >= 1e9 {
        format!("{:.0} GB", f / 1e9)
    } else {
        format!("{:.0} MB", f / 1e6)
    }
}

pub fn mhz(m: u64) -> String {
    if m >= 1000 { format!("{:.2} GHz", m as f64 / 1000.0) } else { format!("{m} MHz") }
}

pub fn duration(secs: u64) -> String {
    let d = secs / 86400;
    let h = (secs % 86400) / 3600;
    let m = (secs % 3600) / 60;
    if d > 0 { crate::i18n::tf("{0} วัน {1} ชม. {2} นาที", &[(d).to_string(), (h).to_string(), (m).to_string()]) } else if h > 0 { crate::i18n::tf("{0} ชม. {1} นาที", &[(h).to_string(), (m).to_string()]) } else { crate::i18n::tf("{0} นาที", &[(m).to_string()]) }
}
