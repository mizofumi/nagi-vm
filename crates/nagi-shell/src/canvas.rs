use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache};
use nagi_core::RgbaColor;
use tiny_skia::{
    Color, FillRule, FilterQuality, LineCap, LineJoin, Paint, PathBuilder, Pixmap, PixmapPaint,
    Rect, Stroke, Transform,
};

/// Premultiplied RGBA8888 (`Fourcc::Abgr8888`) pixel buffer ready for Smithay `MemoryRenderBuffer`.
#[derive(Clone, Debug)]
pub struct RgbaBuffer {
    pub width: i32,
    pub height: i32,
    pub data: Vec<u8>,
}

impl RgbaBuffer {
    pub fn from_pixmap(pixmap: Pixmap) -> Self {
        Self {
            width: pixmap.width() as i32,
            height: pixmap.height() as i32,
            data: pixmap.take(),
        }
    }
}

pub struct ShellPainter {
    pub font_system: FontSystem,
    pub swash_cache: SwashCache,
    icon_cache: HashMap<(PathBuf, u32), Option<Pixmap>>,
}

impl Default for ShellPainter {
    fn default() -> Self {
        Self::new()
    }
}

impl ShellPainter {
    pub fn new() -> Self {
        Self {
            font_system: FontSystem::new(),
            swash_cache: SwashCache::new(),
            icon_cache: HashMap::new(),
        }
    }

    pub fn measure_text(&mut self, text: &str, font_size: f32, font_family: &str) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let metrics = Metrics::new(font_size, (font_size * 1.35).ceil());
        let mut buffer = Buffer::new(&mut self.font_system, metrics);
        buffer.set_size(&mut self.font_system, Some(2000.0), Some(metrics.line_height * 2.0));
        let attrs = if font_family.trim().is_empty() {
            Attrs::new()
        } else {
            Attrs::new().family(Family::Name(font_family))
        };
        buffer.set_text(
            &mut self.font_system,
            text,
            &attrs,
            Shaping::Advanced,
            None,
        );
        buffer.shape_until_scroll(&mut self.font_system, false);
        buffer
            .layout_runs()
            .map(|r| r.line_w)
            .fold(0.0_f32, f32::max)
            .ceil()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_text(
        &mut self,
        pixmap: &mut Pixmap,
        text: &str,
        x: f32,
        y: f32,
        max_width: f32,
        font_size: f32,
        font_family: &str,
        color: RgbaColor,
    ) {
        if text.is_empty() || max_width <= 2.0 {
            return;
        }
        let line_h = (font_size * 1.3).ceil();
        let metrics = Metrics::new(font_size, line_h);
        let mut buffer = Buffer::new(&mut self.font_system, metrics);
        buffer.set_size(&mut self.font_system, Some(max_width), Some(line_h * 1.5));
        let attrs = if font_family.trim().is_empty() {
            Attrs::new()
        } else {
            Attrs::new().family(Family::Name(font_family))
        };
        buffer.set_text(
            &mut self.font_system,
            text,
            &attrs,
            Shaping::Advanced,
            None,
        );
        buffer.shape_until_scroll(&mut self.font_system, false);

        let pm_w = pixmap.width() as i32;
        let pm_h = pixmap.height() as i32;
        let clip_x_max = (x + max_width).ceil() as i32;
        let pixels = pixmap.data_mut();

        for run in buffer.layout_runs() {
            for glyph in run.glyphs.iter() {
                let physical = glyph.physical((x, y + run.line_y), 1.0);
                let Some(img) = self
                    .swash_cache
                    .get_image(&mut self.font_system, physical.cache_key)
                else {
                    continue;
                };
                let gx0 = physical.x + img.placement.left;
                let gy0 = physical.y - img.placement.top;
                let gw = img.placement.width as i32;
                let gh = img.placement.height as i32;

                match img.content {
                    cosmic_text::SwashContent::Mask => {
                        for row in 0..gh {
                            let py = gy0 + row;
                            if py < 0 || py >= pm_h {
                                continue;
                            }
                            for col in 0..gw {
                                let px = gx0 + col;
                                if px < 0 || px >= pm_w || px >= clip_x_max {
                                    continue;
                                }
                                let cov = img.data[(row * gw + col) as usize];
                                if cov == 0 {
                                    continue;
                                }
                                let alpha = ((cov as u32 * color.a as u32) / 255) as u8;
                                blend_pixel(pixels, pm_w, px, py, color.r, color.g, color.b, alpha);
                            }
                        }
                    }
                    cosmic_text::SwashContent::Color => {
                        for row in 0..gh {
                            let py = gy0 + row;
                            if py < 0 || py >= pm_h {
                                continue;
                            }
                            for col in 0..gw {
                                let px = gx0 + col;
                                if px < 0 || px >= pm_w || px >= clip_x_max {
                                    continue;
                                }
                                let idx = ((row * gw + col) * 4) as usize;
                                let r = img.data[idx];
                                let g = img.data[idx + 1];
                                let b = img.data[idx + 2];
                                let a = ((img.data[idx + 3] as u32 * color.a as u32) / 255) as u8;
                                blend_pixel(pixels, pm_w, px, py, r, g, b, a);
                            }
                        }
                    }
                    cosmic_text::SwashContent::SubpixelMask => {}
                }
            }
        }
    }

