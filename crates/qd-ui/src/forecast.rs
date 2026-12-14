//! 未来天气窗口：上面是现在的天气，下面逐日预报（白天、夜间天气和高低温折线）。
//! 点日历上的天气打开，可以拖动，Esc 或右上角关闭。
//! 点"切换城市"在本窗口里换成天气设置（和日历里的天气页同样的内容），选好城市回到预报。

use qd_core::settings::Change;
use qd_core::weather::{day_name, icon_of, province_name, Day, Weather};
use qd_core::Date;

use crate::display_list::{Align, Color, DisplayList};
use crate::geometry::{Point, Rect};
use crate::paint::{sheet_body, text_width, weather_icon, Painter};
use crate::prefs::{weather_sheet_in, Act, Prefs, Sheet};
use crate::theme::Theme;

/// 逻辑像素
pub const SIZE: (f32, f32) = (800.0, 400.0);
const PAD: f32 = 28.0;
/// 左边现在的天气、右边逐日预报，中间的分隔线
const SPLIT: f32 = 300.0;
/// 逐日预报的左边界
const DAYS_X: f32 = SPLIT + 20.0;
/// 逐日预报各行的上边（图标是中心）
const NAME_Y: f32 = 72.0;
const DATE_Y: f32 = 94.0;
const DAY_ICON_Y: f32 = 136.0;
const DAY_TEXT_Y: f32 = 160.0;
/// 高低温折线上最高点、最低点的位置
const CHART_TOP: f32 = 214.0;
const CHART_BOTTOM: f32 = 244.0;
const NIGHT_ICON_Y: f32 = 296.0;
const NIGHT_TEXT_Y: f32 = 316.0;
const WIND_Y: f32 = 338.0;
/// 天气设置从这里往下排，省和城市每行几格
const SHEET_TOP: f32 = 68.0;
const COLUMNS: usize = 9;

/// 窗口里正在看哪一页
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Screen {
    /// 预报
    #[default]
    Now,
    /// 天气设置
    Weather,
    /// 某个省的城市列表
    City(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Close,
    /// 换城市：在本窗口里打开天气设置
    City,
    /// 设置页左上角的返回
    Back,
    /// 设置页上的第几个控件
    Control(usize),
}

pub struct Forecast<'a> {
    /// 天气在 status.weather；设置页要用到设置
    pub prefs: &'a Prefs,
    pub today: Date,
    pub screen: Screen,
    pub hover: Option<Hit>,
}

/// 点了之后：换到哪一页、交给程序做什么、是否关窗口
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Press {
    pub screen: Screen,
    pub act: Option<Act>,
    pub close: bool,
}

impl Forecast<'_> {
    fn weather(&self) -> Option<&Weather> {
        self.prefs.status.weather.as_ref()
    }

    /// 设置页的内容；预报页没有
    pub fn sheet(&self) -> Sheet {
        let area = Rect::new(PAD, SHEET_TOP, SIZE.0 - 2.0 * PAD, SIZE.1 - SHEET_TOP - 12.0);
        match self.screen {
            Screen::Now => Sheet::default(),
            Screen::Weather => weather_sheet_in(self.prefs, None, area, COLUMNS),
            Screen::City(p) => weather_sheet_in(self.prefs, Some(p), area, COLUMNS),
        }
    }

    fn title(&self) -> String {
        match self.screen {
            Screen::Now => self.weather().map_or_else(|| "天气".to_string(), |w| w.city.clone()),
            Screen::Weather => "天气".to_string(),
            Screen::City(p) => province_name(p).to_string(),
        }
    }

    pub fn rect(&self, hit: Hit) -> Rect {
        match hit {
            Hit::Close => Rect::new(SIZE.0 - 50.0, 14.0, 36.0, 36.0),
            Hit::City => {
                let x = PAD + text_width(&self.title(), 20.0) + 12.0;
                Rect::new(x, 24.0, text_width("切换城市", 12.0) + 16.0, 24.0)
            }
            Hit::Back => Rect::new(PAD - 8.0, 18.0, 38.0 + text_width(&self.title(), 18.0), 36.0),
            Hit::Control(i) => {
                self.sheet().controls.get(i).map_or(Rect::new(0.0, 0.0, 0.0, 0.0), |c| c.rect)
            }
        }
    }

    pub fn hit(&self, p: Point) -> Option<Hit> {
        if self.rect(Hit::Close).contains(p) {
            return Some(Hit::Close);
        }
        match self.screen {
            Screen::Now => Some(Hit::City).filter(|&h| self.rect(h).contains(p)),
            _ if self.rect(Hit::Back).contains(p) => Some(Hit::Back),
            _ => {
                let controls = self.sheet().controls;
                let i = controls.iter().position(|c| c.enabled && c.rect.contains(p))?;
                Some(Hit::Control(i))
            }
        }
    }

    /// Esc 或返回：往回一层，已经在预报页就是关窗口
    pub fn back(&self) -> Option<Screen> {
        match self.screen {
            Screen::Now => None,
            Screen::Weather => Some(Screen::Now),
            Screen::City(_) => Some(Screen::Weather),
        }
    }

    pub fn press(&self, hit: Hit) -> Press {
        let stay = Press { screen: self.screen, act: None, close: false };
        match hit {
            Hit::Close => Press { close: true, ..stay },
            Hit::City => Press { screen: Screen::Weather, ..stay },
            Hit::Back => Press { screen: self.back().unwrap_or_default(), ..stay },
            Hit::Control(i) => match self.sheet().controls.get(i).filter(|c| c.enabled) {
                None => stay,
                Some(c) => match c.act {
                    Act::OpenProvince(p) => Press { screen: Screen::City(p), ..stay },
                    // 选好城市就回去看它的天气
                    act @ Act::Change(Change::City(_)) => {
                        Press { screen: Screen::Now, act: Some(act), close: false }
                    }
                    act => Press { act: Some(act), ..stay },
                },
            },
        }
    }
}

