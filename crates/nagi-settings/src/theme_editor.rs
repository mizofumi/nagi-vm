use std::str::FromStr;

use iced::widget::{
    button, column, container, row, scrollable, slider, text, text_input,
};
use iced::{Alignment, Background, Border, Color, Element, Length};
use nagi_core::{RgbaColor, Theme, theme::sanitize_slug};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorField {
    IndicatorBg,
    IndicatorBorder,
    MenuBg,
    MenuBorder,
    MenuHoverBg,
    Accent,
    TextPrimary,
    TextMuted,
    TitlebarActiveBg,
    TitlebarInactiveBg,
    BorderActive,
    WallpaperTop,
    WallpaperBottom,
}

impl ColorField {
    pub const ALL: &'static [ColorField] = &[
        Self::IndicatorBg,
        Self::IndicatorBorder,
        Self::MenuBg,
        Self::MenuBorder,
        Self::MenuHoverBg,
        Self::Accent,
        Self::TextPrimary,
        Self::TextMuted,
        Self::TitlebarActiveBg,
        Self::TitlebarInactiveBg,
        Self::BorderActive,
        Self::WallpaperTop,
        Self::WallpaperBottom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::IndicatorBg => "右上インジケータ背景 (透過可)",
            Self::IndicatorBorder => "インジケータ枠線",
            Self::MenuBg => "右クリックメニュー背景",
            Self::MenuBorder => "メニュー枠線",
            Self::MenuHoverBg => "メニュー選択ハイライト",
            Self::Accent => "アクセント色",
            Self::TextPrimary => "メイン文字色",
            Self::TextMuted => "サブ文字色",
            Self::TitlebarActiveBg => "アクティブタイトルバー",
            Self::TitlebarInactiveBg => "非アクティブタイトルバー",
            Self::BorderActive => "アクティブウィンドウ枠線",
            Self::WallpaperTop => "壁紙グラデーション (上)",
            Self::WallpaperBottom => "壁紙グラデーション (下)",
        }
    }

    pub fn get(self, theme: &Theme) -> RgbaColor {
        match self {
            Self::IndicatorBg => theme.indicator_bg,
            Self::IndicatorBorder => theme.indicator_border,
            Self::MenuBg => theme.menu_bg,
            Self::MenuBorder => theme.menu_border,
            Self::MenuHoverBg => theme.menu_hover_bg,
            Self::Accent => theme.accent,
            Self::TextPrimary => theme.text_primary,
            Self::TextMuted => theme.text_muted,
            Self::TitlebarActiveBg => theme.titlebar_active_bg,
            Self::TitlebarInactiveBg => theme.titlebar_inactive_bg,
            Self::BorderActive => theme.border_active,
            Self::WallpaperTop => theme.wallpaper_top,
            Self::WallpaperBottom => theme.wallpaper_bottom,
        }
    }

    pub fn set(self, theme: &mut Theme, c: RgbaColor) {
        match self {
            Self::IndicatorBg => theme.indicator_bg = c,
            Self::IndicatorBorder => theme.indicator_border = c,
            Self::MenuBg => theme.menu_bg = c,
            Self::MenuBorder => theme.menu_border = c,
            Self::MenuHoverBg => theme.menu_hover_bg = c,
            Self::Accent => theme.accent = c,
            Self::TextPrimary => theme.text_primary = c,
            Self::TextMuted => theme.text_muted = c,
            Self::TitlebarActiveBg => theme.titlebar_active_bg = c,
            Self::TitlebarInactiveBg => theme.titlebar_inactive_bg = c,
            Self::BorderActive => theme.border_active = c,
            Self::WallpaperTop => theme.wallpaper_top = c,
            Self::WallpaperBottom => theme.wallpaper_bottom = c,
        }
    }
}

#[derive(Clone, Debug)]
pub enum ThemeEditorMsg {
    SelectPreset(String),
    EditName(String),
    EditSlug(String),
    SelectColorField(ColorField),
    HexChanged(String),
    ChannelR(u8),
    ChannelG(u8),
    ChannelB(u8),
    ChannelA(u8),
    CornerRadius(f32),
    TitlebarHeight(u32),
    IndicatorHeight(u32),
    BorderWidth(u32),
    FontSize(f32),
    ShadowAlpha(u8),
    LiveApply,
    SaveTheme,
}

pub struct ThemeEditorState {
    pub available_themes: Vec<Theme>,
    pub draft: Theme,
    pub selected_field: ColorField,
    pub hex_input: String,
    pub live_preview_auto: bool,
}

impl ThemeEditorState {
    pub fn new(active_slug: &str) -> Self {
        let available_themes = Theme::discover_all();
        let draft = Theme::resolve(active_slug);
        let selected_field = ColorField::IndicatorBg;
        let hex_input = selected_field.get(&draft).to_hex_rgba();
        Self {
            available_themes,
            draft,
            selected_field,
            hex_input,
            live_preview_auto: true,
        }
    }

