//! 任务栏上替换系统时钟的那一小块：上面时间和星期，下面日期（或农历、天气）。
//! 和系统时钟一样默认是 03:03 星期三 / 2026-12-09；放不下就从详到略地省。

use qd_core::calendar::{cell, Holidays};
use qd_core::Date;

use crate::display_list::{Align, Cmd, Color, DisplayList};
use crate::geometry::Rect;

const FONT: f32 = 12.0;
const LINE: f32 = 16.0;
/// 文字与左右边缘至少留这么多
const MARGIN: f32 = 2.0;

pub struct Bar<'a> {
    /// 逻辑像素，由系统时钟的大小决定，不能自己撑大
    pub size: (f32, f32),
    /// 已按用户的系统格式排好的时间，如 15:42 或 3:42 PM
    pub time: &'a str,
    pub today: Date,
    pub light: bool,
    pub hover: bool,
    /// 第二行显示农历，而不是日期
    pub lunar: bool,
    /// 第二行改为天气：霾 16°、16°，从详到略。空的就按 lunar 显示日期或农历
    pub weather: &'a [String],
}

/// 第二行从详到略的几种写法
fn date_lines(today: Date, lunar: bool) -> Vec<String> {
    let short = format!("{}/{}", today.month, today.day);
    if lunar {
        let label = cell(today, &Holidays::default()).label;
        vec![format!("{short} {label}"), label, short]
    } else {
        vec![format!("{}-{:02}-{:02}", today.year, today.month, today.day), short]
    }
}

/// measure 给出文字的实际宽度（逻辑像素）。背景色配合 backdrop 的不透明度使用。
pub fn paint_bar(bar: &Bar, measure: impl Fn(&str, f32) -> f32) -> DisplayList {
    let (w, h) = bar.size;
    let ink = Color(if bar.light { 0x000000 } else { 0xFFFFFF });
    let room = w - 2.0 * MARGIN;
    let fits = |s: &String| !s.is_empty() && measure(s, FONT) <= room;
    let candidates = bar.weather.iter().cloned().chain(date_lines(bar.today, bar.lunar));
    let date = { candidates }.find(fits).unwrap_or_default();
    // 时间后面带星期，放不下就只有时间
    let weekday = format!("{} 星期{}", bar.time, bar.today.weekday_name());
    let time = Some(weekday).filter(fits).unwrap_or_else(|| bar.time.to_string());

    // 任务栏很矮时（小图标模式）只放得下一行
    let mut lines = vec![time];
    if h >= 2.0 * LINE && !date.is_empty() {
        lines.push(date);
    }
    let top = (h - lines.len() as f32 * LINE) / 2.0;
    let cmds = lines
        .into_iter()
        .enumerate()
        .map(|(i, text)| Cmd::Text {
            rect: Rect::new(0.0, top + i as f32 * LINE, w, LINE),
            text,
            size: FONT,
            bold: false,
            color: ink,
            align: Align::Center,
        })
        .collect();
    DisplayList { size: bar.size, background: ink, cmds }
}

