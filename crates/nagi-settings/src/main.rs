mod theme_editor;

use std::env;
use std::path::PathBuf;

use iced::theme::Palette;
use iced::widget::{
    button, column, container, row, scrollable, slider, text, text_input, toggler,
};
use iced::{Alignment, Background, Border, Element, Font, Length, Theme as IcedTheme};
use nagi_core::{
    AppEntry, DesktopScanner, IpcClient, IpcRequest, NagiConfig, QuickLaunchEntry, WallpaperMode,
    config::discover_wallpapers,
};
use nagi_system::{
    audio::{self, AudioStatus},
    backlight::{self, BacklightStatus},
    bluetooth::{self, BluetoothDevice, BluetoothStatus},
    network::{self, WifiNetwork, WifiStatus},
    power::{self, BatteryStatus},
};

use theme_editor::{ThemeEditorMsg, ThemeEditorState, to_iced_color};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    General,
    QuickLauncher,
    Wallpaper,
    Wifi,
    Bluetooth,
    ThemeEditor,
    Power,
}

impl Tab {
    const ALL: &'static [Tab] = &[
        Tab::General,
        Tab::QuickLauncher,
        Tab::Wallpaper,
        Tab::Wifi,
        Tab::Bluetooth,
        Tab::ThemeEditor,
        Tab::Power,
    ];

    fn from_arg(s: &str) -> Self {
        match s {
            "launcher" | "quick-launcher" => Self::QuickLauncher,
            "wallpaper" => Self::Wallpaper,
            "wifi" => Self::Wifi,
            "bluetooth" | "bt" => Self::Bluetooth,
            "theme" | "theme-editor" => Self::ThemeEditor,
            "power" | "battery" => Self::Power,
            _ => Self::General,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::General => "本体設定",
            Self::QuickLauncher => "クイックランチャー",
            Self::Wallpaper => "壁紙変更",
            Self::Wifi => "WiFi",
            Self::Bluetooth => "Bluetooth",
            Self::ThemeEditor => "テーマエディタ",
            Self::Power => "省電力・音量輝度",
        }
    }
}

#[derive(Clone, Debug)]
enum Message {
    SwitchTab(Tab),
    SaveAllConfig,

    // General tab
    TerminalChanged(String),
    BrowserChanged(String),
    ClockFormatChanged(String),
    ToggleShowSeconds(bool),
    ToggleTitlebar(bool),
    ToggleEdgeSnap(bool),
    ToggleFocusFollowsMouse(bool),
    GapChanged(i32),
    KbLayoutChanged(String),
    ToggleNaturalScroll(bool),
    ToggleTapToClick(bool),
    ToggleIndTray(bool),
    ToggleIndBt(bool),
    ToggleIndWifi(bool),
    ToggleIndBri(bool),
    ToggleIndVol(bool),
    ToggleIndBat(bool),

    // Quick Launcher tab
    AppSearchChanged(String),
    AddAppToQuickLauncher(usize),
    CustomQuickName(String),
    CustomQuickExec(String),
    AddCustomQuickEntry,
    MoveQuickUp(usize),
    MoveQuickDown(usize),
    RemoveQuick(usize),

    // Wallpaper tab
    SelectWallpaperMode(WallpaperMode),
    WallpaperPathInput(String),
    ApplyCustomWallpaperPath,
    PickDiscoveredWallpaper(PathBuf),

    // WiFi tab
    ToggleWifi(bool),
    RescanWifi,
    SelectWifiSsid(String),
    WifiPasswordInput(String),
    ConnectSelectedWifi,
    DisconnectWifi(String),

    // Bluetooth tab
    ToggleBluetooth(bool),
    ScanBluetooth,
    ConnectBluetooth(String),
    DisconnectBluetooth(String),

    // Theme Editor tab
    ThemeEditor(ThemeEditorMsg),

    // Power & Audio/Brightness tab
    VolumeSlider(u8),
    ToggleMute,
    BrightnessSlider(u8),
    PollBatterySecs(u64),
    PollAcSecs(u64),
    IdleDpmsSecs(u64),
    RefreshHardwareStatus,
}

struct SettingsApp {
    tab: Tab,
    config: NagiConfig,
    ipc: IpcClient,
    status_banner: String,

    all_apps: Vec<AppEntry>,
    app_search: String,
    custom_quick_name: String,
    custom_quick_exec: String,

    wallpapers: Vec<PathBuf>,
    wallpaper_path_input: String,

    wifi_status: WifiStatus,
    wifi_networks: Vec<WifiNetwork>,
    selected_ssid: Option<String>,
    wifi_password: String,

