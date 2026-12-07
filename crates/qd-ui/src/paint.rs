//! 把界面状态变成绘制指令。

use qd_core::calendar::{
    cell, detail, next_term, upcoming_holidays, Badge, DayDetail, Holidays, Lunar,
};

use qd_core::weather::Icon;

use crate::display_list::{Align, Cmd, Color, DisplayList};
use crate::geometry::{Point, Rect};
use crate::layout::{Layout, Mode, INNER, PAD};
use crate::prefs::{Control, Kind, Sheet, Tone};
use crate::theme::Theme;
use crate::view::{Hit, Page, View};

const CARD_RADIUS: f32 = 12.0;

pub(crate) struct Painter<'a> {
    pub(crate) theme: &'a Theme,
    pub(crate) cmds: Vec<Cmd>,
}

impl Painter<'_> {
    pub(crate) fn text(
        &mut self,
        rect: Rect,
        text: impl Into<String>,
        size: f32,
        color: Color,
        align: Align,
    ) {
        let text = text.into();
        self.cmds.push(Cmd::Text { rect, text, size, bold: false, color, align });
    }

    pub(crate) fn bold(
        &mut self,
        rect: Rect,
        text: impl Into<String>,
        size: f32,
        color: Color,
        align: Align,
    ) {
        let text = text.into();
        self.cmds.push(Cmd::Text { rect, text, size, bold: true, color, align });
    }

    pub(crate) fn fill(&mut self, rect: Rect, radius: f32, color: Color) {
        self.cmds.push(Cmd::Fill { rect, radius, color });
    }

    pub(crate) fn line(&mut self, from: Point, to: Point, width: f32, color: Color) {
        self.cmds.push(Cmd::Line { from, to, width, color });
    }

    pub(crate) fn stroke(&mut self, rect: Rect, radius: f32, width: f32, color: Color) {
        self.cmds.push(Cmd::Stroke { rect, radius, width, color });
    }

    fn card(&mut self, rect: Rect) {
        let t = self.theme;
        self.fill(rect, CARD_RADIUS, t.background);
        // 高对比度模式两种底色一样，靠描边分清
        if t.background == t.backdrop {
            self.stroke(rect, CARD_RADIUS, 1.0, t.border);
        }
    }

    /// 以 c 为中心的折线箭头，(dx, dy) 指向箭头方向
    pub(crate) fn chevron(&mut self, c: Point, dx: f32, dy: f32, color: Color) {
        let tip = Point { x: c.x + dx * 2.5, y: c.y + dy * 2.5 };
        for side in [-5.0, 5.0] {
            let from = Point { x: c.x - dx * 2.5 + dy * side, y: c.y - dy * 2.5 + dx * side };
            self.cmds.push(Cmd::Line { from, to: tip, width: 1.5, color });
        }
    }
}

/// 估算文字宽度：汉字、全角占一个字宽，其余按 0.6。只用来排版，宁可估大
pub fn text_width(text: &str, size: f32) -> f32 {
    text.chars().map(|c| if c >= '\u{2E80}' { size } else { size * 0.6 }).sum()
}

/// border：Win10 的弹窗没有系统边框，自己画一圈
pub fn paint(view: &View, holidays: &Holidays, theme: &Theme, border: bool) -> DisplayList {
    let mut p = Painter { theme, cmds: Vec::with_capacity(220) };
    match view.page {
        page if page.is_sheet() => preferences(&mut p, view),
        page => {
            for card in view.layout.cards.iter().flat_map(|c| c.all()) {
                p.card(card);
            }
            header(&mut p, view);
            bar(&mut p, view);
            match page {
                Page::Months => months(&mut p, view),
                Page::Years => years(&mut p, view),
                _ => days(&mut p, view, holidays),
            }
            panel(&mut p, view, holidays);
        }
    }
    let size = view.layout.size;
    if border {
        p.stroke(Rect::new(0.0, 0.0, size.0, size.1), 0.0, 1.0, theme.border);
    }
    let roomy = view.layout.mode == Mode::Roomy;
    let background = if roomy { theme.backdrop } else { theme.background };
    DisplayList { size, background, cmds: p.cmds }
}

