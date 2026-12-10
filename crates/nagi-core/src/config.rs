use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::paths;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WallpaperMode {
    Cover,
    Contain,
    Center,
    Gradient,
    Solid,
}

impl WallpaperMode {
    pub const ALL: &'static [WallpaperMode] = &[
        WallpaperMode::Cover,
        WallpaperMode::Contain,
        WallpaperMode::Center,
        WallpaperMode::Gradient,
        WallpaperMode::Solid,
    ];

    pub fn label_ja(self) -> &'static str {
        match self {
            Self::Cover => "画面全体にフィット (Cover)",
            Self::Contain => "全体を表示 (Contain)",
            Self::Center => "中央配置 (Center)",
            Self::Gradient => "テーマグラデーション (省メモリ)",
            Self::Solid => "単色 (最省電力)",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WallpaperConfig {
    pub path: Option<PathBuf>,
    pub mode: WallpaperMode,
    pub solid_color: String,
}

impl Default for WallpaperConfig {
    fn default() -> Self {
        Self {
            path: discover_default_wallpaper(),
            mode: WallpaperMode::Cover,
            solid_color: "#0E1726".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuickLaunchEntry {
    pub name: String,
    pub exec: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub desktop_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowConfig {
    pub show_titlebar: bool,
    pub edge_snap: bool,
    pub snap_threshold_px: i32,
    pub focus_follows_mouse: bool,
    pub gap_px: i32,
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            show_titlebar: true,
            edge_snap: true,
            snap_threshold_px: 20,
            focus_follows_mouse: false,
            gap_px: 8,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct IndicatorConfig {
    pub clock_format: String,
    /// Disabled by default so the compositor wakes only once per minute when idle.
    pub show_seconds: bool,
    pub show_tray: bool,
    pub show_bluetooth: bool,
    pub show_wifi: bool,
    pub show_brightness: bool,
    pub show_volume: bool,
    pub show_battery: bool,
    pub margin_top: i32,
    pub margin_right: i32,
}

impl Default for IndicatorConfig {
    fn default() -> Self {
        Self {
            clock_format: "%m/%d %H:%M".into(),
            show_seconds: false,
            show_tray: true,
            show_bluetooth: true,
            show_wifi: true,
            show_brightness: true,
            show_volume: true,
            show_battery: true,
            margin_top: 10,
            margin_right: 12,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PowerConfig {
    /// System indicator poll interval while running on battery (seconds).
    pub poll_interval_battery_secs: u64,
    /// System indicator poll interval while plugged into AC power (seconds).
    pub poll_interval_ac_secs: u64,
    /// Idle screen DPMS turn-off timeout on TTY/DRM (0 = disabled).
    pub idle_dpms_secs: u64,
    /// Battery warning threshold (%).
    pub low_battery_percent: u8,
    /// Damage-tracked event-driven redraw (keeps idle CPU near 0%).
    pub event_driven_redraw: bool,
}

impl Default for PowerConfig {
    fn default() -> Self {
        Self {
            poll_interval_battery_secs: 15,
            poll_interval_ac_secs: 8,
            idle_dpms_secs: 300,
            low_battery_percent: 15,
            event_driven_redraw: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InputConfig {
    pub kb_layout: String,
    pub kb_variant: String,
    pub kb_options: String,
    pub natural_scroll: bool,
    pub tap_to_click: bool,
    pub repeat_delay_ms: i32,
    pub repeat_rate: i32,
}

impl Default for InputConfig {
    fn default() -> Self {
        Self {
            kb_layout: "jp".into(),
            kb_variant: String::new(),
            kb_options: String::new(),
            natural_scroll: true,
            tap_to_click: true,
            repeat_delay_ms: 220,
            repeat_rate: 30,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NagiConfig {
    pub theme: String,
    pub terminal: String,
    pub browser: String,
    pub autostart: Vec<String>,
    pub wallpaper: WallpaperConfig,
    pub quick_launcher: Vec<QuickLaunchEntry>,
    pub window: WindowConfig,
    pub indicator: IndicatorConfig,
    pub power: PowerConfig,
    pub input: InputConfig,
}

impl Default for NagiConfig {
    fn default() -> Self {
        let terminal = detect_default_terminal();
        let browser = detect_default_browser();
        Self {
            theme: "nagi-dark".into(),
            terminal: terminal.clone(),
            browser: browser.clone(),
            autostart: Vec::new(),
            wallpaper: WallpaperConfig::default(),
            quick_launcher: default_quick_launcher(&terminal, &browser),
            window: WindowConfig::default(),
            indicator: IndicatorConfig::default(),
            power: PowerConfig::default(),
            input: InputConfig::default(),
        }
    }
}

impl NagiConfig {
    pub fn load_or_default() -> Self {
        let path = paths::config_file();
        if path.exists() {
            match Self::load_from(&path) {
                Ok(cfg) => return cfg,
                Err(err) => {
                    tracing::warn!("Failed to parse {}: {err:#}; using defaults", path.display());
                }
            }
        }
        let cfg = Self::default();
        let _ = cfg.save();
        cfg
    }

    pub fn load_from(path: &Path) -> Result<Self> {
        let raw = fs::read_to_string(path)
            .with_context(|| format!("failed to read config {}", path.display()))?;
        toml::from_str(&raw).with_context(|| format!("failed to parse TOML {}", path.display()))
    }

    pub fn save(&self) -> Result<PathBuf> {
        let path = paths::config_file();
        self.save_to(&path)?;
        Ok(path)
    }

    pub fn save_to(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let encoded = toml::to_string_pretty(self).context("failed to serialize NagiConfig")?;
        fs::write(path, encoded)
            .with_context(|| format!("failed to write config {}", path.display()))
    }
}

pub fn detect_default_terminal() -> String {
    for candidate in [
        "foot",
        "alacritty",
        "kitty",
        "wezterm",
        "ghostty",
        "konsole",
        "ptyxis",
        "gnome-terminal",
        "xfce4-terminal",
        "xterm",
    ] {
        if command_exists(candidate) {
            return candidate.to_string();
        }
    }
    "x-terminal-emulator".to_string()
}

pub fn detect_default_browser() -> String {
    for candidate in [
        "firefox",
        "google-chrome",
        "chromium",
        "chromium-browser",
        "brave-browser",
        "vivaldi",
        "epiphany",
    ] {
        if command_exists(candidate) {
            return candidate.to_string();
        }
    }
    "xdg-open https://www.google.com".to_string()
}

fn default_quick_launcher(terminal: &str, browser: &str) -> Vec<QuickLaunchEntry> {
    let mut list = vec![
        QuickLaunchEntry {
            name: "ターミナル".into(),
            exec: terminal.into(),
            icon: Some("utilities-terminal".into()),
            desktop_id: None,
        },
        QuickLaunchEntry {
            name: "ブラウザ".into(),
            exec: browser.into(),
            icon: Some("web-browser".into()),
            desktop_id: None,
        },
    ];
    for (bin, label, icon) in [
        ("dolphin", "ファイル (Dolphin)", "system-file-manager"),
        ("nautilus", "ファイル (Files)", "system-file-manager"),
        ("thunar", "ファイル (Thunar)", "system-file-manager"),
        ("code", "VS Code", "code"),
    ] {
        if command_exists(bin) {
            list.push(QuickLaunchEntry {
                name: label.into(),
                exec: bin.into(),
                icon: Some(icon.into()),
                desktop_id: None,
            });
            break;
        }
    }
    list
}

pub fn command_exists(cmd: &str) -> bool {
    let Some(bin) = cmd.split_whitespace().next() else {
        return false;
    };
    if bin.contains('/') {
        return Path::new(bin).is_file();
    }
    std::env::var_os("PATH")
        .map(|paths| {
            std::env::split_paths(&paths).any(|dir| {
                let candidate = dir.join(bin);
                candidate.is_file()
            })
        })
        .unwrap_or(false)
}

pub fn discover_wallpapers() -> Vec<PathBuf> {
    let home = paths::home_dir();
    let dirs = [
        home.join("Pictures"),
        home.join("ピクチャ"),
        home.join(".local/share/backgrounds"),
        home.join(".local/share/wallpapers"),
        PathBuf::from("/usr/share/backgrounds"),
        PathBuf::from("/usr/share/wallpapers"),
    ];
    let mut found = Vec::new();
    for dir in dirs {
        collect_images_bounded(&dir, 0, 3, &mut found);
    }
    found.sort();
    found.dedup();
    found
}

fn discover_default_wallpaper() -> Option<PathBuf> {
    discover_wallpapers().into_iter().next()
}

fn collect_images_bounded(dir: &Path, depth: usize, max_depth: usize, out: &mut Vec<PathBuf>) {
    if depth > max_depth || out.len() >= 120 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_images_bounded(&path, depth + 1, max_depth, out);
        } else if let Some(ext) = path.extension().and_then(|e| e.to_str())
            && matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "webp"
            )
        {
            out.push(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrip() {
        let cfg = NagiConfig::default();
        let encoded = toml::to_string_pretty(&cfg).unwrap();
        let decoded: NagiConfig = toml::from_str(&encoded).unwrap();
        assert_eq!(cfg.theme, decoded.theme);
        assert_eq!(cfg.power, decoded.power);
        assert_eq!(cfg.indicator, decoded.indicator);
    }
}