    bt_status: BluetoothStatus,
    bt_devices: Vec<BluetoothDevice>,

    theme_editor: ThemeEditorState,

    battery: BatteryStatus,
    audio: AudioStatus,
    backlight: BacklightStatus,
}

impl SettingsApp {
    fn boot(initial_tab: Tab) -> Self {
        let config = NagiConfig::load_or_default();
        let mut scanner = DesktopScanner::new();
        let all_apps = scanner.scan_applications();
        let wallpapers = discover_wallpapers();
        let wallpaper_path_input = config
            .wallpaper
            .path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();

        let wifi_status = network::read_wifi_summary();
        let wifi_networks = if initial_tab == Tab::Wifi && wifi_status.enabled {
            network::scan_wifi_networks(false)
        } else {
            Vec::new()
        };

        let bt_status = bluetooth::read_bluetooth_summary();
        let bt_devices = if initial_tab == Tab::Bluetooth && bt_status.enabled {
            bluetooth::list_bluetooth_devices()
        } else {
            Vec::new()
        };

        let theme_editor = ThemeEditorState::new(&config.theme);

        Self {
            tab: initial_tab,
            config,
            ipc: IpcClient::default(),
            status_banner: "Nagi 設定センター (変更は保存と同時に実行中WMへ即時反映されます)".into(),
            all_apps,
            app_search: String::new(),
            custom_quick_name: String::new(),
            custom_quick_exec: String::new(),
            wallpapers,
            wallpaper_path_input,
            wifi_status,
            wifi_networks,
            selected_ssid: None,
            wifi_password: String::new(),
            bt_status,
            bt_devices,
            theme_editor,
            battery: power::read_battery_status(),
            audio: audio::read_audio(),
            backlight: backlight::read_backlight(),
        }
    }

    fn persist_and_notify(&mut self, msg: &str) {
        match self.config.save() {
            Ok(_) => {
                let _ = self.ipc.send(&IpcRequest::ReloadConfig);
                self.status_banner = msg.to_string();
            }
            Err(err) => {
                self.status_banner = format!("設定保存エラー: {err}");
            }
        }
    }

