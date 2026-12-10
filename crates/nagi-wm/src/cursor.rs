use std::env;
use std::fs::File;
use std::io::Read;
use std::time::Duration;

use tiny_skia::{FillRule, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform};
use xcursor::{
    CursorTheme,
    parser::{Image, parse_xcursor},
};

pub struct SystemCursor {
    images: Vec<Image>,
    size: u32,
}

impl SystemCursor {
    pub fn load() -> Self {
        let theme_name = env::var("XCURSOR_THEME").unwrap_or_else(|_| "default".into());
        let size = env::var("XCURSOR_SIZE")
            .ok()
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(24);

        let theme = CursorTheme::load(&theme_name);
        if let Some(images) = load_cursor_icon(&theme, "default", size)
            .or_else(|| load_cursor_icon(&theme, "left_ptr", size))
        {
            return Self { images, size };
        }

        Self {
            images: vec![fallback_vector_arrow(size)],
            size,
        }
    }

    pub fn get_image(&self, scale: u32, elapsed: Duration) -> Image {
        let target = self.size * scale.max(1);
        let millis = elapsed.as_millis() as u32;
        nearest_frame(target, millis, &self.images)
    }
}

fn load_cursor_icon(theme: &CursorTheme, name: &str, _size: u32) -> Option<Vec<Image>> {
    let path = theme.load_icon(name)?;
    let mut file = File::open(path).ok()?;
    let mut data = Vec::new();
    file.read_to_end(&mut data).ok()?;
    let parsed = parse_xcursor(&data)?;
    if parsed.is_empty() {
        None
    } else {
        Some(parsed)
    }
}

fn nearest_frame(target_size: u32, millis: u32, images: &[Image]) -> Image {
    let nearest_dim = images
        .iter()
        .min_by_key(|img| (target_size as i32 - img.size as i32).abs())
        .map(|i| i.size)
        .unwrap_or(24);

    let frames: Vec<&Image> = images.iter().filter(|i| i.size == nearest_dim).collect();
    let total_delay: u32 = frames.iter().map(|f| f.delay).sum();
    if total_delay == 0 {
        return (*frames[0]).clone();
    }
    let mut rem = millis % total_delay;
    for f in &frames {
        if rem < f.delay {
            return (*f).clone();
        }
        rem -= f.delay;
    }
    (*frames[0]).clone()
}

/// Crisp vector arrow cursor fallback so cursor always renders cleanly even without xcursor-themes installed.
fn fallback_vector_arrow(size: u32) -> Image {
    let s = size.max(24);
    let mut pm = Pixmap::new(s, s).expect("cursor pixmap");
    let mut pb = PathBuilder::new();
    pb.move_to(2.0, 2.0);
    pb.line_to(2.0, 19.0);
    pb.line_to(6.6, 14.8);
    pb.line_to(9.8, 21.2);
    pb.line_to(12.3, 20.0);
    pb.line_to(9.1, 13.6);
    pb.line_to(15.2, 13.6);
    pb.close();

    if let Some(path) = pb.finish() {
        let mut fill = Paint::default();
        fill.set_color_rgba8(245, 248, 255, 255);
        fill.anti_alias = true;
        pm.fill_path(&path, &fill, FillRule::Winding, Transform::identity(), None);

        let mut outline = Paint::default();
        outline.set_color_rgba8(16, 22, 34, 240);
        outline.anti_alias = true;
        let stroke = Stroke {
            width: 1.5,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        pm.stroke_path(&path, &outline, &stroke, Transform::identity(), None);
    }

    let rgba = pm.take();
    // Convert RGBA -> BGRA for XCursor Image (`Argb8888` on little-endian)
    let mut argb = rgba.clone();
    for px in argb.chunks_exact_mut(4) {
        px.swap(0, 2);
    }

    Image {
        size: s,
        width: s,
        height: s,
        xhot: 2,
        yhot: 2,
        delay: 1000,
        pixels_rgba: rgba,
        pixels_argb: argb,
    }
}
