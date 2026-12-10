use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use anyhow::{Context, Result, anyhow};
use serde::{Deserialize, Serialize};

use crate::paths;

/// 8-bit RGBA color serialized as `#RRGGBB` or `#RRGGBBAA`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RgbaColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl RgbaColor {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub fn with_alpha(mut self, a: u8) -> Self {
        self.a = a;
        self
    }

    pub fn to_hex(self) -> String {
        if self.a == 255 {
            format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
        } else {
            format!("#{:02X}{:02X}{:02X}{:02X}", self.r, self.g, self.b, self.a)
        }
    }

    pub fn to_hex_rgba(self) -> String {
        format!("#{:02X}{:02X}{:02X}{:02X}", self.r, self.g, self.b, self.a)
    }

    pub fn to_f32_array(self) -> [f32; 4] {
        [
            self.r as f32 / 255.0,
            self.g as f32 / 255.0,
            self.b as f32 / 255.0,
            self.a as f32 / 255.0,
        ]
    }
}

impl fmt::Display for RgbaColor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

impl FromStr for RgbaColor {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        let trimmed = s.trim().trim_start_matches('#');
        match trimmed.len() {
            6 => {
                let r = u8::from_str_radix(&trimmed[0..2], 16)?;
                let g = u8::from_str_radix(&trimmed[2..4], 16)?;
                let b = u8::from_str_radix(&trimmed[4..6], 16)?;
                Ok(Self::new(r, g, b, 255))
            }
            8 => {
                let r = u8::from_str_radix(&trimmed[0..2], 16)?;
                let g = u8::from_str_radix(&trimmed[2..4], 16)?;
                let b = u8::from_str_radix(&trimmed[4..6], 16)?;
                let a = u8::from_str_radix(&trimmed[6..8], 16)?;
                Ok(Self::new(r, g, b, a))
            }
            _ => Err(anyhow!(
                "invalid hex color '{s}': expected #RRGGBB or #RRGGBBAA"
            )),
        }
    }
}

impl Serialize for RgbaColor {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_hex_rgba())
    }
}

impl<'de> Deserialize<'de> for RgbaColor {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        RgbaColor::from_str(&s).map_err(serde::de::Error::custom)
    }
}

/// Complete visual theme for Nagi WM (indicator pill, right-click menu, minimal window decorations, fallback wallpaper).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Theme {
    pub name: String,
    pub slug: String,
    pub author: String,

    /// Calm gradient colors rendered when no image wallpaper is set or in Gradient mode.
    pub wallpaper_top: RgbaColor,
    pub wallpaper_bottom: RgbaColor,

    /// Top-right floating indicator pill colors (set alpha=0 for completely bare text/icons on wallpaper).
    pub indicator_bg: RgbaColor,
    pub indicator_border: RgbaColor,
    pub indicator_hover_bg: RgbaColor,

    /// Right-click menu & indicator mini-popover colors.
    pub menu_bg: RgbaColor,
    pub menu_border: RgbaColor,
    pub menu_hover_bg: RgbaColor,
    pub menu_separator: RgbaColor,

    /// Typography & semantic palette.
    pub text_primary: RgbaColor,
    pub text_muted: RgbaColor,
    pub accent: RgbaColor,
    pub success: RgbaColor,
    pub warning: RgbaColor,
    pub danger: RgbaColor,

    /// Minimal floating window titlebar & border colors.
    pub titlebar_active_bg: RgbaColor,
    pub titlebar_inactive_bg: RgbaColor,
    pub titlebar_text_active: RgbaColor,
    pub titlebar_text_inactive: RgbaColor,
    pub border_active: RgbaColor,
    pub border_inactive: RgbaColor,

    /// Geometry & typography metrics.
    pub corner_radius: f32,
    pub border_width: u32,
    pub titlebar_height: u32,
    pub indicator_height: u32,
    pub menu_item_height: u32,
    pub font_family: String,
    pub font_size: f32,
    pub shadow_alpha: u8,
}

impl Default for Theme {
    fn default() -> Self {
        Self::nagi_dark()
    }
}

