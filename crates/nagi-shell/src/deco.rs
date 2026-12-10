use nagi_core::Theme;
use tiny_skia::{LineCap, Paint, PathBuilder, Pixmap, Stroke, Transform};

use crate::canvas::{
    RgbaBuffer, ShellPainter, fill_rounded_rect, skia_color, stroke_rounded_rect,
};

/// Renders the minimal server-side floating window titlebar (`width x titlebar_height`).
pub fn render_titlebar(
    painter: &mut ShellPainter,
    width: i32,
    height: i32,
    title: &str,
    focused: bool,
    maximized: bool,
    theme: &Theme,
) -> RgbaBuffer {
    let w = width.max(64) as u32;
    let h = height.max(18) as u32;
    let mut pm = Pixmap::new(w, h).expect("valid titlebar size");

    let bg = if focused {
        theme.titlebar_active_bg
    } else {
        theme.titlebar_inactive_bg
    };
    let fg = if focused {
        theme.titlebar_text_active
    } else {
        theme.titlebar_text_inactive
    };
    let border = if focused {
        theme.border_active
    } else {
        theme.border_inactive
    };

    let radius = if maximized {
        0.0
    } else {
        theme.corner_radius.min(h as f32 * 0.45)
    };

    // Rounded top corners, flat bottom where client surface attaches
    fill_rounded_rect(&mut pm, 0.0, 0.0, w as f32, h as f32 + radius, radius, bg);
    if theme.border_width > 0 && !maximized {
        stroke_rounded_rect(
            &mut pm,
            0.0,
            0.0,
            w as f32,
            h as f32 + radius,
            radius,
            theme.border_width as f32,
            border,
        );
    }

    // Subtle bottom divider line
    fill_rounded_rect(
        &mut pm,
        0.0,
        h as f32 - 1.0,
        w as f32,
        1.0,
        0.0,
        theme.menu_separator,
    );

    // Window title
    let font_size = (theme.font_size - 0.5).max(11.0);
    let text_y = ((h as f32 - font_size * 1.3) * 0.5).max(1.0);
    let buttons_reserved = 88.0;
    let max_title_w = (w as f32 - 14.0 - buttons_reserved).max(10.0);
    painter.draw_text(
        &mut pm,
        title,
        12.0,
        text_y,
        max_title_w,
        font_size,
        &theme.font_family,
        fg,
    );

    // Sleek minimal window controls on right: [Minimize −] [Maximize □] [Close ×]
    let btn_span = 24.0;
    let pad_right = 8.0;
    let cy = h as f32 * 0.5;
    let close_cx = w as f32 - pad_right - btn_span * 0.5;
    let max_cx = close_cx - btn_span;
    let min_cx = max_cx - btn_span;

    let mut stroke_paint = Paint::default();
    stroke_paint.set_color(skia_color(if focused { theme.text_muted } else { fg }));
    stroke_paint.anti_alias = true;
    let stroke = Stroke {
        width: 1.4,
        line_cap: LineCap::Round,
        ..Stroke::default()
    };

    // Minimize line (−)
    let mut pb_min = PathBuilder::new();
    pb_min.move_to(min_cx - 4.0, cy + 2.0);
    pb_min.line_to(min_cx + 4.0, cy + 2.0);
    if let Some(p) = pb_min.finish() {
        pm.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
    }

    // Maximize box (□)
    stroke_rounded_rect(
        &mut pm,
        max_cx - 4.0,
        cy - 4.0,
        8.0,
        8.0,
        1.5,
        1.3,
        if focused { theme.text_muted } else { fg },
    );

    // Close cross (×)
    let mut close_paint = Paint::default();
    close_paint.set_color(skia_color(if focused { theme.danger } else { fg }));
    close_paint.anti_alias = true;
    let mut pb_close = PathBuilder::new();
    pb_close.move_to(close_cx - 3.8, cy - 3.8);
    pb_close.line_to(close_cx + 3.8, cy + 3.8);
    pb_close.move_to(close_cx + 3.8, cy - 3.8);
    pb_close.line_to(close_cx - 3.8, cy + 3.8);
    if let Some(p) = pb_close.finish() {
        pm.stroke_path(&p, &close_paint, &stroke, Transform::identity(), None);
    }

    RgbaBuffer::from_pixmap(pm)
}
