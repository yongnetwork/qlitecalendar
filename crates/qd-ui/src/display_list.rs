//! 绘制指令。坐标是逻辑像素，文字在给定矩形内垂直居中、单行不换行。

use crate::geometry::{Point, Rect};

/// 0xRRGGBB，不透明
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color(pub u32);

impl Color {
    /// 各分量 0.0–1.0
    pub fn rgb(self) -> [f32; 3] {
        [16, 8, 0].map(|shift| (self.0 >> shift & 0xFF) as f32 / 255.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    /// radius 为 0 就是直角矩形
    Fill {
        rect: Rect,
        radius: f32,
        color: Color,
    },
    /// 描边画在矩形内侧
    Stroke {
        rect: Rect,
        radius: f32,
        width: f32,
        color: Color,
    },
    /// 圆头线段
    Line {
        from: Point,
        to: Point,
        width: f32,
        color: Color,
    },
    Text {
        rect: Rect,
        text: String,
        size: f32,
        bold: bool,
        color: Color,
        align: Align,
    },
}

impl Cmd {
    /// 会画到的范围
    pub fn bounds(&self) -> Rect {
        match self {
            Cmd::Fill { rect, .. } | Cmd::Stroke { rect, .. } | Cmd::Text { rect, .. } => *rect,
            Cmd::Line { from, to, width, .. } => Rect::new(from.x, from.y, 0.0, 0.0)
                .union(&Rect::new(to.x, to.y, 0.0, 0.0))
                .inset(-width / 2.0),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DisplayList {
    pub size: (f32, f32),
    pub background: Color,
    pub cmds: Vec<Cmd>,
}

impl DisplayList {
    /// 从 old 变成 self 需要重画的范围，没有变化返回 None。
    /// 悬停、走秒每次只动一两个元素，不用整窗重画。
    pub fn damage(&self, old: &DisplayList) -> Option<Rect> {
        let full = Rect::new(0.0, 0.0, self.size.0, self.size.1);
        if self.size != old.size || self.background != old.background {
            return Some(full);
        }
        // 去掉首尾相同的部分，中间的元素两边都算变化；顺序因此也考虑进去了
        let (a, b) = (&self.cmds, &old.cmds);
        let head = a.iter().zip(b).take_while(|(x, y)| x == y).count();
        let max_tail = a.len().min(b.len()) - head;
        let tail = a.iter().rev().zip(b.iter().rev()).take(max_tail);
        let tail = tail.take_while(|(x, y)| x == y).count();
        let (a, b) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
        // 中间部分再按元素去重：移动悬停格时，两格之间没变的元素不必重画
        let only = |xs: &[Cmd], ys: &[Cmd]| {
            xs.iter().filter(|x| !ys.contains(x)).map(Cmd::bounds).collect::<Vec<_>>()
        };
        only(a, b).into_iter().chain(only(b, a)).reduce(|x, y| x.union(&y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fill(x: f32, color: u32) -> Cmd {
        Cmd::Fill { rect: Rect::new(x, 0.0, 10.0, 10.0), radius: 0.0, color: Color(color) }
    }

    fn list(cmds: Vec<Cmd>) -> DisplayList {
        DisplayList { size: (100.0, 10.0), background: Color(0), cmds }
    }

    #[test]
    fn unchanged_list_has_no_damage() {
        let a = list(vec![fill(0.0, 1), fill(20.0, 2)]);
        assert_eq!(a.damage(&a.clone()), None);
    }

    #[test]
    fn only_changed_elements_are_damaged() {
        let a = list(vec![fill(0.0, 1), fill(20.0, 2), fill(40.0, 3)]);
        let b = list(vec![fill(0.0, 1), fill(20.0, 9), fill(40.0, 3)]);
        assert_eq!(b.damage(&a), Some(Rect::new(20.0, 0.0, 10.0, 10.0)));
        // 插入、删除
        let c = list(vec![fill(0.0, 1), fill(40.0, 3)]);
        assert_eq!(c.damage(&a), Some(Rect::new(20.0, 0.0, 10.0, 10.0)));
        assert_eq!(a.damage(&c), Some(Rect::new(20.0, 0.0, 10.0, 10.0)));
    }

    #[test]
    fn background_change_damages_everything() {
        let a = list(vec![]);
        let b = DisplayList { background: Color(1), ..a.clone() };
        assert_eq!(b.damage(&a), Some(Rect::new(0.0, 0.0, 100.0, 10.0)));
    }
}
