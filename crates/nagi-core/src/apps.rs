use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::paths;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppEntry {
    pub desktop_id: String,
    pub name: String,
    pub generic_name: Option<String>,
    pub exec: String,
    pub icon_name: Option<String>,
    pub icon_path: Option<PathBuf>,
    pub categories: Vec<String>,
    pub terminal: bool,
}

pub struct DesktopScanner {
    icon_cache: HashMap<String, Option<PathBuf>>,
    icon_search_dirs: Vec<PathBuf>,
}

impl Default for DesktopScanner {
    fn default() -> Self {
        Self::new()
    }
}

impl DesktopScanner {
    pub fn new() -> Self {
        let home = paths::home_dir();
        let icon_search_dirs = vec![
            home.join(".local/share/icons"),
            home.join(".icons"),
            PathBuf::from("/usr/share/icons"),
            PathBuf::from("/usr/local/share/icons"),
            PathBuf::from("/var/lib/flatpak/exports/share/icons"),
            PathBuf::from("/usr/share/pixmaps"),
        ];
        Self {
            icon_cache: HashMap::new(),
            icon_search_dirs,
        }
    }

    pub fn scan_applications(&mut self) -> Vec<AppEntry> {
        let home = paths::home_dir();
        let app_dirs = [
            home.join(".local/share/applications"),
            PathBuf::from("/var/lib/flatpak/exports/share/applications"),
            PathBuf::from("/var/lib/snapd/desktop/applications"),
            PathBuf::from("/usr/local/share/applications"),
            PathBuf::from("/usr/share/applications"),
        ];

        let mut seen_ids = HashSet::new();
        let mut apps = Vec::new();

        for dir in app_dirs {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                    continue;
                }
                let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if !seen_ids.insert(file_name.to_string()) {
                    continue;
                }
                if let Some(mut app) = parse_desktop_file(&path, file_name) {
                    if let Some(ref icon_name) = app.icon_name {
                        app.icon_path = self.resolve_icon(icon_name);
                    }
                    apps.push(app);
                }
            }
        }

        apps.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        apps
    }

    pub fn resolve_icon(&mut self, icon_name: &str) -> Option<PathBuf> {
        let trimmed = icon_name.trim();
        if trimmed.is_empty() {
            return None;
        }
        if let Some(cached) = self.icon_cache.get(trimmed) {
            return cached.clone();
        }

        let direct = Path::new(trimmed);
        if direct.is_absolute() && direct.is_file() {
            let p = Some(direct.to_path_buf());
            self.icon_cache.insert(trimmed.to_string(), p.clone());
            return p;
        }

        let found = self.search_icon_in_themes(trimmed);
        self.icon_cache.insert(trimmed.to_string(), found.clone());
        found
    }

    fn search_icon_in_themes(&self, name: &str) -> Option<PathBuf> {
        let themes = [
            "breeze-dark",
            "breeze",
            "Papirus-Dark",
            "Papirus",
            "Yaru",
            "Adwaita",
            "hicolor",
        ];
        let subdirs = [
            "apps/24",
            "apps/32",
            "apps/48",
            "24x24/apps",
            "32x32/apps",
            "48x48/apps",
            "64x64/apps",
            "128x128/apps",
            "scalable/apps",
            "apps/scalable",
            "status/24",
            "devices/24",
            "categories/24",
            "24x24/devices",
            "32x32/devices",
            "48x48/status",
        ];
        let exts = ["png", "svg"];

        for base in &self.icon_search_dirs {
            if !base.exists() {
                continue;
            }
            // Pixmaps root check
            for ext in exts {
                let direct = base.join(format!("{name}.{ext}"));
                if direct.is_file() {
                    return Some(direct);
                }
            }
            for theme in themes {
                let theme_dir = base.join(theme);
                if !theme_dir.is_dir() {
                    continue;
                }
                for sub in subdirs {
                    let dir = theme_dir.join(sub);
                    if !dir.is_dir() {
                        continue;
                    }
                    for ext in exts {
                        let candidate = dir.join(format!("{name}.{ext}"));
                        if candidate.is_file() {
                            return Some(candidate);
                        }
                    }
                }
            }
        }
        None
    }
}

pub fn parse_desktop_file(path: &Path, desktop_id: &str) -> Option<AppEntry> {
    let raw = fs::read_to_string(path).ok()?;
    let mut in_entry = false;
    let mut name = None;
    let mut name_ja = None;
    let mut generic_name = None;
    let mut generic_name_ja = None;
    let mut exec = None;
    let mut icon = None;
    let mut categories = Vec::new();
    let mut no_display = false;
    let mut hidden = false;
    let mut terminal = false;
    let mut entry_type = None;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_entry = trimmed == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((k, v)) = trimmed.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        match key {
            "Type" => entry_type = Some(val.to_string()),
            "Name" => name = Some(val.to_string()),
            "Name[ja]" | "Name[ja_JP]" => name_ja = Some(val.to_string()),
            "GenericName" => generic_name = Some(val.to_string()),
            "GenericName[ja]" => generic_name_ja = Some(val.to_string()),
            "Exec" => exec = Some(clean_desktop_exec(val)),
            "Icon" => icon = Some(val.to_string()),
            "Categories" => {
                categories = val
                    .split(';')
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string)
                    .collect();
            }
            "NoDisplay" => no_display = val.eq_ignore_ascii_case("true"),
            "Hidden" => hidden = val.eq_ignore_ascii_case("true"),
            "Terminal" => terminal = val.eq_ignore_ascii_case("true"),
            _ => {}
        }
    }

    if no_display || hidden || entry_type.as_deref() != Some("Application") {
        return None;
    }
    let final_name = name_ja.or(name)?;
    let final_exec = exec.filter(|e| !e.is_empty())?;

    Some(AppEntry {
        desktop_id: desktop_id.to_string(),
        name: final_name,
        generic_name: generic_name_ja.or(generic_name),
        exec: final_exec,
        icon_name: icon,
        icon_path: None,
        categories,
        terminal,
    })
}

pub fn clean_desktop_exec(raw: &str) -> String {
    raw.split_whitespace()
        .filter(|tok| {
            !matches!(
                *tok,
                "%f" | "%F" | "%u" | "%U" | "%d" | "%D" | "%n" | "%N" | "%i" | "%c" | "%k" | "%v"
                    | "%m"
            )
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_desktop_exec_placeholders() {
        assert_eq!(
            clean_desktop_exec("/usr/bin/firefox %u"),
            "/usr/bin/firefox"
        );
        assert_eq!(
            clean_desktop_exec("code --new-window %F"),
            "code --new-window"
        );
    }
}
