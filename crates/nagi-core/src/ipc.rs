use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::config::WallpaperMode;
use crate::paths;
use crate::theme::Theme;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WindowSummary {
    pub id: u64,
    pub title: String,
    pub app_id: String,
    pub minimized: bool,
    pub focused: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RuntimeStatusSnapshot {
    pub theme_slug: String,
    pub theme_name: String,
    pub wayland_socket: String,
    pub x11_display: Option<String>,
    pub windows: Vec<WindowSummary>,
    pub battery_percent: Option<u8>,
    pub battery_charging: bool,
    pub battery_watts: Option<f32>,
    pub volume_percent: u8,
    pub volume_muted: bool,
    pub brightness_percent: u8,
    pub wifi_enabled: bool,
    pub wifi_ssid: Option<String>,
    pub bluetooth_enabled: bool,
    pub bluetooth_connected: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "cmd", content = "args", rename_all = "snake_case")]
pub enum IpcRequest {
    Ping,
    GetStatus,
    ReloadConfig,
    ApplyTheme(Box<Theme>),
    SetThemeSlug(String),
    SetWallpaper {
        path: Option<String>,
        mode: WallpaperMode,
    },
    SetVolume(i32),
    AdjustVolume(i32),
    ToggleMute,
    SetBrightness(i32),
    AdjustBrightness(i32),
    SetWifiEnabled(bool),
    SetBluetoothEnabled(bool),
    LaunchCommand(String),
    RestoreWindow(u64),
    MinimizeWindow(u64),
    CloseWindow(u64),
    SaveScreenshot(String),
    Quit,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum IpcResponse {
    Ok { message: String },
    Status { snapshot: Box<RuntimeStatusSnapshot> },
    Error { message: String },
}

pub struct IpcClient {
    socket_path: PathBuf,
}

impl Default for IpcClient {
    fn default() -> Self {
        Self {
            socket_path: paths::ipc_socket_path(),
        }
    }
}

impl IpcClient {
    pub fn new(socket_path: PathBuf) -> Self {
        Self { socket_path }
    }

    pub fn is_compositor_running(&self) -> bool {
        matches!(self.send(&IpcRequest::Ping), Ok(IpcResponse::Ok { .. }))
    }

    pub fn send(&self, req: &IpcRequest) -> Result<IpcResponse> {
        let mut stream = UnixStream::connect(&self.socket_path)
            .with_context(|| format!("failed to connect to {}", self.socket_path.display()))?;
        stream.set_read_timeout(Some(Duration::from_secs(3)))?;
        stream.set_write_timeout(Some(Duration::from_secs(3)))?;

        let mut payload = serde_json::to_string(req)?;
        payload.push('\n');
        stream.write_all(payload.as_bytes())?;
        stream.flush()?;

        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let resp: IpcResponse =
            serde_json::from_str(line.trim()).context("invalid IPC JSON response")?;
        Ok(resp)
    }
}
