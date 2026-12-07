//! 逻辑像素坐标，由平台层乘以缩放比例换算成物理像素。

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    /// 左、上边算在内，右、下边不算，相邻格子不会同时命中。
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.x && p.x < self.x + self.w && p.y >= self.y && p.y < self.y + self.h
    }

    /// 四边各缩进 d，负数为外扩
    pub fn inset(&self, d: f32) -> Rect {
        Rect { x: self.x + d, y: self.y + d, w: self.w - 2.0 * d, h: self.h - 2.0 * d }
    }

    pub fn union(&self, o: &Rect) -> Rect {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        let right = (self.x + self.w).max(o.x + o.w);
        let bottom = (self.y + self.h).max(o.y + o.h);
        Rect { x, y, w: right - x, h: bottom - y }
    }

    pub fn intersects(&self, o: &Rect) -> bool {
        self.x < o.x + o.w && o.x < self.x + self.w && self.y < o.y + o.h && o.y < self.y + self.h
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adjacent_cells_do_not_overlap() {
        let left = Rect::new(0.0, 0.0, 48.0, 48.0);
        let right = Rect { x: 48.0, ..left };
        let edge = Point { x: 48.0, y: 10.0 };
        assert!(!left.contains(edge));
        assert!(right.contains(edge));
        assert!(left.contains(Point { x: 0.0, y: 0.0 }));
        assert!(!left.contains(Point { x: 10.0, y: 48.0 }));
        assert!(!left.intersects(&right));
        assert!(left.intersects(&right.inset(-1.0)));
        assert_eq!(left.union(&right), Rect::new(0.0, 0.0, 96.0, 48.0));
    }
}
