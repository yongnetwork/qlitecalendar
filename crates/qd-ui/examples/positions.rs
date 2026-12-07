//! 打印各个可点的位置（逻辑像素），给 scripts/smoke*.ps1 用，免得每次改布局都去改坐标。
//! 用法：cargo run -q -p qd-ui --example positions -- <窗口逻辑高度> [系统允许定位 0|1]

use qd_core::chime::Sound;
use qd_core::settings::Change;
use qd_core::weather::CityId;
use qd_core::Date;
use qd_ui::forecast::{Forecast, Hit as FHit, Screen};
use qd_ui::layout::{Layout, Mode};
use qd_ui::view::{Hit, Page};
use qd_ui::{Act, Clock, Prefs, Rect, View};

fn main() {
    let height: f32 = std::env::args().nth(1).and_then(|s| s.parse().ok()).expect("高度");
    let fits = |m: &Mode| (Layout::new(*m, true).size.1 - height).abs() < 2.0;
    let mode = Mode::ALL.into_iter().find(fits).expect("没有这个高度的布局");

    let mut prefs = Prefs::default();
    prefs.status.clock_supported = true;
    prefs.status.has_voice = true;
    prefs.status.location_allowed = std::env::args().nth(2).as_deref() == Some("1");
    let clock = Clock { hour: 0, minute: 0, second: 0 };
    let mut v = View::new(Date::new(2026, 12, 1), clock, mode, prefs);

    let show = |name: &str, r: Rect| {
        println!("{name} {} {}", (r.x + r.w / 2.0) as i32, (r.y + r.h / 2.0) as i32);
    };
    let l = v.layout;
    println!("clock_bottom 0 {}", (l.time.y + l.time.h).ceil() as i32);
    for (name, hit) in [
        ("title", Hit::Title),
        ("prev", Hit::Prev),
        ("today", Hit::Today),
        ("next", Hit::Next),
        ("settings", Hit::Settings),
        ("weather", Hit::Weather),
    ] {
        show(name, l.rect(hit, Page::Days));
    }
    let w = l.rect(Hit::Weather, Page::Days);
    println!("weather_from {} {}", w.x as i32, w.y as i32);
    println!("weather_size {} {}", w.w as i32, w.h as i32);

    let mut find = |name: &str, page: Page, want: &dyn Fn(&Act) -> bool| {
        v.page = page;
        let c = v.sheet().controls.into_iter().find(|c| want(&c.act));
        show(name, c.unwrap_or_else(|| panic!("{name}")).rect);
    };
    let change = |c: Change| move |a: &Act| *a == Act::Change(c);
    find("start", Page::Welcome, &|a| *a == Act::Welcomed);
    find("autostart", Page::Settings, &|a| matches!(a, Act::Autostart(_)));
    find("chime", Page::Settings, &change(Change::Chime(false)));
    find("sunday", Page::Settings, &change(Change::SundayFirst(true)));
    find("plain_icon", Page::Settings, &change(Change::PlainIcon(true)));
    find("replace_clock", Page::Settings, &change(Change::ReplaceClock(false)));
    find("update", Page::Settings, &|a| *a == Act::CheckUpdate);
    find("hour12", Page::Settings, &change(Change::Hour24(false)));
    find("preview", Page::Settings, &|a| *a == Act::Preview);
    find("chime_popup", Page::Settings, &change(Change::ChimePopup(false)));
    find("bell_voice", Page::Settings, &change(Change::Sound(Sound::BellVoice)));
    find("weather_toggle", Page::Settings, &change(Change::Weather(false)));
    let city = CityId::parse("江苏/南京").expect("南京");
    find("province", Page::Weather, &|a| *a == Act::OpenProvince(city.province));
    find("city", Page::City(city.province), &change(Change::City(Some(city))));

    // 未来天气窗口里的设置页（窗口大小固定，和日历高度无关）
    let prefs = v.prefs.clone();
    let fc = |screen| Forecast { prefs: &prefs, today: v.today, screen, hover: None };
    let f = fc(Screen::Weather);
    show("fc_close", f.rect(FHit::Close));
    show("fc_back", f.rect(FHit::Back));
    let control = |f: &Forecast, name: &str, want: &dyn Fn(&Act) -> bool| {
        let c = f.sheet().controls.into_iter().find(|c| want(&c.act));
        show(name, c.unwrap_or_else(|| panic!("{name}")).rect);
    };
    control(&f, "fc_weather_toggle", &change(Change::Weather(false)));
    control(&f, "fc_auto", &change(Change::City(None)));
    control(&f, "fc_province", &|a| *a == Act::OpenProvince(city.province));
    control(&fc(Screen::City(city.province)), "fc_city", &change(Change::City(Some(city))));
    // 选了城市后没有"开启定位"那一行，下面的格子跟着上移
    let mut chosen = prefs.clone();
    chosen.settings.city = Some(city);
    let f = Forecast { prefs: &chosen, today: v.today, screen: Screen::Weather, hover: None };
    control(&f, "fc_auto_chosen", &change(Change::City(None)));
}
