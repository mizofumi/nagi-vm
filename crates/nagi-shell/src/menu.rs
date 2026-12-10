use std::path::PathBuf;

use nagi_core::{
    AppEntry, DesktopScanner, NagiConfig, RectI32, Theme, WallpaperMode,
    config::discover_wallpapers,
};
use nagi_system::SystemSnapshot;
use nagi_system::bluetooth::{BluetoothDevice, list_bluetooth_devices};
use nagi_system::network::{WifiNetwork, scan_wifi_networks};
use tiny_skia::Pixmap;

use crate::canvas::{
    RgbaBuffer, ShellPainter, draw_glyph_apps_grid, draw_glyph_bluetooth, draw_glyph_chevron_right,
    draw_glyph_sun, draw_glyph_wifi, draw_soft_shadow, fill_rounded_rect, stroke_rounded_rect,
};

#[derive(Clone, Debug, PartialEq)]
pub enum MenuAction {
    LaunchCommand(String),
    ToggleWifi(bool),
    ConnectWifi(String),
    ToggleBluetooth(bool),
    ConnectBluetooth(String),
    SetWallpaperPath(PathBuf),
    SetWallpaperMode(WallpaperMode),
    SetThemeSlug(String),
    OpenSettingsTab(&'static str),
    ReloadConfig,
    Session(crate::session::SessionAction),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubmenuKind {
    Applications,
    Wifi,
    Bluetooth,
    Wallpaper,
    Themes,
}

#[derive(Clone, Debug)]
enum MenuRow {
    Header(String),
    Separator,
    Item {
        label: String,
        icon_path: Option<PathBuf>,
        builtin_glyph: Option<BuiltinGlyph>,
        submenu: Option<SubmenuKind>,
        action: Option<MenuAction>,
        checked: bool,
    },
}

#[derive(Clone, Copy, Debug)]
enum BuiltinGlyph {
    Apps,
    Wifi,
    Bluetooth,
    Wallpaper,
    Theme,
    Settings,
}

pub struct ContextMenuState {
    pub open: bool,
    pub anchor_x: i32,
    pub anchor_y: i32,
    pub hovered_root: Option<usize>,
    pub active_submenu: Option<SubmenuKind>,
    pub hovered_sub: Option<usize>,
    pub sub_scroll: usize,

    root_rows: Vec<MenuRow>,
    sub_rows: Vec<MenuRow>,
    root_rect: RectI32,
    root_row_rects: Vec<(usize, RectI32)>,
    sub_rect: Option<RectI32>,
    sub_row_rects: Vec<(usize, RectI32)>,

    cached_wifi: Vec<WifiNetwork>,
    cached_bt: Vec<BluetoothDevice>,
    cached_wallpapers: Vec<PathBuf>,
    cached_themes: Vec<Theme>,
    dirty: bool,
    cached_root_buf: Option<RgbaBuffer>,
    cached_sub_buf: Option<RgbaBuffer>,
}

impl Default for ContextMenuState {
    fn default() -> Self {
        Self::new()
    }
}

impl ContextMenuState {
    pub fn new() -> Self {
        Self {
            open: false,
            anchor_x: 0,
            anchor_y: 0,
            hovered_root: None,
            active_submenu: None,
            hovered_sub: None,
            sub_scroll: 0,
            root_rows: Vec::new(),
            sub_rows: Vec::new(),
            root_rect: RectI32::default(),
            root_row_rects: Vec::new(),
            sub_rect: None,
            sub_row_rects: Vec::new(),
            cached_wifi: Vec::new(),
            cached_bt: Vec::new(),
            cached_wallpapers: Vec::new(),
            cached_themes: Vec::new(),
            dirty: true,
            cached_root_buf: None,
            cached_sub_buf: None,
        }
    }

    pub fn open_at(
        &mut self,
        x: i32,
        y: i32,
        cfg: &NagiConfig,
        scanner: &mut DesktopScanner,
        sys: &SystemSnapshot,
    ) {
        self.open = true;
        self.anchor_x = x;
        self.anchor_y = y;
        self.hovered_root = None;
        self.active_submenu = None;
        self.hovered_sub = None;
        self.sub_scroll = 0;
        self.cached_wallpapers = discover_wallpapers();
        self.cached_themes = Theme::discover_all();
        self.rebuild_root_rows(cfg, scanner, sys);
        self.sub_rows.clear();
        self.dirty = true;
    }

    pub fn close(&mut self) -> bool {
        if self.open {
            self.open = false;
            self.active_submenu = None;
            self.cached_root_buf = None;
            self.cached_sub_buf = None;
            true
        } else {
            false
        }
    }

    pub fn contains_point(&self, px: f64, py: f64) -> bool {
        if !self.open {
            return false;
        }
        self.root_rect.contains(px, py)
            || self.sub_rect.map(|r| r.contains(px, py)).unwrap_or(false)
    }

    /// Updates hover state & opens submenus on hover. Returns `true` if visual state changed.
    pub fn on_pointer_move(
        &mut self,
        px: f64,
        py: f64,
        cfg: &NagiConfig,
        apps: &[AppEntry],
        sys: &SystemSnapshot,
    ) -> bool {
        if !self.open {
            return false;
        }

        if let Some(sub_r) = self.sub_rect
            && sub_r.contains(px, py)
        {
            let next_sub = self
                .sub_row_rects
                .iter()
                .find(|(_, r)| r.contains(px, py))
                .map(|(idx, _)| *idx);
            if next_sub != self.hovered_sub {
                self.hovered_sub = next_sub;
                self.dirty = true;
                return true;
            }
            return false;
        }

        if self.root_rect.contains(px, py) {
            let next_root = self
                .root_row_rects
                .iter()
                .find(|(_, r)| r.contains(px, py))
                .map(|(idx, _)| *idx);

            let mut changed = false;
            if next_root != self.hovered_root {
                self.hovered_root = next_root;
                self.hovered_sub = None;
                changed = true;
                if let Some(idx) = next_root
                    && let Some(MenuRow::Item { submenu, .. }) = self.root_rows.get(idx)
                    && *submenu != self.active_submenu
                {
                    self.active_submenu = *submenu;
                    self.sub_scroll = 0;
                    if let Some(kind) = self.active_submenu {
                        self.rebuild_submenu_rows(kind, cfg, apps, sys);
                    } else {
                        self.sub_rows.clear();
                    }
                }
            }
            if changed {
                self.dirty = true;
            }
            return changed;
        }

        if self.hovered_root.is_some() || self.hovered_sub.is_some() {
            self.hovered_root = None;
            self.hovered_sub = None;
            self.dirty = true;
            return true;
        }
        false
    }

    /// Scrolls long submenus (such as the Applications list). Returns `true` if scrolled.
    pub fn on_scroll(&mut self, px: f64, py: f64, delta_rows: i32) -> bool {
        if !self.open {
            return false;
        }
        let over_sub = self.sub_rect.map(|r| r.contains(px, py)).unwrap_or(false);
        if !over_sub || self.sub_rows.len() <= 14 {
            return false;
        }
        let max_scroll = self.sub_rows.len().saturating_sub(14);
        let next = (self.sub_scroll as i32 + delta_rows).clamp(0, max_scroll as i32) as usize;
        if next != self.sub_scroll {
            self.sub_scroll = next;
            self.dirty = true;
            true
        } else {
            false
        }
    }

    /// Handles left-click on menu or submenu item.
    pub fn on_click(
        &mut self,
        px: f64,
        py: f64,
        cfg: &NagiConfig,
        apps: &[AppEntry],
        sys: &SystemSnapshot,
    ) -> Option<MenuAction> {
        if !self.open {
            return None;
        }
        if let Some((idx, _)) = self.sub_row_rects.iter().find(|(_, r)| r.contains(px, py))
            && let Some(MenuRow::Item { action: Some(act), .. }) = self.sub_rows.get(*idx)
        {
            let out = act.clone();
            self.close();
            return Some(out);
        }

        if let Some((idx, _)) = self.root_row_rects.iter().find(|(_, r)| r.contains(px, py))
            && let Some(MenuRow::Item {
                action, submenu, ..
            }) = self.root_rows.get(*idx)
        {
            if let Some(act) = action {
                let out = act.clone();
                self.close();
                return Some(out);
            }
            if let Some(kind) = *submenu {
                self.active_submenu = Some(kind);
                self.sub_scroll = 0;
                self.rebuild_submenu_rows(kind, cfg, apps, sys);
                self.dirty = true;
            }
        }
        None
    }

    /// Renders (or returns cached) root menu and optional submenu buffers + screen coordinates.
    pub fn render_if_needed(
        &mut self,
        painter: &mut ShellPainter,
        screen_w: i32,
        screen_h: i32,
        theme: &Theme,
    ) -> (Option<(RectI32, &RgbaBuffer)>, Option<(RectI32, &RgbaBuffer)>) {
        if !self.open {
            return (None, None);
        }
        if self.dirty || self.cached_root_buf.is_none() {
            let (r_rect, r_hits, r_buf) = render_menu_panel(
                painter,
                &self.root_rows,
                0,
                self.root_rows.len(),
                self.hovered_root,
                self.active_submenu,
                self.anchor_x,
                self.anchor_y,
                screen_w,
                screen_h,
                252,
                theme,
            );
            self.root_rect = r_rect;
            self.root_row_rects = r_hits;
            self.cached_root_buf = Some(r_buf);

            if self.active_submenu.is_some() && !self.sub_rows.is_empty() {
                let max_vis = 14;
                let sub_anchor_y = self
                    .hovered_root
                    .and_then(|idx| {
                        self.root_row_rects
                            .iter()
                            .find(|(i, _)| *i == idx)
                            .map(|(_, r)| r.y - 6)
                    })
                    .unwrap_or(self.root_rect.y);

                let prefer_right_x = self.root_rect.x + self.root_rect.w - 6;
                let sub_w = 276;
                let sub_x = if prefer_right_x + sub_w + 16 <= screen_w {
                    prefer_right_x
                } else {
                    (self.root_rect.x - sub_w - 6).max(4)
                };

                let (s_rect, s_hits, s_buf) = render_menu_panel(
                    painter,
                    &self.sub_rows,
                    self.sub_scroll,
                    max_vis,
                    self.hovered_sub,
                    None,
                    sub_x,
                    sub_anchor_y,
                    screen_w,
                    screen_h,
                    sub_w,
                    theme,
                );
                self.sub_rect = Some(s_rect);
                self.sub_row_rects = s_hits;
                self.cached_sub_buf = Some(s_buf);
            } else {
                self.sub_rect = None;
                self.sub_row_rects.clear();
                self.cached_sub_buf = None;
            }
            self.dirty = false;
        }

        let root_out = self.cached_root_buf.as_ref().map(|b| (self.root_rect, b));
        let sub_out = self
            .sub_rect
            .zip(self.cached_sub_buf.as_ref())
            .map(|(r, b)| (r, b));
        (root_out, sub_out)
    }

    fn rebuild_root_rows(
        &mut self,
        cfg: &NagiConfig,
        scanner: &mut DesktopScanner,
        sys: &SystemSnapshot,
    ) {
        let mut rows = Vec::new();

        // 1. Quick Launcher (user-configured favorite apps right inside right-click menu)
        if !cfg.quick_launcher.is_empty() {
            rows.push(MenuRow::Header("クイックランチャー".into()));
            for entry in &cfg.quick_launcher {
                let icon_path = entry
                    .icon
                    .as_deref()
                    .and_then(|name| scanner.resolve_icon(name));
                rows.push(MenuRow::Item {
                    label: entry.name.clone(),
                    icon_path,
                    builtin_glyph: Some(BuiltinGlyph::Apps),
                    submenu: None,
                    action: Some(MenuAction::LaunchCommand(entry.exec.clone())),
                    checked: false,
                });
            }
            rows.push(MenuRow::Separator);
        }

        // 2. All Applications (Icon + Name)
        rows.push(MenuRow::Item {
            label: "アプリケーション一覧".into(),
            icon_path: None,
            builtin_glyph: Some(BuiltinGlyph::Apps),
            submenu: Some(SubmenuKind::Applications),
            action: None,
            checked: false,
        });

        // 3. Dedicated Terminal & Browser shortcuts
        rows.push(MenuRow::Item {
            label: "ターミナルを開く".into(),
            icon_path: scanner.resolve_icon("utilities-terminal"),
            builtin_glyph: Some(BuiltinGlyph::Apps),
            submenu: None,
            action: Some(MenuAction::LaunchCommand(cfg.terminal.clone())),
            checked: false,
        });
        rows.push(MenuRow::Item {
            label: "ブラウザを開く".into(),
            icon_path: scanner.resolve_icon("web-browser"),
            builtin_glyph: Some(BuiltinGlyph::Apps),
            submenu: None,
            action: Some(MenuAction::LaunchCommand(cfg.browser.clone())),
            checked: false,
        });

        rows.push(MenuRow::Separator);

        // 4. WiFi, Bluetooth, Wallpaper, Theme, System Settings
        let wifi_label = match (&sys.wifi.enabled, &sys.wifi.ssid) {
            (false, _) => "WiFi (オフ)".to_string(),
            (true, Some(ssid)) => format!("WiFi ({ssid})"),
            (true, None) => "WiFi (未接続)".to_string(),
        };
        rows.push(MenuRow::Item {
            label: wifi_label,
            icon_path: None,
            builtin_glyph: Some(BuiltinGlyph::Wifi),
            submenu: Some(SubmenuKind::Wifi),
            action: None,
            checked: false,
        });

        let bt_label = if !sys.bluetooth.enabled {
            "Bluetooth (オフ)".to_string()
        } else if !sys.bluetooth.connected_devices.is_empty() {
            format!("Bluetooth ({}台接続)", sys.bluetooth.connected_devices.len())
        } else {
            "Bluetooth (オン)".to_string()
        };
        rows.push(MenuRow::Item {
            label: bt_label,
            icon_path: None,
            builtin_glyph: Some(BuiltinGlyph::Bluetooth),
            submenu: Some(SubmenuKind::Bluetooth),
            action: None,
            checked: false,
        });

        rows.push(MenuRow::Item {
            label: "壁紙を変更".into(),
            icon_path: None,
            builtin_glyph: Some(BuiltinGlyph::Wallpaper),
            submenu: Some(SubmenuKind::Wallpaper),
            action: None,
            checked: false,
        });

        rows.push(MenuRow::Item {
            label: "テーマ・テーマエディタ".into(),
            icon_path: None,
            builtin_glyph: Some(BuiltinGlyph::Theme),
            submenu: Some(SubmenuKind::Themes),
            action: None,
            checked: false,
        });

        rows.push(MenuRow::Item {
            label: "本体設定...".into(),
            icon_path: scanner.resolve_icon("preferences-system"),
            builtin_glyph: Some(BuiltinGlyph::Settings),
            submenu: None,
            action: Some(MenuAction::OpenSettingsTab("general")),
            checked: false,
        });

        rows.push(MenuRow::Separator);
        rows.push(MenuRow::Item {
            label: "設定を再読み込み".into(),
            icon_path: None,
            builtin_glyph: None,
            submenu: None,
            action: Some(MenuAction::ReloadConfig),
            checked: false,
        });
        for action in [
            crate::session::SessionAction::Logout,
            crate::session::SessionAction::Lock,
            crate::session::SessionAction::Reboot,
            crate::session::SessionAction::Shutdown,
        ] {
            rows.push(MenuRow::Item {
                label: action.label().into(),
                icon_path: None,
                builtin_glyph: None,
                submenu: None,
                action: Some(MenuAction::Session(action)),
                checked: false,
            });
        }

        self.root_rows = rows;
    }

    fn rebuild_submenu_rows(
        &mut self,
        kind: SubmenuKind,
        cfg: &NagiConfig,
        apps: &[AppEntry],
        sys: &SystemSnapshot,
    ) {
        let mut rows = Vec::new();
        match kind {
            SubmenuKind::Applications => {
                rows.push(MenuRow::Header(format!(
                    "アプリケーション ({}件・ホイールでスクロール)",
                    apps.len()
                )));
                for app in apps {
                    rows.push(MenuRow::Item {
                        label: app.name.clone(),
                        icon_path: app.icon_path.clone(),
                        builtin_glyph: Some(BuiltinGlyph::Apps),
                        submenu: None,
                        action: Some(MenuAction::LaunchCommand(app.exec.clone())),
                        checked: false,
                    });
                }
                rows.push(MenuRow::Separator);
                rows.push(MenuRow::Item {
                    label: "クイックランチャーを編集...".into(),
                    icon_path: None,
                    builtin_glyph: Some(BuiltinGlyph::Settings),
                    submenu: None,
                    action: Some(MenuAction::OpenSettingsTab("launcher")),
                    checked: false,
                });
            }
            SubmenuKind::Wifi => {
                rows.push(MenuRow::Item {
                    label: if sys.wifi.enabled {
                        "WiFi をオフにする".into()
                    } else {
                        "WiFi をオンにする".into()
                    },
                    icon_path: None,
                    builtin_glyph: Some(BuiltinGlyph::Wifi),
                    submenu: None,
                    action: Some(MenuAction::ToggleWifi(!sys.wifi.enabled)),
                    checked: sys.wifi.enabled,
                });
                if sys.wifi.enabled {
                    self.cached_wifi = scan_wifi_networks(false);
                    if !self.cached_wifi.is_empty() {
                        rows.push(MenuRow::Separator);
                        for net in self.cached_wifi.iter().take(8) {
                            rows.push(MenuRow::Item {
                                label: format!("{} ({}%)", net.ssid, net.signal),
                                icon_path: None,
                                builtin_glyph: Some(BuiltinGlyph::Wifi),
                                submenu: None,
                                action: Some(MenuAction::ConnectWifi(net.ssid.clone())),
                                checked: net.active,
                            });
                        }
                    }
                }
                rows.push(MenuRow::Separator);
                rows.push(MenuRow::Item {
                    label: "WiFi 詳細設定を開く...".into(),
                    icon_path: None,
                    builtin_glyph: Some(BuiltinGlyph::Settings),
                    submenu: None,
                    action: Some(MenuAction::OpenSettingsTab("wifi")),
                    checked: false,
                });
            }
            SubmenuKind::Bluetooth => {
                rows.push(MenuRow::Item {
                    label: if sys.bluetooth.enabled {
                        "Bluetooth をオフにする".into()
                    } else {
                        "Bluetooth をオンにする".into()
                    },
                    icon_path: None,
                    builtin_glyph: Some(BuiltinGlyph::Bluetooth),
                    submenu: None,
                    action: Some(MenuAction::ToggleBluetooth(!sys.bluetooth.enabled)),
                    checked: sys.bluetooth.enabled,
                });
                if sys.bluetooth.enabled {
                    self.cached_bt = list_bluetooth_devices();
                    if !self.cached_bt.is_empty() {
                        rows.push(MenuRow::Separator);
                        for dev in self.cached_bt.iter().take(8) {
                            rows.push(MenuRow::Item {
                                label: dev.name.clone(),
                                icon_path: None,
                                builtin_glyph: Some(BuiltinGlyph::Bluetooth),
                                submenu: None,
                                action: Some(MenuAction::ConnectBluetooth(dev.mac.clone())),
                                checked: dev.connected,
                            });
                        }
                    }
                }
                rows.push(MenuRow::Separator);
                rows.push(MenuRow::Item {
                    label: "Bluetooth 詳細設定を開く...".into(),
                    icon_path: None,
                    builtin_glyph: Some(BuiltinGlyph::Settings),
                    submenu: None,
                    action: Some(MenuAction::OpenSettingsTab("bluetooth")),
                    checked: false,
                });
            }
            SubmenuKind::Wallpaper => {
                rows.push(MenuRow::Item {
                    label: "テーマグラデーション (省メモリ)".into(),
                    icon_path: None,
                    builtin_glyph: Some(BuiltinGlyph::Wallpaper),
                    submenu: None,
                    action: Some(MenuAction::SetWallpaperMode(WallpaperMode::Gradient)),
                    checked: cfg.wallpaper.mode == WallpaperMode::Gradient,
                });
                rows.push(MenuRow::Item {
                    label: "単色ダーク (最省電力)".into(),
                    icon_path: None,
                    builtin_glyph: Some(BuiltinGlyph::Wallpaper),
                    submenu: None,
                    action: Some(MenuAction::SetWallpaperMode(WallpaperMode::Solid)),
                    checked: cfg.wallpaper.mode == WallpaperMode::Solid,
                });
                if !self.cached_wallpapers.is_empty() {
                    rows.push(MenuRow::Separator);
                    for wp in self.cached_wallpapers.iter().take(10) {
                        let name = wp
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("wallpaper")
                            .to_string();
                        let active = cfg.wallpaper.path.as_ref() == Some(wp)
                            && matches!(
                                cfg.wallpaper.mode,
                                WallpaperMode::Cover
                                    | WallpaperMode::Contain
                                    | WallpaperMode::Center
                            );
                        rows.push(MenuRow::Item {
                            label: name,
                            icon_path: Some(wp.clone()),
                            builtin_glyph: Some(BuiltinGlyph::Wallpaper),
                            submenu: None,
                            action: Some(MenuAction::SetWallpaperPath(wp.clone())),
                            checked: active,
                        });
                    }
                }
                rows.push(MenuRow::Separator);
                rows.push(MenuRow::Item {
                    label: "壁紙設定を開く...".into(),
                    icon_path: None,
                    builtin_glyph: Some(BuiltinGlyph::Settings),
                    submenu: None,
                    action: Some(MenuAction::OpenSettingsTab("wallpaper")),
                    checked: false,
                });
            }
            SubmenuKind::Themes => {
                rows.push(MenuRow::Item {
                    label: "テーマエディタを開く...".into(),
                    icon_path: None,
                    builtin_glyph: Some(BuiltinGlyph::Theme),
                    submenu: None,
                    action: Some(MenuAction::OpenSettingsTab("theme-editor")),
                    checked: false,
                });
                rows.push(MenuRow::Separator);
                for th in &self.cached_themes {
                    let active = cfg.theme.eq_ignore_ascii_case(&th.slug)
                        || cfg.theme.eq_ignore_ascii_case(&th.name);
                    rows.push(MenuRow::Item {
                        label: th.name.clone(),
                        icon_path: None,
                        builtin_glyph: Some(BuiltinGlyph::Theme),
                        submenu: None,
                        action: Some(MenuAction::SetThemeSlug(th.slug.clone())),
                        checked: active,
                    });
                }
            }
        }
        self.sub_rows = rows;
    }
}

#[allow(clippy::too_many_arguments)]
fn render_menu_panel(
    painter: &mut ShellPainter,
    rows: &[MenuRow],
    scroll_offset: usize,
    max_visible: usize,
    hovered_idx: Option<usize>,
    open_sub: Option<SubmenuKind>,
    anchor_x: i32,
    anchor_y: i32,
    screen_w: i32,
    screen_h: i32,
    card_w: i32,
    theme: &Theme,
) -> (RectI32, Vec<(usize, RectI32)>, RgbaBuffer) {
    let shadow_pad = 8;
    let item_h = theme.menu_item_height.max(30) as i32;
    let header_h = 24;
    let sep_h = 9;
    let font_size = theme.font_size;

    let end_idx = (scroll_offset + max_visible).min(rows.len());
    let visible_slice = &rows[scroll_offset..end_idx];

    let content_h: i32 = visible_slice
        .iter()
        .map(|r| match r {
            MenuRow::Header(_) => header_h,
            MenuRow::Separator => sep_h,
            MenuRow::Item { .. } => item_h,
        })
        .sum();
    let scroll_footer_h = if rows.len() > max_visible { 20 } else { 0 };
    let card_h = content_h + scroll_footer_h + 12;

    let tex_w = card_w + shadow_pad * 2;
    let tex_h = card_h + shadow_pad * 2;
    let screen_x = (anchor_x - shadow_pad).clamp(4, (screen_w - tex_w - 4).max(4));
    let screen_y = (anchor_y - shadow_pad).clamp(4, (screen_h - tex_h - 4).max(4));

    let mut pm = Pixmap::new(tex_w as u32, tex_h as u32).expect("valid menu pixmap");
    let cx0 = shadow_pad as f32;
    let cy0 = shadow_pad as f32;

    draw_soft_shadow(
        &mut pm,
        cx0,
        cy0,
        card_w as f32,
        card_h as f32,
        theme.corner_radius,
        theme.shadow_alpha,
    );
    fill_rounded_rect(
        &mut pm,
        cx0,
        cy0,
        card_w as f32,
        card_h as f32,
        theme.corner_radius,
        theme.menu_bg,
    );
    stroke_rounded_rect(
        &mut pm,
        cx0,
        cy0,
        card_w as f32,
        card_h as f32,
        theme.corner_radius,
        1.0,
        theme.menu_border,
    );

    let mut cur_y = shadow_pad + 6;
    let mut hit_rects = Vec::new();

    for (offset, row) in visible_slice.iter().enumerate() {
        let abs_idx = scroll_offset + offset;
        match row {
            MenuRow::Header(title) => {
                painter.draw_text(
                    &mut pm,
                    title,
                    cx0 + 14.0,
                    cur_y as f32 + 4.0,
                    (card_w - 24) as f32,
                    (font_size - 2.0).max(10.5),
                    &theme.font_family,
                    theme.text_muted,
                );
                cur_y += header_h;
            }
            MenuRow::Separator => {
                fill_rounded_rect(
                    &mut pm,
                    cx0 + 10.0,
                    cur_y as f32 + 4.0,
                    (card_w - 20) as f32,
                    1.0,
                    0.0,
                    theme.menu_separator,
                );
                cur_y += sep_h;
            }
            MenuRow::Item {
                label,
                icon_path,
                builtin_glyph,
                submenu,
                checked,
                ..
            } => {
                let is_hovered = hovered_idx == Some(abs_idx)
                    || (submenu.is_some() && *submenu == open_sub);
                if is_hovered {
                    fill_rounded_rect(
                        &mut pm,
                        cx0 + 5.0,
                        cur_y as f32 + 1.0,
                        (card_w - 10) as f32,
                        (item_h - 2) as f32,
                        (theme.corner_radius - 3.0).max(4.0),
                        theme.menu_hover_bg,
                    );
                }

                let icon_size = 20_u32;
                let icon_x = cx0 + 12.0;
                let icon_y = cur_y as f32 + (item_h as f32 - icon_size as f32) * 0.5;
                let mut drew_icon = false;
                if let Some(path) = icon_path {
                    drew_icon = painter.draw_icon_from_path(&mut pm, path, icon_x, icon_y, icon_size);
                }
                if !drew_icon && let Some(glyph) = builtin_glyph {
                    let gcx = icon_x + 10.0;
                    let gcy = cur_y as f32 + item_h as f32 * 0.5;
                    match glyph {
                        BuiltinGlyph::Apps => draw_glyph_apps_grid(&mut pm, gcx, gcy, theme.accent),
                        BuiltinGlyph::Wifi => {
                            draw_glyph_wifi(&mut pm, gcx, gcy, true, theme.accent)
                        }
                        BuiltinGlyph::Bluetooth => {
                            draw_glyph_bluetooth(&mut pm, gcx, gcy, theme.accent)
                        }
                        BuiltinGlyph::Wallpaper | BuiltinGlyph::Theme => {
                            draw_glyph_sun(&mut pm, gcx, gcy, theme.accent)
                        }
                        BuiltinGlyph::Settings => {
                            stroke_rounded_rect(
                                &mut pm,
                                gcx - 5.0,
                                gcy - 5.0,
                                10.0,
                                10.0,
                                5.0,
                                1.6,
                                theme.accent,
                            );
                        }
                    }
                }

                if *checked {
                    fill_rounded_rect(
                        &mut pm,
                        cx0 + 6.0,
                        cur_y as f32 + item_h as f32 * 0.5 - 3.0,
                        4.0,
                        6.0,
                        2.0,
                        theme.accent,
                    );
                }

                let text_x = cx0 + 40.0;
                let text_y = cur_y as f32 + ((item_h as f32 - font_size * 1.3) * 0.5).max(1.0);
                let right_pad = if submenu.is_some() { 26.0 } else { 12.0 };
                painter.draw_text(
                    &mut pm,
                    label,
                    text_x,
                    text_y,
                    (card_w as f32 - 40.0 - right_pad).max(20.0),
                    font_size,
                    &theme.font_family,
                    theme.text_primary,
                );

                if submenu.is_some() {
                    draw_glyph_chevron_right(
                        &mut pm,
                        cx0 + card_w as f32 - 14.0,
                        cur_y as f32 + item_h as f32 * 0.5,
                        theme.text_muted,
                    );
                }

                hit_rects.push((
                    abs_idx,
                    RectI32::new(screen_x + shadow_pad + 4, screen_y + cur_y, card_w - 8, item_h),
                ));
                cur_y += item_h;
            }
        }
    }

    if rows.len() > max_visible {
        let info = format!(
            "▲▼ {}-{} / {}",
            scroll_offset + 1,
            end_idx,
            rows.len()
        );
        painter.draw_text(
            &mut pm,
            &info,
            cx0 + 14.0,
            cur_y as f32 + 2.0,
            (card_w - 28) as f32,
            10.5,
            &theme.font_family,
            theme.text_muted,
        );
    }

    (
        RectI32::new(screen_x, screen_y, tex_w, tex_h),
        hit_rects,
        RgbaBuffer::from_pixmap(pm),
    )
}