fn header(p: &mut Painter, view: &View) {
    let Layout { compact, time, date, .. } = view.layout;
    let c = view.clock;
    let clock = format!("{:02}:{:02}:{:02}", c.hour, c.minute, c.second);
    let lunar = Lunar::from_date(view.today).map(|l| format!(" 农历{}", l.text()));
    let lunar = lunar.unwrap_or_default();
    let (text, faint) = (p.theme.text, p.theme.faint);
    if compact {
        // 时间每秒都变，矩形尽量小，走秒时只重画这一小块
        p.text(Rect { w: 106.0, ..time }, clock, 22.0, text, Align::Left);
        let t = view.today;
        let short = format!("{}月{}日 周{}", t.month, t.day, t.weekday_name());
        let rect = Rect { x: date.x + 106.0, w: date.w - 106.0 - 30.0, ..date };
        hover_fill(p, view, Hit::Weather);
        // 有天气时换下农历（下面的详情里还有），从详到略挑放得下的
        let weather = view.prefs.status.weather.as_ref().filter(|_| view.prefs.settings.weather);
        let line = match weather {
            Some(w) => [
                format!("{short} {} {} {}°", w.city, w.text, w.temp),
                format!("{short} {} {}°", w.text, w.temp),
                format!("{short} {}°", w.temp),
            ]
            .into_iter()
            .find(|s| text_width(s, 12.0) <= rect.w)
            .unwrap_or(short),
            None => short + &lunar,
        };
        p.text(rect, line, 12.0, faint, Align::Right);
    } else if let Some(cards) = view.layout.cards {
        p.text(time, clock, 18.0, text, Align::Left);
        let t = view.today;
        let short = format!("{}月{}日 周{}", t.month, t.day, t.weekday_name());
        p.text(date, short + &lunar, 12.0, faint, Align::Left);
        if let Some(card) = cards.weather {
            if view.hover == Some(Hit::Weather) {
                p.fill(card.inset(1.0), CARD_RADIUS - 1.0, p.theme.hover);
            }
            weather_card(p, view, card);
        }
    } else {
        p.text(Rect { w: 180.0, ..time }, clock, 30.0, text, Align::Left);
        p.text(date, view.today.long_text() + &lunar, 13.0, faint, Align::Left);
        if view.prefs.settings.weather {
            hover_fill(p, view, Hit::Weather);
            weather_block(p, view);
        }
    }
    hover_fill(p, view, Hit::Settings);
    sliders(p, view.layout.rect(Hit::Settings, view.page), faint);
}

/// 宽松布局的天气卡片：左边大图标和气温，下面城市和现象，右边三行细节
fn weather_card(p: &mut Painter, view: &View, card: Rect) {
    let t = *p.theme;
    let prefs = &view.prefs;
    let Some(w) = prefs.status.weather.as_ref().filter(|_| prefs.settings.weather) else {
        let note = if prefs.settings.weather {
            "还没有天气数据，点这里选择城市"
        } else {
            "天气已关闭，点这里打开"
        };
        p.text(card, note, 13.0, t.faint, Align::Center);
        return;
    };
    weather_icon(p, w.icon(), Point { x: card.x + 52.0, y: card.y + 48.0 }, 2.6);
    let temp = format!("{}°", w.temp);
    // 零下两位数最宽，小一号才不碰到右边
    let fits = |&size: &f32| text_width(&temp, size) <= 106.0;
    let size = [52.0, 44.0].into_iter().find(fits).unwrap_or(36.0);
    let temp_w = text_width(&temp, size);
    let rect = Rect::new(card.x + 98.0, card.y + 12.0, temp_w, 66.0);
    p.bold(rect, temp, size, t.text, Align::Left);

    let rect = Rect::new(card.x + 18.0, card.y + 90.0, 182.0, 24.0);
    let lines = [format!("{} · {}", w.city, w.text), w.text.clone(), w.city.clone()];
    if let Some(s) = lines.into_iter().find(|s| text_width(s, 15.0) <= rect.w) {
        p.text(rect, s, 15.0, t.text, Align::Left);
    }

    let range = w.range.map(|(l, h)| format!("{l} ~ {h}°"));
    let humidity = w.humidity.map(|h| format!("{h}%"));
    let wind = Some(w.wind.clone()).filter(|s| !s.is_empty());
    let rows: Vec<(&str, String)> = [("气温", range), ("湿度", humidity), ("风", wind)]
        .into_iter()
        .filter_map(|(name, value)| value.map(|v| (name, v)))
        .filter(|(_, v)| text_width(v, 12.0) <= 84.0)
        .collect();
    // 缺的行不留空，整体居中
    let top = card.y + (card.h - rows.len() as f32 * 32.0) / 2.0;
    for (i, (name, value)) in rows.into_iter().enumerate() {
        let row = Rect::new(card.x + 206.0, top + i as f32 * 32.0, 116.0, 32.0);
        p.text(Rect { w: 30.0, ..row }, name, 12.0, t.faint, Align::Left);
        p.text(Rect { x: row.x + 32.0, w: 84.0, ..row }, value, 12.0, t.text, Align::Right);
    }
}

/// 标准布局的右上角：图标、气温和现象、城市和高低温
fn weather_block(p: &mut Painter, view: &View) {
    let r = view.layout.rect(Hit::Weather, view.page);
    let t = *p.theme;
    let Some(w) = &view.prefs.status.weather else {
        // 还没取到：留个入口，可以点进去选城市
        p.text(r, "天气", 12.0, t.faint, Align::Center);
        return;
    };
    weather_icon(p, w.icon(), Point { x: r.x + 20.0, y: r.y + 20.0 }, 1.0);
    let (x, room) = (r.x + 40.0, r.w - 42.0);
    let temp = format!("{}°", w.temp);
    let temp_w = text_width(&temp, 18.0);
    p.bold(Rect::new(x, r.y + 1.0, temp_w, 22.0), temp, 18.0, t.text, Align::Left);
    let rest = room - temp_w - 4.0;
    // 现象太长就不写，图标已经能看出来
    if text_width(&w.text, 12.0) <= rest {
        let rect = Rect::new(x + temp_w + 4.0, r.y + 3.0, rest, 20.0);
        p.text(rect, w.text.as_str(), 12.0, t.text, Align::Left);
    }
    let range = w.range_text();
    let lines = [format!("{} {range}", w.city), range, w.city.clone()];
    let line = lines.into_iter().find(|s| !s.is_empty() && text_width(s.trim(), 11.0) <= room);
    if let Some(s) = line {
        p.text(Rect::new(x, r.y + 22.0, room, 16.0), s.trim(), 11.0, t.faint, Align::Left);
    }
}