    pub fn draw_icon_from_path(
        &mut self,
        pixmap: &mut Pixmap,
        path: &Path,
        x: f32,
        y: f32,
        size: u32,
    ) -> bool {
        let key = (path.to_path_buf(), size);
        if !self.icon_cache.contains_key(&key) {
            let loaded = load_and_scale_icon(path, size);
            self.icon_cache.insert(key.clone(), loaded);
        }
        if let Some(Some(icon_pm)) = self.icon_cache.get(&key) {
            pixmap.draw_pixmap(
                x.round() as i32,
                y.round() as i32,
                icon_pm.as_ref(),
                &PixmapPaint {
                    opacity: 1.0,
                    blend_mode: tiny_skia::BlendMode::SourceOver,
                    quality: FilterQuality::Bilinear,
                },
                Transform::identity(),
                None,
            );
            true
        } else {
            false
        }
    }
}

fn blend_pixel(buf: &mut [u8], stride_w: i32, x: i32, y: i32, r: u8, g: u8, b: u8, a: u8) {
    if a == 0 {
        return;
    }
    let idx = ((y * stride_w + x) * 4) as usize;
    let sa = a as u32;
    let sr = (r as u32 * sa + 127) / 255;
    let sg = (g as u32 * sa + 127) / 255;
    let sb = (b as u32 * sa + 127) / 255;
    let inv = 255 - sa;

    buf[idx] = (sr + (buf[idx] as u32 * inv + 127) / 255).min(255) as u8;
    buf[idx + 1] = (sg + (buf[idx + 1] as u32 * inv + 127) / 255).min(255) as u8;
    buf[idx + 2] = (sb + (buf[idx + 2] as u32 * inv + 127) / 255).min(255) as u8;
    buf[idx + 3] = (sa + (buf[idx + 3] as u32 * inv + 127) / 255).min(255) as u8;
}

fn load_and_scale_icon(path: &Path, size: u32) -> Option<Pixmap> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if ext == "svg" {
        let bytes = fs::read(path).ok()?;
        let opt = usvg::Options::default();
        let tree = usvg::Tree::from_data(&bytes, &opt).ok()?;
        let mut pm = Pixmap::new(size, size)?;
        let ts = tree.size();
        let sx = size as f32 / ts.width().max(1.0);
        let sy = size as f32 / ts.height().max(1.0);
        let s = sx.min(sy);
        let tx = (size as f32 - ts.width() * s) * 0.5;
        let ty = (size as f32 - ts.height() * s) * 0.5;
        resvg::render(
            &tree,
            Transform::from_scale(s, s).post_translate(tx, ty),
            &mut pm.as_mut(),
        );
        return Some(pm);
    }

    let dyn_img = image::open(path).ok()?;
    let resized = dyn_img.resize_exact(size, size, image::imageops::FilterType::Triangle);
    let rgba = resized.to_rgba8();
    let mut pm = Pixmap::new(size, size)?;
    let dst = pm.data_mut();
    for (src_px, dst_px) in rgba.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
        let a = src_px[3] as u32;
        dst_px[0] = ((src_px[0] as u32 * a + 127) / 255) as u8;
        dst_px[1] = ((src_px[1] as u32 * a + 127) / 255) as u8;
        dst_px[2] = ((src_px[2] as u32 * a + 127) / 255) as u8;
        dst_px[3] = src_px[3];
    }
    Some(pm)
}

