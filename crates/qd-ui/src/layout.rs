//! 各区域的位置。三档尺寸，用屏幕放得下的最大一档：
//! 宽松（各功能是独立的卡片，天气最醒目）、标准、紧凑（小屏笔记本开高缩放）。

use crate::geometry::{Point, Rect};
use crate::view::{Hit, Page};

pub const WIDTH: f32 = 360.0;
pub const PAD: f32 = 12.0;
pub const INNER: f32 = WIDTH - 2.0 * PAD;
/// 卡片之间的空隙
const GAP: f32 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Roomy,
    Medium,
    Compact,
}

impl Mode {
    /// 从大到小
    pub const ALL: [Mode; 3] = [Mode::Roomy, Mode::Medium, Mode::Compact];
}

/// 宽松布局的五张卡片
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cards {
    /// 关闭天气后没有这张
    pub weather: Option<Rect>,
    pub calendar: Rect,
    pub almanac: Rect,
    pub hours: Rect,
    pub countdown: Rect,
}

impl Cards {
    pub fn all(&self) -> impl Iterator<Item = Rect> {
        let rest = [self.calendar, self.almanac, self.hours, self.countdown];
        self.weather.into_iter().chain(rest)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub mode: Mode,
    pub compact: bool,
    pub size: (f32, f32),
    pub cards: Option<Cards>,
    pub time: Rect,
    pub date: Rect,
    bar: Rect,
    pub weekdays: Rect,
    pub grid: Rect,
    /// 没有卡片时，月历和黄历之间的分隔线
    pub divider: Option<f32>,
    /// 黄历详情各行
    pub lunar: Rect,
    pub ganzhi: Rect,
    pub yi: Rect,
    pub ji: Rect,
    /// 紧凑布局没有这两行
    pub luck: Option<Rect>,
    pub hours: Option<Rect>,
    pub countdown: Rect,
    pub holiday: Option<Rect>,
}

const fn row(y: f32, h: f32) -> Rect {
    Rect::new(PAD + 6.0, y, INNER - 12.0, h)
}

impl Layout {
    /// weather：显示天气。只有宽松布局会因此多一张卡片
    pub fn new(mode: Mode, weather: bool) -> Layout {
        match mode {
            Mode::Roomy => Self::roomy(weather),
            Mode::Medium => Layout {
                mode,
                compact: false,
                size: (WIDTH, 620.0),
                cards: None,
                time: row(14.0, 40.0),
                date: row(54.0, 22.0),
                bar: Rect::new(PAD, 84.0, INNER, 32.0),
                weekdays: Rect::new(PAD, 118.0, INNER, 22.0),
                grid: Rect::new(PAD, 140.0, INNER, 6.0 * 44.0),
                divider: Some(411.0),
                lunar: row(418.0, 26.0),
                ganzhi: row(444.0, 20.0),
                yi: row(467.0, 22.0),
                ji: row(489.0, 22.0),
                luck: Some(row(512.0, 20.0)),
                hours: Some(Rect::new(PAD, 536.0, INNER, 36.0)),
                countdown: row(577.0, 18.0),
                holiday: Some(row(595.0, 18.0)),
            },
            Mode::Compact => Layout {
                mode,
                compact: true,
                size: (WIDTH, 434.0),
                cards: None,
                time: row(8.0, 32.0),
                date: row(8.0, 32.0),
                bar: Rect::new(PAD, 42.0, INNER, 30.0),
                weekdays: Rect::new(PAD, 72.0, INNER, 20.0),
                grid: Rect::new(PAD, 92.0, INNER, 6.0 * 38.0),
                divider: Some(324.0),
                lunar: row(329.0, 22.0),
                ganzhi: row(351.0, 18.0),
                yi: row(369.0, 19.0),
                ji: row(388.0, 19.0),
                luck: None,
                hours: None,
                countdown: row(408.0, 18.0),
                holiday: None,
            },
        }
    }