/// 以 c 为中心、约 26 见方的天气图标，k 是放大倍数
pub(crate) fn weather_icon(p: &mut Painter, icon: Icon, c: Point, k: f32) {
    let t = *p.theme;
    let at = |dx: f32, dy: f32| Point { x: c.x + dx * k, y: c.y + dy * k };
    let line = |p: &mut Painter, a: Point, b: Point, width: f32, color: Color| {
        p.cmds.push(Cmd::Line { from: a, to: b, width: width * k, color });
    };
    let dot = |p: &mut Painter, o: Point, radius: f32, color: Color| {
        let radius = radius * k;
        p.fill(Rect::new(o.x - radius, o.y - radius, radius * 2.0, radius * 2.0), radius, color);
    };
    let cloud = |p: &mut Painter, dy: f32| {
        dot(p, at(-5.0, dy + 1.0), 5.0, t.faint);
        dot(p, at(1.5, dy - 2.0), 6.5, t.faint);
        dot(p, at(7.0, dy + 2.0), 4.0, t.faint);
        let o = at(-9.0, dy + 0.5);
        p.fill(Rect::new(o.x, o.y, 19.0 * k, 5.5 * k), 2.7 * k, t.faint);
    };
    match icon {
        Icon::Sun => {
            dot(p, c, 5.5, t.work);
            for i in 0..8 {
                let (sin, cos) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                line(p, at(cos * 8.0, sin * 8.0), at(cos * 11.0, sin * 11.0), 1.6, t.work);
            }
        }
        // 圆盘上叠一个底色的圆，剩下一弯
        Icon::Moon => {
            dot(p, c, 8.0, t.work);
            dot(p, at(4.5, -3.5), 7.0, t.background);
        }
        Icon::Cloud => cloud(p, 0.0),
        Icon::Rain => {
            cloud(p, -4.0);
            for dx in [-5.0, 0.5, 6.0] {
                line(p, at(dx + 1.0, 5.5), at(dx - 1.0, 10.0), 1.6, t.festival);
            }
        }
        Icon::Snow => {
            cloud(p, -4.0);
            for (dx, dy) in [(-5.0, 6.0), (0.5, 9.0), (6.0, 6.0)] {
                dot(p, at(dx, dy), 1.5, t.festival);
            }
        }
        Icon::Thunder => {
            cloud(p, -4.0);
            line(p, at(1.5, 3.5), at(-1.5, 7.5), 1.8, t.work);
            line(p, at(-1.5, 7.5), at(2.0, 7.5), 1.8, t.work);
            line(p, at(2.0, 7.5), at(-1.0, 11.5), 1.8, t.work);
        }
        Icon::Fog => {
            for (dy, half) in [(-6.0, 7.0), (-2.0, 10.0), (2.0, 8.0), (6.0, 10.0)] {
                line(p, at(-half, dy), at(half, dy), 2.0, t.faint);
            }
        }
        Icon::Wind => {
            for (dy, from, to) in [(-5.0, -10.0, 5.0), (0.0, -8.0, 10.0), (5.0, -10.0, 3.0)] {
                line(p, at(from, dy), at(to, dy), 1.8, t.festival);
                line(p, at(to, dy), at(to + 2.0, dy - 2.5), 1.8, t.festival);
            }
        }
    }
}

/// 设置图标：三条横线，各有一个滑块
fn sliders(p: &mut Painter, r: Rect, color: Color) {
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    for (dy, knob) in [(-5.0, 2.5), (0.0, -3.0), (5.0, 1.0)] {
        let y = cy + dy;
        let (from, to) = (Point { x: cx - 7.0, y }, Point { x: cx + 7.0, y });
        p.cmds.push(Cmd::Line { from, to, width: 1.2, color });
        p.fill(Rect::new(cx + knob - 2.0, y - 2.0, 4.0, 4.0), 2.0, color);
    }
}

fn preferences(p: &mut Painter, view: &View) {
    let t = *p.theme;
    let sheet = view.sheet();
    for card in &sheet.cards {
        p.card(*card);
    }
    if view.page != Page::Welcome {
        hover_fill(p, view, Hit::Back);
        let r = view.layout.rect(Hit::Back, view.page);
        let c = Point { x: r.x + 14.0, y: r.y + r.h / 2.0 };
        p.chevron(c, -1.0, 0.0, t.text);
        let label = Rect { x: r.x + 28.0, w: r.w - 28.0, ..r };
        p.bold(label, view.title(), 16.0, t.text, Align::Left);
    }
    let hover = match view.hover {
        Some(Hit::Control(i)) => Some(i),
        _ => None,
    };
    sheet_body(p, &sheet, hover, view.focus);
}