/// 背景的不透明度：平时全透明，露出任务栏本来的底色；鼠标经过时稍微提亮
pub fn backdrop(hover: bool) -> f32 {
    if hover {
        0.1
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 汉字 12，其余 6.6，接近微软雅黑 UI 的实际宽度
    fn measure(s: &str, size: f32) -> f32 {
        s.chars().map(|c| if c >= '\u{2E80}' { size } else { size * 0.55 }).sum()
    }

    fn lines_of(w: f32, h: f32, today: Date, lunar: bool) -> Vec<String> {
        let bar = Bar {
            size: (w, h),
            time: "3:38 AM",
            today,
            light: false,
            hover: false,
            lunar,
            weather: &[],
        };
        let f = |c: Cmd| match c {
            Cmd::Text { text, rect, .. } => {
                assert!(rect.y >= 0.0 && rect.y + rect.h <= h && rect.w <= w);
                text
            }
            _ => unreachable!(),
        };
        paint_bar(&bar, measure).cmds.into_iter().map(f).collect()
    }

    fn lines(w: f32, h: f32, today: Date) -> Vec<String> {
        lines_of(w, h, today, true)
    }

    #[test]
    fn shows_time_weekday_and_date_by_default() {
        // 和系统时钟一样宽时：03:03 星期三 / 2026-12-09
        let wide = lines_of(100.0, 40.0, Date::new(2026, 12, 9), false);
        assert_eq!(wide, ["3:38 AM 星期三", "2026-12-09"]);
        // 窄了先省星期，再把日期缩短
        assert_eq!(lines_of(64.0, 40.0, Date::new(2026, 12, 9), false), ["3:38 AM", "12/9"]);
        assert_eq!(lines_of(100.0, 30.0, Date::new(2026, 12, 9), false), ["3:38 AM 星期三"]);
    }

    #[test]
    fn shows_time_and_lunar() {
        assert_eq!(lines(64.0, 40.0, Date::new(2026, 12, 1)), ["3:38 AM", "12/1 廿三"]);
        assert_eq!(lines(64.0, 40.0, Date::new(2026, 12, 7)), ["3:38 AM", "12/7 大雪"]);
    }

    #[test]
    fn drops_detail_instead_of_overflowing() {
        // 12/25 圣诞节 放不下，只留节日名
        assert_eq!(lines(64.0, 40.0, Date::new(2026, 12, 25))[1], "圣诞节");
        // 侧边任务栏更窄
        assert_eq!(lines(40.0, 40.0, Date::new(2026, 12, 1))[1], "廿三");
        assert_eq!(lines(10.0, 40.0, Date::new(2026, 12, 1)).len(), 1);
    }

    #[test]
    fn small_taskbar_shows_only_the_time() {
        assert_eq!(lines(64.0, 30.0, Date::new(2026, 12, 1)), ["3:38 AM"]);
    }

    #[test]
    fn every_day_fits_the_real_clock_width() {
        let mut d = Date::new(1901, 1, 1);
        while d.year <= 2099 {
            let l = lines(64.0, 40.0, d);
            assert_eq!(l.len(), 2, "{d:?}");
            assert!(measure(&l[1], FONT) <= 60.0, "{d:?} {}", l[1]);
            d = d.add_days(1);
        }
    }

    #[test]
    fn weather_replaces_the_lunar_line_when_it_fits() {
        let second = |w: f32, weather: &[&str]| {
            let weather: Vec<String> = weather.iter().map(|s| s.to_string()).collect();
            let today = Date::new(2026, 12, 1);
            let bar = Bar {
                size: (w, 40.0),
                time: "1:00",
                today,
                light: false,
                hover: false,
                lunar: true,
                weather: &weather,
            };
            match paint_bar(&bar, measure).cmds.pop() {
                Some(Cmd::Text { text, .. }) => text,
                c => panic!("{c:?}"),
            }
        };
        assert_eq!(second(64.0, &["霾 16°", "16°"]), "霾 16°");
        assert_eq!(second(64.0, &["雷阵雨并伴有冰雹 -22°", "-22°"]), "-22°");
        assert_eq!(second(64.0, &[]), "12/1 廿三", "没有天气时显示农历");
    }

    #[test]
    fn ink_follows_the_taskbar() {
        let bar = |light| Bar {
            size: (64.0, 40.0),
            time: "1:00",
            today: Date::new(2026, 12, 1),
            light,
            hover: false,
            lunar: false,
            weather: &[],
        };
        assert_eq!(paint_bar(&bar(true), measure).background, Color(0x000000));
        assert_eq!(paint_bar(&bar(false), measure).background, Color(0xFFFFFF));
        assert!(backdrop(false) == 0.0 && backdrop(true) > 0.0);
    }
}
