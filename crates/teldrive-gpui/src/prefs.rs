//! Persistent user preferences stored at
//! `$XDG_CONFIG_HOME/teldrive-gpui/prefs.json` (fallback: `~/.config/teldrive-gpui/prefs.json`).
//! Also provides XDG cache/downloads path helpers for the reader cache and native transfers.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::ThemeChoice;

fn default_locale() -> String {
    "en".to_string()
}
fn default_true() -> bool {
    true
}
fn default_thumb_width() -> f64 {
    208.0
}
fn default_upload_conflict() -> String {
    "rename".to_string()
}
fn default_upload_concurrency() -> f64 {
    4.0
}
fn default_upload_part_size_mib() -> f64 {
    512.0
}
fn default_reader_cache_limit_mib() -> u32 {
    256
}
fn default_caption_font_family() -> String {
    "sans".to_string()
}
fn default_caption_font_size() -> String {
    "medium".to_string()
}
fn default_caption_edge_style() -> String {
    "shadow".to_string()
}
fn default_caption_scale() -> f64 {
    100.0
}
fn default_caption_line_height() -> f64 {
    1.35
}
fn default_white() -> String {
    "#ffffff".to_string()
}
fn default_black() -> String {
    "#000000".to_string()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SavedWindowMode {
    #[default]
    Windowed,
    Maximized,
    Fullscreen,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedWindowState {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub mode: SavedWindowMode,
    #[serde(default)]
    pub display_id: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UserPrefs {
    #[serde(default)]
    pub theme: ThemeChoice,
    #[serde(default = "default_locale")]
    pub locale: String,
    #[serde(default = "default_true")]
    pub thumbnails: bool,
    #[serde(default = "default_thumb_width")]
    pub thumbnail_width: f64,
    #[serde(default = "default_true")]
    pub show_encryption: bool,
    #[serde(default)]
    pub upload_encrypt: bool,
    #[serde(default = "default_upload_conflict")]
    pub upload_conflict: String,
    #[serde(default = "default_upload_concurrency")]
    pub upload_concurrency: f64,
    #[serde(default = "default_upload_part_size_mib")]
    pub upload_part_size_mib: f64,
    #[serde(default = "default_true")]
    pub reader_cache_enabled: bool,
    #[serde(default = "default_reader_cache_limit_mib")]
    pub reader_cache_limit_mib: u32,
    #[serde(default = "default_true")]
    pub player_embedded_tracks: bool,
    #[serde(default)]
    pub player_embedded_shares: bool,
    #[serde(default = "default_caption_font_family")]
    pub caption_font_family: String,
    #[serde(default = "default_caption_font_size")]
    pub caption_font_size: String,
    #[serde(default = "default_caption_edge_style")]
    pub caption_edge_style: String,
    #[serde(default = "default_caption_scale")]
    pub caption_font_scale: f64,
    #[serde(default = "default_caption_scale")]
    pub caption_text_opacity: f64,
    #[serde(default)]
    pub caption_bg_opacity: f64,
    #[serde(default = "default_caption_line_height")]
    pub caption_line_height: f64,
    #[serde(default = "default_white")]
    pub caption_text_color: String,
    #[serde(default = "default_black")]
    pub caption_bg_color: String,
    #[serde(default = "default_black")]
    pub caption_edge_color: String,
    #[serde(default)]
    pub window_state: Option<SavedWindowState>,
}

impl Default for UserPrefs {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::default(),
            locale: default_locale(),
            thumbnails: default_true(),
            thumbnail_width: default_thumb_width(),
            show_encryption: default_true(),
            upload_encrypt: false,
            upload_conflict: default_upload_conflict(),
            upload_concurrency: default_upload_concurrency(),
            upload_part_size_mib: default_upload_part_size_mib(),
            reader_cache_enabled: default_true(),
            reader_cache_limit_mib: default_reader_cache_limit_mib(),
            player_embedded_tracks: default_true(),
            player_embedded_shares: false,
            caption_font_family: default_caption_font_family(),
            caption_font_size: default_caption_font_size(),
            caption_edge_style: default_caption_edge_style(),
            caption_font_scale: default_caption_scale(),
            caption_text_opacity: default_caption_scale(),
            caption_bg_opacity: 0.0,
            caption_line_height: default_caption_line_height(),
            caption_text_color: default_white(),
            caption_bg_color: default_black(),
            caption_edge_color: default_black(),
            window_state: None,
        }
    }
}

fn prefs_path() -> Option<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        let trimmed = xdg.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed).join("teldrive-gpui").join("prefs.json"));
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            let trimmed = appdata.trim();
            if !trimmed.is_empty() {
                return Some(PathBuf::from(trimmed).join("teldrive-gpui").join("prefs.json"));
            }
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            let trimmed = profile.trim();
            if !trimmed.is_empty() {
                return Some(
                    PathBuf::from(trimmed)
                        .join(".config")
                        .join("teldrive-gpui")
                        .join("prefs.json"),
                );
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            let trimmed = home.trim();
            if !trimmed.is_empty() {
                return Some(
                    PathBuf::from(trimmed)
                        .join("Library")
                        .join("Application Support")
                        .join("teldrive-gpui")
                        .join("prefs.json"),
                );
            }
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

pub fn cache_root_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_CACHE_HOME") {
        let trimmed = xdg.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join("teldrive-gpui");
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let trimmed = local.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed).join("teldrive-gpui").join("cache");
            }
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            let trimmed = profile.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed).join(".cache").join("teldrive-gpui");
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            let trimmed = home.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed)
                    .join("Library")
                    .join("Caches")
                    .join("teldrive-gpui");
            }
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let trimmed = home.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join(".cache").join("teldrive-gpui");
        }
    }
    std::env::temp_dir().join("teldrive-gpui-cache")
}

