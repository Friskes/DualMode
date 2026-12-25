use windows::Win32::Foundation::RECT;

/// Прямоугольник в физических точках рабочего стола.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}

impl Rect {
    pub const fn xywh(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { l: x, t: y, r: x + w, b: y + h }
    }

    pub const fn w(self) -> i32 {
        self.r - self.l
    }

    pub const fn h(self) -> i32 {
        self.b - self.t
    }

    /// То же место, а размер пересчитан из масштаба `from` в масштаб `to`.
    pub fn resized(self, from: u32, to: u32) -> Self {
        let k = |v: i32| (v as f64 * to as f64 / from as f64).round() as i32;
        Self::xywh(self.l, self.t, k(self.w()), k(self.h()))
    }

    /// Площадь пересечения: по ней окно относится к монитору.
    pub fn overlap(self, o: Self) -> i64 {
        let w = self.r.min(o.r) - self.l.max(o.l);
        let h = self.b.min(o.b) - self.t.max(o.t);
        if w > 0 && h > 0 { w as i64 * h as i64 } else { 0 }
    }

    /// Каждая сторона отличается не больше чем на `tol` точек.
    pub fn near(self, o: Self, tol: i32) -> bool {
        [self.l - o.l, self.t - o.t, self.r - o.r, self.b - o.b].iter().all(|d| d.abs() <= tol)
    }
}

impl From<RECT> for Rect {
    fn from(r: RECT) -> Self {
        Self { l: r.left, t: r.top, r: r.right, b: r.bottom }
    }
}

impl From<Rect> for RECT {
    fn from(r: Rect) -> Self {
        Self { left: r.l, top: r.t, right: r.r, bottom: r.b }
    }
}

impl std::fmt::Display for Rect {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "({},{}) {}x{}", self.l, self.t, self.w(), self.h())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimized_window_keeps_its_size_through_scale_change() {
        let stored = Rect::xywh(1061, 575, 1017, 590);
        let on_screen = stored.resized(96, 192);
        assert_eq!(on_screen, Rect::xywh(1061, 575, 2034, 1180));
        assert_eq!(on_screen.resized(192, 96), stored);
    }

    #[test]
    fn overlap_counts_only_common_area() {
        let r = Rect::xywh(0, 0, 100, 100);
        assert_eq!(r.overlap(Rect::xywh(50, 50, 100, 100)), 2500);
        assert_eq!(r.overlap(Rect::xywh(100, 0, 50, 50)), 0);
    }
}
