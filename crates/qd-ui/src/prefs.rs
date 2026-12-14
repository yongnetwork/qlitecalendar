//! 设置页和首次使用的引导页：有哪些控件、在哪里、点了之后做什么。
//! 只描述内容，命中判断在 view.rs，绘制在 paint.rs，两边用的是同一份。

use qd_core::chime::Sound;
use qd_core::settings::{Change, ClockLine, Settings};
use qd_core::weather::{cities, province_name, provinces, CityId, Weather};

use crate::geometry::Rect;
use crate::layout::{Layout, Mode, INNER, PAD};
use crate::view::Page;

/// 检查更新的状态
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Update {
    #[default]
    Unknown,
    Checking,
    Latest,
    Failed,
    /// 新版本号
    Available(String),
}

/// 设置以外、由平台告知的情况
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub version: &'static str,
    pub has_voice: bool,
    pub autostart: bool,
    /// 这台电脑能替换系统时钟
    pub clock_supported: bool,
    /// 快捷键被别的程序占用
    pub hotkey_failed: bool,
    pub update: Update,
    /// 没有或太旧时为空
    pub weather: Option<Weather>,
    /// 系统设置允许桌面程序使用位置
    pub location_allowed: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Prefs {
    pub settings: Settings,
    pub status: Status,
}

