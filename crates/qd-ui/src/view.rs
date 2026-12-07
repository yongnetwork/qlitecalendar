//! 日历弹窗的状态和交互。平台层把鼠标、键盘事件转进来，按返回值决定重画或关闭。

use qd_core::calendar::{in_range, MAX_YEAR, MIN_YEAR};
use qd_core::date::days_in_month;
use qd_core::Date;

use qd_core::hotkey::Hotkey;
use qd_core::settings::Change;

use crate::geometry::Point;
use crate::layout::{Layout, Mode};
use crate::prefs::{page_title, sheet, Act, Prefs, Sheet};

/// 时、分、秒
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

/// 中间区域显示什么。点标题逐级放大：日 → 月 → 年
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Days,
    Months,
    Years,
    Settings,
    /// 首次使用的引导
    Welcome,
    /// 天气：开关、选省
    Weather,
    /// 选某个省的城市
    City(u8),
}

impl Page {
    /// 由控件组成的页面，不是日历
    pub fn is_sheet(self) -> bool {
        !matches!(self, Page::Days | Page::Months | Page::Years)
    }
}

/// 可以点的东西
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Title,
    Prev,
    Next,
    Today,
    Cell(usize),
    /// 打开设置
    Settings,
    /// 返回上一页
    Back,
    /// 右上角的天气
    Weather,
    /// 设置页、引导页上的第几个控件
    Control(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    Enter,
    Space,
    Tab,
    Escape,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Response {
    None,
    /// 状态变了，需要重画
    Redraw,
    Close,
    /// 重画，并请平台执行
    Act(Act),
}

#[derive(Clone, Debug)]
pub struct View {
    pub layout: Layout,
    pub today: Date,
    pub clock: Clock,
    /// 正在看的月份。Years 页借用 year 表示所在的 12 年一组
    pub year: i32,
    pub month: u32,
    pub selected: Date,
    pub page: Page,
    pub hover: Option<Hit>,
    pressed: Option<Hit>,
    pub prefs: Prefs,
    /// 设置页、引导页上键盘所在的控件
    pub focus: Option<usize>,
    /// 正在等用户按下新的快捷键
    pub capturing: bool,
    /// 触摸板会发来不足一格的滚动，攒够一格再翻
    wheel: f32,
}

/// 固定 6 行 42 格，周一或周日开头，切换月份时高度不跳动
pub fn first_cell(year: i32, month: u32, sunday_first: bool) -> Date {
    let first = Date::new(year, month, 1);
    let shift = if sunday_first { 0 } else { 6 };
    first.add_days(-(((first.weekday() + shift) % 7) as i32))
}

/// Years 页每页 12 年，从 MIN_YEAR 起对齐
fn first_year(year: i32) -> i32 {
    year - (year - MIN_YEAR).rem_euclid(12)
}

impl View {
    pub fn new(today: Date, clock: Clock, mode: Mode, prefs: Prefs) -> View {
        // 系统时间错得离谱时也要能显示
        let today_shown = clamp(today);
        View {
            layout: Layout::new(mode, prefs.settings.weather),
            today,
            clock,
            year: today_shown.year,
            month: today_shown.month,
            selected: today_shown,
            page: Page::Days,
            hover: None,
            pressed: None,
            prefs,
            focus: None,
            capturing: false,
            wheel: 0.0,
        }
    }

    /// 当前页第 i 格的日期（Days 页）
    pub fn day_at(&self, i: usize) -> Date {
        first_cell(self.year, self.month, self.prefs.settings.sunday_first).add_days(i as i32)
    }

    /// 当前页第 i 格的年份（Years 页），超出范围返回 None
    pub fn year_at(&self, i: usize) -> Option<i32> {
        let y = first_year(self.year) + i as i32;
        (y <= MAX_YEAR).then_some(y)
    }

    /// 设置页、引导页的内容
    pub fn sheet(&self) -> Sheet {
        sheet(self.page, &self.prefs, self.capturing, &self.layout)
    }

    pub fn title(&self) -> String {
        match self.page {
            p if p.is_sheet() => page_title(p).to_string(),
            Page::Days => format!("{}年{}月", self.year, self.month),
            Page::Months => format!("{}年", self.year),
            Page::Years => {
                let first = first_year(self.year);
                format!("{first} – {}", (first + 11).min(MAX_YEAR))
            }
            _ => String::new(),
        }
    }

    pub fn enabled(&self, hit: Hit) -> bool {
        let calendar = !self.page.is_sheet();
        match hit {
            Hit::Control(i) => self.sheet().controls.get(i).is_some_and(|c| c.enabled),
            Hit::Back => self.page.is_sheet() && self.page != Page::Welcome,
            _ if !calendar => false,
            Hit::Settings => true,
            Hit::Weather => self.prefs.settings.weather,
            Hit::Title => self.page != Page::Years,
            Hit::Prev => match self.page {
                Page::Days => (self.year, self.month) > (MIN_YEAR, 1),
                Page::Months => self.year > MIN_YEAR,
                _ => first_year(self.year) > MIN_YEAR,
            },
            Hit::Next => match self.page {
                Page::Days => (self.year, self.month) < (MAX_YEAR, 12),
                Page::Months => self.year < MAX_YEAR,
                _ => first_year(self.year) + 12 <= MAX_YEAR,
            },
            Hit::Today => true,
            Hit::Cell(i) => match self.page {
                Page::Days => i < 42 && in_range(self.day_at(i)),
                Page::Months => i < 12,
                _ => i < 12 && self.year_at(i).is_some(),
            },
        }
    }

    fn hit(&self, p: Point) -> Option<Hit> {
        let found = match self.page {
            page if page.is_sheet() => {
                let back = self.layout.rect(Hit::Back, page).contains(p);
                let control = self.sheet().controls.iter().position(|c| c.rect.contains(p));
                control.map(Hit::Control).or(back.then_some(Hit::Back))
            }
            _ => self.layout.hit(p, self.page),
        };
        found.filter(|&h| self.enabled(h))
    }

    /// 显示某个月。和小程序一样选中 1 号；回到本月时选中今天
    fn show_month(&mut self, year: i32, month: u32) {
        (self.year, self.month) = (year, month);
        let is_current = (year, month) == (self.today.year, self.today.month);
        self.selected = if is_current { self.today } else { Date::new(year, month, 1) };
    }

    fn select(&mut self, date: Date) {
        let date = clamp(date);
        (self.year, self.month, self.selected) = (date.year, date.month, date);
    }

    /// 前后翻一页：日页翻月，月页翻年，年页翻 12 年
    fn turn(&mut self, forward: bool) {
        if !self.enabled(if forward { Hit::Next } else { Hit::Prev }) {
            return;
        }
        let step = if forward { 1 } else { -1 };
        match self.page {
            Page::Days => {
                let m = self.year * 12 + self.month as i32 - 1 + step;
                self.show_month(m.div_euclid(12), m.rem_euclid(12) as u32 + 1);
            }
            Page::Months => self.year += step,
            Page::Years => self.year = (self.year + 12 * step).clamp(MIN_YEAR, MAX_YEAR),
            _ => {}
        }
    }

    /// 返回要交给平台执行的动作
    fn activate(&mut self, hit: Hit) -> Option<Act> {
        match (hit, self.page) {
            (Hit::Settings, _) => self.open_settings(),
            (Hit::Back, _) => self.back(),
            // 有天气就看未来几天；还没有数据时进设置页选城市
            (Hit::Weather, _) if self.prefs.status.weather.is_some() => {
                return Some(Act::ShowForecast)
            }
            (Hit::Weather, _) => self.open_weather(),
            (Hit::Control(i), _) => return self.use_control(i),
            (Hit::Title, Page::Days) => self.page = Page::Months,
            (Hit::Title, _) => self.page = Page::Years,
            (Hit::Prev, _) => self.turn(false),
            (Hit::Next, _) => self.turn(true),
            (Hit::Today, _) => self.go_today(),
            (Hit::Cell(i), Page::Days) => self.select(self.day_at(i)),
            (Hit::Cell(i), Page::Months) => {
                self.page = Page::Days;
                self.show_month(self.year, i as u32 + 1);
            }
            (Hit::Cell(i), Page::Years) => {
                if let Some(y) = self.year_at(i) {
                    self.year = y;
                    self.page = Page::Months;
                }
            }
            (Hit::Cell(_), _) => {}
        }
        None
    }

    fn open_settings(&mut self) {
        self.page = Page::Settings;
        self.focus = None;
        self.capturing = false;
    }

    fn open_weather(&mut self) {
        self.page = Page::Weather;
        (self.focus, self.capturing) = (None, false);
    }

    /// 返回上一页：城市 → 天气 → 日历
    fn back(&mut self) {
        match self.page {
            Page::City(_) => {
                self.page = Page::Weather;
                self.focus = None;
            }
            _ => self.back_to_days(),
        }
    }

    fn use_control(&mut self, i: usize) -> Option<Act> {
        let control = self.sheet().controls.get(i).filter(|c| c.enabled)?.clone();
        let was_capturing = std::mem::replace(&mut self.capturing, false);
        match control.act {
            // 再点一次是取消
            Act::CaptureHotkey => self.capturing = !was_capturing,
            Act::Welcomed => {
                self.back_to_days();
                return Some(control.act);
            }
            Act::OpenProvince(p) => {
                self.page = Page::City(p);
                self.focus = None;
            }
            Act::Change(Change::City(_)) => {
                // 选好城市就回日历看天气
                self.back_to_days();
                return Some(control.act);
            }
            act => return Some(act),
        }
        None
    }

    /// 等待快捷键时收到了按键。不能用的组合不理会，继续等
    pub fn captured(&mut self, hotkey: Hotkey) -> Response {
        if !self.capturing || !hotkey.is_allowed() {
            return Response::None;
        }
        self.capturing = false;
        Response::Act(Act::Change(Change::Hotkey(Some(hotkey))))
    }

    /// 平台执行完动作后，把最新的设置和状态告诉界面
    pub fn set_prefs(&mut self, prefs: Prefs) {
        self.prefs = prefs;
        let n = self.sheet().controls.len();
        self.focus = self.focus.filter(|&f| f < n);
        self.hover = self.hover.filter(|&h| self.enabled(h));
    }

    /// 键盘在控件之间移动，跳过不可用的，首尾相接
    fn move_focus(&mut self, forward: bool) {
        let controls = self.sheet().controls;
        let n = controls.len();
        let start = self.focus.unwrap_or(if forward { n.wrapping_sub(1) } else { 0 });
        let step = |i: usize| if forward { (i + 1) % n } else { (i + n - 1) % n };
        let mut i = start;
        for _ in 0..n {
            i = step(i);
            if controls[i].enabled {
                self.focus = Some(i);
                return;
            }
        }
    }

    fn go_today(&mut self) {
        self.page = Page::Days;
        (self.focus, self.capturing) = (None, false);
        self.select(self.today);
    }

    /// 从别的页退回日历，恢复成选中日期所在的月份
    fn back_to_days(&mut self) {
        self.page = Page::Days;
        (self.focus, self.capturing) = (None, false);
        self.select(self.selected);
    }

    /// 执行 f，按可见状态有没有变化决定要不要重画
    fn update(&mut self, f: impl FnOnce(&mut View)) -> Response {
        self.update_act(|v| {
            f(v);
            None
        })
    }

    fn update_act(&mut self, f: impl FnOnce(&mut View) -> Option<Act>) -> Response {
        let state = |v: &View| (v.year, v.month, v.selected, v.page, v.hover, v.focus, v.capturing);
        let before = state(self);
        let act = f(self);
        // 翻页后原来悬停的东西可能已经不能点了
        self.hover = self.hover.filter(|&h| self.enabled(h));
        if let Some(act) = act {
            Response::Act(act)
        } else if state(self) == before {
            Response::None
        } else {
            Response::Redraw
        }
    }

    pub fn mouse_move(&mut self, p: Point) -> Response {
        let hit = self.hit(p);
        self.update(|v| v.hover = hit)
    }

    pub fn mouse_leave(&mut self) -> Response {
        self.pressed = None;
        self.update(|v| v.hover = None)
    }

    pub fn mouse_down(&mut self, p: Point) -> Response {
        self.pressed = self.hit(p);
        self.mouse_move(p)
    }

    /// 按下和松开在同一个东西上才算点击
    pub fn mouse_up(&mut self, p: Point) -> Response {
        let hit = self.hit(p);
        let clicked = self.pressed.take().filter(|&h| Some(h) == hit);
        self.update_act(|v| {
            let act = clicked.and_then(|h| {
                v.focus = None;
                v.activate(h)
            });
            v.hover = v.hit(p);
            act
        })
    }

    /// 滚动的格数，向上（手指推离自己）为正，翻到更早
    pub fn mouse_wheel(&mut self, notches: f32) -> Response {
        // 换方向时不受之前攒下的零头影响
        if self.wheel * notches < 0.0 {
            self.wheel = 0.0;
        }
        // 防止异常输入（NaN、极大值）卡死
        self.wheel += if notches.is_finite() { notches.clamp(-12.0, 12.0) } else { 0.0 };
        let turns = self.wheel.trunc();
        self.wheel -= turns;
        self.update(|v| (0..turns.abs() as u32).for_each(|_| v.turn(turns < 0.0)))
    }

    pub fn key(&mut self, key: Key) -> Response {
        if key == Key::Escape && matches!(self.page, Page::Days | Page::Welcome) {
            return Response::Close;
        }
        if self.page.is_sheet() {
            return self.sheet_key(key);
        }
        self.update(|v| match (key, v.page) {
            (Key::Escape, _) => v.back_to_days(),
            (Key::Home, _) => v.go_today(),
            (Key::PageUp, _) => v.turn(false),
            (Key::PageDown, _) => v.turn(true),
            (Key::Left, Page::Days) => v.select(v.selected.add_days(-1)),
            (Key::Right, Page::Days) => v.select(v.selected.add_days(1)),
            (Key::Up, Page::Days) => v.select(v.selected.add_days(-7)),
            (Key::Down, Page::Days) => v.select(v.selected.add_days(7)),
            (Key::Enter, Page::Days) | (Key::Space | Key::Tab, _) => {}
            // 月、年页：方向键移动当前的月、年，回车进入
            (Key::Left, page) => v.step(page, -1),
            (Key::Right, page) => v.step(page, 1),
            (Key::Up, page) => v.step(page, -4),
            (Key::Down, page) => v.step(page, 4),
            (Key::Enter, Page::Months) => {
                v.page = Page::Days;
                v.show_month(v.year, v.month);
            }
            (Key::Enter, Page::Years) => v.page = Page::Months,
            (Key::Enter, _) => {}
        })
    }

    /// 设置页、引导页的键盘操作
    fn sheet_key(&mut self, key: Key) -> Response {
        self.update_act(|v| {
            match key {
                // 等待快捷键时按 Esc 只是取消等待
                Key::Escape if v.capturing => v.capturing = false,
                Key::Escape => v.back(),
                Key::Down | Key::Right | Key::Tab => v.move_focus(true),
                Key::Up | Key::Left => v.move_focus(false),
                Key::Enter | Key::Space => return v.focus.and_then(|i| v.use_control(i)),
                Key::Home | Key::PageUp | Key::PageDown => {}
            }
            None
        })
    }

    fn step(&mut self, page: Page, n: i32) {
        if page == Page::Years {
            self.year = (self.year + n).clamp(MIN_YEAR, MAX_YEAR);
            return;
        }
        let first = MIN_YEAR * 12;
        let m = (self.year * 12 + self.month as i32 - 1 + n).clamp(first, MAX_YEAR * 12 + 11);
        (self.year, self.month) = (m.div_euclid(12), m.rem_euclid(12) as u32 + 1);
    }

    /// 每秒走时，或系统日期变了。原来看的是今天，就跟到新的今天
    pub fn tick(&mut self, today: Date, clock: Clock) {
        self.clock = clock;
        if today == self.today {
            return;
        }
        let follow = self.page == Page::Days && self.selected == clamp(self.today);
        self.today = today;
        if follow {
            self.go_today();
        }
        self.hover = self.hover.filter(|&h| self.enabled(h));
    }
}

/// 收进支持的范围
fn clamp(date: Date) -> Date {
    if date.year < MIN_YEAR {
        Date::new(MIN_YEAR, 1, 1)
    } else if date.year > MAX_YEAR {
        Date::new(MAX_YEAR, 12, days_in_month(MAX_YEAR, 12))
    } else {
        date
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qd_core::weather::CityId;

    const CLOCK: Clock = Clock { hour: 15, minute: 42, second: 8 };

    fn d(y: i32, m: u32, day: u32) -> Date {
        Date::new(y, m, day)
    }

    fn view() -> View {
        View::new(d(2026, 11, 30), CLOCK, Mode::Medium, Prefs::default())
    }

    fn center(v: &View, hit: Hit) -> Point {
        let r = match hit {
            Hit::Control(i) => v.sheet().controls[i].rect,
            _ => v.layout.rect(hit, v.page),
        };
        Point { x: r.x + r.w / 2.0, y: r.y + r.h / 2.0 }
    }

    fn click(v: &mut View, hit: Hit) -> Response {
        let p = center(v, hit);
        v.mouse_down(p);
        v.mouse_up(p)
    }

    #[test]
    fn grid_starts_on_monday_and_covers_the_month() {
        for year in 1901..=2099 {
            for month in 1..=12 {
                for (sunday, weekday) in [(false, 1), (true, 0)] {
                    let start = first_cell(year, month, sunday);
                    assert_eq!(start.weekday(), weekday);
                    assert!(start <= d(year, month, 1));
                    assert!(start.add_days(41) >= d(year, month, days_in_month(year, month)));
                }
            }
        }
    }

    #[test]
    fn turning_pages_selects_the_first_and_returns_to_today() {
        let mut v = view();
        assert_eq!(click(&mut v, Hit::Next), Response::Redraw);
        assert_eq!((v.year, v.month, v.selected), (2026, 12, d(2026, 12, 1)));
        click(&mut v, Hit::Next);
        assert_eq!((v.year, v.month), (2027, 1));
        v.mouse_wheel(2.0);
        assert_eq!(v.selected, d(2026, 11, 30), "回到本月选中今天");
        v.mouse_wheel(1.0);
        click(&mut v, Hit::Today);
        assert_eq!((v.month, v.selected), (11, d(2026, 11, 30)));
    }

    #[test]
    fn clicking_an_adjacent_month_day_jumps_there() {
        let mut v = view();
        // 2026-11 的网格从 10-26 开始
        click(&mut v, Hit::Cell(0));
        assert_eq!((v.month, v.selected), (10, d(2026, 10, 26)));
        // 跳月后鼠标没动，悬停跟到新网格里同一位置
        assert_eq!(v.hover, Some(Hit::Cell(0)));
    }

    #[test]
    fn press_and_release_must_match() {
        let mut v = view();
        v.mouse_down(center(&v, Hit::Next));
        v.mouse_up(center(&v, Hit::Prev));
        assert_eq!(v.month, 11);
        // 只有松开（例如点托盘打开时按键还没抬起）不算点击
        v.mouse_up(center(&v, Hit::Next));
        assert_eq!(v.month, 11);
        // 按下后拖出窗口再回来松开，不算点击
        v.mouse_down(center(&v, Hit::Next));
        v.mouse_leave();
        v.mouse_up(center(&v, Hit::Next));
        assert_eq!(v.month, 11);
    }

    #[test]
    fn touchpad_scroll_accumulates() {
        let mut v = view();
        for _ in 0..3 {
            assert_eq!(v.mouse_wheel(-0.25), Response::None);
        }
        assert_eq!(v.mouse_wheel(-0.25), Response::Redraw);
        assert_eq!(v.month, 12);
        v.mouse_wheel(-0.75);
        assert_eq!(v.mouse_wheel(0.5), Response::None, "换方向清掉零头");
        v.mouse_wheel(0.5);
        assert_eq!(v.month, 11);
        v.mouse_wheel(f32::NAN);
        v.mouse_wheel(f32::INFINITY);
        assert_eq!(v.month, 11);
    }

    #[test]
    fn keyboard() {
        let mut v = view();
        v.key(Key::Right);
        assert_eq!((v.month, v.selected), (12, d(2026, 12, 1)));
        v.key(Key::Up);
        assert_eq!((v.month, v.selected), (11, d(2026, 11, 24)));
        v.key(Key::PageDown);
        assert_eq!(v.selected, d(2026, 12, 1));
        v.key(Key::Home);
        assert_eq!(v.selected, d(2026, 11, 30));
        assert_eq!(v.key(Key::Enter), Response::None);
        assert_eq!(v.key(Key::Escape), Response::Close);
    }

    #[test]
    fn pick_year_then_month() {
        let mut v = view();
        click(&mut v, Hit::Title);
        assert_eq!((v.page, v.title()), (Page::Months, "2026年".into()));
        click(&mut v, Hit::Title);
        assert_eq!((v.page, v.title()), (Page::Years, "2021 – 2032".into()));
        assert!(!v.enabled(Hit::Title));
        click(&mut v, Hit::Cell(12 - 5)); // 2028
        assert_eq!((v.page, v.year), (Page::Months, 2028));
        click(&mut v, Hit::Cell(1));
        assert_eq!((v.page, v.selected), (Page::Days, d(2028, 2, 1)));
    }

    #[test]
    fn escape_in_the_picker_goes_back_to_the_selected_day() {
        let mut v = view();
        click(&mut v, Hit::Title);
        v.key(Key::PageUp);
        assert_eq!(v.key(Key::Escape), Response::Redraw);
        assert_eq!((v.page, v.year, v.selected), (Page::Days, 2026, d(2026, 11, 30)));
    }

    #[test]
    fn stops_at_both_ends() {
        for (date, key, hit) in
            [(d(1901, 1, 1), Key::Left, Hit::Prev), (d(2099, 12, 31), Key::Right, Hit::Next)]
        {
            let mut v = View::new(date, CLOCK, Mode::Medium, Prefs::default());
            assert!(!v.enabled(hit));
            assert_eq!(click(&mut v, hit), Response::None);
            assert_eq!(v.key(key), Response::None);
            v.mouse_wheel(if hit == Hit::Prev { 5.0 } else { -5.0 });
            assert_eq!(v.selected, date);
            // 年、月页也不越界
            for _ in 0..2 {
                v.activate(Hit::Title);
                v.turn(hit == Hit::Next);
                assert_eq!(v.year, date.year);
            }
        }
        // 1901-01 网格开头是 1900 年 12 月，不能点
        let v = View::new(d(1901, 1, 1), CLOCK, Mode::Medium, Prefs::default());
        assert!(!v.enabled(Hit::Cell(0)));
        // 最后一页不足 12 年
        let mut v = View::new(d(2099, 1, 1), CLOCK, Mode::Medium, Prefs::default());
        v.page = Page::Years;
        assert!(v.enabled(Hit::Cell(6)) && !v.enabled(Hit::Cell(7)));
    }

    #[test]
    fn midnight_follows_today_only_when_looking_at_it() {
        let mut v = view();
        v.tick(d(2026, 12, 1), CLOCK);
        assert_eq!((v.month, v.selected), (12, d(2026, 12, 1)));
        v.key(Key::Right);
        v.tick(d(2026, 12, 2), CLOCK);
        v.key(Key::Right);
        v.tick(d(2026, 12, 4), CLOCK);
        assert_eq!(v.selected, d(2026, 12, 3), "看的不是今天就不动");
    }

    #[test]
    fn absurd_system_date_is_clamped() {
        for y in [1601, 1900, 2100, 9999] {
            let mut v = View::new(d(y, 6, 1), CLOCK, Mode::Medium, Prefs::default());
            assert!(in_range(v.selected));
            v.key(Key::Home);
            v.key(Key::PageUp);
            assert!(in_range(v.selected));
        }
    }

    fn find(v: &View, f: impl Fn(&Act) -> bool) -> Hit {
        Hit::Control(v.sheet().controls.iter().position(|c| f(&c.act)).unwrap())
    }

    #[test]
    fn settings_page_opens_acts_and_returns() {
        let mut v = view();
        v.key(Key::Left);
        assert_eq!(click(&mut v, Hit::Settings), Response::Redraw);
        assert_eq!(v.page, Page::Settings);
        // 设置页上日历的按钮不能点
        assert!(!v.enabled(Hit::Next) && !v.enabled(Hit::Cell(3)));
        assert_eq!(v.mouse_wheel(-3.0), Response::None);
        let chime = find(&v, |a| *a == Act::Change(Change::Chime(false)));
        assert_eq!(click(&mut v, chime), Response::Act(Act::Change(Change::Chime(false))));
        // 平台改完设置后回填，开关翻面
        let mut p = v.prefs.clone();
        p.settings.apply(Change::Chime(false));
        v.set_prefs(p);
        assert_eq!(click(&mut v, chime), Response::Act(Act::Change(Change::Chime(true))));
        click(&mut v, Hit::Back);
        assert_eq!((v.page, v.selected), (Page::Days, d(2026, 11, 29)));
        click(&mut v, Hit::Settings);
        assert_eq!(v.key(Key::Escape), Response::Redraw);
        assert_eq!(v.page, Page::Days);
    }

    #[test]
    fn settings_by_keyboard_reach_every_enabled_control() {
        let mut v = view();
        click(&mut v, Hit::Settings);
        let enabled = v.sheet().controls.iter().filter(|c| c.enabled).count();
        let mut seen = Vec::new();
        for _ in 0..enabled {
            v.key(Key::Down);
            seen.push(v.focus.unwrap());
        }
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), enabled, "转一圈，每个可用的控件恰好经过一次");
        let here = v.focus;
        v.key(Key::Down);
        v.key(Key::Up);
        assert_eq!(v.focus, here);
        assert!(matches!(v.key(Key::Space), Response::Act(_)));
    }

    #[test]
    fn capturing_a_hotkey() {
        let mut v = view();
        click(&mut v, Hit::Settings);
        let field = find(&v, |a| *a == Act::CaptureHotkey);
        let h = Hotkey::parse("Ctrl+Shift+D").unwrap();
        assert_eq!(v.captured(h), Response::None, "没在等就不理会");
        click(&mut v, field);
        assert!(v.capturing);
        let bad = Hotkey { ctrl: false, alt: false, ..h };
        assert_eq!(v.captured(bad), Response::None);
        assert!(v.capturing, "不能用的组合，继续等");
        assert_eq!(v.captured(h), Response::Act(Act::Change(Change::Hotkey(Some(h)))));
        assert!(!v.capturing);
        // Esc 只取消等待，不退出设置页；点别处也取消
        click(&mut v, field);
        v.key(Key::Escape);
        assert_eq!((v.capturing, v.page), (false, Page::Settings));
        click(&mut v, field);
        click(&mut v, field);
        assert!(!v.capturing);
    }

    #[test]
    fn sunday_first_changes_the_grid_only() {
        let mut v = view();
        let mut p = v.prefs.clone();
        p.settings.sunday_first = true;
        v.set_prefs(p);
        assert_eq!(v.day_at(0).weekday(), 0);
        assert_eq!(v.selected, d(2026, 11, 30));
    }

    #[test]
    fn weather_page_chooses_a_city() {
        let nanjing = CityId::parse("江苏/南京").unwrap();
        let mut v = view();
        click(&mut v, Hit::Weather);
        assert_eq!((v.page, v.title().as_str()), (Page::Weather, "天气"));
        let province = find(&v, |a| *a == Act::OpenProvince(nanjing.province));
        assert_eq!(click(&mut v, province), Response::Redraw);
        assert_eq!((v.page, v.title().as_str()), (Page::City(nanjing.province), "江苏"));
        // 一级一级返回
        v.key(Key::Escape);
        assert_eq!(v.page, Page::Weather);
        click(&mut v, province);
        click(&mut v, Hit::Back);
        click(&mut v, province);
        let city = Act::Change(Change::City(Some(nanjing)));
        let cell = find(&v, |a| *a == city);
        assert_eq!(click(&mut v, cell), Response::Act(city));
        assert_eq!(v.page, Page::Days);
    }

    #[test]
    fn weather_with_data_opens_the_forecast() {
        let mut v = view();
        let mut p = v.prefs.clone();
        p.status.weather = Some(qd_core::weather::Weather {
            city: "南京".into(),
            text: "晴".into(),
            ..Default::default()
        });
        v.set_prefs(p);
        assert_eq!(click(&mut v, Hit::Weather), Response::Act(Act::ShowForecast));
        assert_eq!(v.page, Page::Days, "日历本身不换页");
    }

    #[test]
    fn settings_only_switch_the_weather_on_and_off() {
        let mut v = view();
        click(&mut v, Hit::Settings);
        let sheet = v.sheet();
        let weather: Vec<_> = sheet
            .controls
            .iter()
            .filter(|c| {
                matches!(c.act, Act::Change(Change::Weather(_) | Change::City(_)))
                    || matches!(c.act, Act::OpenProvince(_))
            })
            .collect();
        assert_eq!(weather.len(), 1, "设置页只有天气开关，没有选城市");
        assert_eq!(weather[0].kind, crate::prefs::Kind::Toggle(true));
        assert_eq!(weather[0].act, Act::Change(Change::Weather(false)));
        let off = find(&v, |a| *a == Act::Change(Change::Weather(false)));
        assert_eq!(click(&mut v, off), Response::Act(Act::Change(Change::Weather(false))));
        assert_eq!(v.page, Page::Settings);
        click(&mut v, Hit::Back);
        // 还没有天气数据时，点天气进天气页，返回回到日历
        click(&mut v, Hit::Weather);
        assert_eq!(v.page, Page::Weather);
        v.key(Key::Escape);
        assert_eq!(v.page, Page::Days);
        // 关掉天气后，右上角就不能点了
        let mut p = v.prefs.clone();
        p.settings.weather = false;
        v.set_prefs(p);
        assert!(!v.enabled(Hit::Weather));
        assert_eq!(click(&mut v, Hit::Weather), Response::None);
    }

    #[test]
    fn welcome_page_finishes_into_the_calendar() {
        let mut v = view();
        v.page = Page::Welcome;
        assert!(!v.enabled(Hit::Back) && !v.enabled(Hit::Settings));
        let done = find(&v, |a| *a == Act::Welcomed);
        assert_eq!(click(&mut v, done), Response::Act(Act::Welcomed));
        assert_eq!(v.page, Page::Days);
        v.page = Page::Welcome;
        assert_eq!(v.key(Key::Escape), Response::Close);
    }

    // 随机操作十万次：不崩溃，状态始终合法
    #[test]
    fn monkey() {
        let mut seed = 20261130u32;
        let mut rnd = |n: u32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed % n
        };
        let keys = [
            Key::Left,
            Key::Right,
            Key::Up,
            Key::Down,
            Key::PageUp,
            Key::PageDown,
            Key::Home,
            Key::Enter,
            Key::Space,
            Key::Tab,
            Key::Escape,
        ];
        for mode in Mode::ALL {
            let mut v = View::new(d(2026, 11, 30), CLOCK, mode, Prefs::default());
            let (w, h) = v.layout.size;
            for i in 0..50_000 {
                let p = Point { x: rnd(w as u32 + 20) as f32, y: rnd(h as u32 + 20) as f32 };
                match rnd(8) {
                    0 => _ = v.mouse_move(p),
                    1 | 2 => {
                        v.mouse_down(p);
                        v.mouse_up(p);
                    }
                    3 => _ = v.mouse_wheel(rnd(9) as f32 - 4.0),
                    4 => _ = v.mouse_leave(),
                    5 if i % 50 == 0 => v.tick(v.today.add_days(rnd(5) as i32), CLOCK),
                    _ => _ = v.key(keys[rnd(11) as usize]),
                }
                assert!((MIN_YEAR..=MAX_YEAR).contains(&v.year) && (1..=12).contains(&v.month));
                assert!(in_range(v.selected));
                assert!(v.hover.is_none_or(|h| v.enabled(h)));
                assert!(v.focus.is_none_or(|f| f < v.sheet().controls.len()));
                if v.page == Page::Days {
                    assert!(!v.capturing);
                    assert_eq!((v.selected.year, v.selected.month), (v.year, v.month));
                }
            }
        }
    }
}
