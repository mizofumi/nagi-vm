use nagi_core::{RectI32, Theme};
use tiny_skia::Pixmap;

use crate::canvas::{RgbaBuffer, ShellPainter, fill_rounded_rect};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionAction {
    Logout,
    Lock,
    Reboot,
    Shutdown,
}

impl SessionAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Logout => "ログアウト",
            Self::Lock => "ロック",
            Self::Reboot => "再起動",
            Self::Shutdown => "シャットダウン",
        }
    }

    pub fn needs_confirmation(self) -> bool {
        self != Self::Lock
    }
}

pub struct SessionConfirmation {
    pub action: SessionAction,
    // Cancel is the default keyboard selection.
    pub confirm_selected: bool,
}

pub struct ConfirmationLayout {
    pub panel: RectI32,
    pub cancel: RectI32,
    pub confirm: RectI32,
}

impl ConfirmationLayout {
    pub fn new(screen: RectI32) -> Self {
        let w = 420.min(screen.w).max(1);
        let h = 184.min(screen.h).max(1);
        let panel = RectI32::new(
            screen.x + (screen.w - w) / 2,
            screen.y + (screen.h - h) / 2,
            w,
            h,
        );
        let button_w = ((w - 60) / 2).max(1);
        Self {
            panel,
            cancel: RectI32::new(panel.x + 20, panel.y + h - 54, button_w, 34),
            confirm: RectI32::new(panel.x + w - 20 - button_w, panel.y + h - 54, button_w, 34),
        }
    }
}

pub fn render_confirmation(
    painter: &mut ShellPainter,
    dialog: &SessionConfirmation,
    layout: &ConfirmationLayout,
    theme: &Theme,
) -> RgbaBuffer {
    let r = layout.panel;
    let mut pm = Pixmap::new(r.w as u32, r.h as u32).expect("valid dialog size");
    fill_rounded_rect(
        &mut pm,
        0.0,
        0.0,
        r.w as f32,
        r.h as f32,
        theme.corner_radius,
        theme.menu_bg,
    );
    painter.draw_text(
        &mut pm,
        &format!("{}しますか？", dialog.action.label()),
        20.0,
        20.0,
        (r.w - 40) as f32,
        theme.font_size + 2.0,
        &theme.font_family,
        theme.text_primary,
    );
    painter.draw_text(
        &mut pm,
        "未保存の作業は失われる場合があります。",
        20.0,
        62.0,
        (r.w - 40) as f32,
        theme.font_size,
        &theme.font_family,
        theme.text_muted,
    );
    for (button, label, selected) in [
        (layout.cancel, "キャンセル", !dialog.confirm_selected),
        (
            layout.confirm,
            dialog.action.label(),
            dialog.confirm_selected,
        ),
    ] {
        let x = (button.x - r.x) as f32;
        let y = (button.y - r.y) as f32;
        fill_rounded_rect(
            &mut pm,
            x,
            y,
            button.w as f32,
            button.h as f32,
            6.0,
            if selected {
                theme.accent.with_alpha(80)
            } else {
                theme.menu_hover_bg
            },
        );
        painter.draw_text(
            &mut pm,
            label,
            x + 12.0,
            y + 6.0,
            (button.w - 24) as f32,
            theme.font_size,
            &theme.font_family,
            theme.text_primary,
        );
    }
    RgbaBuffer::from_pixmap(pm)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destructive_actions_require_confirmation() {
        for action in [
            SessionAction::Logout,
            SessionAction::Reboot,
            SessionAction::Shutdown,
        ] {
            assert!(action.needs_confirmation());
        }
        assert!(!SessionAction::Lock.needs_confirmation());
    }

    #[test]
    fn dialog_buttons_are_separate_and_inside_offset_output() {
        let l = ConfirmationLayout::new(RectI32::new(1920, 0, 1280, 720));
        for r in [l.cancel, l.confirm] {
            assert!(l.panel.contains(r.x as f64, r.y as f64));
            assert!(
                l.panel
                    .contains((r.x + r.w - 1) as f64, (r.y + r.h - 1) as f64)
            );
        }
        assert!(l.cancel.x + l.cancel.w <= l.confirm.x);
    }
}