    fn roomy(weather: bool) -> Layout {
        let card = |y: f32, h: f32| Rect::new(PAD, y, INNER, h);
        // 卡片里的文字离卡片边 14，网格本身有留白，离边 6
        let text = |c: Rect, y: f32, h: f32| Rect::new(c.x + 14.0, c.y + y, c.w - 28.0, h);
        let wide = |c: Rect, y: f32, h: f32| Rect::new(c.x + 6.0, c.y + y, c.w - 12.0, h);
        let below = |c: Rect| c.y + c.h + GAP;

        let top = 46.0;
        let sky = weather.then(|| card(top, 126.0));
        let calendar = card(sky.map_or(top, below), 326.0);
        let almanac = card(below(calendar), 142.0);
        let hours = card(below(almanac), 52.0);
        let countdown = card(below(hours), 54.0);
        Layout {
            mode: Mode::Roomy,
            compact: false,
            size: (WIDTH, countdown.y + countdown.h + PAD),
            cards: Some(Cards { weather: sky, calendar, almanac, hours, countdown }),
            time: Rect::new(PAD + 8.0, 10.0, 90.0, 28.0),
            date: Rect::new(PAD + 102.0, 10.0, 200.0, 28.0),
            bar: wide(calendar, 6.0, 34.0),
            weekdays: wide(calendar, 42.0, 22.0),
            grid: wide(calendar, 66.0, 6.0 * 42.0),
            divider: None,
            lunar: text(almanac, 10.0, 26.0),
            ganzhi: text(almanac, 37.0, 20.0),
            yi: text(almanac, 63.0, 22.0),
            ji: text(almanac, 86.0, 22.0),
            luck: Some(text(almanac, 112.0, 20.0)),
            hours: Some(wide(hours, 7.0, 38.0)),
            countdown: text(countdown, 8.0, 20.0),
            holiday: Some(text(countdown, 29.0, 18.0)),
        }
    }

    /// 网格的列数和行数
    fn shape(page: Page) -> (usize, usize) {
        match page {
            Page::Days => (7, 6),
            _ => (4, 3),
        }
    }

    fn cell(&self, i: usize, page: Page) -> Rect {
        let (cols, rows) = Self::shape(page);
        // 月、年页没有星期行，把那块高度也用上
        let area = match page {
            Page::Days => self.grid,
            _ => self.weekdays.union(&self.grid),
        };
        let (w, h) = (area.w / cols as f32, area.h / rows as f32);
        Rect::new(area.x + (i % cols) as f32 * w, area.y + (i / cols) as f32 * h, w, h)
    }

    pub fn weekday(&self, i: usize) -> Rect {
        let w = self.weekdays.w / 7.0;
        Rect { x: self.weekdays.x + i as f32 * w, w, ..self.weekdays }
    }