/// 设置类页面的控件和文字（卡片底和标题另画）
pub(crate) fn sheet_body(
    p: &mut Painter,
    sheet: &Sheet,
    hover: Option<usize>,
    focus: Option<usize>,
) {
    let t = *p.theme;
    for (i, c) in sheet.controls.iter().enumerate() {
        if focus == Some(i) {
            p.stroke(c.rect.inset(-2.0), 8.0, 1.5, t.festival);
        }
        control(p, c, hover == Some(i));
    }
    for l in sheet.labels.iter().filter(|l| !l.text.is_empty()) {
        match l.tone {
            Tone::Title => p.bold(l.rect, l.text.as_str(), l.size, t.text, Align::Left),
            Tone::Text => p.text(l.rect, l.text.as_str(), l.size, t.text, Align::Left),
            Tone::Faint => p.text(l.rect, l.text.as_str(), l.size, t.faint, Align::Left),
            Tone::Alert => p.text(l.rect, l.text.as_str(), l.size, t.work, Align::Left),
            Tone::Value => p.text(l.rect, l.text.as_str(), l.size, t.text, Align::Center),
        }
    }
}

fn control(p: &mut Painter, c: &Control, hover: bool) {
    let t = *p.theme;
    let r = c.rect;
    let ink = if c.enabled { t.text } else { t.muted };
    match &c.kind {
        Kind::Toggle(on) => {
            let h = r.h;
            let (track, knob) = if *on { (t.accent, t.on_accent) } else { (t.muted, t.background) };
            p.fill(r, h / 2.0, track);
            let x = if *on { r.x + r.w - h + 3.0 } else { r.x + 3.0 };
            p.fill(Rect::new(x, r.y + 3.0, h - 6.0, h - 6.0), (h - 6.0) / 2.0, knob);
            if hover {
                p.stroke(r, h / 2.0, 1.5, t.faint);
            }
        }
        Kind::Choice(label, on) => {
            let (fill, ink) = match (on, hover) {
                (true, _) => (Some(t.accent), t.on_accent),
                (_, true) => (Some(t.hover), ink),
                _ => (None, ink),
            };
            if let Some(f) = fill {
                p.fill(r, 6.0, f);
            } else {
                p.stroke(r, 6.0, 1.0, t.border);
            }
            p.text(r, label.as_str(), 12.0, ink, Align::Center);
        }
        Kind::Step(more) => {
            if hover {
                p.fill(r, 6.0, t.hover);
            }
            p.stroke(r, 6.0, 1.0, t.border);
            let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
            let (from, to) = (Point { x: cx - 4.0, y: cy }, Point { x: cx + 4.0, y: cy });
            p.cmds.push(Cmd::Line { from, to, width: 1.3, color: ink });
            if *more {
                let (from, to) = (Point { x: cx, y: cy - 4.0 }, Point { x: cx, y: cy + 4.0 });
                p.cmds.push(Cmd::Line { from, to, width: 1.3, color: ink });
            }
        }
        Kind::Button(label) => {
            if hover {
                p.fill(r, 6.0, t.hover);
            }
            p.stroke(r, 6.0, 1.0, t.border);
            p.text(r, label.as_str(), 12.0, ink, Align::Center);
        }
        Kind::Primary(label) => {
            p.fill(r, 8.0, t.accent);
            if hover {
                p.stroke(r.inset(2.0), 6.0, 1.0, t.on_accent);
            }
            p.text(r, label.as_str(), 13.0, t.on_accent, Align::Center);
        }
    }
}

fn hover_fill(p: &mut Painter, view: &View, hit: Hit) {
    if view.hover == Some(hit) {
        let rect = view.layout.rect(hit, view.page).inset(1.0);
        // 不在卡片上的按钮，底色和悬停色太接近，反过来用卡片的颜色
        let bare = matches!(hit, Hit::Settings | Hit::Back) && view.layout.cards.is_some();
        p.fill(rect, 6.0, if bare { p.theme.background } else { p.theme.hover });
    }
}

fn bar(p: &mut Painter, view: &View) {
    let l = &view.layout;
    let rect = |hit| l.rect(hit, view.page);
    let (text, faint, muted) = (p.theme.text, p.theme.faint, p.theme.muted);
    for hit in [Hit::Title, Hit::Prev, Hit::Today, Hit::Next] {
        hover_fill(p, view, hit);
    }
    let title = rect(Hit::Title);
    let label = Rect { x: title.x + 6.0, w: title.w - 30.0, ..title };
    p.bold(label, view.title(), 15.0, text, Align::Left);
    if view.enabled(Hit::Title) {
        let c = Point { x: title.x + title.w - 14.0, y: title.y + title.h / 2.0 };
        p.chevron(c, 0.0, 1.0, faint);
    }
    for (hit, dx) in [(Hit::Prev, -1.0), (Hit::Next, 1.0)] {
        let r = rect(hit);
        let c = Point { x: r.x + r.w / 2.0, y: r.y + r.h / 2.0 };
        p.chevron(c, dx, 0.0, if view.enabled(hit) { text } else { muted });
    }
    p.text(rect(Hit::Today), "今天", 13.0, text, Align::Center);
}