    pub fn reload_list(&mut self) {
        self.available_themes = Theme::discover_all();
    }

    /// Returns `(should_live_apply, saved_slug_opt, status_msg_opt)`.
    pub fn update(&mut self, msg: ThemeEditorMsg) -> (bool, Option<String>, Option<String>) {
        match msg {
            ThemeEditorMsg::SelectPreset(slug) => {
                self.draft = Theme::resolve(&slug);
                self.hex_input = self.selected_field.get(&self.draft).to_hex_rgba();
                return (true, None, Some(format!("プリセット '{}' を読み込みました", self.draft.name)));
            }
            ThemeEditorMsg::EditName(name) => {
                self.draft.name = name;
                return (false, None, None);
            }
            ThemeEditorMsg::EditSlug(slug) => {
                self.draft.slug = sanitize_slug(&slug, &self.draft.name);
                return (false, None, None);
            }
            ThemeEditorMsg::SelectColorField(field) => {
                self.selected_field = field;
                self.hex_input = field.get(&self.draft).to_hex_rgba();
                return (false, None, None);
            }
            ThemeEditorMsg::HexChanged(hex) => {
                self.hex_input = hex.clone();
                if let Ok(parsed) = RgbaColor::from_str(&hex) {
                    self.selected_field.set(&mut self.draft, parsed);
                    return (self.live_preview_auto, None, None);
                }
                return (false, None, None);
            }
            ThemeEditorMsg::ChannelR(r) => {
                let mut c = self.selected_field.get(&self.draft);
                c.r = r;
                self.selected_field.set(&mut self.draft, c);
                self.hex_input = c.to_hex_rgba();
                return (self.live_preview_auto, None, None);
            }
            ThemeEditorMsg::ChannelG(g) => {
                let mut c = self.selected_field.get(&self.draft);
                c.g = g;
                self.selected_field.set(&mut self.draft, c);
                self.hex_input = c.to_hex_rgba();
                return (self.live_preview_auto, None, None);
            }
            ThemeEditorMsg::ChannelB(b) => {
                let mut c = self.selected_field.get(&self.draft);
                c.b = b;
                self.selected_field.set(&mut self.draft, c);
                self.hex_input = c.to_hex_rgba();
                return (self.live_preview_auto, None, None);
            }
            ThemeEditorMsg::ChannelA(a) => {
                let mut c = self.selected_field.get(&self.draft);
                c.a = a;
                self.selected_field.set(&mut self.draft, c);
                self.hex_input = c.to_hex_rgba();
                return (self.live_preview_auto, None, None);
            }
            ThemeEditorMsg::CornerRadius(r) => {
                self.draft.corner_radius = (r * 2.0).round() / 2.0;
                return (self.live_preview_auto, None, None);
            }
            ThemeEditorMsg::TitlebarHeight(h) => {
                self.draft.titlebar_height = h;
                return (self.live_preview_auto, None, None);
            }
            ThemeEditorMsg::IndicatorHeight(h) => {
                self.draft.indicator_height = h;
                return (self.live_preview_auto, None, None);
            }
            ThemeEditorMsg::BorderWidth(w) => {
                self.draft.border_width = w;
                return (self.live_preview_auto, None, None);
            }
            ThemeEditorMsg::FontSize(sz) => {
                self.draft.font_size = (sz * 2.0).round() / 2.0;
                return (self.live_preview_auto, None, None);
            }
            ThemeEditorMsg::ShadowAlpha(sa) => {
                self.draft.shadow_alpha = sa;
                return (self.live_preview_auto, None, None);
            }
            ThemeEditorMsg::LiveApply => {
                return (true, None, Some("現在の編集テーマをWMへライブ反映しました".into()));
            }
            ThemeEditorMsg::SaveTheme => {
                self.draft.slug = sanitize_slug(&self.draft.slug, &self.draft.name);
                match self.draft.save_to_user_dir() {
                    Ok(path) => {
                        self.reload_list();
                        return (
                            true,
                            Some(self.draft.slug.clone()),
                            Some(format!("テーマを保存し適用しました: {}", path.display())),
                        );
                    }
                    Err(err) => {
                        return (false, None, Some(format!("保存エラー: {err}")));
                    }
                }
            }
        }
    }