pub fn skia_color(c: RgbaColor) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, c.a)
}

pub fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Option<tiny_skia::Path> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let r = radius.clamp(0.0, (w.min(h)) * 0.5);
    if r <= 0.5 {
        let rect = Rect::from_xywh(x, y, w, h)?;
        return Some(PathBuilder::from_rect(rect));
    }
    let mut pb = PathBuilder::new();
    let k = 0.552_284_8 * r;
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

pub fn fill_rounded_rect(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    color: RgbaColor,
) {
    if color.a == 0 {
        return;
    }
    let Some(path) = rounded_rect_path(x, y, w, h, radius) else {
        return;
    };
    let mut paint = Paint::default();
    paint.set_color(skia_color(color));
    paint.anti_alias = true;
    pixmap.fill_path(
        &path,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );
}

pub fn stroke_rounded_rect(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    stroke_w: f32,
    color: RgbaColor,
) {
    if color.a == 0 || stroke_w <= 0.0 {
        return;
    }
    let half = stroke_w * 0.5;
    let Some(path) = rounded_rect_path(x + half, y + half, w - stroke_w, h - stroke_w, radius)
    else {
        return;
    };
    let mut paint = Paint::default();
    paint.set_color(skia_color(color));
    paint.anti_alias = true;
    let stroke = Stroke {
        width: stroke_w,
        ..Stroke::default()
    };
    pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
}

pub fn draw_soft_shadow(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    max_alpha: u8,
) {
    if max_alpha == 0 {
        return;
    }
    for step in (1..=4).rev() {
        let spread = step as f32 * 1.5;
        let alpha = (max_alpha as u32 / (step as u32 + 2)) as u8;
        fill_rounded_rect(
            pixmap,
            x - spread,
            y - spread * 0.6 + 1.5,
            w + spread * 2.0,
            h + spread * 2.0,
            radius + spread,
            RgbaColor::new(0, 0, 0, alpha),
        );
    }
}

// --- Crisp Vector System Glyphs ---