fn days(p: &mut Painter, view: &View, holidays: &Holidays) {
    let l = &view.layout;
    for i in 0..7 {
        p.text(l.weekday(i), view.day_at(i).weekday_name(), 12.0, p.theme.faint, Align::Center);
    }
    let t = *p.theme;
    for i in 0..42 {
        let hit = Hit::Cell(i);
        let date = view.day_at(i);
        let rect = l.rect(hit, Page::Days);
        let info = cell(date, holidays);
        let is_today = date == view.today;
        let in_month = date.month == view.month;
        // 优先级：今天的反白 > 非本月的淡色 > 各自的颜色
        let pick = |own: Color| match (is_today, in_month) {
            (true, _) => t.on_accent,
            (_, false) => t.muted,
            _ => own,
        };
        if is_today {
            p.fill(rect.inset(2.0), 7.0, t.accent);
        } else {
            hover_fill(p, view, hit);
        }
        // 今天本身是实心块，不用再描边
        if date == view.selected && !is_today {
            p.stroke(rect.inset(2.0), 7.0, 1.5, t.accent);
        }

        let (day_y, day_h, sub_y, sub_h) =
            if l.compact { (2.0, 19.0, 21.0, 14.0) } else { (4.0, 21.0, 25.0, 15.0) };
        let at = |y, h| Rect { y: rect.y + y, h, ..rect };
        // 调休上班的周末按工作日显示，放假的工作日按周末显示
        let color = pick(if holidays.is_workday(date) { t.text } else { t.weekend });
        let size = if l.compact { 15.0 } else { 16.0 };
        let day = date.day.to_string();
        let day_rect = if info.label.is_empty() { rect } else { at(day_y, day_h) };
        if is_today {
            p.bold(day_rect, day, size, color, Align::Center);
        } else {
            p.text(day_rect, day, size, color, Align::Center);
        }
        if !info.label.is_empty() {
            let color = pick(if info.highlight { t.festival } else { t.faint });
            let size = if l.compact { 10.0 } else { 11.0 };
            p.text(at(sub_y, sub_h), info.label, size, color, Align::Center);
        }
        if info.badge != Badge::None {
            let color = pick(if info.badge == Badge::Rest { t.good } else { t.work });
            let corner = Rect::new(rect.x + rect.w - 13.0, rect.y + 3.0, 11.0, 13.0);
            p.text(corner, info.badge.text(), 10.0, color, Align::Center);
        }
    }
}

/// 月、年页的一格：当前这个月（年）实心，键盘所在的描边
fn picker_cell(p: &mut Painter, view: &View, i: usize, label: String, now: bool, cursor: bool) {
    let hit = Hit::Cell(i);
    let rect = view.layout.rect(hit, view.page).inset(4.0);
    let t = *p.theme;
    if now {
        p.fill(rect, 8.0, t.accent);
    } else if view.hover == Some(hit) {
        p.fill(rect, 8.0, t.hover);
    }
    if cursor && !now {
        p.stroke(rect, 8.0, 1.5, t.accent);
    }
    p.text(rect, label, 15.0, if now { t.on_accent } else { t.text }, Align::Center);
}

fn months(p: &mut Painter, view: &View) {
    for i in 0..12 {
        let m = i as u32 + 1;
        let now = (view.year, m) == (view.today.year, view.today.month);
        picker_cell(p, view, i, format!("{m}月"), now, m == view.month);
    }
}

fn years(p: &mut Painter, view: &View) {
    for i in 0..12 {
        if let Some(y) = view.year_at(i) {
            picker_cell(p, view, i, y.to_string(), y == view.today.year, y == view.year);
        }
    }
}

/// 从左往右排几个词，放不下的舍去
fn words(p: &mut Painter, rect: Rect, list: &[&str], size: f32, color: Color) {
    let mut x = rect.x;
    for w in list {
        let width = text_width(w, size);
        if x + width > rect.x + rect.w {
            break;
        }
        p.text(Rect { x, w: width, ..rect }, *w, size, color, Align::Left);
        x += width + size * 0.7;
    }
}

