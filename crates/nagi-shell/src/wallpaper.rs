use std::path::PathBuf;
use std::str::FromStr;

use image::GenericImageView;
use nagi_core::{RgbaColor, Theme, WallpaperConfig, WallpaperMode};
use tiny_skia::{
    FillRule, FilterQuality, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap, PixmapPaint,
    Point, Rect, SpreadMode, Transform,
};

use crate::canvas::{RgbaBuffer, fill_rounded_rect, skia_color};

#[derive(Clone, Debug, PartialEq)]
struct WallpaperKey {
    width: i32,
    height: i32,
    path: Option<PathBuf>,
    mode: WallpaperMode,
    solid_color: String,
    top: RgbaColor,
    bottom: RgbaColor,
    accent: RgbaColor,
}

#[derive(Default)]
pub struct WallpaperCache {
    last_key: Option<WallpaperKey>,
    cached: Option<RgbaBuffer>,
    /// Decoded source image cached separately so resizing screen doesn't re-read disk.
    decoded_src: Option<(PathBuf, image::DynamicImage)>,
}

impl WallpaperCache {
    pub fn get_or_render(
        &mut self,
        width: i32,
        height: i32,
        cfg: &WallpaperConfig,
        theme: &Theme,
    ) -> &RgbaBuffer {
        let w = width.max(64);
        let h = height.max(64);
        let key = WallpaperKey {
            width: w,
            height: h,
            path: cfg.path.clone(),
            mode: cfg.mode,
            solid_color: cfg.solid_color.clone(),
            top: theme.wallpaper_top,
            bottom: theme.wallpaper_bottom,
            accent: theme.accent,
        };

        if self.last_key.as_ref() != Some(&key) || self.cached.is_none() {
            let rendered = self.render_wallpaper(w as u32, h as u32, cfg, theme);
            self.last_key = Some(key);
            self.cached = Some(rendered);
        }

        self.cached.as_ref().unwrap()
    }

    pub fn invalidate(&mut self) {
        self.last_key = None;
        self.cached = None;
    }

    fn render_wallpaper(
        &mut self,
        w: u32,
        h: u32,
        cfg: &WallpaperConfig,
        theme: &Theme,
    ) -> RgbaBuffer {
        let mut pixmap = Pixmap::new(w, h).expect("valid wallpaper dimensions");

        match cfg.mode {
            WallpaperMode::Solid => {
                let col = RgbaColor::from_str(&cfg.solid_color).unwrap_or(theme.wallpaper_top);
                pixmap.fill(skia_color(col));
                return RgbaBuffer::from_pixmap(pixmap);
            }
            WallpaperMode::Gradient => {
                draw_nagi_calm_gradient(&mut pixmap, theme);
                return RgbaBuffer::from_pixmap(pixmap);
            }
            WallpaperMode::Cover | WallpaperMode::Contain | WallpaperMode::Center => {}
        }

        // Render gradient backdrop first (visible behind Contain/Center or if image missing)
        draw_nagi_calm_gradient(&mut pixmap, theme);

        if let Some(ref path) = cfg.path {
            let need_load = self
                .decoded_src
                .as_ref()
                .map(|(p, _)| p != path)
                .unwrap_or(true);
            if need_load {
                if let Ok(img) = image::open(path) {
                    self.decoded_src = Some((path.clone(), img));
                } else {
                    self.decoded_src = None;
                }
            }

            if let Some((_, ref img)) = self.decoded_src {
                let (iw, ih) = img.dimensions();
                if iw > 0 && ih > 0 {
                    let rgba = img.to_rgba8();
                    if let Some(mut src_pm) = Pixmap::new(iw, ih) {
                        for (src_px, dst_px) in
                            rgba.chunks_exact(4).zip(src_pm.data_mut().chunks_exact_mut(4))
                        {
                            let a = src_px[3] as u32;
                            dst_px[0] = ((src_px[0] as u32 * a + 127) / 255) as u8;
                            dst_px[1] = ((src_px[1] as u32 * a + 127) / 255) as u8;
                            dst_px[2] = ((src_px[2] as u32 * a + 127) / 255) as u8;
                            dst_px[3] = src_px[3];
                        }

                        let sx = w as f32 / iw as f32;
                        let sy = h as f32 / ih as f32;
                        let scale = match cfg.mode {
                            WallpaperMode::Cover => sx.max(sy),
                            WallpaperMode::Contain => sx.min(sy),
                            WallpaperMode::Center => 1.0,
                            _ => sx.max(sy),
                        };
                        let dw = iw as f32 * scale;
                        let dh = ih as f32 * scale;
                        let tx = (w as f32 - dw) * 0.5;
                        let ty = (h as f32 - dh) * 0.5;

                        pixmap.draw_pixmap(
                            0,
                            0,
                            src_pm.as_ref(),
                            &PixmapPaint {
                                opacity: 1.0,
                                blend_mode: tiny_skia::BlendMode::SourceOver,
                                quality: FilterQuality::Bilinear,
                            },
                            Transform::from_scale(scale, scale).post_translate(tx, ty),
                            None,
                        );
                    }
                }
            }
        }

        RgbaBuffer::from_pixmap(pixmap)
    }
}

/// Calm Nagi (凪 - calm sea at dusk) procedural gradient wallpaper with zero disk asset dependency.
fn draw_nagi_calm_gradient(pixmap: &mut Pixmap, theme: &Theme) {
    let w = pixmap.width() as f32;
    let h = pixmap.height() as f32;
    let Some(rect) = Rect::from_xywh(0.0, 0.0, w, h) else {
        return;
    };
    let path = PathBuilder::from_rect(rect);

    if let Some(shader) = LinearGradient::new(
        Point::from_xy(0.0, 0.0),
        Point::from_xy(w * 0.35, h),
        vec![
            GradientStop::new(0.0, skia_color(theme.wallpaper_top)),
            GradientStop::new(1.0, skia_color(theme.wallpaper_bottom)),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        let paint = Paint {
            shader,
            anti_alias: false,
            ..Paint::default()
        };
        pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    } else {
        pixmap.fill(skia_color(theme.wallpaper_top));
    }

    // Subtle calm horizon line & soft ambient glow representing "凪" (still water)
    let glow = theme.accent.with_alpha(14);
    fill_rounded_rect(pixmap, w * 0.15, h * 0.68, w * 0.70, 1.5, 0.75, glow);
}