    fn update(&mut self, message: Message) {
        match message {
            Message::SwitchTab(tab) => {
                self.tab = tab;
                match tab {
                    Tab::Wifi => {
                        self.wifi_status = network::read_wifi_summary();
                        if self.wifi_status.enabled {
                            self.wifi_networks = network::scan_wifi_networks(false);
                        }
                    }
                    Tab::Bluetooth => {
                        self.bt_status = bluetooth::read_bluetooth_summary();
                        if self.bt_status.enabled {
                            self.bt_devices = bluetooth::list_bluetooth_devices();
                        }
                    }
                    Tab::Power => {
                        self.battery = power::read_battery_status();
                        self.audio = audio::read_audio();
                        self.backlight = backlight::read_backlight();
                    }
                    Tab::Wallpaper => {
                        self.wallpapers = discover_wallpapers();
                    }
                    _ => {}
                }
            }
            Message::SaveAllConfig => {
                self.persist_and_notify("設定を保存し、Nagi WM に反映しました。");
            }

            // General
            Message::TerminalChanged(v) => self.config.terminal = v,
            Message::BrowserChanged(v) => self.config.browser = v,
            Message::ClockFormatChanged(v) => self.config.indicator.clock_format = v,
            Message::ToggleShowSeconds(v) => self.config.indicator.show_seconds = v,
            Message::ToggleTitlebar(v) => self.config.window.show_titlebar = v,
            Message::ToggleEdgeSnap(v) => self.config.window.edge_snap = v,
            Message::ToggleFocusFollowsMouse(v) => self.config.window.focus_follows_mouse = v,
            Message::GapChanged(v) => self.config.window.gap_px = v,
            Message::KbLayoutChanged(v) => self.config.input.kb_layout = v,
            Message::ToggleNaturalScroll(v) => self.config.input.natural_scroll = v,
            Message::ToggleTapToClick(v) => self.config.input.tap_to_click = v,
            Message::ToggleIndTray(v) => self.config.indicator.show_tray = v,
            Message::ToggleIndBt(v) => self.config.indicator.show_bluetooth = v,
            Message::ToggleIndWifi(v) => self.config.indicator.show_wifi = v,
            Message::ToggleIndBri(v) => self.config.indicator.show_brightness = v,
            Message::ToggleIndVol(v) => self.config.indicator.show_volume = v,
            Message::ToggleIndBat(v) => self.config.indicator.show_battery = v,

            // Quick Launcher
            Message::AppSearchChanged(q) => self.app_search = q,
            Message::AddAppToQuickLauncher(idx) => {
                if let Some(app) = self.all_apps.get(idx) {
                    self.config.quick_launcher.push(QuickLaunchEntry {
                        name: app.name.clone(),
                        exec: app.exec.clone(),
                        icon: app.icon_name.clone(),
                        desktop_id: Some(app.desktop_id.clone()),
                    });
                    self.persist_and_notify("クイックランチャー（右クリックメニュー）に追加しました。");
                }
            }
            Message::CustomQuickName(n) => self.custom_quick_name = n,
            Message::CustomQuickExec(e) => self.custom_quick_exec = e,
            Message::AddCustomQuickEntry => {
                if !self.custom_quick_name.trim().is_empty()
                    && !self.custom_quick_exec.trim().is_empty()
                {
                    self.config.quick_launcher.push(QuickLaunchEntry {
                        name: self.custom_quick_name.trim().to_string(),
                        exec: self.custom_quick_exec.trim().to_string(),
                        icon: None,
                        desktop_id: None,
                    });
                    self.custom_quick_name.clear();
                    self.custom_quick_exec.clear();
                    self.persist_and_notify("カスタム項目を右クリックメニューに追加しました。");
                }
            }
            Message::MoveQuickUp(idx) => {
                if idx > 0 && idx < self.config.quick_launcher.len() {
                    self.config.quick_launcher.swap(idx - 1, idx);
                    self.persist_and_notify("クイックランチャーの並び順を更新しました。");
                }
            }
            Message::MoveQuickDown(idx) => {
                if idx + 1 < self.config.quick_launcher.len() {
                    self.config.quick_launcher.swap(idx, idx + 1);
                    self.persist_and_notify("クイックランチャーの並び順を更新しました。");
                }
            }
            Message::RemoveQuick(idx) => {
                if idx < self.config.quick_launcher.len() {
                    self.config.quick_launcher.remove(idx);
                    self.persist_and_notify("クイックランチャーから削除しました。");
                }
            }

            // Wallpaper
            Message::SelectWallpaperMode(mode) => {
                self.config.wallpaper.mode = mode;
                self.persist_and_notify("壁紙表示モードを変更しました。");
            }
            Message::WallpaperPathInput(p) => self.wallpaper_path_input = p,
            Message::ApplyCustomWallpaperPath => {
                let p = PathBuf::from(self.wallpaper_path_input.trim());
                if p.is_file() {
                    self.config.wallpaper.path = Some(p);
                    if matches!(
                        self.config.wallpaper.mode,
                        WallpaperMode::Gradient | WallpaperMode::Solid
                    ) {
                        self.config.wallpaper.mode = WallpaperMode::Cover;
                    }
                    self.persist_and_notify("指定した画像を壁紙に適用しました。");
                } else {
                    self.status_banner = "指定された画像ファイルが見つかりません。".into();
                }
            }
            Message::PickDiscoveredWallpaper(path) => {
                self.wallpaper_path_input = path.to_string_lossy().into_owned();
                self.config.wallpaper.path = Some(path);
                if matches!(
                    self.config.wallpaper.mode,
                    WallpaperMode::Gradient | WallpaperMode::Solid
                ) {
                    self.config.wallpaper.mode = WallpaperMode::Cover;
                }
                self.persist_and_notify("壁紙を切り替えました。");
            }

            // WiFi
            Message::ToggleWifi(on) => {
                network::set_wifi_enabled(on);
                let _ = self.ipc.send(&IpcRequest::SetWifiEnabled(on));
                self.wifi_status = network::read_wifi_summary();
                self.wifi_networks = if on {
                    network::scan_wifi_networks(false)
                } else {
                    Vec::new()
                };
                self.status_banner = if on {
                    "WiFi をオンにしました。".into()
                } else {
                    "WiFi をオフにしました。".into()
                };
            }
            Message::RescanWifi => {
                self.wifi_status = network::read_wifi_summary();
                self.wifi_networks = network::scan_wifi_networks(true);
                self.status_banner = format!("{} 件のWiFiネットワークを検出しました。", self.wifi_networks.len());
            }
            Message::SelectWifiSsid(ssid) => {
                self.selected_ssid = Some(ssid);
            }
            Message::WifiPasswordInput(pw) => self.wifi_password = pw,
            Message::ConnectSelectedWifi => {
                if let Some(ref ssid) = self.selected_ssid.clone() {
                    let pw = (!self.wifi_password.is_empty()).then_some(self.wifi_password.as_str());
                    match network::connect_wifi(ssid, pw) {
                        Ok(_) => {
                            self.status_banner = format!("WiFi '{ssid}' に接続しました。");
                            self.wifi_password.clear();
                            let _ = self.ipc.send(&IpcRequest::ReloadConfig);
                        }
                        Err(e) => {
                            self.status_banner = format!("WiFi接続エラー: {e}");
                        }
                    }
                    self.wifi_status = network::read_wifi_summary();
                    self.wifi_networks = network::scan_wifi_networks(false);
                }
            }
            Message::DisconnectWifi(ssid) => {
                network::disconnect_wifi(&ssid);
                self.wifi_status = network::read_wifi_summary();
                self.wifi_networks = network::scan_wifi_networks(false);
                let _ = self.ipc.send(&IpcRequest::ReloadConfig);
                self.status_banner = format!("'{ssid}' を切断しました。");
            }

            // Bluetooth
            Message::ToggleBluetooth(on) => {
                bluetooth::set_bluetooth_enabled(on);
                let _ = self.ipc.send(&IpcRequest::SetBluetoothEnabled(on));
                self.bt_status = bluetooth::read_bluetooth_summary();
                self.bt_devices = if on {
                    bluetooth::list_bluetooth_devices()
                } else {
                    Vec::new()
                };
                self.status_banner = if on {
                    "Bluetooth をオンにしました。".into()
                } else {
                    "Bluetooth をオフにしました。".into()
                };
            }
            Message::ScanBluetooth => {
                bluetooth::trigger_bluetooth_scan_brief();
                self.bt_status = bluetooth::read_bluetooth_summary();
                self.bt_devices = bluetooth::list_bluetooth_devices();
                self.status_banner = "Bluetooth 周辺スキャンを実行しました。".into();
            }
            Message::ConnectBluetooth(mac) => {
                match bluetooth::connect_bluetooth_device(&mac) {
                    Ok(_) => self.status_banner = format!("Bluetooth機器 ({mac}) に接続しました。"),
                    Err(e) => self.status_banner = format!("Bluetooth接続失敗: {e}"),
                }
                self.bt_status = bluetooth::read_bluetooth_summary();
                self.bt_devices = bluetooth::list_bluetooth_devices();
                let _ = self.ipc.send(&IpcRequest::ReloadConfig);
            }
            Message::DisconnectBluetooth(mac) => {
                bluetooth::disconnect_bluetooth_device(&mac);
                self.bt_status = bluetooth::read_bluetooth_summary();
                self.bt_devices = bluetooth::list_bluetooth_devices();
                let _ = self.ipc.send(&IpcRequest::ReloadConfig);
                self.status_banner = format!("Bluetooth機器 ({mac}) を切断しました。");
            }

            // Theme Editor
            Message::ThemeEditor(tmsg) => {
                let (live_apply, saved_slug, status) = self.theme_editor.update(tmsg);
                if let Some(slug) = saved_slug {
                    self.config.theme = slug;
                    let _ = self.config.save();
                }
                if live_apply {
                    let _ = self
                        .ipc
                        .send(&IpcRequest::ApplyTheme(Box::new(self.theme_editor.draft.clone())));
                }
                if let Some(st) = status {
                    self.status_banner = st;
                }
            }

            // Power & Audio/Brightness
            Message::VolumeSlider(v) => {
                self.audio = audio::set_volume_percent(v as i32);
                let _ = self.ipc.send(&IpcRequest::SetVolume(v as i32));
            }
            Message::ToggleMute => {
                self.audio = audio::toggle_mute();
                let _ = self.ipc.send(&IpcRequest::ToggleMute);
            }
            Message::BrightnessSlider(v) => {
                backlight::set_backlight_percent(v as i32);
                self.backlight = backlight::read_backlight();
                let _ = self.ipc.send(&IpcRequest::SetBrightness(v as i32));
            }
            Message::PollBatterySecs(s) => self.config.power.poll_interval_battery_secs = s,
            Message::PollAcSecs(s) => self.config.power.poll_interval_ac_secs = s,
            Message::IdleDpmsSecs(s) => self.config.power.idle_dpms_secs = s,
            Message::RefreshHardwareStatus => {
                self.battery = power::read_battery_status();
                self.audio = audio::read_audio();
                self.backlight = backlight::read_backlight();
                self.status_banner = "電源・バッテリー状態を更新しました。".into();
            }
        }
    }

