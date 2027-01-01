//! Lightweight persistent user preferences stored at
//! `$XDG_CONFIG_HOME/teldrive-gpui/prefs.json` (fallback: `~/.config/teldrive-gpui/prefs.json`).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::ThemeChoice;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct UserPrefs {
    #[serde(default)]
    pub theme: ThemeChoice,
}

fn prefs_path() -> Option<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        let trimmed = xdg.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed).join("teldrive-gpui").join("prefs.json"));
        }
    }
    let home = std::env::var("HOME").ok()?;
    let trimmed = home.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(
        PathBuf::from(trimmed)
            .join(".config")
            .join("teldrive-gpui")
            .join("prefs.json"),
    )
}

pub fn load() -> UserPrefs {
    let Some(path) = prefs_path() else {
        return UserPrefs::default();
    };
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return UserPrefs::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save(prefs: &UserPrefs) {
    let Some(path) = prefs_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let Ok(json) = serde_json::to_string_pretty(prefs) else {
        return;
    };
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, &json).is_ok() {
        if std::fs::rename(&tmp, &path).is_err() {
            let _ = std::fs::write(&path, &json);
            let _ = std::fs::remove_file(&tmp);
        }
    } else {
        let _ = std::fs::write(&path, &json);
    }
}

pub fn save_theme(theme: ThemeChoice) {
    let mut prefs = load();
    prefs.theme = theme;
    save(&prefs);
}