pub fn paint(f: &Forecast, theme: &Theme, border: bool) -> DisplayList {
    let mut p = Painter { theme, cmds: Vec::with_capacity(160) };
    let t = *theme;
    if let Some(hit) = f.hover.filter(|h| !matches!(h, Hit::Control(_))) {
        p.fill(f.rect(hit), 6.0, t.hover);
    }
    close_mark(&mut p, f.rect(Hit::Close), t.faint);
    if f.screen == Screen::Now {
        forecast(&mut p, f);
    } else {
        let r = f.rect(Hit::Back);
        p.chevron(Point { x: r.x + 14.0, y: r.y + r.h / 2.0 }, -1.0, 0.0, t.text);
        let label = Rect { x: r.x + 28.0, w: r.w - 28.0, ..r };
        p.bold(label, f.title(), 18.0, t.text, Align::Left);
        let hover = match f.hover {
            Some(Hit::Control(i)) => Some(i),
            _ => None,
        };
        sheet_body(&mut p, &f.sheet(), hover, None);
    }

    if border {
        p.stroke(Rect::new(0.0, 0.0, SIZE.0, SIZE.1), 0.0, 1.0, t.border);
    }
    DisplayList { size: SIZE, background: t.background, cmds: p.cmds }
}

/// 预报页：城市和"切换城市"，现在的天气，逐日预报
fn forecast(p: &mut Painter, f: &Forecast) {
    let t = *p.theme;
    let city = f.title();
    let rect = Rect::new(PAD, 20.0, text_width(&city, 20.0) + 4.0, 32.0);
    p.bold(rect, city, 20.0, t.text, Align::Left);
    p.text(f.rect(Hit::City), "切换城市", 12.0, t.festival, Align::Center);

    // 整个窗口居中，或者只在右边的预报区居中
    let message = |p: &mut Painter, x: f32, text: &str| {
        let rect = Rect::new(x, 180.0, SIZE.0 - PAD - x, 40.0);
        p.text(rect, text, 13.0, t.faint, Align::Center);
    };
    match f.weather() {
        _ if !f.prefs.settings.weather => {
            message(p, PAD, "天气已关闭，点上面的“切换城市”可以重新打开")
        }
        Some(w) => {
            now(p, w);
            let days: Vec<&Day> = w.upcoming(f.today).collect();
            if days.is_empty() {
                message(p, DAYS_X, "暂时没有未来几天的预报");
            } else {
                columns(p, &days, f.today);
            }
        }
        None => message(p, PAD, "还没有天气数据，请稍后再看"),
    }
}

fn close_mark(p: &mut Painter, r: Rect, color: Color) {
    let (cx, cy, d) = (r.x + r.w / 2.0, r.y + r.h / 2.0, 6.0);
    p.line(Point { x: cx - d, y: cy - d }, Point { x: cx + d, y: cy + d }, 1.6, color);
    p.line(Point { x: cx - d, y: cy + d }, Point { x: cx + d, y: cy - d }, 1.6, color);
}

