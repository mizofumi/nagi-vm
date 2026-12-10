use nagi_core::{IndicatorConfig, PowerConfig, RectI32, Theme};
use nagi_system::SystemSnapshot;
use nagi_system::tray::TrayItem;
use tiny_skia::Pixmap;

use crate::canvas::{
    RgbaBuffer, ShellPainter, draw_glyph_apps_grid, draw_glyph_battery, draw_glyph_bluetooth,
    draw_glyph_sun, draw_glyph_volume, draw_glyph_wifi, draw_soft_shadow, fill_rounded_rect,
    stroke_rounded_rect,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackgroundWindowEntry {
    pub id: u64,
    pub title: String,
    pub minimized: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndicatorSegmentKind {
    BackgroundApps,
    Bluetooth,
    Wifi,
    Brightness,
    Volume,
    Battery,
    Clock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndicatorPopover {
    BackgroundApps,
    Bluetooth,
    Wifi,
    Brightness,
    Volume,
    Battery,
    Clock,
}

#[derive(Clone, Debug, PartialEq)]
pub enum IndicatorAction {
    TogglePopover(IndicatorPopover),
    SetVolume(i32),
    ToggleMute,
    SetBrightness(i32),
    ToggleWifi(bool),
    ToggleBluetooth(bool),
    RestoreWindow(u64),
    ActivateTrayItem(TrayItem),
    OpenSettingsTab(&'static str),
}

#[derive(Clone, Debug)]
pub struct IndicatorSegmentHit {
    pub kind: IndicatorSegmentKind,
    pub screen_rect: RectI32,
}

#[derive(Clone, Debug)]
pub struct IndicatorLayout {
    pub buffer: RgbaBuffer,
    pub screen_rect: RectI32,
    pub segments: Vec<IndicatorSegmentHit>,
}

#[derive(Clone, Debug)]
pub struct PopoverHit {
    pub screen_rect: RectI32,
    pub action: IndicatorAction,
}

#[derive(Clone, Debug)]
pub struct PopoverLayout {
    pub buffer: RgbaBuffer,
    pub screen_rect: RectI32,
    pub hits: Vec<PopoverHit>,
    pub slider_rect: Option<(RectI32, IndicatorSegmentKind)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct IndicatorBarModel {
    pub sys: SystemSnapshot,
    pub bg_windows: Vec<BackgroundWindowEntry>,
    pub hovered: Option<IndicatorSegmentKind>,
    pub active_popover: Option<IndicatorPopover>,
}

impl IndicatorLayout {
    pub fn hit_test(&self, px: f64, py: f64) -> Option<IndicatorSegmentKind> {
        self.segments
            .iter()
            .find(|s| s.screen_rect.contains(px, py))
            .map(|s| s.kind)
    }
}

impl PopoverLayout {
    pub fn hit_test_click(&self, px: f64, py: f64) -> Option<IndicatorAction> {
        if let Some((rect, kind)) = self.slider_rect
            && rect.contains(px, py)
        {
            let ratio = ((px - rect.x as f64) / (rect.w.max(1) as f64)).clamp(0.0, 1.0);
            let pct = (ratio * 100.0).round() as i32;
            return match kind {
                IndicatorSegmentKind::Volume => Some(IndicatorAction::SetVolume(pct)),
                IndicatorSegmentKind::Brightness => {
                    Some(IndicatorAction::SetBrightness(pct.max(2)))
                }
                _ => None,
            };
        }
        self.hits
            .iter()
            .find(|h| h.screen_rect.contains(px, py))
            .map(|h| h.action.clone())
    }
}

/// Renders ONLY the floating top-right translucent indicator pill (no full-width panel bar!).
pub fn render_indicator_pill(
    painter: &mut ShellPainter,
    screen_w: i32,
    model: &IndicatorBarModel,
    ind_cfg: &IndicatorConfig,
    power_cfg: &PowerConfig,
    theme: &Theme,
) -> IndicatorLayout {
    let font_size = (theme.font_size - 0.5).max(11.5);
    let pill_h = theme.indicator_height.max(26) as i32;
    let shadow_pad = if theme.indicator_bg.a > 0 && theme.shadow_alpha > 0 {
        6
    } else {
        0
    };

    struct SegSpec {
        kind: IndicatorSegmentKind,
        label: String,
        icon_w: f32,
        width: i32,
    }

    let mut specs = Vec::new();

    // 1. Background / Tray apps segment
    let bg_count = model.sys.tray_items.len()
        + model.bg_windows.iter().filter(|w| w.minimized).count();
    if ind_cfg.show_tray && (bg_count > 0 || !model.bg_windows.is_empty()) {
        let label = if bg_count > 0 {
            format!("{bg_count}")
        } else {
            format!("{}", model.bg_windows.len())
        };
        let tw = painter.measure_text(&label, font_size, &theme.font_family);
        specs.push(SegSpec {
            kind: IndicatorSegmentKind::BackgroundApps,
            label,
            icon_w: 16.0,
            width: (16.0 + 4.0 + tw + 14.0).ceil() as i32,
        });
    }

    // 2. Bluetooth
    if ind_cfg.show_bluetooth {
        let label = if !model.sys.bluetooth.connected_devices.is_empty() {
            format!("{}", model.sys.bluetooth.connected_devices.len())
        } else {
            String::new()
        };
        let tw = painter.measure_text(&label, font_size, &theme.font_family);
        let extra = if label.is_empty() { 0.0 } else { 4.0 + tw };
        specs.push(SegSpec {
            kind: IndicatorSegmentKind::Bluetooth,
            label,
            icon_w: 14.0,
            width: (14.0 + extra + 12.0).ceil() as i32,
        });
    }

    // 3. WiFi
    if ind_cfg.show_wifi {
        let label = if !model.sys.wifi.enabled {
            "Off".into()
        } else if let Some(ref ssid) = model.sys.wifi.ssid {
            truncate_chars(ssid, 11)
        } else {
            "WiFi".into()
        };
        let tw = painter.measure_text(&label, font_size, &theme.font_family);
        specs.push(SegSpec {
            kind: IndicatorSegmentKind::Wifi,
            label,
            icon_w: 17.0,
            width: (17.0 + 5.0 + tw + 14.0).ceil() as i32,
        });
    }

    // 4. Brightness
    if ind_cfg.show_brightness {
        let label = format!("{}%", model.sys.backlight.percent);
        let tw = painter.measure_text(&label, font_size, &theme.font_family);
        specs.push(SegSpec {
            kind: IndicatorSegmentKind::Brightness,
            label,
            icon_w: 15.0,
            width: (15.0 + 4.0 + tw + 12.0).ceil() as i32,
        });
    }

    // 5. Volume
    if ind_cfg.show_volume {
        let label = if model.sys.audio.muted {
            "Mute".into()
        } else {
            format!("{}%", model.sys.audio.percent)
        };
        let tw = painter.measure_text(&label, font_size, &theme.font_family);
        specs.push(SegSpec {
            kind: IndicatorSegmentKind::Volume,
            label,
            icon_w: 16.0,
            width: (16.0 + 4.0 + tw + 12.0).ceil() as i32,
        });
    }

    // 6. Battery
    if ind_cfg.show_battery {
        let label = format!("{}%", model.sys.battery.percent);
        let tw = painter.measure_text(&label, font_size, &theme.font_family);
        specs.push(SegSpec {
            kind: IndicatorSegmentKind::Battery,
            label,
            icon_w: 18.0,
            width: (18.0 + 5.0 + tw + 12.0).ceil() as i32,
        });
    }

    // 7. Clock (always shown at far right)
    {
        let label = model.sys.clock_text.clone();
        let tw = painter.measure_text(&label, font_size, &theme.font_family);
        specs.push(SegSpec {
            kind: IndicatorSegmentKind::Clock,
            label,
            icon_w: 0.0,
            width: (tw + 16.0).ceil() as i32,
        });
    }

    let inner_pad_x = 6;
    let pill_w: i32 = specs.iter().map(|s| s.width).sum::<i32>() + inner_pad_x * 2;
    let tex_w = pill_w + shadow_pad * 2;
    let tex_h = pill_h + shadow_pad * 2;

    let mut pm = Pixmap::new(tex_w as u32, tex_h as u32).expect("valid indicator pixmap");
    let px0 = shadow_pad as f32;
    let py0 = shadow_pad as f32;
    let radius = (pill_h as f32 * 0.5).min(theme.corner_radius + 4.0);

    if theme.indicator_bg.a > 0 {
        draw_soft_shadow(
            &mut pm,
            px0,
            py0,
            pill_w as f32,
            pill_h as f32,
            radius,
            theme.shadow_alpha,
        );
        fill_rounded_rect(
            &mut pm,
            px0,
            py0,
            pill_w as f32,
            pill_h as f32,
            radius,
            theme.indicator_bg,
        );
        stroke_rounded_rect(
            &mut pm,
            px0,
            py0,
            pill_w as f32,
            pill_h as f32,
            radius,
            1.0,
            theme.indicator_border,
        );
    }

    let screen_x = (screen_w - ind_cfg.margin_right - pill_w - shadow_pad).max(4);
    let screen_y = (ind_cfg.margin_top - shadow_pad).max(2);

    let mut cur_x = shadow_pad + inner_pad_x;
    let cy = py0 + pill_h as f32 * 0.5;
    let text_y = py0 + ((pill_h as f32 - font_size * 1.3) * 0.5).max(1.0);
    let mut segments = Vec::with_capacity(specs.len());

    for spec in specs {
        let is_active = model
            .active_popover
            .map(|p| popover_matches(p, spec.kind))
            .unwrap_or(false);
        let is_hovered = model.hovered == Some(spec.kind);
        if is_active || is_hovered {
            fill_rounded_rect(
                &mut pm,
                cur_x as f32 + 1.0,
                py0 + 3.0,
                spec.width as f32 - 2.0,
                pill_h as f32 - 6.0,
                (radius - 3.0).max(4.0),
                theme.indicator_hover_bg,
            );
        }

        let icon_cx = cur_x as f32 + 6.0 + spec.icon_w * 0.5;
        let mut fg = theme.text_primary;

        match spec.kind {
            IndicatorSegmentKind::BackgroundApps => {
                let col = if bg_count > 0 {
                    theme.accent
                } else {
                    theme.text_muted
                };
                draw_glyph_apps_grid(&mut pm, icon_cx, cy, col);
            }
            IndicatorSegmentKind::Bluetooth => {
                let col = if !model.sys.bluetooth.enabled {
                    fg = theme.text_muted;
                    theme.text_muted
                } else if !model.sys.bluetooth.connected_devices.is_empty() {
                    theme.accent
                } else {
                    theme.text_primary
                };
                draw_glyph_bluetooth(&mut pm, icon_cx, cy, col);
            }
            IndicatorSegmentKind::Wifi => {
                let col = if !model.sys.wifi.enabled {
                    fg = theme.text_muted;
                    theme.text_muted
                } else if model.sys.wifi.connected {
                    theme.accent
                } else {
                    theme.warning
                };
                draw_glyph_wifi(&mut pm, icon_cx, cy, model.sys.wifi.enabled, col);
            }
            IndicatorSegmentKind::Brightness => {
                draw_glyph_sun(&mut pm, icon_cx, cy, theme.warning);
            }
            IndicatorSegmentKind::Volume => {
                let col = if model.sys.audio.muted {
                    fg = theme.text_muted;
                    theme.text_muted
                } else {
                    theme.text_primary
                };
                draw_glyph_volume(&mut pm, icon_cx, cy, model.sys.audio.muted, col);
            }
            IndicatorSegmentKind::Battery => {
                let fill_col = if model.sys.battery.charging {
                    theme.success
                } else if model.sys.battery.percent <= power_cfg.low_battery_percent {
                    fg = theme.danger;
                    theme.danger
                } else {
                    theme.accent
                };
                draw_glyph_battery(
                    &mut pm,
                    icon_cx,
                    cy,
                    model.sys.battery.percent,
                    model.sys.battery.charging,
                    fg,
                    fill_col,
                );
            }
            IndicatorSegmentKind::Clock => {}
        }

        if !spec.label.is_empty() {
            let tx = if spec.icon_w > 0.0 {
                cur_x as f32 + 6.0 + spec.icon_w + 4.0
            } else {
                cur_x as f32 + 8.0
            };
            painter.draw_text(
                &mut pm,
                &spec.label,
                tx,
                text_y,
                (spec.width as f32 - 8.0).max(8.0),
                font_size,
                &theme.font_family,
                fg,
            );
        }

        segments.push(IndicatorSegmentHit {
            kind: spec.kind,
            screen_rect: RectI32::new(screen_x + cur_x, screen_y + shadow_pad, spec.width, pill_h),
        });
        cur_x += spec.width;
    }

    IndicatorLayout {
        buffer: RgbaBuffer::from_pixmap(pm),
        screen_rect: RectI32::new(screen_x, screen_y, tex_w, tex_h),
        segments,
    }
}

/// Renders the interactive mini-popover anchored below the top-right indicator pill.
pub fn render_indicator_popover(
    painter: &mut ShellPainter,
    popover: IndicatorPopover,
    pill_layout: &IndicatorLayout,
    screen_w: i32,
    model: &IndicatorBarModel,
    theme: &Theme,
) -> PopoverLayout {
    let shadow_pad = 8;
    let card_w = 264;
    let row_h = theme.menu_item_height.max(30) as i32;
    let font_size = theme.font_size;

    struct RowSpec {
        label: String,
        sub: Option<String>,
        highlight: bool,
        action: Option<IndicatorAction>,
    }

    let title: String;
    let mut slider: Option<(u8, IndicatorSegmentKind)> = None;
    let mut rows: Vec<RowSpec> = Vec::new();

    match popover {
        IndicatorPopover::Volume => {
            title = format!(
                "音量  {}{}",
                model.sys.audio.percent,
                if model.sys.audio.muted { "% (ミュート中)" } else { "%" }
            );
            slider = Some((model.sys.audio.percent.min(100), IndicatorSegmentKind::Volume));
            rows.push(RowSpec {
                label: if model.sys.audio.muted {
                    "ミュート解除".into()
                } else {
                    "ミュート切替".into()
                },
                sub: Some("ホイール操作でも調整可能".into()),
                highlight: model.sys.audio.muted,
                action: Some(IndicatorAction::ToggleMute),
            });
        }
        IndicatorPopover::Brightness => {
            title = format!("画面輝度  {}%", model.sys.backlight.percent);
            slider = Some((
                model.sys.backlight.percent.min(100),
                IndicatorSegmentKind::Brightness,
            ));
            rows.push(RowSpec {
                label: "省電力設定を開く...".into(),
                sub: None,
                highlight: false,
                action: Some(IndicatorAction::OpenSettingsTab("power")),
            });
        }
        IndicatorPopover::Wifi => {
            title = if !model.sys.wifi.enabled {
                "WiFi (オフ)".into()
            } else if let Some(ref s) = model.sys.wifi.ssid {
                format!("WiFi: {s} ({}%)", model.sys.wifi.signal)
            } else {
                "WiFi (未接続)".into()
            };
            rows.push(RowSpec {
                label: if model.sys.wifi.enabled {
                    "WiFi をオフにする".into()
                } else {
                    "WiFi をオンにする".into()
                },
                sub: None,
                highlight: model.sys.wifi.enabled,
                action: Some(IndicatorAction::ToggleWifi(!model.sys.wifi.enabled)),
            });
            rows.push(RowSpec {
                label: "WiFi設定を開く...".into(),
                sub: Some("SSID選択・パスワード接続".into()),
                highlight: false,
                action: Some(IndicatorAction::OpenSettingsTab("wifi")),
            });
        }
        IndicatorPopover::Bluetooth => {
            title = if model.sys.bluetooth.enabled {
                "Bluetooth (オン)".into()
            } else {
                "Bluetooth (オフ)".into()
            };
            for dev in &model.sys.bluetooth.connected_devices {
                rows.push(RowSpec {
                    label: format!("接続中: {dev}"),
                    sub: None,
                    highlight: true,
                    action: None,
                });
            }
            rows.push(RowSpec {
                label: if model.sys.bluetooth.enabled {
                    "Bluetooth をオフにする".into()
                } else {
                    "Bluetooth をオンにする".into()
                },
                sub: None,
                highlight: false,
                action: Some(IndicatorAction::ToggleBluetooth(
                    !model.sys.bluetooth.enabled,
                )),
            });
            rows.push(RowSpec {
                label: "Bluetooth設定を開く...".into(),
                sub: Some("ペアリング・機器管理".into()),
                highlight: false,
                action: Some(IndicatorAction::OpenSettingsTab("bluetooth")),
            });
        }
        IndicatorPopover::Battery => {
            let state_txt = if model.sys.battery.charging {
                "充電中"
            } else if model.sys.battery.ac_online {
                "AC電源接続"
            } else {
                "バッテリー駆動"
            };
            title = format!("バッテリー  {}% ({state_txt})", model.sys.battery.percent);
            if let Some(w) = model.sys.battery.watts() {
                rows.push(RowSpec {
                    label: format!("現在の消費電力: {w:.1} W"),
                    sub: Some("イベント駆動・省リソース稼働中".into()),
                    highlight: false,
                    action: None,
                });
            } else {
                rows.push(RowSpec {
                    label: "省リソース駆動: アクティブ (アイドル0% CPU)".into(),
                    sub: None,
                    highlight: false,
                    action: None,
                });
            }
            rows.push(RowSpec {
                label: "省電力・バッテリー設定...".into(),
                sub: None,
                highlight: false,
                action: Some(IndicatorAction::OpenSettingsTab("power")),
            });
        }
        IndicatorPopover::BackgroundApps => {
            title = "バックグラウンド / 最小化アプリ".into();
            for win in &model.bg_windows {
                let prefix = if win.minimized { "[最小化] " } else { "[稼働中] " };
                rows.push(RowSpec {
                    label: format!("{prefix}{}", truncate_chars(&win.title, 22)),
                    sub: None,
                    highlight: win.minimized,
                    action: Some(IndicatorAction::RestoreWindow(win.id)),
                });
            }
            for item in &model.sys.tray_items {
                rows.push(RowSpec {
                    label: format!("[常駐] {}", truncate_chars(&item.title, 24)),
                    sub: None,
                    highlight: false,
                    action: Some(IndicatorAction::ActivateTrayItem(item.clone())),
                });
            }
            if rows.is_empty() {
                rows.push(RowSpec {
                    label: "常駐・最小化アプリはありません".into(),
                    sub: None,
                    highlight: false,
                    action: None,
                });
            }
        }
        IndicatorPopover::Clock => {
            title = nagi_system::clock::format_local_now("%Y年%m月%d日 (%a) %H:%M:%S");
            rows.push(RowSpec {
                label: "本体設定 (時計フォーマット)...".into(),
                sub: None,
                highlight: false,
                action: Some(IndicatorAction::OpenSettingsTab("general")),
            });
        }
    }

    let header_h = 34;
    let slider_h = if slider.is_some() { 34 } else { 0 };
    let rows_total_h: i32 = rows
        .iter()
        .map(|r| if r.sub.is_some() { row_h + 12 } else { row_h })
        .sum();
    let card_h = header_h + slider_h + rows_total_h + 12;

    let tex_w = card_w + shadow_pad * 2;
    let tex_h = card_h + shadow_pad * 2;
    let mut pm = Pixmap::new(tex_w as u32, tex_h as u32).expect("valid popover pixmap");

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

    // Anchor horizontally under clicked segment, clamped to screen right margin
    let anchor_x = pill_layout
        .segments
        .iter()
        .find(|s| popover_matches(popover, s.kind))
        .map(|s| s.screen_rect.x + s.screen_rect.w / 2 - card_w / 2)
        .unwrap_or(screen_w - card_w - 12);
    let screen_x = (anchor_x - shadow_pad).clamp(4, (screen_w - tex_w - 6).max(4));
    let screen_y = pill_layout.screen_rect.y + pill_layout.screen_rect.h + 2;

    // Header title
    painter.draw_text(
        &mut pm,
        &title,
        cx0 + 14.0,
        cy0 + 9.0,
        (card_w - 28) as f32,
        font_size,
        &theme.font_family,
        theme.text_primary,
    );
    fill_rounded_rect(
        &mut pm,
        cx0 + 10.0,
        cy0 + header_h as f32 - 1.0,
        (card_w - 20) as f32,
        1.0,
        0.0,
        theme.menu_separator,
    );

    let mut cur_y = shadow_pad + header_h + 4;
    let mut slider_rect = None;

    if let Some((pct, kind)) = slider {
        let track_x = cx0 + 16.0;
        let track_y = cur_y as f32 + 10.0;
        let track_w = (card_w - 32) as f32;
        let track_h = 8.0;
        fill_rounded_rect(
            &mut pm,
            track_x,
            track_y,
            track_w,
            track_h,
            4.0,
            theme.menu_separator,
        );
        let fill_w = (track_w * (pct as f32 / 100.0)).max(6.0);
        fill_rounded_rect(&mut pm, track_x, track_y, fill_w, track_h, 4.0, theme.accent);
        fill_rounded_rect(
            &mut pm,
            (track_x + fill_w - 6.0).clamp(track_x, track_x + track_w - 12.0),
            track_y - 3.0,
            14.0,
            14.0,
            7.0,
            theme.text_primary,
        );

        slider_rect = Some((
            RectI32::new(screen_x + shadow_pad + 12, screen_y + cur_y, card_w - 24, 28),
            kind,
        ));
        cur_y += slider_h;
    }

    let mut hits = Vec::new();
    for row in rows {
        let this_h = if row.sub.is_some() { row_h + 12 } else { row_h };
        if row.highlight {
            fill_rounded_rect(
                &mut pm,
                cx0 + 6.0,
                cur_y as f32 + 1.0,
                (card_w - 12) as f32,
                (this_h - 2) as f32,
                (theme.corner_radius - 3.0).max(4.0),
                theme.menu_hover_bg,
            );
        }
        let fg = if row.action.is_some() || row.highlight {
            theme.text_primary
        } else {
            theme.text_muted
        };
        painter.draw_text(
            &mut pm,
            &row.label,
            cx0 + 14.0,
            cur_y as f32 + 6.0,
            (card_w - 28) as f32,
            font_size - 0.5,
            &theme.font_family,
            fg,
        );
        if let Some(ref sub) = row.sub {
            painter.draw_text(
                &mut pm,
                sub,
                cx0 + 14.0,
                cur_y as f32 + 6.0 + font_size + 2.0,
                (card_w - 28) as f32,
                (font_size - 2.0).max(10.0),
                &theme.font_family,
                theme.text_muted,
            );
        }
        if let Some(action) = row.action {
            hits.push(PopoverHit {
                screen_rect: RectI32::new(screen_x + shadow_pad + 6, screen_y + cur_y, card_w - 12, this_h),
                action,
            });
        }
        cur_y += this_h;
    }

    PopoverLayout {
        buffer: RgbaBuffer::from_pixmap(pm),
        screen_rect: RectI32::new(screen_x, screen_y, tex_w, tex_h),
        hits,
        slider_rect,
    }
}

pub fn popover_for_segment(kind: IndicatorSegmentKind) -> IndicatorPopover {
    match kind {
        IndicatorSegmentKind::BackgroundApps => IndicatorPopover::BackgroundApps,
        IndicatorSegmentKind::Bluetooth => IndicatorPopover::Bluetooth,
        IndicatorSegmentKind::Wifi => IndicatorPopover::Wifi,
        IndicatorSegmentKind::Brightness => IndicatorPopover::Brightness,
        IndicatorSegmentKind::Volume => IndicatorPopover::Volume,
        IndicatorSegmentKind::Battery => IndicatorPopover::Battery,
        IndicatorSegmentKind::Clock => IndicatorPopover::Clock,
    }
}

fn popover_matches(pop: IndicatorPopover, seg: IndicatorSegmentKind) -> bool {
    popover_for_segment(seg) == pop
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else {
        let head: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{head}…")
    }
}