pub fn reader_cache_dir() -> PathBuf {
    cache_root_dir().join("reader")
}

pub fn thumbnail_cache_dir() -> PathBuf {
    cache_root_dir().join("thumbnails")
}

pub fn default_downloads_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_DOWNLOAD_DIR") {
        let trimmed = xdg.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    #[cfg(target_os = "windows")]
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let trimmed = profile.trim();
        if !trimmed.is_empty() {
            let dl = PathBuf::from(trimmed).join("Downloads");
            if dl.exists() || std::fs::create_dir_all(&dl).is_ok() {
                return dl;
            }
            return PathBuf::from(trimmed);
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let trimmed = home.trim();
        if !trimmed.is_empty() {
            let dl = PathBuf::from(trimmed).join("Downloads");
            if dl.exists() || std::fs::create_dir_all(&dl).is_ok() {
                return dl;
            }
            return PathBuf::from(trimmed);
        }
    }
    std::env::temp_dir()
}

/// Measure `(file_count, total_bytes)` currently stored in the on-disk reader cache.
pub fn reader_cache_usage() -> (u32, u64) {
    let dir = reader_cache_dir();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return (0, 0);
    };
    let mut files = 0u32;
    let mut bytes = 0u64;
    for entry in entries.flatten() {
        if let Ok(meta) = entry.metadata() {
            if meta.is_file() {
                files += 1;
                bytes = bytes.saturating_add(meta.len());
            }
        }
    }
    (files, bytes)
}

/// Clear all files in the on-disk reader cache.
pub fn clear_reader_cache() {
    let dir = reader_cache_dir();
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Enforce the configured reader cache size limit (in MiB) by evicting oldest files first.
pub fn trim_reader_cache(limit_mib: u32) {
    let limit_bytes = (limit_mib as u64).saturating_mul(1024 * 1024);
    let dir = reader_cache_dir();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    let mut items: Vec<(PathBuf, u64, std::time::SystemTime)> = entries
        .flatten()
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            if !meta.is_file() {
                return None;
            }
            let modified = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
            Some((e.path(), meta.len(), modified))
        })
        .collect();
    let mut total: u64 = items.iter().map(|(_, len, _)| *len).sum();
    if total <= limit_bytes {
        return;
    }
    items.sort_by_key(|(_, _, modified)| *modified);
    for (path, len, _) in items {
        if total <= limit_bytes {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
        }
    }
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

pub fn save_window_state(state: SavedWindowState) {
    let mut prefs = load();
    prefs.window_state = Some(state);
    save(&prefs);
}

pub fn intern_locale(s: &str) -> &'static str {
    match s {
        "zh-CN" => "zh-CN",
        "es" => "es",
        "de" => "de",
        "ru" => "ru",
        "hi" => "hi",
        _ => "en",
    }
}

pub fn intern_upload_conflict(s: &str) -> &'static str {
    match s {
        "overwrite" => "overwrite",
        "skip" => "skip",
        _ => "rename",
    }
}

pub fn intern_caption_font_family(s: &str) -> &'static str {
    match s {
        "serif" => "serif",
        "mono" => "mono",
        "casual" => "casual",
        _ => "sans",
    }
}

pub fn intern_caption_font_size(s: &str) -> &'static str {
    match s {
        "small" => "small",
        "large" => "large",
        "xlarge" => "xlarge",
        _ => "medium",
    }
}

pub fn intern_caption_edge_style(s: &str) -> &'static str {
    match s {
        "none" => "none",
        "outline" => "outline",
        "raised" => "raised",
        "depressed" => "depressed",
        _ => "shadow",
    }
}

pub fn intern_caption_color(s: &str, fallback: &'static str) -> &'static str {
    match s {
        "#ffffff" => "#ffffff",
        "#000000" => "#000000",
        "#ffff00" => "#ffff00",
        "#00ffff" => "#00ffff",
        "#00ff00" => "#00ff00",
        "#ff00ff" => "#ff00ff",
        "#ff0000" => "#ff0000",
        "#0000ff" => "#0000ff",
        _ => fallback,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_prefs_backward_compat_without_window_state() {
        let json = r#"{"theme":"dark","locale":"en"}"#;
        let prefs: UserPrefs = serde_json::from_str(json).expect("legacy prefs should parse");
        assert_eq!(prefs.theme, ThemeChoice::Dark);
        assert!(prefs.window_state.is_none());
    }

    #[test]
    fn user_prefs_roundtrip_window_state() {
        let mut prefs = UserPrefs::default();
        prefs.window_state = Some(SavedWindowState {
            x: 120.0,
            y: 80.0,
            width: 1440.0,
            height: 900.0,
            mode: SavedWindowMode::Maximized,
            display_id: Some(42),
        });
        let raw = serde_json::to_string(&prefs).expect("serialize");
        let parsed: UserPrefs = serde_json::from_str(&raw).expect("deserialize");
        assert_eq!(parsed.window_state, prefs.window_state);
    }
}
