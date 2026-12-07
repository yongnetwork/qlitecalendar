//! 抗锯齿的圆角矩形、描边、线段，直接写像素。GDI 自己画没有抗锯齿，所以这几项自己算。
//! 坐标都是物理像素。

/// 左、上、右、下，右下不含
pub type Clip = [i32; 4];

/// 像素 (px, py) 被圆角矩形覆盖的比例，0.0–1.0。
pub fn round_rect_coverage(px: i32, py: i32, rect: [f32; 4], radius: f32) -> f32 {
    let [x, y, w, h] = rect;
    let r = radius.min(w / 2.0).min(h / 2.0);
    // 到圆角矩形边界的有符号距离，里面为负
    let dx = (px as f32 + 0.5 - (x + w / 2.0)).abs() - (w / 2.0 - r);
    let dy = (py as f32 + 0.5 - (y + h / 2.0)).abs() - (h / 2.0 - r);
    let outside = dx.max(0.0).hypot(dy.max(0.0));
    let inside = dx.max(dy).min(0.0);
    (0.5 - (outside + inside - r)).clamp(0.0, 1.0)
}

/// 像素被圆头线段覆盖的比例
fn line_coverage(px: i32, py: i32, from: [f32; 2], to: [f32; 2], width: f32) -> f32 {
    let (x, y) = (px as f32 + 0.5 - from[0], py as f32 + 0.5 - from[1]);
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 { ((x * dx + y * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
    (0.5 - ((x - t * dx).hypot(y - t * dy) - width / 2.0)).clamp(0.0, 1.0)
}

/// 把不透明颜色 0xRRGGBB 按覆盖率混到 32 位像素上。
pub fn blend(dst: u32, color: u32, coverage: f32) -> u32 {
    let a = (coverage * 256.0) as u32;
    let mix = |shift: u32| {
        let (d, s) = (dst >> shift & 0xFF, color >> shift & 0xFF);
        ((d * (256 - a) + s * a) >> 8) << shift
    };
    mix(16) | mix(8) | mix(0)
}

/// 按行从上到下的像素，只在 clip 内画
pub struct Canvas<'a> {
    pub pixels: &'a mut [u32],
    pub width: i32,
    pub clip: Clip,
}

impl Canvas<'_> {
    /// 在 rect 与 clip 的交集里逐像素按覆盖率上色
    fn paint(&mut self, rect: [f32; 4], color: u32, coverage: impl Fn(i32, i32) -> f32) {
        let [x, y, w, h] = rect;
        let [left, top, right, bottom] = self.clip;
        let (x0, x1) = ((x.floor() as i32).max(left), ((x + w).ceil() as i32).min(right));
        let (y0, y1) = ((y.floor() as i32).max(top), ((y + h).ceil() as i32).min(bottom));
        for py in y0..y1 {
            for px in x0..x1 {
                let p = &mut self.pixels[(py * self.width + px) as usize];
                *p = blend(*p, color, coverage(px, py));
            }
        }
    }

    pub fn clear(&mut self, color: u32) {
        let [left, top, right, bottom] = self.clip;
        for y in top..bottom {
            let row = (y * self.width) as usize;
            self.pixels[row + left as usize..row + right as usize].fill(color);
        }
    }

    pub fn fill(&mut self, rect: [f32; 4], radius: f32, color: u32) {
        let edge = |px: i32, py: i32| round_rect_coverage(px, py, rect, radius);
        let [x, y, w, h] = rect;
        // 卡片很大，内部一定整个被盖住，不用逐像素算；左右两条和上下两头照常算
        let m = radius.min(w / 2.0).min(h / 2.0).max(1.0);
        let (x0, x1) = ((x + m).ceil(), (x + w - m).floor());
        let (y0, y1) = (y.ceil() + 1.0, (y + h).floor() - 1.0);
        if x1 <= x0 || y1 <= y0 {
            return self.paint(rect, color, edge);
        }
        self.paint([x, y, w, y0 - y], color, edge);
        self.paint([x, y0, x0 - x, y1 - y0], color, edge);
        self.solid([x0 as i32, y0 as i32, x1 as i32, y1 as i32], color);
        self.paint([x1, y0, x + w - x1, y1 - y0], color, edge);
        self.paint([x, y1, w, y + h - y1], color, edge);
    }

    fn solid(&mut self, [x0, y0, x1, y1]: Clip, color: u32) {
        let [left, top, right, bottom] = self.clip;
        let (x0, x1) = (x0.max(left), x1.min(right));
        if x0 >= x1 {
            return;
        }
        for y in y0.max(top)..y1.min(bottom) {
            let row = y * self.width;
            self.pixels[(row + x0) as usize..(row + x1) as usize].fill(color);
        }
    }

    pub fn stroke(&mut self, rect: [f32; 4], radius: f32, width: f32, color: u32) {
        let [x, y, w, h] = rect;
        let inner = [x + width, y + width, w - 2.0 * width, h - 2.0 * width];
        let inner_radius = (radius - width).max(0.0);
        // 太窄时没有内部，整块都是边
        let hollow = inner[2] > 0.0 && inner[3] > 0.0;
        let edge = move |px: i32, py: i32| {
            let hole = if hollow { round_rect_coverage(px, py, inner, inner_radius) } else { 0.0 };
            (round_rect_coverage(px, py, rect, radius) - hole).max(0.0)
        };
        // 只扫四条边，不扫中间大片空白
        let band = (width + radius).ceil().min(h / 2.0);
        let side = (width + 1.0).min(w / 2.0);
        let (y_top, y_bottom) = ((y + band).ceil(), (y + h - band).floor());
        self.paint([x, y, w, y_top - y], color, edge);
        if y_bottom > y_top {
            let middle = |x0: f32, x1: f32| [x0, y_top, x1 - x0, y_bottom - y_top];
            let (left, right) = ((x + side).ceil(), (x + w - side).floor());
            self.paint(middle(x, left), color, edge);
            self.paint(middle(right.max(left), x + w), color, edge);
        }
        let from = y_bottom.max(y_top);
        self.paint([x, from, w, y + h - from], color, edge);
    }

    pub fn line(&mut self, from: [f32; 2], to: [f32; 2], width: f32, color: u32) {
        let m = width / 2.0 + 1.0;
        let (x, y) = (from[0].min(to[0]) - m, from[1].min(to[1]) - m);
        let (r, b) = (from[0].max(to[0]) + m, from[1].max(to[1]) + m);
        let rect = [x, y, r - x, b - y];
        self.paint(rect, color, |px, py| line_coverage(px, py, from, to, width));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coverage_inside_edge_outside() {
        let rect = [0.0, 0.0, 16.0, 16.0];
        assert_eq!(round_rect_coverage(8, 8, rect, 4.0), 1.0);
        assert_eq!(round_rect_coverage(0, 8, rect, 4.0), 1.0);
        assert!(round_rect_coverage(0, 0, rect, 4.0) < 0.2);
        assert_eq!(round_rect_coverage(-1, 8, rect, 4.0), 0.0);
        // 半个像素的边
        let half = [0.5, 0.0, 15.0, 16.0];
        assert!((round_rect_coverage(0, 8, half, 0.0) - 0.5).abs() < 0.01);
    }

    #[test]
    fn blend_endpoints_are_exact() {
        assert_eq!(blend(0x123456, 0xFFEEDD, 0.0), 0x123456);
        assert_eq!(blend(0x123456, 0xFFEEDD, 1.0), 0xFFEEDD);
    }

    #[test]
    fn everything_respects_the_clip() {
        let clip = [2, 3, 6, 5];
        let mut px = vec![0u32; 64];
        let mut c = Canvas { pixels: &mut px, width: 8, clip };
        c.fill([-10.0, -10.0, 40.0, 40.0], 0.0, 0xABCDEF);
        c.stroke([-1.0, -1.0, 10.0, 10.0], 2.0, 4.0, 0x111111);
        c.line([-5.0, -5.0], [20.0, 20.0], 3.0, 0x222222);
        for (i, p) in px.iter().enumerate() {
            let (x, y) = (i as i32 % 8, i as i32 / 8);
            let inside = (2..6).contains(&x) && (3..5).contains(&y);
            assert_eq!(*p != 0, inside, "{x},{y}");
        }
    }

    // 只扫四边的描边，结果必须和整块逐像素算一样，且没有哪个像素被画两遍
    #[test]
    fn stroke_matches_brute_force() {
        let rects = [
            [2.0, 2.0, 40.0, 30.0],
            [1.5, 3.25, 41.0, 37.5],
            [0.0, 0.0, 48.0, 44.0],
            [5.0, 5.0, 6.0, 20.0],
            [5.0, 5.0, 20.0, 5.0],
            [10.2, 10.7, 3.0, 3.0],
        ];
        for rect in rects {
            for (radius, width) in [(0.0, 1.0), (7.0, 1.5), (7.0, 2.25), (20.0, 3.0)] {
                let mut px = vec![0u32; 48 * 44];
                let mut c = Canvas { pixels: &mut px, width: 48, clip: [0, 0, 48, 44] };
                c.stroke(rect, radius, width, 0xFFFFFF);
                let [x, y, w, h] = rect;
                let inner = [x + width, y + width, w - 2.0 * width, h - 2.0 * width];
                for (i, p) in px.iter().enumerate() {
                    let (ix, iy) = (i as i32 % 48, i as i32 / 48);
                    let hole = if inner[2] > 0.0 && inner[3] > 0.0 {
                        round_rect_coverage(ix, iy, inner, (radius - width).max(0.0))
                    } else {
                        0.0
                    };
                    let cov = (round_rect_coverage(ix, iy, rect, radius) - hole).max(0.0);
                    let want = blend(0, 0xFFFFFF, cov);
                    assert_eq!(*p, want, "{rect:?} r={radius} w={width} at {ix},{iy}");
                }
            }
        }
    }

    // 内部整段填充的快路径，结果必须和逐像素算一样
    #[test]
    fn fill_matches_brute_force() {
        for x in [0.0, 1.5, 2.25, 3.9, -4.5] {
            for (w, h) in [
                (40.0, 30.0),
                (41.5, 37.5),
                (52.0, 48.0),
                (6.0, 20.0),
                (20.0, 5.0),
                (3.0, 3.0),
                (2.5, 1.0),
            ] {
                for radius in [0.0, 1.0, 7.5, 12.0, 18.0, 40.0] {
                    let rect = [x, x * 0.7, w, h];
                    let clip = [1, 2, 45, 40];
                    let mut px = vec![0x102030u32; 48 * 44];
                    let mut c = Canvas { pixels: &mut px, width: 48, clip };
                    c.fill(rect, radius, 0xE0C0A0);
                    for (i, p) in px.iter().enumerate() {
                        let (ix, iy) = (i as i32 % 48, i as i32 / 48);
                        let inside = (1..45).contains(&ix) && (2..40).contains(&iy);
                        let cov =
                            if inside { round_rect_coverage(ix, iy, rect, radius) } else { 0.0 };
                        let want = blend(0x102030, 0xE0C0A0, cov);
                        assert_eq!(*p, want, "{rect:?} r={radius} at {ix},{iy}");
                    }
                }
            }
        }
    }

    #[test]
    fn line_covers_its_ends() {
        assert_eq!(line_coverage(5, 5, [5.5, 5.5], [9.5, 5.5], 2.0), 1.0);
        assert_eq!(line_coverage(5, 9, [5.5, 5.5], [9.5, 5.5], 2.0), 0.0);
        // 两端重合时退化成一个点
        assert_eq!(line_coverage(5, 5, [5.5, 5.5], [5.5, 5.5], 2.0), 1.0);
    }
}
