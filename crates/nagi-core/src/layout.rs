use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RectI32 {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl RectI32 {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(self, px: f64, py: f64) -> bool {
        let x = px as i32;
        let y = py as i32;
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SnapZone {
    LeftHalf,
    RightHalf,
    Maximize,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl SnapZone {
    pub fn detect(px: f64, py: f64, screen: RectI32, threshold: i32) -> Option<Self> {
        let x = px as i32;
        let y = py as i32;
        let near_left = x <= screen.x + threshold;
        let near_right = x >= screen.x + screen.w - threshold;
        let near_top = y <= screen.y + threshold;
        let near_bottom = y >= screen.y + screen.h - threshold;

        match (near_left, near_right, near_top, near_bottom) {
            (true, _, true, _) => Some(Self::TopLeft),
            (_, true, true, _) => Some(Self::TopRight),
            (true, _, _, true) => Some(Self::BottomLeft),
            (_, true, _, true) => Some(Self::BottomRight),
            (_, _, true, _) => Some(Self::Maximize),
            (true, _, _, _) => Some(Self::LeftHalf),
            (_, true, _, _) => Some(Self::RightHalf),
            _ => None,
        }
    }

    /// Computes target client geometry (excluding server-side titlebar above it).
    pub fn target_geometry(
        self,
        screen: RectI32,
        gap: i32,
        titlebar_h: i32,
        top_reserved: i32,
    ) -> RectI32 {
        let work_x = screen.x + gap;
        let work_y = screen.y + top_reserved + gap;
        let work_w = (screen.w - gap * 2).max(200);
        let work_h = (screen.h - top_reserved - gap * 2).max(160);
        let half_w = ((work_w - gap) / 2).max(120);
        let half_h = ((work_h - gap) / 2).max(100);

        let outer = match self {
            Self::Maximize => RectI32::new(work_x, work_y, work_w, work_h),
            Self::LeftHalf => RectI32::new(work_x, work_y, half_w, work_h),
            Self::RightHalf => RectI32::new(work_x + half_w + gap, work_y, half_w, work_h),
            Self::TopLeft => RectI32::new(work_x, work_y, half_w, half_h),
            Self::TopRight => RectI32::new(work_x + half_w + gap, work_y, half_w, half_h),
            Self::BottomLeft => RectI32::new(work_x, work_y + half_h + gap, half_w, half_h),
            Self::BottomRight => {
                RectI32::new(work_x + half_w + gap, work_y + half_h + gap, half_w, half_h)
            }
        };

        RectI32::new(
            outer.x,
            outer.y + titlebar_h,
            outer.w,
            (outer.h - titlebar_h).max(80),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResizeEdgeMask {
    pub top: bool,
    pub bottom: bool,
    pub left: bool,
    pub right: bool,
}

impl ResizeEdgeMask {
    pub fn any(self) -> bool {
        self.top || self.bottom || self.left || self.right
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitlebarHit {
    CloseButton,
    MaximizeButton,
    MinimizeButton,
    TitleDrag,
    Resize(ResizeEdgeMask),
    ClientArea,
}

/// Hit-tests a decorated floating window whose client surface sits at `client_rect`
/// with a server-side titlebar of height `titlebar_h` directly above it (`y - titlebar_h`).
pub fn hit_test_decorated_window(
    px: f64,
    py: f64,
    client_rect: RectI32,
    titlebar_h: i32,
    resize_grip: i32,
) -> Option<TitlebarHit> {
    let outer = RectI32::new(
        client_rect.x - resize_grip,
        client_rect.y - titlebar_h - resize_grip,
        client_rect.w + resize_grip * 2,
        client_rect.h + titlebar_h + resize_grip * 2,
    );
    if !outer.contains(px, py) {
        return None;
    }

    let x = px as i32;
    let y = py as i32;
    let frame_top = client_rect.y - titlebar_h;
    let frame_bottom = client_rect.y + client_rect.h;
    let frame_left = client_rect.x;
    let frame_right = client_rect.x + client_rect.w;

    // Check titlebar buttons first (top-right inside titlebar: [Minimize] [Maximize] [Close])
    if titlebar_h > 0
        && y >= frame_top
        && y < client_rect.y
        && x >= frame_left
        && x < frame_right
    {
        let btn_span = 24;
        let pad_right = 8;
        let close_x = frame_right - pad_right - btn_span;
        let max_x = close_x - btn_span;
        let min_x = max_x - btn_span;
        if x >= close_x && x < close_x + btn_span {
            return Some(TitlebarHit::CloseButton);
        }
        if x >= max_x && x < max_x + btn_span {
            return Some(TitlebarHit::MaximizeButton);
        }
        if x >= min_x && x < min_x + btn_span {
            return Some(TitlebarHit::MinimizeButton);
        }
        return Some(TitlebarHit::TitleDrag);
    }

    let mask = ResizeEdgeMask {
        left: x < frame_left + 4 && x >= frame_left - resize_grip,
        right: x >= frame_right - 4 && x < frame_right + resize_grip,
        top: y < frame_top + 4 && y >= frame_top - resize_grip,
        bottom: y >= frame_bottom - 4 && y < frame_bottom + resize_grip,
    };
    if mask.any() {
        return Some(TitlebarHit::Resize(mask));
    }

    if client_rect.contains(px, py) {
        Some(TitlebarHit::ClientArea)
    } else {
        None
    }
}

/// Computes a clean cascade position for newly opened windows.
pub fn cascade_window_position(
    window_index: usize,
    win_w: i32,
    win_h: i32,
    screen: RectI32,
    titlebar_h: i32,
) -> (i32, i32) {
    let step = 32;
    let slot = (window_index % 8) as i32;
    let base_x = screen.x + ((screen.w - win_w).max(80) / 4).min(180);
    let base_y = screen.y + 54 + titlebar_h;
    let x = (base_x + slot * step).min((screen.x + screen.w - win_w - 20).max(screen.x + 16));
    let y = (base_y + slot * step).min((screen.y + screen.h - win_h - 20).max(base_y));
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snap_zone_detection_and_geometry() {
        let screen = RectI32::new(0, 0, 1920, 1080);
        assert_eq!(SnapZone::detect(5.0, 500.0, screen, 20), Some(SnapZone::LeftHalf));
        assert_eq!(SnapZone::detect(1915.0, 500.0, screen, 20), Some(SnapZone::RightHalf));
        assert_eq!(SnapZone::detect(960.0, 4.0, screen, 20), Some(SnapZone::Maximize));
        assert_eq!(SnapZone::detect(4.0, 4.0, screen, 20), Some(SnapZone::TopLeft));
        assert_eq!(SnapZone::detect(600.0, 500.0, screen, 20), None);

        let left_geo = SnapZone::LeftHalf.target_geometry(screen, 8, 26, 44);
        assert_eq!(left_geo.x, 8);
        assert_eq!(left_geo.y, 44 + 8 + 26);
        assert!(left_geo.w > 900 && left_geo.w < 960);
    }

    #[test]
    fn titlebar_button_hit_testing() {
        let client = RectI32::new(100, 126, 800, 600);
        // Close button near right end of titlebar (x in 868..892, y in 100..126)
        assert_eq!(
            hit_test_decorated_window(880.0, 112.0, client, 26, 6),
            Some(TitlebarHit::CloseButton)
        );
        assert_eq!(
            hit_test_decorated_window(856.0, 112.0, client, 26, 6),
            Some(TitlebarHit::MaximizeButton)
        );
        assert_eq!(
            hit_test_decorated_window(832.0, 112.0, client, 26, 6),
            Some(TitlebarHit::MinimizeButton)
        );
        assert_eq!(
            hit_test_decorated_window(300.0, 112.0, client, 26, 6),
            Some(TitlebarHit::TitleDrag)
        );
        assert_eq!(
            hit_test_decorated_window(300.0, 300.0, client, 26, 6),
            Some(TitlebarHit::ClientArea)
        );
    }
}