impl Theme {
    /// Signature default theme: deep calm sea dusk with translucent glass pill.
    pub fn nagi_dark() -> Self {
        Self {
            name: "Nagi Dark (凪)".into(),
            slug: "nagi-dark".into(),
            author: "Nagi Project".into(),
            wallpaper_top: RgbaColor::rgb(0x0E, 0x17, 0x26),
            wallpaper_bottom: RgbaColor::rgb(0x1B, 0x2A, 0x41),
            indicator_bg: RgbaColor::new(0x10, 0x16, 0x22, 0xBF),
            indicator_border: RgbaColor::new(0x7A, 0xA2, 0xF7, 0x38),
            indicator_hover_bg: RgbaColor::new(0x7A, 0xA2, 0xF7, 0x30),
            menu_bg: RgbaColor::new(0x12, 0x18, 0x24, 0xEA),
            menu_border: RgbaColor::new(0x7A, 0xA2, 0xF7, 0x40),
            menu_hover_bg: RgbaColor::new(0x3D, 0x59, 0xA1, 0x70),
            menu_separator: RgbaColor::new(0xFF, 0xFF, 0xFF, 0x16),
            text_primary: RgbaColor::rgb(0xE6, 0xED, 0xF7),
            text_muted: RgbaColor::rgb(0x94, 0xA3, 0xB8),
            accent: RgbaColor::rgb(0x7A, 0xA2, 0xF7),
            success: RgbaColor::rgb(0x73, 0xDA, 0xCA),
            warning: RgbaColor::rgb(0xE0, 0xAF, 0x68),
            danger: RgbaColor::rgb(0xF7, 0x76, 0x8E),
            titlebar_active_bg: RgbaColor::new(0x16, 0x1E, 0x2E, 0xF2),
            titlebar_inactive_bg: RgbaColor::new(0x11, 0x16, 0x22, 0xD8),
            titlebar_text_active: RgbaColor::rgb(0xE6, 0xED, 0xF7),
            titlebar_text_inactive: RgbaColor::rgb(0x6E, 0x7B, 0x91),
            border_active: RgbaColor::new(0x7A, 0xA2, 0xF7, 0xB0),
            border_inactive: RgbaColor::new(0x2D, 0x37, 0x48, 0x90),
            corner_radius: 10.0,
            border_width: 1,
            titlebar_height: 26,
            indicator_height: 30,
            menu_item_height: 32,
            font_family: "Noto Sans CJK JP".into(),
            font_size: 13.0,
            shadow_alpha: 72,
        }
    }

    /// OLED battery-saver ink black theme.
    pub fn sumi_oled() -> Self {
        Self {
            name: "Sumi (墨・省電力OLED)".into(),
            slug: "sumi".into(),
            wallpaper_top: RgbaColor::rgb(0x05, 0x05, 0x07),
            wallpaper_bottom: RgbaColor::rgb(0x0D, 0x10, 0x14),
            indicator_bg: RgbaColor::new(0x08, 0x09, 0x0C, 0xC8),
            indicator_border: RgbaColor::new(0xFF, 0xFF, 0xFF, 0x1E),
            indicator_hover_bg: RgbaColor::new(0xFF, 0xFF, 0xFF, 0x1A),
            menu_bg: RgbaColor::new(0x09, 0x0A, 0x0E, 0xF2),
            menu_border: RgbaColor::new(0xFF, 0xFF, 0xFF, 0x22),
            menu_hover_bg: RgbaColor::new(0xFF, 0xFF, 0xFF, 0x1C),
            text_primary: RgbaColor::rgb(0xEC, 0xEF, 0xF4),
            text_muted: RgbaColor::rgb(0x7C, 0x84, 0x92),
            accent: RgbaColor::rgb(0xA3, 0xBE, 0x8C),
            titlebar_active_bg: RgbaColor::new(0x0B, 0x0D, 0x11, 0xFA),
            titlebar_inactive_bg: RgbaColor::new(0x06, 0x07, 0x09, 0xEB),
            border_active: RgbaColor::new(0xA3, 0xBE, 0x8C, 0x99),
            border_inactive: RgbaColor::new(0x22, 0x26, 0x2E, 0x99),
            ..Self::nagi_dark()
        }
    }

    /// Calm forest matcha green theme.
    pub fn matcha() -> Self {
        Self {
            name: "Matcha (抹茶)".into(),
            slug: "matcha".into(),
            wallpaper_top: RgbaColor::rgb(0x11, 0x1C, 0x17),
            wallpaper_bottom: RgbaColor::rgb(0x1E, 0x31, 0x28),
            indicator_bg: RgbaColor::new(0x12, 0x1E, 0x18, 0xC4),
            indicator_border: RgbaColor::new(0x8F, 0xBC, 0x8F, 0x42),
            indicator_hover_bg: RgbaColor::new(0x8F, 0xBC, 0x8F, 0x2E),
            menu_bg: RgbaColor::new(0x14, 0x21, 0x1A, 0xEE),
            menu_border: RgbaColor::new(0x8F, 0xBC, 0x8F, 0x45),
            menu_hover_bg: RgbaColor::new(0x3B, 0x5E, 0x49, 0x7A),
            accent: RgbaColor::rgb(0x98, 0xC3, 0x79),
            titlebar_active_bg: RgbaColor::new(0x17, 0x26, 0x1E, 0xF4),
            titlebar_inactive_bg: RgbaColor::new(0x11, 0x1B, 0x15, 0xDC),
            border_active: RgbaColor::new(0x98, 0xC3, 0x79, 0xAA),
            ..Self::nagi_dark()
        }
    }