/// 左栏现在的天气：大图标和大字气温，下面现象、高低温，再下面湿度和风各一行；
/// 右边用一条竖线和逐日预报隔开
fn now(p: &mut Painter, w: &Weather) {
    let t = *p.theme;
    let room = SPLIT - 20.0 - PAD;
    if !w.report.is_empty() {
        let rect = Rect::new(PAD, 52.0, room, 18.0);
        p.text(rect, format!("{} 发布", w.report), 12.0, t.faint, Align::Left);
    }
    weather_icon(p, w.icon(), Point { x: PAD + 36.0, y: 124.0 }, 2.6);
    let temp = format!("{}°", w.temp);
    let x = PAD + 92.0;
    let temp_w = text_width(&temp, 60.0).min(SPLIT - 12.0 - x);
    p.bold(Rect::new(x, 84.0, temp_w, 80.0), temp, 60.0, t.text, Align::Left);
    // 现象字多就小一号，再放不下就不写（图标还在）
    if let Some(size) = [20.0, 16.0].into_iter().find(|&s| text_width(&w.text, s) <= room) {
        p.text(Rect::new(PAD, 178.0, room, 28.0), w.text.as_str(), size, t.text, Align::Left);
    }
    if let Some((l, h)) = w.range {
        let rect = Rect::new(PAD, 208.0, room, 22.0);
        p.text(rect, format!("{l} ~ {h}°"), 14.0, t.faint, Align::Left);
    }
    let details =
        [w.humidity.map(|h| format!("湿度 {h}%")), Some(w.wind.clone()).filter(|s| !s.is_empty())];
    for (i, d) in details.into_iter().flatten().enumerate() {
        if text_width(&d, 13.0) <= room {
            let rect = Rect::new(PAD, 250.0 + i as f32 * 24.0, room, 20.0);
            p.text(rect, d, 13.0, t.faint, Align::Left);
        }
    }
    let (top, bottom) = (Point { x: SPLIT, y: 72.0 }, Point { x: SPLIT, y: SIZE.1 - 28.0 });
    p.line(top, bottom, 1.0, t.border);
}

