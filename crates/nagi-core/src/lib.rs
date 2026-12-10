pub mod apps;
pub mod config;
pub mod ipc;
pub mod layout;
pub mod paths;
pub mod theme;

pub use apps::{AppEntry, DesktopScanner};
pub use config::{
    IndicatorConfig, InputConfig, NagiConfig, PowerConfig, QuickLaunchEntry, WallpaperConfig,
    WallpaperMode, WindowConfig,
};
pub use ipc::{IpcClient, IpcRequest, IpcResponse, RuntimeStatusSnapshot, WindowSummary};
pub use layout::{RectI32, ResizeEdgeMask, SnapZone, TitlebarHit};
pub use theme::{RgbaColor, Theme};