    /// Evening cherry blossom theme.
    pub fn sakura_yoru() -> Self {
        Self {
            name: "Yozakura (夜桜)".into(),
            slug: "yozakura".into(),
            wallpaper_top: RgbaColor::rgb(0x1C, 0x13, 0x21),
            wallpaper_bottom: RgbaColor::rgb(0x2F, 0x1E, 0x36),
            indicator_bg: RgbaColor::new(0x1D, 0x14, 0x23, 0xC4),
            indicator_border: RgbaColor::new(0xF2, 0xA2, 0xC0, 0x44),
            indicator_hover_bg: RgbaColor::new(0xF2, 0xA2, 0xC0, 0x2E),
            menu_bg: RgbaColor::new(0x1E, 0x15, 0x24, 0xEE),
            menu_border: RgbaColor::new(0xF2, 0xA2, 0xC0, 0x48),
            menu_hover_bg: RgbaColor::new(0x6E, 0x3B, 0x5E, 0x78),
            accent: RgbaColor::rgb(0xF2, 0xA2, 0xC0),
            titlebar_active_bg: RgbaColor::new(0x24, 0x19, 0x2B, 0xF4),
            titlebar_inactive_bg: RgbaColor::new(0x19, 0x11, 0x1F, 0xDC),
            border_active: RgbaColor::new(0xF2, 0xA2, 0xC0, 0xB0),
            ..Self::nagi_dark()
        }
    }

    /// Crisp Nordic ice theme.
    pub fn kori_nord() -> Self {
        Self {
            name: "Kori (氷・Nord)".into(),
            slug: "kori".into(),
            wallpaper_top: RgbaColor::rgb(0x24, 0x29, 0x33),
            wallpaper_bottom: RgbaColor::rgb(0x2E, 0x34, 0x40),
            indicator_bg: RgbaColor::new(0x2E, 0x34, 0x40, 0xCC),
            indicator_border: RgbaColor::new(0x88, 0xC0, 0xD0, 0x48),
            indicator_hover_bg: RgbaColor::new(0x88, 0xC0, 0xD0, 0x30),
            menu_bg: RgbaColor::new(0x2E, 0x34, 0x40, 0xF0),
            menu_border: RgbaColor::new(0x88, 0xC0, 0xD0, 0x48),
            menu_hover_bg: RgbaColor::new(0x4C, 0x56, 0x6A, 0x99),
            text_primary: RgbaColor::rgb(0xEC, 0xEF, 0xF4),
            text_muted: RgbaColor::rgb(0xD8, 0xDE, 0xE9),
            accent: RgbaColor::rgb(0x88, 0xC0, 0xD0),
            titlebar_active_bg: RgbaColor::new(0x3B, 0x42, 0x52, 0xF4),
            titlebar_inactive_bg: RgbaColor::new(0x2E, 0x34, 0x40, 0xDD),
            border_active: RgbaColor::new(0x88, 0xC0, 0xD0, 0xB0),
            border_inactive: RgbaColor::new(0x4C, 0x56, 0x6A, 0x90),
            ..Self::nagi_dark()
        }
    }

    /// Japanese paper daylight theme.
    pub fn washi_light() -> Self {
        Self {
            name: "Washi (和紙・Light)".into(),
            slug: "washi".into(),
            wallpaper_top: RgbaColor::rgb(0xE8, 0xEC, 0xF2),
            wallpaper_bottom: RgbaColor::rgb(0xD5, 0xDF, 0xEC),
            indicator_bg: RgbaColor::new(0xFA, 0xFB, 0xFD, 0xCC),
            indicator_border: RgbaColor::new(0x1E, 0x29, 0x3B, 0x22),
            indicator_hover_bg: RgbaColor::new(0x25, 0x63, 0xEB, 0x1C),
            menu_bg: RgbaColor::new(0xFC, 0xFD, 0xFF, 0xF2),
            menu_border: RgbaColor::new(0x1E, 0x29, 0x3B, 0x24),
            menu_hover_bg: RgbaColor::new(0x25, 0x63, 0xEB, 0x22),
            menu_separator: RgbaColor::new(0x0F, 0x17, 0x2A, 0x16),
            text_primary: RgbaColor::rgb(0x1E, 0x29, 0x3B),
            text_muted: RgbaColor::rgb(0x64, 0x74, 0x8B),
            accent: RgbaColor::rgb(0x25, 0x63, 0xEB),
            success: RgbaColor::rgb(0x05, 0x96, 0x69),
            warning: RgbaColor::rgb(0xD9, 0x77, 0x06),
            danger: RgbaColor::rgb(0xDC, 0x26, 0x26),
            titlebar_active_bg: RgbaColor::new(0xF8, 0xFA, 0xFC, 0xF5),
            titlebar_inactive_bg: RgbaColor::new(0xE2, 0xE8, 0xF0, 0xE5),
            titlebar_text_active: RgbaColor::rgb(0x0F, 0x17, 0x2A),
            titlebar_text_inactive: RgbaColor::rgb(0x64, 0x74, 0x8B),
            border_active: RgbaColor::new(0x25, 0x63, 0xEB, 0x99),
            border_inactive: RgbaColor::new(0x94, 0xA3, 0xB8, 0x88),
            ..Self::nagi_dark()
        }
    }