fn panel(p: &mut Painter, view: &View, holidays: &Holidays) {
    let l = &view.layout;
    let t = *p.theme;
    if let Some(y) = l.divider {
        p.fill(Rect::new(PAD, y, INNER, 1.0), 0.0, t.border);
    }
    let Some(d) = detail(view.selected) else { return };
    let small = if l.compact { 11.0 } else { 12.0 };
    let size = if l.compact { 14.0 } else { 16.0 };

    let width = text_width(&d.lunar, size) + 2.0;
    p.bold(Rect { w: width, ..l.lunar }, d.lunar.as_str(), size, t.text, Align::Left);
    let s = view.selected;
    let date = format!("{}月{}日 周{}", s.month, s.day, s.weekday_name());
    let date_w = text_width(&date, small) + 2.0;
    let date_rect = Rect { x: l.lunar.x + l.lunar.w - date_w, w: date_w, ..l.lunar };
    p.text(date_rect, date, small, t.faint, Align::Right);
    let x = l.lunar.x + width + 8.0;
    let festivals = Rect { x, w: date_rect.x - x - 4.0, ..l.lunar };
    words(p, festivals, &d.festivals, 12.0, t.festival);

    let info = format!("{} · 属{} · {}", d.ganzhi, d.zodiac, d.term);
    p.text(l.ganzhi, info, small, t.faint, Align::Left);

    for (rect, name, list, color) in [(l.yi, "宜", &d.yi, t.good), (l.ji, "忌", &d.ji, t.bad)] {
        p.bold(Rect { w: 18.0, ..rect }, name, small + 1.0, color, Align::Left);
        let rest = Rect { x: rect.x + 24.0, w: rect.w - 24.0, ..rect };
        words(p, rest, list, small, t.text);
    }
    if let Some(rect) = l.luck {
        let pos: Vec<String> = d.positions.iter().map(|(k, v)| format!("{k}{v}")).collect();
        let text = format!("{} · {}", d.chong_sha, pos.join(" "));
        p.text(rect, text, small, t.faint, Align::Left);
    }
    if let Some(rect) = l.hours {
        hours(p, view, &d, rect);
    }
    countdown(p, view, holidays, small);
}

fn hours(p: &mut Painter, view: &View, d: &DayDetail, area: Rect) {
    let t = *p.theme;
    // 子时跨 23 点到 1 点
    let current = (view.selected == view.today).then(|| ((view.clock.hour + 1) % 24 / 2) as usize);
    let w = area.w / 12.0;
    for (i, h) in d.hours.iter().enumerate() {
        let rect = Rect { x: area.x + i as f32 * w, w, ..area };
        let now = current == Some(i);
        if now {
            p.fill(rect.inset(1.0), 5.0, t.accent);
        }
        let (zhi, luck) = match (now, h.lucky) {
            (true, _) => (t.on_accent, t.on_accent),
            (_, true) => (t.text, t.good),
            _ => (t.text, t.faint),
        };
        p.text(Rect { y: rect.y + 2.0, h: 17.0, ..rect }, h.zhi, 12.0, zhi, Align::Center);
        let luck_text = if h.lucky { "吉" } else { "凶" };
        p.text(Rect { y: rect.y + 18.0, h: 16.0, ..rect }, luck_text, 11.0, luck, Align::Center);
    }
}

