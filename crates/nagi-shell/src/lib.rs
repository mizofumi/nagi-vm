pub mod canvas;
pub mod deco;
pub mod indicator;
pub mod menu;
pub mod wallpaper;

pub use canvas::{RgbaBuffer, ShellPainter};
pub use deco::render_titlebar;
pub use indicator::{
    BackgroundWindowEntry, IndicatorAction, IndicatorBarModel, IndicatorLayout, IndicatorPopover,
    IndicatorSegmentKind, PopoverLayout,
};
pub use menu::{ContextMenuState, MenuAction};
pub use wallpaper::WallpaperCache;

pub mod session;
pub use session::{ConfirmationLayout, SessionAction, SessionConfirmation, render_confirmation};
