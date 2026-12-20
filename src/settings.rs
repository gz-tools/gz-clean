//! User settings, stored as JSON in `%APPDATA%\gz-clean\settings.json`.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// 0 = follow Windows, 1 = Spanish, 2 = English.
    pub language: i32,
    /// 0 = follow Windows, 1 = light, 2 = dark.
    pub theme: i32,
    /// Create a System Restore point before uninstalling.
    pub restore_point: bool,
    /// Uninstall silently when the program supports it.
    pub quiet_uninstall: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { language: 0, theme: 0, restore_point: true, quiet_uninstall: true }
    }
}

pub fn data_dir() -> PathBuf {
    dirs::config_dir().unwrap_or_else(std::env::temp_dir).join("gz-clean")
}

fn file() -> PathBuf {
    data_dir().join("settings.json")
}

impl Settings {
    pub fn load() -> Settings {
        std::fs::read_to_string(file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn save(&self) {
        let path = file();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, json);
        }
    }
}