    pub fn view<M>(&self, map_msg: fn(ThemeEditorMsg) -> M) -> Element<'_, M>
    where
        M: Clone + 'static,
    {
        let th = &self.draft;
        let cur_color = self.selected_field.get(th);

        // 1. Preset switcher strip
        let mut preset_row = row![].spacing(6);
        for p in &self.available_themes {
            let slug = p.slug.clone();
            let label = if p.slug == th.slug {
                format!("● {}", p.name)
            } else {
                p.name.clone()
            };
            let is_active = p.slug == th.slug;
            let btn = button(text(label).size(13))
                .padding([6, 10])
                .on_press(map_msg(ThemeEditorMsg::SelectPreset(slug)));
            preset_row = preset_row.push(if is_active {
                btn.style(button::primary)
            } else {
                btn.style(button::secondary)
            });
        }
        let preset_row = preset_row.wrap();

        // 2. Live Desktop Mockup Preview Card (shows Wallpaper + Top-Right Floating Pill + Window + Right-Click Menu!)
        let wp_bg = to_iced_color(th.wallpaper_bottom);
        let pill_bg = to_iced_color(th.indicator_bg);
        let pill_border = to_iced_color(th.indicator_border);
        let menu_bg = to_iced_color(th.menu_bg);
        let menu_border = to_iced_color(th.menu_border);
        let hover_bg = to_iced_color(th.menu_hover_bg);
        let tb_bg = to_iced_color(th.titlebar_active_bg);
        let win_border = to_iced_color(th.border_active);
        let fg = to_iced_color(th.text_primary);
        let muted = to_iced_color(th.text_muted);
        let accent = to_iced_color(th.accent);
        let radius = th.corner_radius;
        let bw = th.border_width as f32;

        let pill_preview = container(
            row![
                text("BT").size(12).color(accent),
                text("WiFi").size(12).color(fg),
                text("☀ 80%").size(12).color(fg),
                text("🔊 65%").size(12).color(fg),
                text("⚡ 92%").size(12).color(accent),
                text("12/10 18:10").size(12).color(fg),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .padding([6, 12])
        .style(move |_| container::Style {
            background: Some(Background::Color(pill_bg)),
            border: Border {
                color: pill_border,
                width: 1.0,
                radius: (radius + 4.0).into(),
            },
            text_color: Some(fg),
            ..Default::default()
        });

        let menu_preview = container(
            column![
                text("クイックランチャー").size(11).color(muted),
                container(text("  ターミナル").size(13).color(fg))
                    .width(Length::Fill)
                    .padding([4, 8])
                    .style(move |_| container::Style {
                        background: Some(Background::Color(hover_bg)),
                        border: Border {
                            radius: (radius - 3.0).max(3.0).into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
                text("  アプリケーション一覧  ▸").size(13).color(fg),
                text("  テーマエディタ...").size(13).color(accent),
            ]
            .spacing(4),
        )
        .width(205)
        .padding(10)
        .style(move |_| container::Style {
            background: Some(Background::Color(menu_bg)),
            border: Border {
                color: menu_border,
                width: 1.0,
                radius: radius.into(),
            },
            ..Default::default()
        });

        let win_preview = container(
            column![
                container(
                    row![
                        text("terminal — fish").size(12).color(fg),
                        container(text("−  □  ×").size(12).color(muted))
                            .width(Length::Fill)
                            .align_x(Alignment::End),
                    ]
                    .align_y(Alignment::Center)
                )
                .padding([5, 10])
                .width(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(Background::Color(tb_bg)),
                    border: Border {
                        radius: radius.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
                container(text("$ nagi-ctl status  # Idle 0% CPU").size(12).color(muted))
                    .padding(12)
                    .width(Length::Fill),
            ],
        )
        .width(250)
        .style(move |_| container::Style {
            background: Some(Background::Color(Color::from_rgba(0.06, 0.08, 0.12, 0.92))),
            border: Border {
                color: win_border,
                width: bw.max(1.0),
                radius: radius.into(),
            },
            ..Default::default()
        });

        let preview_desktop = container(
            column![
                container(pill_preview)
                    .width(Length::Fill)
                    .align_x(Alignment::End),
                row![menu_preview, win_preview]
                    .spacing(18)
                    .align_y(Alignment::Center),
            ]
            .spacing(14),
        )
        .width(Length::Fill)
        .padding(16)
        .style(move |_| container::Style {
            background: Some(Background::Color(wp_bg)),
            border: Border {
                color: pill_border,
                width: 1.0,
                radius: 12.0.into(),
            },
            ..Default::default()
        });

        // 3. Color target selector + RGBA sliders
        let mut field_buttons = row![].spacing(6);
        for &field in ColorField::ALL {
            let label = if field == self.selected_field {
                format!("● {}", field.label())
            } else {
                field.label().to_string()
            };
            let is_sel = field == self.selected_field;
            let btn = button(text(label).size(12))
                .padding([5, 10])
                .on_press(map_msg(ThemeEditorMsg::SelectColorField(field)));
            field_buttons = field_buttons.push(if is_sel {
                btn.style(button::primary)
            } else {
                btn.style(button::secondary)
            });
        }
        let field_buttons = field_buttons.wrap();

        let swatch_col = to_iced_color(cur_color);
        let swatch = container(text(" "))
            .width(42)
            .height(32)
            .style(move |_| container::Style {
                background: Some(Background::Color(swatch_col)),
                border: Border {
                    color: Color::WHITE,
                    width: 1.0,
                    radius: 6.0.into(),
                },
                ..Default::default()
            });

        let color_controls = column![
            text(format!("選択中の色項目: {}", self.selected_field.label())).size(14),
            row![
                swatch,
                text_input("#RRGGBBAA", &self.hex_input)
                    .on_input(move |s| map_msg(ThemeEditorMsg::HexChanged(s)))
                    .width(150),
                text(format!(
                    "R:{}  G:{}  B:{}  A:{} ({:.0}%)",
                    cur_color.r,
                    cur_color.g,
                    cur_color.b,
                    cur_color.a,
                    (cur_color.a as f32 / 255.0) * 100.0
                ))
                .size(13),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
            channel_slider_row("Red", cur_color.r, move |v| map_msg(ThemeEditorMsg::ChannelR(v))),
            channel_slider_row("Green", cur_color.g, move |v| map_msg(ThemeEditorMsg::ChannelG(v))),
            channel_slider_row("Blue", cur_color.b, move |v| map_msg(ThemeEditorMsg::ChannelB(v))),
            channel_slider_row("Alpha (不透明度)", cur_color.a, move |v| {
                map_msg(ThemeEditorMsg::ChannelA(v))
            }),
        ]
        .spacing(8);

        // 4. Geometry & Typography sliders
        let metrics_controls = column![
            text("形状・サイズ・タイポグラフィ").size(15),
            row![
                text(format!("角丸半径: {:.1}px", th.corner_radius)).width(180),
                slider(0.0..=22.0, th.corner_radius, move |v| {
                    map_msg(ThemeEditorMsg::CornerRadius(v))
                }),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
            row![
                text(format!("タイトルバー高さ: {}px", th.titlebar_height)).width(180),
                slider(18..=40, th.titlebar_height, move |v| {
                    map_msg(ThemeEditorMsg::TitlebarHeight(v))
                }),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
            row![
                text(format!("右上インジケータ高さ: {}px", th.indicator_height)).width(180),
                slider(24..=42, th.indicator_height, move |v| {
                    map_msg(ThemeEditorMsg::IndicatorHeight(v))
                }),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
            row![
                text(format!("ウィンドウ枠線幅: {}px", th.border_width)).width(180),
                slider(0..=4, th.border_width, move |v| {
                    map_msg(ThemeEditorMsg::BorderWidth(v))
                }),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
            row![
                text(format!("フォントサイズ: {:.1}px", th.font_size)).width(180),
                slider(11.0..=18.0, th.font_size, move |v| {
                    map_msg(ThemeEditorMsg::FontSize(v))
                }),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
            row![
                text(format!("ドロップシャドウ濃さ: {}", th.shadow_alpha)).width(180),
                slider(0..=130, th.shadow_alpha, move |v| {
                    map_msg(ThemeEditorMsg::ShadowAlpha(v))
                }),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        ]
        .spacing(8);

        // 5. Name / Save / Live Apply bar
        let save_bar = row![
            text("テーマ名:").size(13),
            text_input("My Custom Theme", &th.name)
                .on_input(move |s| map_msg(ThemeEditorMsg::EditName(s)))
                .width(165),
            text("ID:").size(13),
            text_input("my-theme", &th.slug)
                .on_input(move |s| map_msg(ThemeEditorMsg::EditSlug(s)))
                .width(115),
            button(text("WMへライブ反映").size(13))
                .style(button::secondary)
                .padding([7, 12])
                .on_press(map_msg(ThemeEditorMsg::LiveApply)),
            button(text("保存してテーマに設定").size(13))
                .style(button::primary)
                .padding([7, 14])
                .on_press(map_msg(ThemeEditorMsg::SaveTheme)),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        scrollable(
            column![
                text("テーマ切替 & テーマエディタ").size(20),
                text("プリセット選択または各色・透過度・角丸を編集し、再起動なしで即座にデスクトップへ反映できます。")
                    .size(13),
                preset_row,
                preview_desktop,
                save_bar,
                field_buttons,
                color_controls,
                metrics_controls,
            ]
            .spacing(14)
            .padding(4),
        )
        .into()
    }
}

fn channel_slider_row<'a, M: Clone + 'a>(
    name: &'a str,
    val: u8,
    on_change: impl Fn(u8) -> M + 'a,
) -> Element<'a, M> {
    row![
        text(format!("{name}: {val}")).size(13).width(150),
        slider(0..=255, val, on_change),
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .into()
}

pub fn to_iced_color(c: RgbaColor) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, c.a as f32 / 255.0)
}