    pub fn builtin_presets() -> Vec<Self> {
        vec![
            Self::nagi_dark(),
            Self::sumi_oled(),
            Self::matcha(),
            Self::sakura_yoru(),
            Self::kori_nord(),
            Self::washi_light(),
        ]
    }

    /// Lists all available themes (built-in presets + user/system TOML themes).
    pub fn discover_all() -> Vec<Self> {
        let mut themes = Self::builtin_presets();
        for dir in [paths::system_themes_dir(), paths::user_themes_dir()] {
            if let Ok(entries) = fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension().and_then(|e| e.to_str()) == Some("toml")
                        && let Ok(loaded) = Self::load_from_file(&path)
                    {
                        if let Some(existing) = themes.iter_mut().find(|t| t.slug == loaded.slug) {
                            *existing = loaded;
                        } else {
                            themes.push(loaded);
                        }
                    }
                }
            }
        }
        themes
    }

    pub fn resolve(slug_or_name: &str) -> Self {
        let needle = slug_or_name.trim().to_lowercase();
        Self::discover_all()
            .into_iter()
            .find(|t| t.slug.to_lowercase() == needle || t.name.to_lowercase() == needle)
            .unwrap_or_default()
    }

    pub fn load_from_file(path: &Path) -> Result<Self> {
        let raw = fs::read_to_string(path)
            .with_context(|| format!("failed to read theme file {}", path.display()))?;
        let mut theme: Self = toml::from_str(&raw)
            .with_context(|| format!("failed to parse theme TOML {}", path.display()))?;
        if theme.slug.is_empty()
            && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
        {
            theme.slug = stem.to_string();
        }
        Ok(theme)
    }

    pub fn save_to_user_dir(&self) -> Result<PathBuf> {
        let dir = paths::user_themes_dir();
        fs::create_dir_all(&dir)?;
        let slug = sanitize_slug(&self.slug, &self.name);
        let path = dir.join(format!("{slug}.toml"));
        self.save_to_file(&path)?;
        Ok(path)
    }

    pub fn save_to_file(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let encoded = toml::to_string_pretty(self).context("failed to serialize Theme")?;
        fs::write(path, encoded)
            .with_context(|| format!("failed to write theme file {}", path.display()))
    }
}

pub fn sanitize_slug(slug: &str, fallback_name: &str) -> String {
    let src = if slug.trim().is_empty() {
        fallback_name
    } else {
        slug
    };
    let out: String = src
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let collapsed = out
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if collapsed.is_empty() {
        "custom-theme".into()
    } else {
        collapsed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgba_hex_roundtrip() {
        let c1 = RgbaColor::from_str("#7AA2F7").unwrap();
        assert_eq!(c1, RgbaColor::new(0x7A, 0xA2, 0xF7, 0xFF));
        assert_eq!(c1.to_hex(), "#7AA2F7");

        let c2 = RgbaColor::from_str("#101622BF").unwrap();
        assert_eq!(c2, RgbaColor::new(0x10, 0x16, 0x22, 0xBF));
        assert_eq!(c2.to_hex_rgba(), "#101622BF");
    }

    #[test]
    fn theme_toml_roundtrip() {
        let assets_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/themes");
        let _ = fs::create_dir_all(&assets_dir);
        for preset in Theme::builtin_presets() {
            let serialized = toml::to_string_pretty(&preset).unwrap();
            let decoded: Theme = toml::from_str(&serialized).unwrap();
            assert_eq!(preset, decoded);
            let out_path = assets_dir.join(format!("{}.toml", preset.slug));
            if !out_path.exists() {
                let _ = fs::write(&out_path, &serialized);
            }
        }
    }
}