fn countdown(p: &mut Painter, view: &View, holidays: &Holidays, size: f32) {
    let l = &view.layout;
    let mut parts = Vec::new();
    if let Some(t) = next_term(view.today) {
        parts.push(format!("距{} {} 天", t.name, t.days));
    }
    // 节日当天不显示"距 0 天"，给出下一个
    let next = upcoming_holidays(view.today, holidays, 3).into_iter().find(|h| h.days > 0);
    if let Some(h) = &next {
        parts.push(format!("距{} {} 天", h.name, h.days));
    }
    p.text(l.countdown, parts.join(" · "), size, p.theme.text, Align::Left);
    if let (Some(rect), Some(h)) = (l.holiday, next) {
        p.text(rect, format!("{} {}", h.name, h.text), size - 1.0, p.theme.faint, Align::Left);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs::Prefs;
    use crate::theme::{DARK, LIGHT};
    use crate::view::{Clock, Key};
    use qd_core::weather::Weather;
    use qd_core::Date;

    const CLOCK: Clock = Clock { hour: 15, minute: 42, second: 8 };

    fn view(y: i32, m: u32, d: u32) -> View {
        View::new(Date::new(y, m, d), CLOCK, Mode::Medium, Prefs::default())
    }

    fn list(v: &View) -> DisplayList {
        paint(v, &Holidays::default(), &LIGHT, true)
    }

    fn texts(list: &DisplayList) -> Vec<&str> {
        let f = |c: &'_ Cmd| matches!(c, Cmd::Text { .. });
        let t = list.cmds.iter().filter(|c| f(c));
        t.map(|c| if let Cmd::Text { text, .. } = c { text.as_str() } else { "" }).collect()
    }

    fn color_of(list: &DisplayList, want: &str) -> Vec<Color> {
        let find = |c: &Cmd| match c {
            Cmd::Text { text, color, .. } if text == want => Some(*color),
            _ => None,
        };
        list.cmds.iter().filter_map(find).collect()
    }

    #[test]
    fn shows_lunar_festival_and_badges() {
        // 2026 年 10 月：国庆放假，10 日（周六）调休上班
        let list = list(&view(2026, 10, 20));
        assert!(color_of(&list, "国庆节").contains(&LIGHT.festival));
        assert_eq!(color_of(&list, "寒露"), [LIGHT.festival]);
        assert!(color_of(&list, "休").iter().filter(|c| **c == LIGHT.good).count() >= 7);
        assert!(color_of(&list, "班").contains(&LIGHT.work));
        assert_eq!(color_of(&list, "10"), [LIGHT.text]);
        assert_eq!(color_of(&list, "17"), [LIGHT.weekend]);
    }

    #[test]
    fn panel_follows_the_selected_day() {
        let mut v = view(2026, 2, 16);
        assert!(texts(&list(&v)).contains(&"除夕"));
        v.key(Key::Right);
        let l = list(&v);
        let t = texts(&l);
        assert!(t.contains(&"农历正月初一") && t.contains(&"2月17日 周二"));
        assert!(t.iter().any(|s| s.starts_with("丙午年") && s.contains("属马")));
    }

    #[test]
    fn current_hour_is_marked_only_for_today() {
        let mut v = view(2026, 11, 30);
        let fills = |v: &View| {
            let f = |c: &&Cmd| matches!(c, Cmd::Fill { color, .. } if *color == LIGHT.accent);
            list(v).cmds.iter().filter(f).count()
        };
        assert_eq!(fills(&v), 2); // 今天的格子 + 当前时辰
        v.key(Key::Left);
        assert_eq!(fills(&v), 1);
    }

    #[test]
    fn holiday_itself_is_not_counted_down() {
        let l = list(&view(2026, 10, 1));
        assert!(texts(&l).iter().all(|s| !s.contains(" 0 天")));
    }

    #[test]
    fn a_tick_redraws_only_the_clock() {
        let mut v = view(2026, 11, 30);
        let before = list(&v);
        v.tick(v.today, Clock { second: 9, ..CLOCK });
        let damage = list(&v).damage(&before).unwrap();
        assert!(damage.w <= 180.0 && damage.h <= 40.0, "{damage:?}");
    }

    #[test]
    fn hovering_redraws_only_one_cell() {
        let mut v = view(2026, 11, 30);
        let before = list(&v);
        let r = v.layout.rect(Hit::Cell(3), Page::Days);
        v.mouse_move(Point { x: r.x + 5.0, y: r.y + 5.0 });
        let damage = list(&v).damage(&before).unwrap();
        assert!(damage.w <= r.w && damage.h <= r.h, "{damage:?}");
    }

    #[test]
    fn roomy_weather_is_bigger_than_the_clock() {
        let mut v = View::new(Date::new(2026, 12, 1), CLOCK, Mode::Roomy, Prefs::default());
        v.prefs.status.weather = Some(weather("南京", "霾", 16, Some((10, 23))));
        let size = |want: &str| {
            list(&v).cmds.iter().find_map(|c| match c {
                Cmd::Text { text, size, .. } if text == want => Some(*size),
                _ => None,
            })
        };
        assert!(size("16°").unwrap() >= 2.0 * size("15:42:08").unwrap());
        assert!(size("10 ~ 23°").is_some() && size("南京 · 霾").is_some());
        // 整张卡片都能点
        let card = v.layout.cards.unwrap().weather.unwrap();
        for (x, y) in [(5.0, 5.0), (330.0, 5.0), (5.0, 98.0), (330.0, 98.0)] {
            v.mouse_move(Point { x: card.x + x, y: card.y + y });
            assert_eq!(v.hover, Some(Hit::Weather));
        }
    }

    #[test]
    fn weather_card_never_lets_text_collide() {
        for text in ["霾", "雷阵雨并伴有冰雹", "强沙尘暴"] {
            for (temp, range) in [(-22, Some((-30, -12))), (5, None), (38, Some((28, 40)))] {
                for wind in ["", "东南风 ≤3级", "东南风 10-11级"] {
                    let mut w = weather("呼和浩特", text, temp, range);
                    (w.humidity, w.wind) = (Some(100), wind.to_string());
                    let p = Prefs::default();
                    let mut v = View::new(Date::new(2026, 12, 31), CLOCK, Mode::Roomy, p);
                    v.prefs.status.weather = Some(w);
                    let card = v.layout.cards.unwrap().weather.unwrap();
                    let inside: Vec<(Rect, String)> = list(&v)
                        .cmds
                        .into_iter()
                        .filter_map(|c| match c {
                            Cmd::Text { rect, text, .. } if card.intersects(&rect) => {
                                Some((rect, text))
                            }
                            _ => None,
                        })
                        .collect();
                    for (i, a) in inside.iter().enumerate() {
                        for b in &inside[i + 1..] {
                            assert!(!a.0.intersects(&b.0), "{a:?} 压住 {b:?}");
                        }
                    }
                }
            }
        }
    }

    fn weather(city: &str, text: &str, temp: i32, range: Option<(i32, i32)>) -> Weather {
        let (city, text) = (city.to_string(), text.to_string());
        Weather {
            city,
            text,
            temp,
            range,
            humidity: None,
            wind: String::new(),
            district: String::new(),
            precise: false,
            ..Weather::default()
        }
    }

    #[test]
    fn weather_is_shown_and_fits() {
        let cases = [
            weather("南京", "霾", 16, Some((10, 23))),
            weather("呼和浩特", "雷阵雨并伴有冰雹", -22, Some((-30, -12))),
            weather("克孜勒苏柯尔克孜自治州", "晴", 0, None),
            weather("三沙", "大风", 8, None),
            weather("延边", "小雪", -8, Some((-15, -3))),
            weather("南京", "多云", 30, Some((25, 38))),
            weather("南京", "小雨", 5, Some((2, 9))),
        ];
        for mode in Mode::ALL {
            for w in &cases {
                let mut v = View::new(Date::new(2026, 12, 31), CLOCK, mode, Prefs::default());
                v.prefs.status.weather = Some(w.clone());
                let l = list(&v);
                assert!(texts(&l).iter().any(|s| s.contains(&format!("{}°", w.temp))), "{w:?}");
                let area = v.layout.rect(Hit::Weather, v.page);
                for c in &l.cmds {
                    let b = c.bounds();
                    assert!(b.x >= 0.0 && b.x + b.w <= l.size.0 && b.y >= 0.0, "{c:?}");
                    // 天气区里的图标和文字都不越出天气区，也就不会压到设置按钮
                    let row = b.y >= area.y && b.y + b.h <= area.y + area.h;
                    let inside = row && (area.x..area.x + area.w).contains(&b.x);
                    if inside && mode != Mode::Compact {
                        assert!(b.x + b.w <= area.x + area.w, "{c:?}");
                        if let Cmd::Text { rect, text, size, .. } = c {
                            assert!(text_width(text, *size) <= rect.w + 0.5, "{c:?}");
                        }
                    }
                }
                // 左边的时间也伸不进来
                let clock = l
                    .cmds
                    .iter()
                    .find(|c| matches!(c, Cmd::Text { text, .. } if text == "15:42:08"));
                if let (Some(Cmd::Text { text, size, rect, .. }), false) =
                    (clock, mode != Mode::Medium)
                {
                    assert!(rect.x + text_width(text, *size) <= area.x);
                }
            }
        }
    }
    #[test]
    fn weather_can_be_turned_off() {
        let mut v = view(2026, 12, 1);
        v.prefs.status.weather = Some(weather("南京", "霾", 16, None));
        v.prefs.settings.weather = false;
        assert!(texts(&list(&v)).iter().all(|s| !s.contains("16°") && *s != "天气"));
        v.prefs.settings.weather = true;
        v.prefs.status.weather = None;
        assert!(texts(&list(&v)).contains(&"天气"), "还没取到时留个入口");
    }

    // 1901–2099：所有元素都在窗口内，文字不超出自己的矩形。逐日全量跑过，平时抽样
    #[test]
    fn every_day_fits() {
        for (mode, step) in [(Mode::Roomy, 3), (Mode::Medium, 7), (Mode::Compact, 11)] {
            let mut date = Date::new(1901, 1, 1);
            while date.year <= 2099 {
                let l = list(&View::new(date, CLOCK, mode, Prefs::default()));
                for c in &l.cmds {
                    let b = c.bounds();
                    let ok = b.x >= 0.0 && b.y >= 0.0 && b.w >= 0.0;
                    let ok = ok && b.x + b.w <= l.size.0 && b.y + b.h <= l.size.1;
                    assert!(ok, "{date:?} 越界 {c:?}");
                    if let Cmd::Text { rect, text, size, .. } = c {
                        // 西文按 0.6 估得偏大，这里用较紧的 0.55
                        let w: f32 = text
                            .chars()
                            .map(|c| if c >= '\u{2E80}' { *size } else { size * 0.55 })
                            .sum();
                        assert!(w <= rect.w + 0.5, "{date:?} 太长 {w} > {} {text}", rect.w);
                    }
                }
                date = date.add_days(step);
            }
        }
    }

    #[test]
    fn preference_pages_paint_inside_the_window() {
        for mode in Mode::ALL {
            for page in [Page::Settings, Page::Welcome, Page::Weather, Page::City(9)] {
                let mut v = View::new(Date::new(2026, 11, 30), CLOCK, mode, Prefs::default());
                v.page = page;
                for i in 0..v.sheet().controls.len() {
                    v.focus = Some(i);
                    v.hover = Some(Hit::Control(i));
                    let l = list(&v);
                    for c in &l.cmds {
                        let b = c.bounds();
                        assert!(b.x >= 0.0 && b.x + b.w <= l.size.0, "{c:?}");
                        assert!(b.y >= 0.0 && b.y + b.h <= l.size.1, "{c:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn picker_pages_and_themes_paint() {
        for theme in [&LIGHT, &DARK] {
            let mut v = view(2026, 11, 30);
            v.page = Page::Months;
            let l = paint(&v, &Holidays::default(), theme, false);
            assert!(texts(&l).contains(&"12月"));
            v.page = Page::Years;
            let l = paint(&v, &Holidays::default(), theme, false);
            assert!(texts(&l).contains(&"2032"));
        }
    }
}
