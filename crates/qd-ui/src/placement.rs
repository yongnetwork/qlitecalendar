//! 弹窗定位：贴着托盘图标，在任务栏内侧弹出。坐标是物理像素。

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl IRect {
    fn center(&self) -> (i32, i32) {
        ((self.left + self.right) / 2, (self.top + self.bottom) / 2)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Edge {
    Left,
    Top,
    Right,
    Bottom,
}

/// 任务栏在哪一边：图标中心在工作区外的那一边；
/// 都在工作区内（任务栏自动隐藏，或图标在"^"展开的面板里）时，
/// 先看工作区缺了哪一边，再看图标离屏幕哪一边最近。
fn taskbar_edge(anchor: IRect, monitor: IRect, work: IRect) -> Edge {
    let (cx, cy) = anchor.center();
    let gaps = [
        (Edge::Bottom, cy - work.bottom, monitor.bottom - work.bottom, monitor.bottom - cy),
        (Edge::Top, work.top - cy, work.top - monitor.top, cy - monitor.top),
        (Edge::Right, cx - work.right, monitor.right - work.right, monitor.right - cx),
        (Edge::Left, work.left - cx, work.left - monitor.left, cx - monitor.left),
    ];
    if let Some(g) = gaps.iter().find(|g| g.1 >= 0 && g.2 > 0) {
        return g.0;
    }
    // 其他停靠栏也会占工作区，缺口不止一边时取最大的；并列时前面的优先
    if let Some(g) = gaps.iter().rev().filter(|g| g.2 > 0).max_by_key(|g| g.2) {
        return g.0;
    }
    gaps.iter().min_by_key(|g| g.3).map_or(Edge::Bottom, |g| g.0)
}

/// 返回弹窗左上角。弹窗始终完整落在工作区内；工作区放不下时优先保证左上角可见。
pub fn place(
    anchor: IRect,
    monitor: IRect,
    work: IRect,
    size: (i32, i32),
    margin: i32,
) -> (i32, i32) {
    let (w, h) = size;
    let (cx, cy) = anchor.center();
    let (left, top) = (work.left + margin, work.top + margin);
    let (right, bottom) = (work.right - margin - w, work.bottom - margin - h);
    let (x, y) = match taskbar_edge(anchor, monitor, work) {
        Edge::Bottom => (cx - w / 2, bottom),
        Edge::Top => (cx - w / 2, top),
        Edge::Right => (right, cy - h / 2),
        Edge::Left => (left, cy - h / 2),
    };
    (x.min(right).max(left), y.min(bottom).max(top))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (i32, i32) = (360, 480);

    fn r(left: i32, top: i32, right: i32, bottom: i32) -> IRect {
        IRect { left, top, right, bottom }
    }

    #[test]
    fn four_edges() {
        let m = r(0, 0, 1920, 1080);
        let p = |a, w| place(a, m, w, SIZE, 8);
        // 下：图标靠右，弹窗被限制在屏幕内
        assert_eq!(p(r(1700, 1048, 1724, 1072), r(0, 0, 1920, 1040)), (1532, 552));
        assert_eq!(p(r(1700, 8, 1724, 32), r(0, 40, 1920, 1080)), (1532, 48));
        assert_eq!(p(r(1888, 900, 1912, 924), r(0, 0, 1860, 1080)), (1492, 592));
        assert_eq!(p(r(8, 900, 32, 924), r(62, 0, 1920, 1080)), (70, 592));
    }

    #[test]
    fn centered_on_icon_when_there_is_room() {
        let got =
            place(r(988, 1048, 1012, 1072), r(0, 0, 1920, 1080), r(0, 0, 1920, 1040), SIZE, 8);
        assert_eq!(got, (820, 552));
    }

    #[test]
    fn auto_hidden_taskbar_uses_nearest_edge() {
        let m = r(0, 0, 1920, 1080);
        assert_eq!(place(r(1700, 1048, 1724, 1072), m, m, SIZE, 8), (1532, 592));
        assert_eq!(place(r(4, 500, 28, 524), m, m, SIZE, 8), (8, 272));
    }

    #[test]
    fn icon_inside_overflow_flyout_follows_the_taskbar() {
        // 展开的面板在工作区里，离右边比离下边近，但任务栏在下边
        let got = place(r(1880, 900, 1904, 924), r(0, 0, 1920, 1080), r(0, 0, 1920, 1040), SIZE, 8);
        assert_eq!(got, (1552, 552));
    }

    #[test]
    fn secondary_monitor_with_negative_coordinates() {
        let m = r(-2560, -200, 0, 1240);
        let w = r(-2560, -200, 0, 1180);
        assert_eq!(place(r(-200, 1190, -168, 1222), m, w, (540, 720), 12), (-552, 448));
    }

    #[test]
    fn docked_sidebar_does_not_steal_the_edge() {
        // 左边停靠了一个 300 像素的侧栏，图标仍在下边的任务栏里
        let got =
            place(r(1700, 1048, 1724, 1072), r(0, 0, 1920, 1080), r(300, 0, 1920, 1040), SIZE, 8);
        assert_eq!(got, (1532, 552));
    }

    #[test]
    fn tiny_work_area_keeps_top_left_visible() {
        let m = r(0, 0, 320, 400);
        let got = place(r(280, 380, 296, 396), m, r(0, 0, 320, 370), SIZE, 8);
        assert_eq!(got, (8, 8));
    }
}
