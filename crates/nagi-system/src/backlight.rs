use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BacklightStatus {
    pub available: bool,
    pub percent: u8,
}

impl Default for BacklightStatus {
    fn default() -> Self {
        Self {
            available: false,
            percent: 100,
        }
    }
}

pub fn read_backlight() -> BacklightStatus {
    let Some((dir, cur, max)) = find_primary_backlight() else {
        return BacklightStatus::default();
    };
    let _ = dir;
    if max == 0 {
        return BacklightStatus::default();
    }
    let pct = ((cur as f64 / max as f64) * 100.0).round().clamp(1.0, 100.0) as u8;
    BacklightStatus {
        available: true,
        percent: pct,
    }
}

pub fn set_backlight_percent(target_pct: i32) -> bool {
    let pct = target_pct.clamp(2, 100);
    let Some((dir, _cur, max)) = find_primary_backlight() else {
        return false;
    };
    let raw = (((pct as f64 / 100.0) * max as f64).round() as u64).clamp(1, max);

    // 1. Direct sysfs write (fastest, zero fork if user has udev backlight permissions)
    if fs::write(dir.join("brightness"), raw.to_string()).is_ok() {
        return true;
    }

    // 2. Unprivileged systemd-logind D-Bus SetBrightness (works out-of-the-box on Ubuntu/systemd!)
    if let Some(dev_name) = dir.file_name().and_then(|n| n.to_str())
        && set_brightness_via_logind(dev_name, raw as u32)
    {
        return true;
    }

    // 3. Fallback to brightnessctl if installed
    Command::new("brightnessctl")
        .args(["set", &format!("{pct}%")])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn adjust_backlight_percent(delta: i32) -> u8 {
    let cur = read_backlight();
    if !cur.available {
        return cur.percent;
    }
    let next = (cur.percent as i32 + delta).clamp(2, 100);
    let _ = set_backlight_percent(next);
    read_backlight().percent
}

fn set_brightness_via_logind(device_name: &str, raw_value: u32) -> bool {
    let Ok(conn) = zbus::blocking::Connection::system() else {
        return false;
    };
    conn.call_method(
        Some("org.freedesktop.login1"),
        "/org/freedesktop/login1/session/auto",
        Some("org.freedesktop.login1.Session"),
        "SetBrightness",
        &("backlight", device_name, raw_value),
    )
    .is_ok()
}

fn find_primary_backlight() -> Option<(PathBuf, u64, u64)> {
    let base = Path::new("/sys/class/backlight");
    let entries = fs::read_dir(base).ok()?;
    let mut best: Option<(PathBuf, u64, u64)> = None;
    for entry in entries.flatten() {
        let dir = entry.path();
        let max = fs::read_to_string(dir.join("max_brightness"))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);
        let cur = fs::read_to_string(dir.join("brightness"))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);
        if max > 0 && best.as_ref().map(|b| max > b.2).unwrap_or(true) {
            best = Some((dir, cur, max));
        }
    }
    best
}