    pub fn rect(&self, hit: Hit, page: Page) -> Rect {
        let b = self.bar;
        let right = b.x + b.w;
        match hit {
            Hit::Title => Rect::new(b.x, b.y, 136.0, b.h),
            Hit::Prev => Rect::new(right - 124.0, b.y, 36.0, b.h),
            Hit::Today => Rect::new(right - 86.0, b.y, 48.0, b.h),
            Hit::Next => Rect::new(right - 36.0, b.y, 36.0, b.h),
            Hit::Cell(i) => self.cell(i, page),
            // 右上角，和时间同一行
            Hit::Settings => {
                let y = if self.cards.is_some() { 8.0 } else { self.time.y };
                Rect::new(WIDTH - PAD - 32.0, y, 32.0, 32.0)
            }
            Hit::Weather => match self.cards {
                // 关了天气就没有这张卡片
                Some(c) => c.weather.unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0)),
                None if self.compact => Rect::new(128.0, self.time.y, 182.0, 32.0),
                None => Rect::new(192.0, self.time.y, 120.0, 40.0),
            },
            Hit::Back => Rect::new(PAD, if self.compact { 4.0 } else { 12.0 }, 110.0, 30.0),
            // 控件的位置由 prefs.rs 给出
            Hit::Control(_) => Rect::new(0.0, 0.0, 0.0, 0.0),
        }
    }

    /// 某一点上的东西，不考虑是否可用
    pub fn hit(&self, p: Point, page: Page) -> Option<Hit> {
        let (cols, rows) = Self::shape(page);
        [Hit::Settings, Hit::Weather, Hit::Title, Hit::Prev, Hit::Today, Hit::Next]
            .into_iter()
            .chain((0..cols * rows).map(Hit::Cell))
            .find(|&h| self.rect(h, page).contains(p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<Layout> {
        let pairs = Mode::ALL.into_iter().flat_map(|m| [(m, true), (m, false)]);
        pairs.map(|(m, w)| Layout::new(m, w)).collect()
    }

    #[test]
    fn rows_stack_without_overlap_and_fit() {
        for l in all() {
            let mut rows = vec![l.time];
            if l.mode == Mode::Medium {
                rows.push(l.date);
            }
            rows.extend(l.cards.and_then(|c| c.weather));
            rows.extend([l.bar, l.weekdays, l.grid]);
            rows.extend(l.divider.map(|y| Rect::new(0.0, y, WIDTH, 1.0)));
            rows.extend([l.lunar, l.ganzhi, l.yi, l.ji]);
            rows.extend([l.luck, l.hours].into_iter().flatten());
            rows.push(l.countdown);
            rows.extend(l.holiday);
            for w in rows.windows(2) {
                assert!(w[0].y + w[0].h <= w[1].y, "{:?} 压住 {:?}", w[0], w[1]);
            }
            let last = rows.last().unwrap();
            assert!(last.y + last.h + 6.0 <= l.size.1);
        }
    }

    #[test]
    fn cards_are_evenly_spaced_and_hold_their_content() {
        for l in all() {
            let Some(c) = l.cards else { continue };
            let cards: Vec<Rect> = c.all().collect();
            for w in cards.windows(2) {
                assert_eq!(w[0].y + w[0].h + GAP, w[1].y);
            }
            let last = cards.last().unwrap();
            assert_eq!(last.y + last.h + PAD, l.size.1);
            let holds = |card: Rect, r: Rect| {
                let x = card.x <= r.x && r.x + r.w <= card.x + card.w;
                let y = card.y <= r.y && r.y + r.h <= card.y + card.h;
                assert!(x && y, "{r:?} 不在 {card:?} 里");
            };
            [l.bar, l.weekdays, l.grid].into_iter().for_each(|r| holds(c.calendar, r));
            [l.lunar, l.ganzhi, l.yi, l.ji, l.luck.unwrap()]
                .into_iter()
                .for_each(|r| holds(c.almanac, r));
            holds(c.hours, l.hours.unwrap());
            [l.countdown, l.holiday.unwrap()].into_iter().for_each(|r| holds(c.countdown, r));
        }
    }

    #[test]
    fn each_mode_fits_the_screens_it_is_meant_for() {
        // 屏幕高减去 48 的任务栏（Win11）和上下边距，逻辑像素
        let room = |height: f32, scale: f32| height / scale - 48.0 - 16.0;
        assert!(Layout::new(Mode::Roomy, true).size.1 <= room(1080.0, 1.25));
        assert!(Layout::new(Mode::Medium, true).size.1 <= room(768.0, 1.0));
        assert!(Layout::new(Mode::Medium, true).size.1 <= room(1080.0, 1.5));
        assert!(Layout::new(Mode::Compact, true).size.1 <= room(1080.0, 2.0));
        // 从大到小排列
        let heights = Mode::ALL.map(|m| Layout::new(m, false).size.1);
        assert!(heights.windows(2).all(|w| w[0] > w[1]), "{heights:?}");
    }

    #[test]
    fn every_target_is_hit_at_its_center() {
        for l in all() {
            for page in [Page::Days, Page::Months, Page::Years] {
                let n = if page == Page::Days { 42 } else { 12 };
                let cells = (0..n).map(Hit::Cell);
                let buttons = [Hit::Settings, Hit::Title, Hit::Prev, Hit::Today, Hit::Next];
                let weather = Some(Hit::Weather).filter(|&h| l.rect(h, page).w > 0.0);
                for h in buttons.into_iter().chain(weather).chain(cells) {
                    let r = l.rect(h, page);
                    let c = Point { x: r.x + r.w / 2.0, y: r.y + r.h / 2.0 };
                    assert_eq!(l.hit(c, page), Some(h));
                }
            }
        }
    }
}