    fn view(&self) -> Element<'_, Message> {
        let th = &self.theme_editor.draft;
        let sidebar_bg = to_iced_color(th.titlebar_active_bg.with_alpha(255));
        let border_col = to_iced_color(th.menu_border);

        let mut nav = column![
            text("Nagi WM").size(22),
            text("凪 — 本体設定").size(12),
        ]
        .spacing(8)
        .width(185);

        for &t in Tab::ALL {
            let is_active = self.tab == t;
            let label = if is_active {
                format!("▸ {}", t.label())
            } else {
                format!("  {}", t.label())
            };
            let btn = button(text(label).size(14))
                .width(Length::Fill)
                .padding([9, 12])
                .on_press(Message::SwitchTab(t));
            let styled_btn = if is_active {
                btn.style(button::primary)
            } else {
                btn.style(button::secondary)
            };
            nav = nav.push(styled_btn);
        }

        nav = nav.push(
            container(
                button(text("設定を保存・WMへ適用").size(13))
                    .width(Length::Fill)
                    .padding([9, 10])
                    .on_press(Message::SaveAllConfig),
            )
            .padding([16, 0]),
        );

        let sidebar = container(nav)
            .padding(14)
            .height(Length::Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(sidebar_bg)),
                border: Border {
                    color: border_col,
                    width: 1.0,
                    radius: 0.0.into(),
                },
                ..Default::default()
            });

        let page_content: Element<'_, Message> = match self.tab {
            Tab::General => self.view_general(),
            Tab::QuickLauncher => self.view_quick_launcher(),
            Tab::Wallpaper => self.view_wallpaper(),
            Tab::Wifi => self.view_wifi(),
            Tab::Bluetooth => self.view_bluetooth(),
            Tab::ThemeEditor => self.theme_editor.view(Message::ThemeEditor),
            Tab::Power => self.view_power(),
        };

        let main_pane = column![
            container(page_content)
                .width(Length::Fill)
                .height(Length::Fill)
                .padding(18),
            container(text(&self.status_banner).size(12))
                .width(Length::Fill)
                .padding([8, 18]),
        ];

        row![sidebar, main_pane].height(Length::Fill).into()
    }

    fn view_general(&self) -> Element<'_, Message> {
        let cfg = &self.config;
        scrollable(
            column![
                text("本体設定 (基本動作・ウィンドウ・インジケータ)").size(20),
                text("既定アプリケーション").size(16),
                row![
                    text("ターミナル:").width(140),
                    text_input("foot / konsole / alacritty", &cfg.terminal)
                        .on_input(Message::TerminalChanged),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
                row![
                    text("ブラウザ:").width(140),
                    text_input("firefox / chromium", &cfg.browser)
                        .on_input(Message::BrowserChanged),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
                text("ウィンドウ動作").size(16),
                toggler(cfg.window.show_titlebar)
                    .label("極細サーバーサイド・タイトルバーを表示する")
                    .on_toggle(Message::ToggleTitlebar),
                toggler(cfg.window.edge_snap)
                    .label("画面端へのドラッグでウィンドウをスナップ配置する")
                    .on_toggle(Message::ToggleEdgeSnap),
                toggler(cfg.window.focus_follows_mouse)
                    .label("マウスカーソル移動でフォーカスを追従する")
                    .on_toggle(Message::ToggleFocusFollowsMouse),
                row![
                    text(format!("スナップ時の画面端余白: {}px", cfg.window.gap_px)).width(220),
                    slider(0..=28, cfg.window.gap_px, Message::GapChanged),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
                text("右上インジケータ表示項目").size(16),
                row![
                    text("日時フォーマット:").width(140),
                    text_input("%m/%d %H:%M", &cfg.indicator.clock_format)
                        .on_input(Message::ClockFormatChanged)
                        .width(220),
                    text("(%Y %m %d %a %H %M %S)").size(12),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
                toggler(cfg.indicator.show_seconds)
                    .label("秒を表示する (オフ推奨: 毎分1回のみ起床しバッテリー消費を最小化)")
                    .on_toggle(Message::ToggleShowSeconds),
                toggler(cfg.indicator.show_tray)
                    .label("バックグラウンド / 最小化アプリインジケータを表示")
                    .on_toggle(Message::ToggleIndTray),
                toggler(cfg.indicator.show_bluetooth)
                    .label("Bluetooth インジケータを表示")
                    .on_toggle(Message::ToggleIndBt),
                toggler(cfg.indicator.show_wifi)
                    .label("WiFi インジケータを表示")
                    .on_toggle(Message::ToggleIndWifi),
                toggler(cfg.indicator.show_brightness)
                    .label("輝度インジケータを表示 (ホイール操作対応)")
                    .on_toggle(Message::ToggleIndBri),
                toggler(cfg.indicator.show_volume)
                    .label("音量インジケータを表示 (ホイール操作対応)")
                    .on_toggle(Message::ToggleIndVol),
                toggler(cfg.indicator.show_battery)
                    .label("バッテリーインジケータを表示")
                    .on_toggle(Message::ToggleIndBat),
                text("入力デバイス (キーボード・タッチパッド)").size(16),
                row![
                    text("キーボード配列:").width(140),
                    text_input("jp / us", &cfg.input.kb_layout)
                        .on_input(Message::KbLayoutChanged)
                        .width(120),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
                toggler(cfg.input.natural_scroll)
                    .label("タッチパッドのナチュラルスクロールを有効化")
                    .on_toggle(Message::ToggleNaturalScroll),
                toggler(cfg.input.tap_to_click)
                    .label("タッチパッドのタップでクリックを有効化")
                    .on_toggle(Message::ToggleTapToClick),
            ]
            .spacing(12),
        )
        .into()
    }

    fn view_quick_launcher(&self) -> Element<'_, Message> {
        let mut current_col = column![].spacing(6);
        for (idx, item) in self.config.quick_launcher.iter().enumerate() {
            current_col = current_col.push(
                row![
                    text(format!("{}. {}  ({})", idx + 1, item.name, item.exec))
                        .size(14)
                        .width(Length::Fill),
                    button(text("▲").size(12))
                        .padding([4, 8])
                        .on_press(Message::MoveQuickUp(idx)),
                    button(text("▼").size(12))
                        .padding([4, 8])
                        .on_press(Message::MoveQuickDown(idx)),
                    button(text("削除").size(12))
                        .padding([4, 10])
                        .on_press(Message::RemoveQuick(idx)),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }

        let needle = self.app_search.trim().to_lowercase();
        let mut apps_col = column![].spacing(5);
        for (idx, app) in self
            .all_apps
            .iter()
            .enumerate()
            .filter(|(_, a)| {
                needle.is_empty()
                    || a.name.to_lowercase().contains(&needle)
                    || a.exec.to_lowercase().contains(&needle)
            })
            .take(30)
        {
            apps_col = apps_col.push(
                row![
                    text(&app.name).size(13).width(220),
                    text(&app.exec).size(12).width(Length::Fill),
                    button(text("＋ 右クリメニューに追加").size(12))
                        .padding([4, 10])
                        .on_press(Message::AddAppToQuickLauncher(idx)),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }

        scrollable(
            column![
                text("クイックランチャー設定").size(20),
                text("壁紙上の右クリックメニュー最上部に表示するアプリを自由に登録・並び替えできます。")
                    .size(13),
                text("現在のクイックランチャー登録一覧").size(16),
                current_col,
                text("カスタムコマンドを追加").size(16),
                row![
                    text_input("表示名 (例: Htop)", &self.custom_quick_name)
                        .on_input(Message::CustomQuickName)
                        .width(180),
                    text_input("実行コマンド", &self.custom_quick_exec)
                        .on_input(Message::CustomQuickExec),
                    button(text("追加").size(13))
                        .padding([7, 14])
                        .on_press(Message::AddCustomQuickEntry),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                text("インストール済みアプリから追加").size(16),
                text_input("アプリ名・コマンドで絞り込み...", &self.app_search)
                    .on_input(Message::AppSearchChanged),
                apps_col,
            ]
            .spacing(12),
        )
        .into()
    }

    fn view_wallpaper(&self) -> Element<'_, Message> {
        let mut mode_row = row![].spacing(6);
        for &m in WallpaperMode::ALL {
            let label = if self.config.wallpaper.mode == m {
                format!("● {}", m.label_ja())
            } else {
                m.label_ja().to_string()
            };
            mode_row = mode_row.push(
                button(text(label).size(13))
                    .padding([6, 10])
                    .on_press(Message::SelectWallpaperMode(m)),
            );
        }
        let mode_row = mode_row.wrap();

        let mut wp_list = column![].spacing(6);
        if self.wallpapers.is_empty() {
            wp_list = wp_list.push(
                text("~/Pictures・~/ピクチャ・/usr/share/backgrounds に画像が見つかりませんでした。下のパス欄から任意のPNG/JPG/WebPを指定できます。")
                    .size(13),
            );
        } else {
            for wp in &self.wallpapers {
                let active = self.config.wallpaper.path.as_ref() == Some(wp);
                let label = if active {
                    format!("● {}", wp.display())
                } else {
                    wp.display().to_string()
                };
                wp_list = wp_list.push(
                    button(text(label).size(13))
                        .width(Length::Fill)
                        .padding([6, 10])
                        .on_press(Message::PickDiscoveredWallpaper(wp.clone())),
                );
            }
        }

        scrollable(
            column![
                text("壁紙設定").size(20),
                text("表示モード").size(16),
                mode_row,
                text("画像ファイルパスを直接指定").size(16),
                row![
                    text_input("/path/to/wallpaper.png", &self.wallpaper_path_input)
                        .on_input(Message::WallpaperPathInput),
                    button(text("この壁紙を適用").size(13))
                        .padding([7, 14])
                        .on_press(Message::ApplyCustomWallpaperPath),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                text("検出された壁紙一覧 (クリックで即時切替)").size(16),
                wp_list,
            ]
            .spacing(12),
        )
        .into()
    }

    fn view_wifi(&self) -> Element<'_, Message> {
        let header_state = match (self.wifi_status.enabled, &self.wifi_status.ssid) {
            (false, _) => "現在の状態: WiFi オフ".to_string(),
            (true, Some(ssid)) => {
                format!("現在の状態: 接続中 — {} (電波 {}%)", ssid, self.wifi_status.signal)
            }
            (true, None) => "現在の状態: WiFi オン (未接続)".to_string(),
        };

        let mut net_col = column![].spacing(6);
        for net in &self.wifi_networks {
            let is_sel = self.selected_ssid.as_deref() == Some(net.ssid.as_str());
            let prefix = if net.active {
                "● [接続中]"
            } else if is_sel {
                "▸ [選択中]"
            } else {
                "  "
            };
            let info = format!(
                "{prefix} {}   ({}% / {})",
                net.ssid,
                net.signal,
                if net.security.is_empty() { "Open" } else { &net.security }
            );
            let mut r = row![
                button(text(info).size(13))
                    .width(Length::Fill)
                    .padding([6, 10])
                    .on_press(Message::SelectWifiSsid(net.ssid.clone())),
            ]
            .spacing(6);

            if net.active {
                r = r.push(
                    button(text("切断").size(12))
                        .padding([6, 10])
                        .on_press(Message::DisconnectWifi(net.ssid.clone())),
                );
            }
            net_col = net_col.push(r);
        }

        let connect_box: Element<'_, Message> = if let Some(ref ssid) = self.selected_ssid {
            column![
                text(format!("接続先: {ssid}")).size(15),
                row![
                    text_input("パスワード (保存済み/Openなら空欄でOK)", &self.wifi_password)
                        .secure(true)
                        .on_input(Message::WifiPasswordInput),
                    button(text("接続する").size(13))
                        .padding([7, 16])
                        .on_press(Message::ConnectSelectedWifi),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            ]
            .spacing(6)
            .into()
        } else {
            text("一覧から接続したいSSIDをクリックしてください。").size(13).into()
        };

        scrollable(
            column![
                text("WiFi 設定").size(20),
                row![
                    toggler(self.wifi_status.enabled)
                        .label("WiFi を有効にする")
                        .on_toggle(Message::ToggleWifi),
                    button(text("周囲のネットワークを再スキャン").size(13))
                        .padding([6, 12])
                        .on_press(Message::RescanWifi),
                ]
                .spacing(16)
                .align_y(Alignment::Center),
                text(header_state).size(14),
                connect_box,
                text("アクセスポイント一覧").size(16),
                net_col,
            ]
            .spacing(12),
        )
        .into()
    }

    fn view_bluetooth(&self) -> Element<'_, Message> {
        let mut dev_col = column![].spacing(6);
        if self.bt_devices.is_empty() {
            dev_col = dev_col.push(text("検出されたBluetooth機器はありません。").size(13));
        } else {
            for dev in &self.bt_devices {
                let badge = if dev.connected {
                    "[接続中]"
                } else if dev.paired {
                    "[ペアリング済]"
                } else {
                    "[未接続]"
                };
                let act_btn = if dev.connected {
                    button(text("切断").size(12))
                        .padding([5, 12])
                        .on_press(Message::DisconnectBluetooth(dev.mac.clone()))
                } else {
                    button(text("接続").size(12))
                        .padding([5, 12])
                        .on_press(Message::ConnectBluetooth(dev.mac.clone()))
                };
                dev_col = dev_col.push(
                    row![
                        text(format!("{badge} {}  ({})", dev.name, dev.mac))
                            .size(13)
                            .width(Length::Fill),
                        act_btn,
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                );
            }
        }

        scrollable(
            column![
                text("Bluetooth 設定").size(20),
                row![
                    toggler(self.bt_status.enabled)
                        .label("Bluetooth を有効にする")
                        .on_toggle(Message::ToggleBluetooth),
                    button(text("周辺機器をスキャン").size(13))
                        .padding([6, 12])
                        .on_press(Message::ScanBluetooth),
                ]
                .spacing(16)
                .align_y(Alignment::Center),
                text("デバイス一覧").size(16),
                dev_col,
            ]
            .spacing(12),
        )
        .into()
    }

    fn view_power(&self) -> Element<'_, Message> {
        let bat_line = if self.battery.present {
            let st = if self.battery.charging {
                "充電中"
            } else if self.battery.ac_online {
                "AC電源接続"
            } else {
                "バッテリー放電中"
            };
            let w_str = self
                .battery
                .watts()
                .map(|w| format!(" / 消費電力 {w:.1} W"))
                .unwrap_or_default();
            format!("バッテリー残量: {}% ({st}{w_str})", self.battery.percent)
        } else {
            "バッテリー: デスクトップ / AC常時給電".to_string()
        };

        scrollable(
            column![
                text("省電力・音量・画面輝度").size(20),
                row![
                    text(bat_line).size(15).width(Length::Fill),
                    button(text("状態を更新").size(12))
                        .padding([5, 10])
                        .on_press(Message::RefreshHardwareStatus),
                ]
                .align_y(Alignment::Center),
                text("音量・画面輝度クイック調整").size(16),
                row![
                    text(format!(
                        "音量: {}%{}",
                        self.audio.percent,
                        if self.audio.muted { " (Mute)" } else { "" }
                    ))
                    .width(170),
                    slider(0..=100, self.audio.percent.min(100), Message::VolumeSlider),
                    button(text(if self.audio.muted { "ミュート解除" } else { "ミュート" }).size(12))
                        .padding([5, 10])
                        .on_press(Message::ToggleMute),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
                row![
                    text(format!("画面輝度: {}%", self.backlight.percent)).width(170),
                    slider(2..=100, self.backlight.percent.clamp(2, 100), Message::BrightnessSlider),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
                text("省リソース駆動チューニング").size(16),
                text("Nagi WM はアイドル時にフレーム再描画ループを完全停止 (0 FPS / epoll待機) し、sysfs直接読取でプロセス生成コストを排除しています。")
                    .size(13),
                row![
                    text(format!(
                        "バッテリー駆動時の状態更新間隔: {}秒",
                        self.config.power.poll_interval_battery_secs
                    ))
                    .width(290),
                    slider(
                        5_u32..=60,
                        self.config.power.poll_interval_battery_secs as u32,
                        |v| Message::PollBatterySecs(v as u64)
                    ),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
                row![
                    text(format!(
                        "AC電源接続時の状態更新間隔: {}秒",
                        self.config.power.poll_interval_ac_secs
                    ))
                    .width(290),
                    slider(
                        3_u32..=30,
                        self.config.power.poll_interval_ac_secs as u32,
                        |v| Message::PollAcSecs(v as u64)
                    ),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
                row![
                    text(format!(
                        "アイドル時の画面オフ目安 (DPMS): {}秒",
                        self.config.power.idle_dpms_secs
                    ))
                    .width(290),
                    slider(
                        0_u32..=1800,
                        self.config.power.idle_dpms_secs as u32,
                        |v| Message::IdleDpmsSecs(v as u64)
                    ),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            ]
            .spacing(12),
        )
        .into()
    }

    fn iced_theme(&self) -> IcedTheme {
        let th = &self.theme_editor.draft;
        IcedTheme::custom(
            th.name.clone(),
            Palette {
                background: to_iced_color(th.menu_bg.with_alpha(255)),
                text: to_iced_color(th.text_primary),
                primary: to_iced_color(th.accent),
                success: to_iced_color(th.success),
                warning: to_iced_color(th.warning),
                danger: to_iced_color(th.danger),
            },
        )
    }
}

fn main() -> iced::Result {
    let mut initial_tab = Tab::General;
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--tab" => {
                if let Some(val) = args.next() {
                    initial_tab = Tab::from_arg(&val);
                }
            }
            "--help" | "-h" => {
                println!(
                    "nagi-settings [--tab general|launcher|wallpaper|wifi|bluetooth|theme-editor|power]"
                );
                return Ok(());
            }
            "--version" | "-V" => {
                println!("nagi-settings {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            _ => {}
        }
    }

    iced::application(
        move || SettingsApp::boot(initial_tab),
        SettingsApp::update,
        SettingsApp::view,
    )
    .title("Nagi 設定 & テーマエディタ")
    .theme(SettingsApp::iced_theme)
    .default_font(Font::with_name("Noto Sans CJK JP"))
    .decorations(false)
    .window_size((960.0, 660.0))
    .centered()
    .run()
}