/// 点了控件之后做什么，交给平台执行
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Change(Change),
    Autostart(bool),
    Preview,
    CheckUpdate,
    OpenUpdate,
    TaskbarSettings,
    /// 打开系统的位置隐私设置
    LocationSettings,
    /// 引导看完了
    Welcomed,
    /// 打开未来天气窗口（点了日历上的天气，而且有数据）
    ShowForecast,
    /// 等用户按下新的快捷键。这几项界面内部处理，不会交给平台
    CaptureHotkey,
    /// 进入某个省的城市列表
    OpenProvince(u8),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Toggle(bool),
    /// 一组选项中的一个
    Choice(String, bool),
    /// 加、减
    Step(bool),
    Button(String),
    /// 实心的主按钮
    Primary(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Control {
    pub rect: Rect,
    pub kind: Kind,
    pub act: Act,
    pub enabled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Title,
    Text,
    Faint,
    Alert,
    /// 数值，居中
    Value,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub rect: Rect,
    pub text: String,
    pub size: f32,
    pub tone: Tone,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sheet {
    /// 宽松布局里，各组控件的底
    pub cards: Vec<Rect>,
    pub labels: Vec<Label>,
    pub controls: Vec<Control>,
}

const X: f32 = PAD + 6.0;
const W: f32 = INNER - 12.0;
const RIGHT: f32 = X + W;
const DAY: u32 = 24 * 60;
/// 卡片上下的内边距
const CARD_PAD: f32 = 6.0;

struct Builder {
    /// 内容的左边和宽度
    x: f32,
    w: f32,
    sheet: Sheet,
    y: f32,
    row: f32,
    font: f32,
}

impl Builder {
    fn new(y: f32, row: f32, font: f32) -> Builder {
        Builder { x: X, w: W, sheet: Sheet::default(), y, row, font }
    }

    /// 宽松布局：内容再往里缩，给卡片留出内边距
    fn inset(mut self) -> Builder {
        (self.x, self.w) = (X + 8.0, W - 16.0);
        self
    }

    fn right(&self) -> f32 {
        self.x + self.w
    }

    /// 从 top 到当前位置是一张卡片
    fn card_from(&mut self, top: f32) {
        let rect = Rect::new(PAD, top - CARD_PAD, INNER, self.y - top + 2.0 * CARD_PAD);
        self.sheet.cards.push(rect);
    }

    fn label(&mut self, rect: Rect, text: impl Into<String>, size: f32, tone: Tone) {
        self.sheet.labels.push(Label { rect, text: text.into(), size, tone });
    }

    fn control(&mut self, rect: Rect, kind: Kind, act: Act, enabled: bool) {
        self.sheet.controls.push(Control { rect, kind, act, enabled });
    }

    /// 一行的标题，返回这一行
    fn title(&mut self, text: &str) -> Rect {
        let row = Rect::new(self.x, self.y, self.w, self.row);
        self.label(Rect { w: 150.0, ..row }, text, self.font, Tone::Text);
        self.y += self.row;
        row
    }

    /// 行内靠右的控件：right 是右边界，w、h 是大小
    fn at(row: Rect, right: f32, w: f32, h: f32) -> Rect {
        Rect::new(right - w, row.y + (row.h - h) / 2.0, w, h)
    }

    fn toggle(&mut self, text: &str, on: bool, act: Act) -> Rect {
        let row = self.title(text);
        self.control(Self::at(row, self.right(), 36.0, 20.0), Kind::Toggle(on), act, true);
        row
    }

    /// 一排靠右的选项，每格至少 width 宽，字多的格子按字放宽
    fn choices(&mut self, text: &str, width: f32, items: Vec<(&str, bool, Act, bool)>) {
        let row = self.title(text);
        let widths: Vec<f32> =
            items.iter().map(|x| width.max(crate::paint::text_width(x.0, 12.0) + 16.0)).collect();
        let mut right = self.right() - widths.iter().sum::<f32>();
        for ((label, on, act, enabled), w) in items.into_iter().zip(widths) {
            right += w;
            let rect = Self::at(row, right, w - 2.0, self.row - 8.0);
            self.control(rect, Kind::Choice(label.to_string(), on), act, enabled);
        }
    }

    /// 减、数值、加，返回左边界
    #[allow(clippy::too_many_arguments)]
    fn stepper(
        &mut self,
        row: Rect,
        right: f32,
        value_w: f32,
        value: String,
        less: Act,
        more: Act,
        enabled: (bool, bool),
    ) -> f32 {
        let button = 24.0;
        let h = self.row - 8.0;
        self.control(Self::at(row, right, button, h), Kind::Step(true), more, enabled.1);
        let value_rect = Self::at(row, right - button, value_w, h);
        self.label(value_rect, value, self.font, Tone::Value);
        let left = right - button - value_w;
        self.control(Self::at(row, left, button, h), Kind::Step(false), less, enabled.0);
        left - button
    }
}

fn clock(minute: u32) -> String {
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

/// 免打扰时间每次调半小时，首尾相接
fn shift(minute: u32, forward: bool) -> u32 {
    (minute + if forward { 30 } else { DAY - 30 }) % DAY
}

pub fn sheet(page: Page, prefs: &Prefs, capturing: bool, layout: &Layout) -> Sheet {
    match page {
        Page::Weather => weather_sheet(prefs, layout),
        Page::City(province) => city_sheet(prefs, province, layout),
        Page::Settings => settings_sheet(prefs, capturing, layout),
        Page::Welcome => welcome_sheet(prefs, layout),
        _ => Sheet::default(),
    }
}

fn settings_sheet(prefs: &Prefs, capturing: bool, layout: &Layout) -> Sheet {
    let (s, c, st) = (&prefs.settings, &prefs.settings.chime, &prefs.status);
    let compact = layout.compact;
    let roomy = layout.mode == Mode::Roomy;
    let mut b = match layout.mode {
        // 高度够就一行 38；关了天气窗口矮一些，行距跟着收
        Mode::Roomy => {
            let row = ((layout.size.1 - 206.0) / 16.0).min(38.0);
            Builder::new(50.0, row, 13.0).inset()
        }
        Mode::Medium => Builder::new(50.0, 29.5, 13.0),
        Mode::Compact => Builder::new(36.0, 22.0, 12.0),
    };
    let section = |b: &mut Builder, text: &str| {
        if !compact {
            b.label(Rect::new(b.x, b.y, b.w, 24.0), text, 12.0, Tone::Faint);
            b.y += if roomy { 24.0 + CARD_PAD + 2.0 } else { 24.0 };
        }
    };

    section(&mut b, "通用");
    let top = b.y;
    b.toggle("开机自动启动", st.autostart, Act::Autostart(!st.autostart));

    let title =
        if st.hotkey_failed && !capturing { "快捷键（被占用）" } else { "快捷键" };
    let next = if s.hotkey.is_some() { None } else { Some(qd_core::hotkey::DEFAULT) };
    let row = b.toggle(title, s.hotkey.is_some(), Act::Change(Change::Hotkey(next)));
    if let Some(h) = s.hotkey {
        let text = if capturing { "请按组合键…".to_string() } else { h.text() };
        let rect = Builder::at(row, b.right() - 44.0, 140.0, b.row - 8.0);
        b.control(rect, Kind::Button(text), Act::CaptureHotkey, true);
    }

    let first = |sunday| Act::Change(Change::SundayFirst(sunday));
    b.choices(
        "每周第一天",
        60.0,
        vec![
            ("周一", !s.sunday_first, first(false), true),
            ("周日", s.sunday_first, first(true), true),
        ],
    );
    let icon = |plain| Act::Change(Change::PlainIcon(plain));
    b.choices(
        "托盘图标",
        60.0,
        vec![("方块", !s.plain_icon, icon(false), true), ("数字", s.plain_icon, icon(true), true)],
    );

    if st.clock_supported {
        let change = Change::ReplaceClock(!s.replace_clock);
        let row = b.toggle("替换系统时钟", s.replace_clock, Act::Change(change));
        // 同一行、开关左边：时间格式只对替换后的时钟有用，不另占一行
        let mut right = b.right() - 36.0 - 10.0;
        for (label, on) in [("24 小时", true), ("12 小时", false)] {
            let w = crate::paint::text_width(label, 12.0) + 16.0;
            let rect = Builder::at(row, right, w - 2.0, b.row - 8.0);
            let kind = Kind::Choice(label.to_string(), s.hour24 == on);
            b.control(rect, kind, Act::Change(Change::Hour24(on)), s.replace_clock);
            right -= w;
        }
    }

    // 只管开关；城市等在未来天气窗口的"切换城市"里选
    b.toggle("天气", s.weather, Act::Change(Change::Weather(!s.weather)));

    if roomy {
        b.card_from(top);
        b.y += CARD_PAD + 8.0;
    }
    section(&mut b, "整点报时");
    let top = b.y;
    b.toggle("整点报时", c.enabled, Act::Change(Change::Chime(!c.enabled)));
    let half = |on| Act::Change(Change::HalfHour(on));
    b.choices(
        "频率",
        60.0,
        vec![("整点", !c.half_hour, half(false), true), ("半点", c.half_hour, half(true), true)],
    );
    let sounds = Sound::ALL
        .into_iter()
        .map(|x| {
            let usable = !x.speaks() || st.has_voice;
            (x.label(), c.sound == x, Act::Change(Change::Sound(x)), usable)
        })
        .collect();
    b.choices("声音", 60.0, sounds);

    let row = b.title("音量");
    let volume = |v: u32| Act::Change(Change::Volume(v));
    let (less, more) = (c.volume.saturating_sub(10).max(10), (c.volume + 10).min(100));
    let left = b.stepper(
        row,
        b.right(),
        46.0,
        format!("{}%", c.volume),
        volume(less),
        volume(more),
        (c.volume > 10, c.volume < 100),
    );
    let preview = Builder::at(row, left - 8.0, 52.0, b.row - 8.0);
    b.control(preview, Kind::Button("试听".into()), Act::Preview, true);
    b.toggle("屏幕中间显示时间", c.popup, Act::Change(Change::ChimePopup(!c.popup)));

    b.toggle("免打扰", c.quiet, Act::Change(Change::Quiet(!c.quiet)));
    let row = b.title("免打扰时段");
    let on = (c.quiet, c.quiet);
    let to = |m| Act::Change(Change::QuietTo(m));
    let (less, more) = (to(shift(c.quiet_to, false)), to(shift(c.quiet_to, true)));
    let left = b.stepper(row, b.right(), 42.0, clock(c.quiet_to), less, more, on);
    b.label(Rect { x: left - 14.0, w: 14.0, ..row }, "–", b.font, Tone::Value);
    let from = |m| Act::Change(Change::QuietFrom(m));
    let (less, more) = (from(shift(c.quiet_from, false)), from(shift(c.quiet_from, true)));
    b.stepper(row, left - 14.0, 42.0, clock(c.quiet_from), less, more, on);

    let workdays = Act::Change(Change::Workdays(!c.workdays_only));
    b.toggle("仅工作日（按调休）", c.workdays_only, workdays);
    let fullscreen = Act::Change(Change::MuteFullscreen(!c.mute_fullscreen));
    b.toggle("全屏时静音", c.mute_fullscreen, fullscreen);
    b.toggle("锁屏时静音", c.mute_locked, Act::Change(Change::MuteLocked(!c.mute_locked)));

    if roomy {
        b.card_from(top);
    }

    // 底部：版本与更新
    let h = if compact { 30.0 } else { 40.0 };
    let row = Rect::new(X, layout.size.1 - h - if roomy { 12.0 } else { 4.0 }, W, h);
    let (note, tone) = match &st.update {
        Update::Unknown => (String::new(), Tone::Faint),
        Update::Checking => ("正在检查…".into(), Tone::Faint),
        Update::Latest => ("已是最新版本".into(), Tone::Faint),
        Update::Failed => ("检查失败，请稍后再试".into(), Tone::Alert),
        Update::Available(v) => (format!("新版本 {v}"), Tone::Alert),
    };
    b.label(Rect { w: 96.0, ..row }, format!("版本 {}", st.version), 12.0, Tone::Faint);
    b.label(Rect { x: X + 98.0, w: 136.0, ..row }, note, 12.0, tone);
    let button = Builder::at(row, RIGHT - 2.0, 84.0, 26.0);
    match st.update {
        Update::Available(_) => {
            b.control(button, Kind::Primary("去下载".into()), Act::OpenUpdate, true)
        }
        _ => {
            let idle = st.update != Update::Checking;
            b.control(button, Kind::Button("检查更新".into()), Act::CheckUpdate, idle)
        }
    }
    b.sheet
}

/// 一格一格的按钮，每行 columns 个
fn grid(b: &mut Builder, top: f32, height: f32, columns: usize, items: Vec<(String, bool, Act)>) {
    let gap = 4.0;
    let w = (b.w + gap) / columns as f32;
    for (i, (name, on, act)) in items.into_iter().enumerate() {
        let (col, row) = ((i % columns) as f32, (i / columns) as f32);
        let rect = Rect::new(b.x + col * w, top + row * height, w - gap, height - gap);
        b.control(rect, Kind::Choice(name, on), act, true);
        b.y = rect.y + rect.h;
    }
}

const WEATHER_CREDIT: &str = "天气数据：高德 · 城市坐标：GeoNames (CC BY 4.0)";

/// 天气页上面的开关：显示天气、任务栏时钟第二行
fn weather_switches(b: &mut Builder, prefs: &Prefs) {
    let s = &prefs.settings;
    b.toggle("显示天气", s.weather, Act::Change(Change::Weather(!s.weather)));
    if prefs.status.clock_supported {
        // 天气要开着才能选天气
        let items = ClockLine::ALL
            .into_iter()
            .map(|l| {
                let usable = l != ClockLine::Weather || s.weather;
                (l.label(), s.clock_line == l, Act::Change(Change::ClockLine(l)), usable)
            })
            .collect();
        b.choices("任务栏时钟第二行", 52.0, items);
    }
}

/// "自动"加各省，点省进城市列表
fn province_items(prefs: &Prefs) -> Vec<(String, bool, Act)> {
    let city = prefs.settings.city;
    let mut items = vec![("自动".to_string(), city.is_none(), Act::Change(Change::City(None)))];
    items.extend(provinces().enumerate().map(|(i, name)| {
        let here = city.is_some_and(|c| usize::from(c.province) == i);
        (name.to_string(), here, Act::OpenProvince(i as u8))
    }));
    items
}

fn city_items(prefs: &Prefs, province: u8) -> Vec<(String, bool, Act)> {
    cities(province)
        .enumerate()
        .map(|(i, name)| {
            let id = CityId { province, city: i as u8 };
            let on = prefs.settings.city == Some(id);
            (name.to_string(), on, Act::Change(Change::City(Some(id))))
        })
        .collect()
}

/// 未来天气窗口里的天气设置。area 是内容区，比日历宽，每行放 columns 格；
/// province 为空是天气页，否则是这个省的城市列表
pub fn weather_sheet_in(prefs: &Prefs, province: Option<u8>, area: Rect, columns: usize) -> Sheet {
    let mut b = Builder::new(area.y, 36.0, 13.0);
    (b.x, b.w) = (area.x, area.w);
    match province {
        None => {
            weather_switches(&mut b, prefs);
            weather_place(&mut b, prefs, false);
            let top = b.y + 30.0;
            grid(&mut b, top, 40.0, columns, province_items(prefs));
            let foot = Rect::new(b.x, area.y + area.h - 20.0, b.w, 20.0);
            b.label(foot, WEATHER_CREDIT, 11.0, Tone::Faint);
        }
        Some(p) => grid(&mut b, area.y, 44.0, columns, city_items(prefs, p)),
    }
    b.sheet
}

fn weather_sheet(prefs: &Prefs, layout: &Layout) -> Sheet {
    let compact = layout.compact;
    let mut b =
        if compact { Builder::new(36.0, 26.0, 12.0) } else { Builder::new(52.0, 34.0, 13.0) };
    let roomy = layout.mode == Mode::Roomy;
    if roomy {
        b = Builder::new(60.0, 40.0, 13.0).inset();
    }
    let first = b.y;
    weather_switches(&mut b, prefs);
    if roomy {
        b.card_from(first);
        b.y += CARD_PAD + 8.0;
    }
    weather_place(&mut b, prefs, compact);
    let items = province_items(prefs);
    if roomy {
        let top = b.y + 24.0 + CARD_PAD + 8.0;
        grid(&mut b, top, 46.0, 4, items);
        b.y += 4.0;
        b.card_from(top - 4.0);
    } else {
        let top = b.y + 26.0;
        grid(&mut b, top, if compact { 32.0 } else { 42.0 }, 4, items);
    }
    let foot = Rect::new(b.x, layout.size.1 - 28.0, b.w, 20.0);
    b.label(foot, WEATHER_CREDIT, 11.0, Tone::Faint);
    b.sheet
}

/// 现在按哪里查天气；自动定位又没开 Windows 定位时，多一行"去开启"
fn weather_place(b: &mut Builder, prefs: &Prefs, compact: bool) {
    let (s, st) = (&prefs.settings, &prefs.status);
    let here = st.weather.as_ref().map(|w| format!("：{}", w.city)).unwrap_or_default();
    let precise = st.weather.as_ref().is_some_and(|w| w.precise);
    let note = match s.city {
        Some(c) => format!("城市：{}", c.name()),
        None if precise => format!("城市：按电脑位置自动定位{here}"),
        None => format!("城市：按网络 IP 自动定位{here}"),
    };
    b.label(Rect::new(b.x, b.y, b.w, 24.0), note, 12.0, Tone::Faint);
    // 自动定位但 Windows 不让用位置：告诉用户怎么定得更准
    if s.city.is_none() && !st.location_allowed {
        b.y += 24.0;
        let h = if compact { 24.0 } else { 28.0 };
        let row = Rect::new(b.x, b.y, b.w, h);
        b.label(row, "开启 Windows 定位，可精确到区县", 12.0, Tone::Faint);
        let button = Builder::at(row, b.right(), 72.0, h - 2.0);
        b.control(button, Kind::Button("去开启".into()), Act::LocationSettings, true);
        b.y += h - 24.0;
    }
}

fn city_sheet(prefs: &Prefs, province: u8, layout: &Layout) -> Sheet {
    let compact = layout.compact;
    let mut b = Builder::new(0.0, 30.0, 13.0);
    let items = city_items(prefs, province);
    if layout.mode == Mode::Roomy {
        b = b.inset();
        grid(&mut b, 68.0, 46.0, 4, items);
        b.y += 4.0;
        b.card_from(64.0);
    } else {
        let (top, h) = if compact { (44.0, 36.0) } else { (64.0, 46.0) };
        grid(&mut b, top, h, 4, items);
    }
    b.sheet
}

/// 设置类页面的标题
pub fn page_title(page: Page) -> &'static str {
    match page {
        Page::Settings => "设置",
        Page::Weather => "天气",
        Page::City(p) => province_name(p),
        _ => "",
    }
}

fn welcome_sheet(prefs: &Prefs, layout: &Layout) -> Sheet {
    let mut b = Builder::new(0.0, 36.0, 14.0);
    let top = if layout.compact { 20.0 } else { 70.0 };
    let line = |y: f32, h: f32| Rect::new(X + 6.0, top + y, W - 12.0, h);
    b.label(line(0.0, 34.0), "欢迎使用轻点日历", 22.0, Tone::Title);
    let st = &prefs.status;
    let replaced = st.clock_supported && prefs.settings.replace_clock;
    let notes = if replaced {
        [
            "任务栏右下角的系统时钟已换成它，",
            "点一下打开日历，再点一下关闭。",
            "",
            "右键可以打开设置、调整时间或退出，",
            "退出后系统时钟自动恢复。",
        ]
    } else {
        [
            "任务栏右下角的日期数字就是它，",
            "点一下打开日历，再点一下关闭。",
            "",
            "看不到？点任务栏上的“^”，",
            "把图标拖到任务栏上，就会一直显示。",
        ]
    };
    for (i, text) in notes.iter().enumerate() {
        b.label(line(46.0 + i as f32 * 24.0, 24.0), *text, 14.0, Tone::Text);
    }
    let roomy = layout.mode == Mode::Roomy;
    // 图标不会被收进"^"的时候，不需要去任务栏设置，把位置留给开关
    b.y = top + 222.0;
    b.x += 6.0;
    b.w -= 12.0;
    if roomy {
        b.row = 42.0;
        b.y = top + if replaced { 190.0 } else { 232.0 };
    }
    let first = b.y;
    if replaced {
        if !roomy {
            b.y = top + 176.0;
        }
        let off = Act::Change(Change::ReplaceClock(false));
        b.toggle("替换系统时钟", true, off);
    } else {
        let button = Rect::new(X + 6.0, top + 176.0, 150.0, 32.0);
        b.control(button, Kind::Button("打开任务栏设置".into()), Act::TaskbarSettings, true);
    }
    let c = &prefs.settings.chime;
    b.toggle("开机自动启动", st.autostart, Act::Autostart(!st.autostart));
    b.toggle("整点报时", c.enabled, Act::Change(Change::Chime(!c.enabled)));
    if roomy {
        b.card_from(first);
        b.y += CARD_PAD + 4.0;
    }
    let start = Rect::new(b.x, b.y + 16.0, b.w, 38.0);
    b.control(start, Kind::Primary("开始使用".into()), Act::Welcomed, true);
    b.sheet
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::text_width;

    fn all_prefs() -> Vec<Prefs> {
        let mut out = Vec::new();
        let updates = [
            Update::Unknown,
            Update::Checking,
            Update::Latest,
            Update::Failed,
            Update::Available("10.20.30".into()),
        ];
        for update in updates {
            for flag in [false, true] {
                let status = Status {
                    version: "10.20.30",
                    has_voice: flag,
                    autostart: flag,
                    clock_supported: flag,
                    hotkey_failed: flag,
                    update: update.clone(),
                    location_allowed: flag,
                    weather: flag.then(|| Weather {
                        city: "克孜勒苏柯尔克孜自治州".into(),
                        text: "雷阵雨并伴有冰雹".into(),
                        temp: -22,
                        range: Some((-30, -12)),
                        humidity: None,
                        wind: String::new(),
                        district: "克孜勒苏柯尔克孜自治州阿图什市".into(),
                        precise: flag,
                        ..Weather::default()
                    }),
                };
                let mut p = Prefs { status, ..Prefs::default() };
                p.settings.hotkey =
                    flag.then(|| qd_core::hotkey::Hotkey::parse("Ctrl+Alt+Shift+F12").unwrap());
                p.settings.chime.volume = if flag { 100 } else { 1 };
                out.push(p);
            }
        }
        out
    }

    fn sheets() -> Vec<(Layout, Sheet)> {
        let mut out = Vec::new();
        for p in all_prefs() {
            for l in Mode::ALL
                .map(|m| Layout::new(m, true))
                .into_iter()
                .chain([Layout::new(Mode::Roomy, false)])
            {
                out.push((l, sheet(Page::Settings, &p, false, &l)));
                out.push((l, sheet(Page::Settings, &p, true, &l)));
                out.push((l, sheet(Page::Welcome, &p, false, &l)));
                out.push((l, sheet(Page::Weather, &p, false, &l)));
                for province in 0..provinces().count() as u8 {
                    out.push((l, sheet(Page::City(province), &p, false, &l)));
                }
            }
        }
        out
    }

    #[test]
    fn everything_fits_inside_the_window() {
        for (l, s) in sheets() {
            let rects = s.labels.iter().map(|x| x.rect).chain(s.controls.iter().map(|x| x.rect));
            for r in rects {
                assert!(r.x >= PAD && r.x + r.w <= l.size.0 - PAD, "{r:?}");
                assert!(r.y >= 0.0 && r.y + r.h <= l.size.1, "{r:?} {:?}", l.size);
            }
        }
    }

    #[test]
    fn controls_do_not_overlap_each_other_or_text() {
        for (_, s) in sheets() {
            for (i, a) in s.controls.iter().enumerate() {
                for b in &s.controls[i + 1..] {
                    assert!(!a.rect.intersects(&b.rect), "{a:?} {b:?}");
                }
                for t in &s.labels {
                    // 标题矩形是固定宽度，按实际文字宽度比较
                    let w = text_width(&t.text, t.size).min(t.rect.w);
                    let used = if t.tone == Tone::Value { t.rect } else { Rect { w, ..t.rect } };
                    assert!(!a.rect.intersects(&used), "{a:?} 压住 {t:?}");
                }
            }
        }
    }

    #[test]
    fn text_fits() {
        for (_, s) in sheets() {
            for t in &s.labels {
                assert!(text_width(&t.text, t.size) <= t.rect.w + 0.5, "{t:?}");
            }
            for c in &s.controls {
                // 与 paint.rs 一致：主按钮 13，其余 12
                let (text, size) = match &c.kind {
                    Kind::Button(t) | Kind::Choice(t, _) => (t, 12.0),
                    Kind::Primary(t) => (t, 13.0),
                    _ => continue,
                };
                assert!(text_width(text, size) + 8.0 <= c.rect.w, "{text} {}", c.rect.w);
            }
        }
    }

    // 每个控件点下去，对应的状态真的会变
    #[test]
    fn every_control_changes_what_it_shows() {
        let mut p = Prefs::default();
        p.status.has_voice = true;
        let l = Layout::new(Mode::Roomy, true);
        for c in sheet(Page::Settings, &p, false, &l).controls {
            let Act::Change(change) = c.act else { continue };
            let mut after = p.clone();
            after.settings.apply(change);
            let already = matches!(c.kind, Kind::Choice(_, true));
            assert_eq!(after.settings == p.settings, already, "{c:?}");
        }
    }

    #[test]
    fn every_city_can_be_chosen() {
        let l = Layout::new(Mode::Roomy, true);
        let mut seen = 0;
        for province in 0..provinces().count() as u8 {
            let s = sheet(Page::City(province), &Prefs::default(), false, &l);
            for c in &s.controls {
                let Act::Change(Change::City(Some(id))) = c.act else { panic!("{c:?}") };
                assert!(id.location().is_some());
                seen += 1;
            }
        }
        assert!(seen > 350);
        assert!(sheet(Page::City(200), &Prefs::default(), false, &l).controls.is_empty());
    }

    #[test]
    fn quiet_time_wraps_around_midnight() {
        assert_eq!(shift(0, false), DAY - 30);
        assert_eq!(shift(DAY - 30, true), 0);
        let mut m = 600;
        (0..48).for_each(|_| m = shift(m, true));
        assert_eq!(m, 600);
    }
}
