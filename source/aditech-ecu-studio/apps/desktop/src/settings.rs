//! Settings and the data folder.

use std::path::PathBuf;

/// %APPDATA%\Aditech\ECU Studio (or ~/.config/Aditech/ECU Studio elsewhere).
pub fn data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("ADITECH_ECU_DATA") {
        return PathBuf::from(d);
    }
    let base = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("Aditech").join("ECU Studio")
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {
    /// professional mode (all tools) or beginner mode (guided, fewer tools)
    pub pro: bool,
    /// keep a copy of every unknown file in the library when it is opened
    pub auto_backup: bool,
    /// ELM327: last port and speed
    pub port: String,
    pub baud: u32,
    pub tcp: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { pro: false, auto_backup: true, port: String::new(), baud: 38400, tcp: "192.168.0.10:35000".into() }
    }
}

impl Settings {
    fn path() -> PathBuf {
        data_dir().join("settings.json")
    }

    pub fn load() -> Settings {
        std::fs::read_to_string(Self::path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn save(&self) {
        let _ = std::fs::create_dir_all(data_dir());
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(Self::path(), s);
        }
    }
}