fn stroke_paint(color: RgbaColor) -> (Paint<'static>, Stroke) {
    let mut paint = Paint::default();
    paint.set_color(skia_color(color));
    paint.anti_alias = true;
    let stroke = Stroke {
        width: 1.5,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    (paint, stroke)
}

pub fn draw_glyph_wifi(pixmap: &mut Pixmap, cx: f32, cy: f32, enabled: bool, color: RgbaColor) {
    let (paint, stroke) = stroke_paint(color);
    for r in [3.2_f32, 6.0, 8.8] {
        let mut pb = PathBuilder::new();
        let dx = r * 0.72;
        let dy = r * 0.68;
        pb.move_to(cx - dx, cy + 3.5 - dy);
        pb.quad_to(cx, cy + 3.5 - r * 1.25, cx + dx, cy + 3.5 - dy);
        if let Some(p) = pb.finish() {
            pixmap.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
        }
    }
    fill_rounded_rect(pixmap, cx - 1.3, cy + 2.8, 2.6, 2.6, 1.3, color);
    if !enabled {
        let mut pb = PathBuilder::new();
        pb.move_to(cx - 6.0, cy - 5.5);
        pb.line_to(cx + 6.0, cy + 5.5);
        if let Some(p) = pb.finish() {
            pixmap.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
        }
    }
}

pub fn draw_glyph_bluetooth(pixmap: &mut Pixmap, cx: f32, cy: f32, color: RgbaColor) {
    let (paint, stroke) = stroke_paint(color);
    let mut pb = PathBuilder::new();
    pb.move_to(cx - 3.5, cy - 3.2);
    pb.line_to(cx + 3.5, cy + 3.2);
    pb.line_to(cx, cy + 6.5);
    pb.line_to(cx, cy - 6.5);
    pb.line_to(cx + 3.5, cy - 3.2);
    pb.line_to(cx - 3.5, cy + 3.2);
    if let Some(p) = pb.finish() {
        pixmap.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
    }
}

pub fn draw_glyph_sun(pixmap: &mut Pixmap, cx: f32, cy: f32, color: RgbaColor) {
    let (paint, stroke) = stroke_paint(color);
    stroke_rounded_rect(pixmap, cx - 3.5, cy - 3.5, 7.0, 7.0, 3.5, 1.4, color);
    for i in 0..8 {
        let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
        let mut pb = PathBuilder::new();
        pb.move_to(cx + ang.cos() * 5.0, cy + ang.sin() * 5.0);
        pb.line_to(cx + ang.cos() * 6.8, cy + ang.sin() * 6.8);
        if let Some(p) = pb.finish() {
            pixmap.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
        }
    }
}

pub fn draw_glyph_volume(pixmap: &mut Pixmap, cx: f32, cy: f32, muted: bool, color: RgbaColor) {
    let (paint, stroke) = stroke_paint(color);
    let mut pb = PathBuilder::new();
    pb.move_to(cx - 6.0, cy - 2.2);
    pb.line_to(cx - 3.2, cy - 2.2);
    pb.line_to(cx + 0.5, cy - 5.2);
    pb.line_to(cx + 0.5, cy + 5.2);
    pb.line_to(cx - 3.2, cy + 2.2);
    pb.line_to(cx - 6.0, cy + 2.2);
    pb.close();
    if let Some(p) = pb.finish() {
        pixmap.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
    }
    if muted {
        let mut xpb = PathBuilder::new();
        xpb.move_to(cx + 2.8, cy - 2.6);
        xpb.line_to(cx + 6.6, cy + 2.6);
        xpb.move_to(cx + 6.6, cy - 2.6);
        xpb.line_to(cx + 2.8, cy + 2.6);
        if let Some(p) = xpb.finish() {
            pixmap.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
        }
    } else {
        let mut wpb = PathBuilder::new();
        wpb.move_to(cx + 3.0, cy - 2.8);
        wpb.quad_to(cx + 5.6, cy, cx + 3.0, cy + 2.8);
        wpb.move_to(cx + 4.8, cy - 4.8);
        wpb.quad_to(cx + 8.2, cy, cx + 4.8, cy + 4.8);
        if let Some(p) = wpb.finish() {
            pixmap.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
        }
    }
}

pub fn draw_glyph_battery(
    pixmap: &mut Pixmap,
    cx: f32,
    cy: f32,
    percent: u8,
    charging: bool,
    outline: RgbaColor,
    fill_color: RgbaColor,
) {
    stroke_rounded_rect(pixmap, cx - 7.5, cy - 4.5, 13.5, 9.0, 2.0, 1.3, outline);
    fill_rounded_rect(pixmap, cx + 6.2, cy - 2.0, 1.8, 4.0, 0.8, outline);
    let inner_w = 9.8 * (percent.min(100) as f32 / 100.0);
    if inner_w > 0.8 {
        fill_rounded_rect(pixmap, cx - 5.7, cy - 2.7, inner_w, 5.4, 1.0, fill_color);
    }
    if charging {
        let (paint, stroke) = stroke_paint(outline);
        let mut pb = PathBuilder::new();
        pb.move_to(cx + 0.5, cy - 5.5);
        pb.line_to(cx - 2.2, cy + 0.3);
        pb.line_to(cx + 0.6, cy + 0.3);
        pb.line_to(cx - 1.2, cy + 5.5);
        if let Some(p) = pb.finish() {
            pixmap.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
        }
    }
}

pub fn draw_glyph_apps_grid(pixmap: &mut Pixmap, cx: f32, cy: f32, color: RgbaColor) {
    for dy in [-3.2_f32, 1.2] {
        for dx in [-3.2_f32, 1.2] {
            fill_rounded_rect(pixmap, cx + dx, cy + dy, 3.0, 3.0, 1.0, color);
        }
    }
}

pub fn draw_glyph_chevron_right(pixmap: &mut Pixmap, cx: f32, cy: f32, color: RgbaColor) {
    let (paint, stroke) = stroke_paint(color);
    let mut pb = PathBuilder::new();
    pb.move_to(cx - 2.0, cy - 3.8);
    pb.line_to(cx + 2.0, cy);
    pb.line_to(cx - 2.0, cy + 3.8);
    if let Some(p) = pb.finish() {
        pixmap.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
    }
}