/// 一天一列：名字、日期、白天图标和现象、高低温折线、夜间图标和现象、风
fn columns(p: &mut Painter, days: &[&Day], today: Date) {
    let t = *p.theme;
    let col = (SIZE.0 - PAD - DAYS_X) / days.len() as f32;
    let center = |i: usize| DAYS_X + col * (i as f32 + 0.5);
    let cell = |i: usize, y: f32, h: f32| Rect::new(center(i) - col / 2.0, y, col, h);
    // 字放不下就小一号，再不行就不写（图标还在）
    let fit = |text: &str, size: f32| {
        [size, size - 1.0].into_iter().find(|&s| text_width(text, s) <= col - 8.0)
    };

    // 所有天共用一个刻度，曲线的高低才能比
    let temps: Vec<i32> = days.iter().filter_map(|d| d.range).flat_map(|(l, h)| [l, h]).collect();
    let (min, max) = (temps.iter().min().copied(), temps.iter().max().copied());
    let y_of = |v: i32| match (min, max) {
        (Some(lo), Some(hi)) if hi > lo => {
            CHART_BOTTOM - (v - lo) as f32 / (hi - lo) as f32 * (CHART_BOTTOM - CHART_TOP)
        }
        _ => (CHART_TOP + CHART_BOTTOM) / 2.0,
    };
    let points: Vec<Option<(Point, Point)>> = days
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let x = center(i);
            d.range.map(|(l, h)| (Point { x, y: y_of(h) }, Point { x, y: y_of(l) }))
        })
        .collect();
    // 先画线和点，文字最后统一盖上
    for pair in points.windows(2) {
        if let [Some(a), Some(b)] = pair {
            p.line(a.0, b.0, 2.0, t.work);
            p.line(a.1, b.1, 2.0, t.festival);
        }
    }
    for (high, low) in points.iter().flatten() {
        for (o, color) in [(high, t.work), (low, t.festival)] {
            p.fill(Rect::new(o.x - 3.5, o.y - 3.5, 7.0, 7.0), 3.5, color);
        }
    }

    for (i, d) in days.iter().enumerate() {
        let name = day_name(d.date, today);
        let is_today = d.date == today;
        let color = if is_today { t.festival } else { t.text };
        if is_today {
            p.bold(cell(i, NAME_Y, 22.0), name, 14.0, color, Align::Center);
        } else {
            p.text(cell(i, NAME_Y, 22.0), name, 14.0, color, Align::Center);
        }
        let date = format!("{}/{}", d.date.month, d.date.day);
        p.text(cell(i, DATE_Y, 18.0), date, 12.0, t.faint, Align::Center);

        let icon = Point { x: center(i), y: DAY_ICON_Y };
        weather_icon(p, icon_of(&d.day_text, false), icon, 1.3);
        if let Some(size) = fit(&d.day_text, 13.0) {
            p.text(cell(i, DAY_TEXT_Y, 20.0), d.day_text.as_str(), size, t.text, Align::Center);
        }
        if let Some((high, low)) = points[i] {
            let (l, h) = d.range.unwrap_or_default();
            let label = |y: f32| Rect::new(high.x - col / 2.0, y, col, 18.0);
            p.text(label(high.y - 24.0), format!("{h}°"), 13.0, t.text, Align::Center);
            p.text(label(low.y + 6.0), format!("{l}°"), 13.0, t.text, Align::Center);
        }

        let icon = Point { x: center(i), y: NIGHT_ICON_Y };
        weather_icon(p, icon_of(&d.night_text, true), icon, 1.2);
        if let Some(size) = fit(&d.night_text, 13.0) {
            p.text(cell(i, NIGHT_TEXT_Y, 20.0), d.night_text.as_str(), size, t.text, Align::Center);
        }
        if let Some(size) = fit(&d.wind, 12.0) {
            p.text(cell(i, WIND_Y, 18.0), d.wind.as_str(), size, t.faint, Align::Center);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display_list::Cmd;
    use crate::theme::{DARK, LIGHT};

    fn day(d: u32, text: &str, night: &str, range: Option<(i32, i32)>) -> Day {
        Day {
            date: Date::new(2026, 12, d),
            day_text: text.into(),
            night_text: night.into(),
            range,
            wind: "东北风 1-3级".into(),
        }
    }

    fn weather(days: Vec<Day>) -> Weather {
        Weather {
            city: "湘潭 岳塘区".into(),
            text: "晴转多云".into(),
            temp: 25,
            range: Some((19, 29)),
            humidity: Some(65),
            wind: "南风 2级".into(),
            report: "14:50".into(),
            days,
            ..Weather::default()
        }
    }

    fn four() -> Vec<Day> {
        vec![
            day(6, "晴", "晴", Some((19, 29))),
            day(7, "小雨", "雷阵雨并伴有冰雹", Some((-5, 0))),
            day(8, "多云", "阴", Some((-7, -2))),
            day(9, "雨夹雪", "晴", Some((-8, 0))),
        ]
    }

    const TODAY: Date = Date { year: 2026, month: 12, day: 6 };

    fn prefs(weather: Option<Weather>) -> Prefs {
        let mut p = Prefs::default();
        p.settings.weather = true;
        p.status.weather = weather;
        p
    }

    fn fc(prefs: &Prefs, screen: Screen, hover: Option<Hit>) -> Forecast<'_> {
        Forecast { prefs, today: TODAY, screen, hover }
    }

    fn all_texts(f: &Forecast) -> Vec<String> {
        texts(&paint(f, &LIGHT, false)).into_iter().map(|t| t.0).collect()
    }

    fn texts(list: &DisplayList) -> Vec<(String, f32, Rect)> {
        let f = |c: &Cmd| match c {
            Cmd::Text { text, size, rect, .. } => Some((text.clone(), *size, *rect)),
            _ => None,
        };
        list.cmds.iter().filter_map(f).collect()
    }

    #[test]
    fn shows_now_and_each_day() {
        let p = prefs(Some(weather(four())));
        let all = all_texts(&fc(&p, Screen::Now, None));
        for want in
            ["湘潭 岳塘区", "14:50 发布", "25°", "晴转多云", "19 ~ 29°", "湿度 65%", "南风 2级"]
        {
            assert!(all.iter().any(|t| t == want), "{want}: {all:?}");
        }
        for want in ["今天", "明天", "后天", "周三", "12/9", "雨夹雪", "29°", "-8°"] {
            assert!(all.iter().any(|t| t == want), "{want}: {all:?}");
        }
    }

    #[test]
    fn everything_fits_and_text_does_not_collide() {
        for n in 1..=7 {
            let mut days = four();
            while days.len() < n {
                let d = days.len() as u32 + 6;
                days.push(day(d, "中到大雨", "暴雪", Some((-30, 40))));
            }
            days.truncate(n);
            let p = prefs(Some(weather(days)));
            for theme in [LIGHT, DARK] {
                let f = fc(&p, Screen::Now, Some(Hit::City));
                let ts = texts(&paint(&f, &theme, true));
                for (text, size, r) in &ts {
                    assert!(r.x >= 0.0 && r.x + r.w <= SIZE.0, "{text} {r:?}");
                    assert!(r.y >= 0.0 && r.y + r.h <= SIZE.1, "{text} {r:?}");
                    assert!(text_width(text, *size) <= r.w + 0.5, "{n}: {text} {r:?}");
                }
                // 按实际字宽比，互不重叠：右边预报区的字居中，左栏的字靠左
                let ink = |x: &(String, f32, Rect)| {
                    let w = text_width(&x.0, x.1);
                    if x.2.x >= SPLIT {
                        Rect { x: x.2.x + (x.2.w - w) / 2.0, w, ..x.2 }
                    } else {
                        Rect { w, ..x.2 }
                    }
                };
                let below_title: Vec<Rect> = ts.iter().filter(|x| x.2.y >= 52.0).map(ink).collect();
                for (i, a) in below_title.iter().enumerate() {
                    for b in &below_title[i + 1..] {
                        assert!(!a.intersects(b), "{n}: {a:?} 碰到 {b:?}");
                    }
                    let side = a.x + a.w <= SPLIT || a.x >= SPLIT;
                    assert!(side, "{n}: {a:?} 压到分隔线");
                }
            }
        }
    }

    #[test]
    fn same_temperatures_and_missing_ranges_do_not_break_the_chart() {
        let flat = vec![day(6, "晴", "晴", Some((5, 5))), day(7, "晴", "晴", None)];
        let p = prefs(Some(weather(flat)));
        let list = paint(&fc(&p, Screen::Now, None), &DARK, false);
        let all: Vec<String> = texts(&list).into_iter().map(|t| t.0).collect();
        assert_eq!(all.iter().filter(|t| *t == "5°").count(), 2);
        // 缺温度的那天没有线连过去
        let lines =
            list.cmds.iter().filter(|c| matches!(c, Cmd::Line { width, .. } if *width == 2.0));
        assert_eq!(lines.count(), 0);
    }

    #[test]
    fn yesterday_is_dropped_and_empty_forecast_says_so() {
        let p = prefs(Some(weather(four())));
        let f = Forecast { today: Date::new(2026, 12, 7), ..fc(&p, Screen::Now, None) };
        let all = all_texts(&f);
        assert!(all.contains(&"今天".to_string()) && !all.contains(&"12/6".to_string()));
        let p = prefs(Some(weather(vec![])));
        assert!(all_texts(&fc(&p, Screen::Now, None)).iter().any(|t| t.contains("暂时没有")));
        let p = prefs(None);
        assert!(all_texts(&fc(&p, Screen::Now, None)).iter().any(|t| t.contains("还没有天气")));
        let mut p = prefs(None);
        p.settings.weather = false;
        assert!(all_texts(&fc(&p, Screen::Now, None)).iter().any(|t| t.contains("天气已关闭")));
    }

    /// 页上所有文字和控件都在窗口里，控件互不重叠
    fn assert_fits(f: &Forecast) {
        for (text, size, r) in texts(&paint(f, &LIGHT, true)) {
            assert!(r.x >= 0.0 && r.x + r.w <= SIZE.0, "{text} {r:?}");
            assert!(r.y >= 0.0 && r.y + r.h <= SIZE.1, "{text} {r:?}");
            assert!(text_width(&text, size) <= r.w + 0.5, "{text} {r:?}");
        }
        let controls = f.sheet().controls;
        for (i, a) in controls.iter().enumerate() {
            assert!(a.rect.x >= PAD - 0.5 && a.rect.x + a.rect.w <= SIZE.0 - PAD + 0.5);
            assert!(a.rect.y >= SHEET_TOP && a.rect.y + a.rect.h <= SIZE.1 - 32.0, "{a:?}");
            assert!(!a.rect.intersects(&f.rect(Hit::Close)));
            for b in &controls[i + 1..] {
                assert!(!a.rect.intersects(&b.rect), "{a:?} 碰到 {b:?}");
            }
        }
    }

    fn find(f: &Forecast, want: impl Fn(&Act) -> bool) -> Hit {
        let i = f.sheet().controls.iter().position(|c| want(&c.act)).expect("没有这个控件");
        Hit::Control(i)
    }

    #[test]
    fn switch_city_opens_the_weather_page_in_the_window() {
        let p = prefs(Some(weather(four())));
        let f = fc(&p, Screen::Now, None);
        let press = f.press(Hit::City);
        assert_eq!(press, Press { screen: Screen::Weather, act: None, close: false });
        let f = fc(&p, Screen::Weather, None);
        let all = all_texts(&f);
        for want in ["天气", "显示天气", "自动", "江苏", "新疆"] {
            assert!(all.iter().any(|t| t == want), "{want}: {all:?}");
        }
        assert!(
            all.iter().any(|t| t.starts_with("城市：")) && all.iter().any(|t| t.contains("高德"))
        );
        // 返回、Esc 回到预报
        assert_eq!(f.press(Hit::Back).screen, Screen::Now);
        assert_eq!(f.back(), Some(Screen::Now));
        assert_eq!(fc(&p, Screen::Now, None).back(), None);
        assert!(f.press(Hit::Close).close);
    }

    #[test]
    fn settings_pages_fit_the_window() {
        for (clock, location) in [(false, true), (true, false)] {
            let mut p = prefs(Some(weather(four())));
            (p.status.clock_supported, p.status.location_allowed) = (clock, location);
            for hover in [None, Some(Hit::Back), Some(Hit::Control(3))] {
                assert_fits(&fc(&p, Screen::Weather, hover));
            }
            for province in 0..qd_core::weather::provinces().count() as u8 {
                let f = fc(&p, Screen::City(province), None);
                assert!(!f.sheet().controls.is_empty());
                assert_fits(&f);
            }
        }
    }

    #[test]
    fn choosing_a_city_goes_back_to_the_forecast() {
        let mut p = prefs(Some(weather(four())));
        p.status.clock_supported = true;
        let f = fc(&p, Screen::Weather, None);
        // 省 → 城市列表，不交给程序
        let first = find(&f, |a| matches!(a, Act::OpenProvince(_)));
        let Press { screen: Screen::City(province), act: None, close: false } = f.press(first)
        else {
            panic!("应该进城市列表")
        };
        let f = fc(&p, Screen::City(province), None);
        assert_eq!(f.title(), province_name(province));
        assert_eq!(f.back(), Some(Screen::Weather));
        let city = find(&f, |a| matches!(a, Act::Change(Change::City(Some(_)))));
        let press = f.press(city);
        assert_eq!(press.screen, Screen::Now);
        assert!(
            matches!(press.act, Some(Act::Change(Change::City(Some(c)))) if c.province == province)
        );
        // "自动"也回预报
        let f = fc(&p, Screen::Weather, None);
        let auto = find(&f, |a| *a == Act::Change(Change::City(None)));
        assert_eq!(f.press(auto).screen, Screen::Now);
        // 其他开关留在设置页
        let off = find(&f, |a| *a == Act::Change(Change::Weather(false)));
        let press = f.press(off);
        assert_eq!(
            (press.screen, press.act),
            (Screen::Weather, Some(Act::Change(Change::Weather(false))))
        );
        // 点得到的才算命中：控件中心命中自己
        let r = f.rect(off);
        assert_eq!(f.hit(Point { x: r.x + r.w / 2.0, y: r.y + r.h / 2.0 }), Some(off));
    }

    #[test]
    fn disabled_controls_cannot_be_clicked() {
        let mut p = prefs(Some(weather(four())));
        p.status.clock_supported = true;
        p.settings.weather = false;
        let f = fc(&p, Screen::Weather, None);
        let line = find(&f, |a| {
            *a == Act::Change(Change::ClockLine(qd_core::settings::ClockLine::Weather))
        });
        let r = f.rect(line);
        assert_eq!(f.hit(Point { x: r.x + r.w / 2.0, y: r.y + r.h / 2.0 }), None);
        assert_eq!(f.press(line).act, None);
    }

    #[test]
    fn hits() {
        let p = prefs(Some(weather(four())));
        let f = fc(&p, Screen::Now, None);
        let c = f.rect(Hit::Close);
        assert_eq!(f.hit(Point { x: c.x + 5.0, y: c.y + 5.0 }), Some(Hit::Close));
        let city = f.rect(Hit::City);
        assert!(city.x > PAD + text_width("湘潭 岳塘区", 20.0));
        assert_eq!(f.hit(Point { x: city.x + 5.0, y: city.y + 5.0 }), Some(Hit::City));
        assert_eq!(f.hit(Point { x: 300.0, y: 300.0 }), None);
        assert!(city.x + city.w < c.x, "城市名再长也不能压到关闭按钮");
    }
}
